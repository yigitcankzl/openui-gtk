# openui-gtk public API (frozen at M0)

This is the contract later milestones build on. Additions are allowed (new methods, new
`#[non_exhaustive]` enum variants, new `ViewOptions` fields); renaming or changing the
signatures below needs a decision entry in `docs/DECISIONS.md`. Rustdoc on each item is the
detailed reference (`cargo doc -p openui-gtk --open`).

Crate: `openui-gtk` (`crates/openui-gtk`). Feature `adwaita` (optional) enables libadwaita
integration. All calls happen on the GTK main thread.

## Library functions

`Library::intelligent_ui()` carries implementations of all 59 functions of the pinned spec
(`openui_gtk::functions`, no GTK types). `Library::intelligent_ui_spec_only()` is the spec alone.
`Library::with_intelligent_ui_functions(FunctionEnv)` installs them on any library with a chosen
`FunctionEnv`: clock (`with_clock`, `with_fixed_clock`), time zone (`with_utc_offset`, seconds
east of UTC at an instant) and random source (`with_random`); the default is the system clock,
the system zone (GLib) and a process-seeded generator. `functions::call(env, name, args)` calls one
function without a runtime (arguments are not schema-checked then). Behaviour and limits:
`docs/COVERAGE.md`.

## Entry points

```rust
let library = Library::intelligent_ui()                      // pinned upstream LibrarySpec + the
                                                             // 59 library functions (pure Rust)
    .with_function("Upper", |args| Ok(json!(/* ... */)));    // host impls replace by name
let library = Library::from_json_str(spec_json)?;            // or the host's own LibrarySpec

let view = OpenUiView::new(library, ViewOptions::default());
window.set_child(Some(&view.widget()));                      // one stable root widget
```

| Method | Semantics | Errors |
| --- | --- | --- |
| `OpenUiView::new(library, options)` | empty view; requires `gtk::init` | - |
| `widget() -> gtk::Widget` | the view's root container (`gtk::Box`, CSS class `openui-view`); same widget for the view's lifetime | - |
| `push(chunk) -> Result<()>` | append streaming text (any split); state updates now, render on next idle | `InvalidState` after `finish`/`cancel`; `LimitExceeded` over `max_source_bytes` |
| `finish() -> Result<()>` | end the stream: final parse, queries start | `InvalidState` if already ended or cancelled |
| `set_program(source) -> Result<()>` | replace with a complete program; user-changed state and surviving widget keys are kept | `LimitExceeded` |
| `apply_patch(patch) -> Result<()>` | merge an edit (changed statements, spec section 7) into the program | `InvalidState` while streaming |
| `reset()` | drop program, state, widgets, queued effects; older tool replies become stale | - |
| `cancel()` | stop the stream where it is; later chunks rejected; in-flight replies ignored | - |
| `state_snapshot() -> serde_json::Map` | the state store (`$name` values, form values) | - |
| `diagnostics() -> Vec<Diagnostic>` | last render's language + renderer problems, recent tool problems | - |
| `register_tool(name, handler) -> Result<()>` | allowlist a host tool for `Query`/`Mutation` | `InvalidArgument` (empty name) |
| `register_component(name, factory) -> Result<()>` | add/replace a native factory; mounted widgets of that type are recreated next render | `InvalidArgument` |
| `on_event(f) -> SubscriptionId` / `remove_event_listener(id)` | observe `ViewEvent::Host(HostEvent)` and `ViewEvent::Rendered(RenderStats)` | - |
| `set_theme(theme) -> Result<()>` | `System` (follows the desktop dark preference live), `Light`, `Dark`, `HighContrast` (follows dark/light too) toggle scoped CSS classes without recreating widgets; a new view starts on `System` | - |
| `flush()` | run queued effects and render now (tests, synchronous hosts) | - |
| `source()`, `render_tree()`, `widget_for_key(key)`, `mounted_count()` | introspection for inspectors and tests | - |

Errors are `openui_gtk::Error { kind: ErrorKind, message }`; the SDK does not panic on model
output or unsupported calls. `ErrorKind`: `NotImplemented`, `InvalidLibrary`,
`InvalidArgument`, `InvalidState`, `LimitExceeded`, `Stale` (non-exhaustive).

## Tools (`effects.rs`)

```rust
view.register_tool("list_items", sync_tool(|call: &ToolCall| Ok(json!({"rows": []}))))?;
view.register_tool("save_item", |call: ToolCall, responder: ToolResponder| {
    // answer now or later, on the main thread
    glib::timeout_add_local_once(dur, move || responder.resolve(Ok(json!({"ok": true}))));
})?;
```

- `ToolCall { tool, args: serde_json::Value, kind: ToolKind::{Query, Mutation}, statement, request_id }`.
- `ToolResponder::resolve(Result<Value, String>)` exactly once; consumed by value. A reply after
  `reset`/`cancel`/view drop is ignored and reported (`tool-stale-reply`).
- Unregistered tools never run: the runtime gets `tool-not-found`, a `tool-not-registered`
  diagnostic is recorded, and a plan waiting on that mutation stops.
- M2 adds tool options, structured errors and cancellation (additive, see "M2 additions").
  Destructive mutations need the user's confirmation: `ToolOptions::destructive()` +
  `set_confirm_handler`, deny by default (see "M5 additions"; the only confirmation API, D-022).

## Component registry (`registry.rs`)

```rust
pub trait ComponentFactory: 'static {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget;
    fn update(&self, widget: &gtk::Widget, old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome;
    fn mount_children(&self, widget: &gtk::Widget, children: &[MountedChild<'_>], ctx: &NodeContext) {}
    fn dispose(&self, widget: &gtk::Widget, ctx: &NodeContext) {}
}
pub enum UpdateOutcome { Updated, Replace }
pub struct MountedChild<'a> { pub slot: &'a str, pub key: &'a WidgetKey, pub widget: &'a gtk::Widget }
pub fn sync_box_children(container: &gtk::Box, children: &[MountedChild<'_>]);
```

Contract (also in the `registry` rustdoc):
1. `create` once per new key; returns an unparented widget.
2. `update` only when the node's own props changed (children compared by key). Update in place
   and return `Updated`; return `Replace` only when impossible (focus/caret inside are lost).
3. `mount_children` when the ordered child widget list changed, after `create`/`update` of the
   node, or when a child is no longer attached under the node's widget; it must be idempotent.
   Place exactly these widgets, never remove-and-re-add one that stays (`sync_box_children`
   does this for `gtk::Box`). A container may hold children inside inner widgets (a frame, a
   popover); "attached" means anywhere under the node's widget.
4. `dispose` once when the node leaves the tree.
5. Widgets report user input via `ctx.handle()` (`NodeHandle`, clone into signal handlers):
   `user_input(prop, field_type, value)` writes the bound `$name` (or the form field) and
   `activate(prop)` runs the action plan (or sends the label). Both act on the node's current
   props; both are ignored while the reconciler applies a render (signal guard).
   `open_url(url) -> bool` (added in M1) emits an `open_url` host event for an absolute
   http(s) URL and returns `false` (nothing emitted) for anything else; the SDK never opens it.

### Additions in M3 (additive; nothing above changed)

- Markdown links and the YouTube placeholder use M1's `NodeHandle::open_url`.
- `NodeHandle::is_streaming(&self) -> bool`: whether the program is still streaming
  (`Celebration` ignores changes until it ends, as upstream's `paused`).
- `ImageFactory::new(ImagePolicy)` and `ImagePolicy` (`with_asset_dir`, `with_http_fetcher`,
  `with_max_bytes`, `with_max_pixels`, `with_timeout`), `ImageFetchDone =
  Box<dyn FnOnce(Result<Vec<u8>, String>)>`. The built-in `Image` uses
  `ImagePolicy::default()` (data: URIs only, 8 MiB, 24 MP, 10 s); a host allows more with
  `view.register_component("Image", ImageFactory::new(policy))`.
- `#[doc(hidden)] __data_testing`: test hooks for the M3 widgets, not part of the contract.

## Render tree (`node.rs`, no GTK types)

`RenderNode { key: WidgetKey, component, statement: Option<String>, props: IndexMap<String, PropValue>, partial }`
with `PropValue::{Null, Bool, Number, String, List, Map, Node, Binding { target, value }, Action(ActionPlan)}`.
Helpers: `prop`, `str_prop`, `f64_prop`, `bool_prop`, `children()`, `find(key)`, `same_own_props`.
`ActionPlan` is opaque (`describe()` for inspectors).

`WidgetKey` rules (D-004): `@root`, `<parent>/<prop>/@<statement>[#n]` for statement children,
`<parent>/<prop>.<index>` positional fallback for anonymous inline children. Never text hashes.

## Events and diagnostics

- `HostEvent { kind, params, message, form_state, form_name }`: `continue_conversation`,
  `open_url`, or a library action name (spec section 6.3 shape).
- `RenderStats { created, updated, reused, replaced, disposed }` per render pass.
- `Diagnostic { severity, source: DiagnosticSource, code, message, statement, component, key }`.
  Upstream codes for language problems (`unknown-component`, `tool-not-found`, ...), SDK codes
  `renderer-unknown-component`, `renderer-effect-limit`, `tool-not-registered`, `tool-stale-reply`.

## Not part of the contract

The vendored runtime (`openui_lang`) is an implementation detail behind `runtime_adapter.rs`;
none of its types appear in the public API except through `ActionPlan` (opaque).

## Implementation status

Implemented and tested: every method above. Built-in factories after M1: layout (`Col`, `Row`,
`Box`, `Grid`, `Card`, `Carousel`, `Popover`, `Divider`, `Spacer`), text (`Title`, `Text`,
`Caption`, `Label`, `Badge`, `Link`, `List`, `ListItem`, `Quote`, `Code`), `Icon` (partial
lucide map), `Stack`, and from M2 the forms set (`Button`, `IconButton`, `Pressable`, `Input`,
`TextArea`, `Select`, `SegmentedControl`, `Slider`, `Checkbox`, `RadioGroup`, `DatePicker`,
`Timer`, `Form`). Anything else renders a visible
placeholder with a `renderer-unknown-component` diagnostic. Per-component status and test
references are in `artifacts/coverage.json`.

## M2 additions (additive; nothing above changed meaning)

Tools (`effects.rs`, `OpenUiView`):

| Item | Meaning |
| --- | --- |
| `register_tool_with(name, handler, ToolOptions) -> Result<()>` | `register_tool` is `register_tool_with(.., ToolOptions::default())` |
| `ToolOptions::default().with_timeout(d).with_max_concurrent(n).with_input_schema(json).queries_only()` / `.mutations_only()` | timeout (call fails with `tool-timeout`, responder marked cancelled, late reply ignored); at most `n` calls in flight (the rest queue, FIFO); arguments checked against a JSON Schema subset before the handler runs (`tool-invalid-arguments`, the handler never runs); allowlist per kind (`tool-not-allowed`, e.g. a query-only tool used by a `Mutation`) |
| `ToolResponder::reject(ToolError)` | structured failure; `ToolError::new(code, message).retryable(bool)`; a code other than `tool-error` is also recorded as a diagnostic with that code |
| `ToolResponder::is_cancelled()` | true once the call is superseded (a newer fetch of the same query), timed out, reset, cancelled or the view dropped; the reply is then ignored |
| `query_status(statement) -> Option<QueryStatus { loading, error, has_result }>` | fetch state of a `Query` statement |
| `refresh()` | re-runs every query now (no-op while streaming) |
| `pending_tool_calls() -> usize` | calls started and not yet answered |

Rules: handlers are called with no SDK borrow held (they may call back into the view); a query
fetch made stale by a newer one of the same statement is cancelled (or skipped when both are
queued in one flush); replies carry the view generation; nothing runs while the program
streams (actions are refused with the `action-while-streaming` diagnostic and action controls
are insensitive), so partial streams never start mutations.

`NodeHandle` (for custom factories): `value(prop)` (the node's prop as last rendered, form
field values included), `is_alive()`, `is_applying()`, `activate_with(prop, message,
send_without_plan)`, `validate()` (blur: check this field's rules inside a `Form`), `submit()`
(keyboard submit: activate the form's first sending `Button`).

Forms (spec 5.3/5.4, upstream Intelligent UI semantics):
- A field's name is its `name` prop, else its statement id, else its label. An input whose value
  is not a `$binding` stores its edits as a form field (`{value, componentType}`), shown in
  `state_snapshot()` and sent as `formState`.
- Rules apply only inside a `Form`: checked on blur, cleared when the field is edited, and all
  checked before any send (no plan, `@ToAssistant`, a library action, or `@Run` of a
  mutation). A send with an error does nothing; `@Set`-only plans never validate.
- Enter in a single-line `Input` inside a `Form` activates the form's first sending `Button`
  exactly once.
- Reserved render-tree props written by the SDK before factories run (never by the model):
  `__openui_error` (the field's error), `__openui_form` (the enclosing form name),
  `__openui_streaming` (on action controls while streaming). Exported as `ERROR_PROP`,
  `FORM_PROP`, `STREAMING_PROP`.

New diagnostic codes: `tool-timeout`, `tool-not-allowed`, `tool-invalid-arguments`,
`tool-late-reply`, `action-while-streaming`, plus the code of any `ToolError` a host rejects with.

Built-in form factories (M2): `Button`, `IconButton`, `Pressable`, `Input`, `TextArea`,
`Select`, `SegmentedControl`, `Slider`, `Checkbox`, `RadioGroup`, `DatePicker`, `Timer`, `Form`.
Statuses and the remaining gaps are in `artifacts/coverage.json`.

## Prompt generation (T0.16)

`openui_gtk::prompt::generate_system_prompt(&spec_json, &PromptOptions)` (or
`Library::system_prompt(&PromptOptions)`) is a pure-Rust port of upstream
`generateSystemPrompt({ library, promptOptions })` (`@openuidev/lang-core` 1.3.0) and returns the
same bytes (`tests/fixtures/local/prompts/`, test `prompt_golden`). `PromptOptions` mirrors the
upstream options (spec `prompt.md` 4.2): `tool_calls` / `bindings` (`None` = upstream default),
`builtin_functions` (true = `builtinFunctions: true`), `disable_builtin_functions`
(`builtinFunctions: false`), `edit_mode`, `inline_mode`, `tools: Vec<ToolDescriptor>`, `preamble`,
`examples`, `tool_examples`, `additional_rules`, with `with_*` builders and
`from_json` / `to_json` for upstream's JSON form. A `ToolDescriptor` with no description, schemas
or annotations is a bare tool name. Options are merged over the spec's top-level keys, as upstream
does.

## M6 additions (additive; nothing above changed meaning)

**Tool activity.** `ViewEvent::Tool(ToolActivity)` reports every tool request the session sees:
`ToolActivity { request_id, tool, kind: Option<ToolKind>, statement, phase }` with
`ToolPhase::{Started { args }, Queued { args }, Refused { code, message },
Succeeded { result }, Failed { code, message }, Ignored { code }}`. Refusals cover
not-registered, not-allowed and invalid-args; `Ignored` covers stale, late and superseded replies.
Payloads are the raw values; redact before logging (see `inspect::redact`).

**Confirmation.** M6 shipped a per-handler wrapper (`with_confirmation` / `Confirmation`, code
`tool-denied`). It was **removed** in favour of the M5 policy flag (`ToolOptions::destructive()` +
`OpenUiView::set_confirm_handler`, codes `tool-confirmation-required` / `-denied`), see D-022.
Migration: register the tool with `.destructive()` instead of wrapping its handler, and move the
dialog into `view.set_confirm_handler(|request: ConfirmRequest, responder: ConfirmResponder| ...)`
(`responder.approve()` / `responder.deny()`; the tool name and arguments are in `request`).

**Inspector (`openui_gtk::inspect`).** `Inspector::attach(&view)` listens to a view and keeps:
`nodes() -> Vec<NodeRecord { key, depth, component, statement, native_type, outcome,
changed_props, reuse_streak, partial }>` (`NodeOutcome::{Created, Updated, Reused, Replaced}`,
decided per pass from the mounted widget and the node's own props), `node(key)`,
`totals() -> Totals { renders, created, updated, reused, replaced, disposed, tool_calls,
tool_failures }` (per-node outcomes add up to `RenderStats`, test `workbench_gtk`),
`last_render_stats()`, `activity() -> Vec<ActivityRecord>` (tool history with redacted payloads and
durations), `latency() -> Latency { samples, last, p50, p95, max }` (input chunk to widgets,
started by `mark_input()`), `connect_changed`, `clear`, `detach`. `redact(&Value)`,
`redact_text` and `is_secret_key` mask values under secret-looking keys (`pass`, `secret`,
`token`, `api_key`, `authorization`, `cookie`, `credential`, `session`, ...) and strings that look
like bearer tokens or API keys.

**Transport (feature `transport`).** `openui_gtk::transport`:
- `Recording` (format `openui-gtk-recording/1`): `id`, `title`, `provenance`
  (`Provenance::Live` or `Provenance::AuthoredFixture`), optional `model`, `prompt`, `library`,
  `tools`, `created`, `end` (`StreamEnd`), `notes`, `chunks: Vec<RecordedChunk { t_ms, text }>`,
  `final_sha256`. `from_json_str` verifies the hash and monotonic timestamps; `verify`,
  `to_json_string`, `full_text`, `duration_ms`. `author_fixture(...)` splits a hand-written
  program into deterministic chunks labelled `authored-fixture` (never presented as model
  output); `Recorder` captures a live stream.
- `ReplayPlayer::new(recording, sink)` feeds chunks to `sink(StreamEvent)` with the recorded timing
  on the thread-default main context: `play`, `pause`, `cancel`, `set_speed` (0 = instant),
  `state() -> PlayerState`, `position`, `connect_changed`. Hosts push chunks into the view exactly
  as for a live stream.
- `StreamEvent::{Chunk(String), Done, Error(TransportError)}`,
  `TransportErrorKind::{Config, Connect, Http(u16), Timeout, Disconnected, Protocol, Provider,
  Cancelled}`; `SseDecoder` and `parse_chat_delta` for OpenAI-style event streams.

**Live (feature `live` = `transport` + TLS).** `LiveConfig::from_env()` reads `OPENUI_MODEL`
(required), `OPENAI_BASE_URL` (default `https://api.openai.com/v1`), `OPENAI_API_KEY`, and
`OPENUI_TIMEOUT_SECS`; there is no other configuration source. The key is a `Secret` whose
`Debug`/`Display` never print the value; error messages are passed through `redact_error`, and
recordings never contain it. `LiveStream::start(config, messages)` runs the HTTP/1.1 + SSE client
on a worker thread with a bounded channel; the host drains it with `try_next()` on the main thread.
`cancel()` never blocks (it shuts the socket down); `[DONE]`, connect/idle/total timeouts, HTTP
errors, provider errors, non-SSE responses and disconnects end the stream with a typed event.
Tested against local mock servers (`tests/transport_live.rs`) and used against a real model for
the recordings in `recordings/live/` (EVALS.md section 4).
## M4 additions (streaming, scheduling, instrumentation; additive)

| Item | Meaning |
| --- | --- |
| `push(chunk)` | unchanged signature; now only appends. The text received since the last render is parsed in one call at the next render, or at once by anything that reads the program (`state_snapshot`, `query_status`, `flush`, `finish`, `cancel`, user input), so the laziness is not observable |
| `push_bytes(bytes) -> Result<()>` | raw UTF-8 bytes; a character split across calls is held until complete, invalid bytes become U+FFFD; `finish` turns an incomplete tail into U+FFFD |
| `Utf8Decoder` (`decode`, `finish`, `pending_bytes`, `replacements`) | the same streaming decoder for hosts that decode themselves |
| `ViewOptions::frame_interval` / `with_frame_interval(d)` | the shortest time between two renders while text streams (default 16.667 ms; when a flush took longer, the next waits that long, so streaming uses at most about half the main thread). `Duration::ZERO`: render on every idle. Input, tool replies, `finish`, `set_program`, `apply_patch` are never paced |
| `ViewOptions::max_unparsed_bytes` / `with_max_unparsed_bytes(n)` | backpressure: when more streamed text than this waits, `push` parses it before returning (default 64 KiB); text is never dropped |
| `render_scheduled() -> bool` | a render is scheduled and has not run (tests wait for it) |
| `unparsed_bytes() -> usize`, `stream_sequence() -> u64` | the backlog a transport can throttle on; chunks received in this stream |
| `RenderStats` (now `#[non_exhaustive]`) | adds `skipped` (nodes in unchanged subtrees, not visited), `parse_us`, `build_us`, `apply_us` (main-thread time of the runtime work, the render tree build and the GTK apply of this pass) and `sequence` (stream sequence shown; never decreases within a stream) |
| `instrumentation::counters() -> Counters` | per-thread live objects: `live_sessions`, `scheduled_renders`, `wake_timers` (query refreshes), `timer_sources` (running `Timer` widgets), and the cumulative `child_moves` |
| `sync_box_children` | same signature; a reorder now moves the fewest children (those outside the longest run already in order) |

Scheduling: at most one flush is scheduled per view. A paced flush runs on the widget's frame
clock when the view is mapped (with a 250 ms backstop timeout for a hidden window), else on a
GLib timeout; an unpaced one at the next idle. `reset` and dropping the view cancel the
scheduled flush and all query wake-ups; `cancel` renders the text accepted before it.

Reconciler: compares the new tree with the one rendered last. An identical subtree whose
children are still attached is skipped as a whole (no factory or GTK call). Keys that collide
(only possible through model-written map keys) get `~n` appended and a
`renderer-key-collision` warning. A disposed widget is never reused.

Diagnostic codes added: `renderer-key-collision`.

## M5 additions (hardening; additive)

| Item | Contract |
| --- | --- |
| `Limits` (`#[non_exhaustive]`, `Default`, `with_max_statements`, `with_max_source_depth`, `with_max_eval_steps`, `with_max_depth`, `with_max_nodes`, `with_max_list_items`, `with_max_tool_calls_in_flight`) | per-view resource limits; defaults 10,000 statements, nesting 48, 1,000,000 evaluation steps, render depth 48, 20,000 nodes, 10,000 list items, 16 tool calls in flight (table in docs/SECURITY.md) |
| `ViewOptions::limits` / `with_limits(Limits)` | the view's limits; `max_source_bytes` stays where it was |
| `push`, `set_program`, `apply_patch` | also refuse text over the statement or nesting limit (`LimitExceeded` + Error diagnostic `limit-statements` / `limit-source-depth`); a refused streamed chunk (also over `max_source_bytes`, now with a `limit-source-bytes` diagnostic) cancels the stream as by `cancel()`; a refused `set_program`/`apply_patch` keeps the previous program |
| rendering | nodes past `max_depth`/`max_nodes` and list items past `max_list_items` are dropped before widgets are built (`limit-depth`, `limit-nodes`, `limit-list-size`); evaluation past `max_eval_steps` stops with the runtime's `too-large` |
| `ToolOptions::destructive()` | marks a mutation-only tool as destructive: every call waits for the view's confirm handler; without one it fails with `tool-confirmation-required` (deny by default); a denial fails with `tool-confirmation-denied`. Calls waiting for an answer count in `pending_tool_calls()` but not against concurrency limits or timeouts |
| `set_confirm_handler(Fn(ConfirmRequest, ConfirmResponder))` / `clear_confirm_handler()` | `ConfirmRequest { tool, args, statement, request_id }` (`#[non_exhaustive]`); `ConfirmResponder::approve()` / `deny()` (now or later, main thread), `is_cancelled()`; dropping it denies; answers after `reset`/`cancel` are ignored. `ConfirmHandler` is the trait behind it (blanket impl for closures) |
| `redact_secrets(&str) -> Cow<str>`, `register_secret(&str)`, `REDACTED` | masks credential shapes and registered values (process-wide); `diagnostics()` returns redacted diagnostics; `inspect::redact`/`redact_text` apply it too |
| `ImagePolicy::with_max_concurrent_fetches(n)` (default 4), `fetches_in_flight()` | host fetches per policy at once; the rest wait |
| `@OpenUrl` | only absolute http(s) URLs reach the host as `open_url`; others are dropped with an `unsafe-url` warning |
| `ToolPhase::Refused` | also for `tool-confirmation-required` / `tool-confirmation-denied`; `ToolPhase::Queued` also when the view-wide limit queues a call |

This is the only confirmation API (D-022). A typical host:

```rust
view.register_tool_with("close_issue", handler, ToolOptions::default().destructive())?;
view.set_confirm_handler(|request: ConfirmRequest, responder: ConfirmResponder| {
    // Ask the person (a dialog naming request.tool and request.args), then, now or later:
    responder.approve(); // or responder.deny(); dropping the responder denies too
});
```

One handler serves every destructive tool of the view; it tells them apart by `request.tool`.
The tool's timeout starts only after approval, so a person can take their time.

## Implementation status at 0.1.0 (supersedes the M1 list under "Implementation status")

Every component of the pinned Intelligent UI library has a built-in factory except `HtmlView`
(no web view; it renders the SDK's visible fallback) and `YouTube` (a placeholder card with an
"Open video" host event). Per-component and per-prop status with test references:
`docs/COVERAGE.md` and `artifacts/coverage.json`. No public signature changed in M7; the
Workbench gained `openui-gtk-demo --tour MARKERS [--size WxH]` (demo binary only, not SDK API),
used by `scripts/capture-demo.sh`.

## Export and use additions (additive; nothing above changed meaning)

**Program introspection (`openui_gtk::program_tools`).** `program_tools(source: &str) ->
Vec<ProgramTool>` lists the host tools a program calls, without a view or GTK: it parses with
the pinned parser (fences and comments ignored, an unfinished tail closed, a later definition
replacing an earlier one) and never evaluates. `ProgramTool { name, kind: ToolKind, statements:
Vec<String>, args: Vec<ProgramToolArg>, defaults: Option<Value> }` (`#[non_exhaustive]`), one
per tool name and kind in first-use order; `ProgramToolArg { key, sample: Option<Value> }` is
the union of argument keys over the call sites, with the literal written there or the
`$state`'s initial value as sample. `defaults` is a query's literal third argument. Tool
names that are not string literals are not listed (a host learns of them through
`tool-not-registered`).

**Runner crate (`crates/openui-gtk-run`, not part of the SDK contract).** Library
`openui_gtk_run`:

| Item | Meaning |
| --- | --- |
| `oui::{write, parse, Header, OuiFile, MAGIC, EXTENSION}` | the `.oui` file: program text, optionally after `#` comment lines `# openui-gtk program v1`, `# title:`, `# generated-by:`, `# source:`, `# date:`, `# tools:` and one blank line; `parse(write(p, h)).program == p` byte for byte; text without the header is a program as is |
| `runner::{build, settle, tree_dump, NOT_PROVIDED}` | the runner surface: an `OpenUiView` whose discovered tools fail with `ToolError` code `tool-not-provided` and a banner naming every missing tool (also tools refused as `tool-not-registered`) |
| `runner::build_with(program, provide: FnOnce(&OpenUiView) -> Vec<String>)` | `build`, but `provide` registers the tools it serves first (returns their names); the rest get the `tool-not-provided` handler. `Runner::provided_tools()`, `Runner::set_info(text)` (a one-line note above the screen) |
| `mcp::{McpClient, ClientOptions, McpTool, McpError, ClientStats, split_command, map_call_result, PROTOCOL_VERSION, SUPPORTED_VERSIONS, DEFAULT_ENV}` | a minimal MCP client over stdio (no GTK): `McpClient::spawn(&[program, args..], &ClientOptions)` runs the `initialize` handshake; `list_tools(timeout)` (follows `nextCursor`), `call_tool(name, args, timeout)` (blocking), `start_call_tool(name, args, on_done)` → request id (callback on a client thread), `cancel(id, reason)` (sends `notifications/cancelled`; the callback never runs), `request` / `start_request` for other methods, `shutdown()` (also on drop of the last clone), `is_alive`, `pending`, `stats`, `stderr_tail`, `server_info`, `protocol_version`. Error codes: `mcp-spawn-failed`, `mcp-server-exited`, `mcp-timeout`, `mcp-cancelled`, `mcp-protocol`, `mcp-payload-too-large`, `mcp-error` (JSON-RPC error), `mcp-tool-error` (`isError: true`), `mcp-busy`. `ClientOptions { label, env, max_message_bytes (8 MiB), connect_timeout (10 s), echo_stderr }`; the child gets `DEFAULT_ENV` plus `env` only |
| `mcp_bridge::{McpBridge, BridgeOptions, ServerConfig, Binding, Server, is_destructive, set_confirm_dialog, confirmation_text}` | `McpBridge::connect(&BridgeOptions)` starts every server and lists its tools; `plan(program) -> Result<Vec<Binding>, String>` binds each referenced tool a server offers (`allow` narrows; two servers offering one referenced tool is an error) with `ToolOptions` (timeout, `inputSchema`, kind from the call sites, `destructive()` when `is_destructive`); `register(view, &bindings) -> Vec<String>`; `set_confirm_dialog(view, &bridge, &bindings)` installs a `GtkAlertDialog` confirm handler (Cancel default, closing denies); `shutdown()` |
| `app::{generate, write, AppOptions, SdkDependency, default_sdk, rust_string_literal, ident, crate_name, is_destructive_name}` | "Export as Rust app": template-based files (`Cargo.toml`, `src/main.rs`, `src/tools.rs`, `README.md`, `.gitignore`); program text reaches Rust only as string literals, identifiers are rebuilt from `[a-z0-9_]`; `write` refuses a non-empty folder |
| `desktop::{install, entry, data_home}` | `.desktop` launcher in `$XDG_DATA_HOME/applications` (quoted `Exec`) |

Binary `openui-gtk-run [--title T] [--export-app DIR | --desktop | --dump-tree OUT |
--screenshot PNG] [--mcp "COMMAND ARGS" ... [--mcp-allow A,B] [--mcp-env KEY ...]
[--mcp-timeout SECS]] FILE.oui` (exit 2 on bad arguments or an unreadable file; exit 1 when an
MCP server cannot be started, fails the handshake, or two servers offer the same referenced
tool). With `--mcp`, `--dump-tree`/`--screenshot` print `provided_tools`, `info`, `mcp`
(servers, their tools and the bindings) and `labels` (the mapped label texts) in the summary. The Workbench
binary adds `--replay ID|FILE [--export-oui FILE] [--export-app DIR] [--dump-tree FILE]` and
`--export-screenshots DIR` (demo binary only, not SDK API).

## Motion and design system additions (additive; nothing above changed meaning)

- `ViewOptions::motion: bool` and `ViewOptions::with_motion(bool)`: native motion for the
  view (enter transitions, count-up numbers, sliding reorders, press feedback). Default:
  `openui_gtk::default_motion()`. Motion plays only while the desktop's
  `gtk-enable-animations` is on and the view is mapped.
- `openui_gtk::set_default_motion(bool)` / `openui_gtk::default_motion() -> bool`: the
  process-wide default for views created afterwards. Before any call it is `true` unless the
  environment variable `OPENUI_GTK_MOTION` is `0`, `off`, `false` or `no`. The SDK's test
  suites and the demo's screenshot modes call `set_default_motion(false)`.
- `OpenUiView::finish_motion()`: ends every running animation of the view at once with the
  exact final values (for screenshots or a settled layout).
- `OpenUiView::running_animations() -> usize`: animations of the view running or waiting for
  their stagger delay.
- `instrumentation::Counters` gains `animations` (live animations on the thread; 0 once every
  view is idle or dropped) and `animations_started` (cumulative).
- Styling: the stylesheet is regenerated from new tokens (docs/DESIGN.md). CSS class names are
  unchanged; card padding is now 24 px (18 px nested) instead of 20 / 16 px, which hosts that
  measured exact offsets will see. While motion is on, the view root also carries the CSS class
  `openui-motion`.

```rust
use openui_gtk::{Library, OpenUiView, ViewOptions};
# gtk::init().unwrap();
// A dashboard that should not move (e.g. a kiosk), whatever the desktop says:
let still = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default().with_motion(false));
```

## judge-fixes additions (additive)

- `Library::openui_default()`: OpenUI's default component library (`@openuidev/react-ui`
  0.20.3, 82 components, `specs/openui-default/`) rendered with native widgets
  (`docs/DEFAULT-LIBRARY.md`). `Library::is_openui_default()`.
  `Library::openui_default_prompt_options()` gives upstream's `openuiPromptOptions` as
  `PromptOptions`. `Library::openui_default_examples()` gives the six `(title, program)` pairs.
  `Library::from_json_str` on a spec with exactly those 82 components picks the same preset.
- `OpenUiView::set_library(library)` resets the view and renders against another library from
  then on. Tools and listeners stay; custom components must be registered again.
  `OpenUiView::library()` returns the current library.
- `ViewOptions::with_placeholders(bool)` (default on since 0.2.0; `false` gives upstream's behaviour of dropping the reference) handles a statement that a list names
  before it has streamed in. That statement renders as an `OpenUiPending` element
  (`openui_gtk::PENDING_COMPONENT`, prop `name`), drawn as a sized shimmer block. The real node
  replaces it under the same key. After `finish()` no placeholder is left.
