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
| `set_theme(theme) -> Result<()>` | `System`/`Light`/`Dark` toggle scoped CSS classes without recreating widgets | `NotImplemented` for `Theme::HighContrast` (M1) |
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
- Planned additions (M2): timeouts, concurrency limits, argument schemas, confirmation for
  destructive mutations.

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
3. `mount_children` when the ordered child widget list changed; place exactly these widgets,
   never remove-and-re-add one that stays (`sync_box_children` does this for `gtk::Box`).
4. `dispose` once when the node leaves the tree.
5. Widgets report user input via `ctx.handle()` (`NodeHandle`, clone into signal handlers):
   `user_input(prop, field_type, value)` writes the bound `$name` (or the form field) and
   `activate(prop)` runs the action plan (or sends the label). Both act on the node's current
   props; both are ignored while the reconciler applies a render (signal guard).

### Additions in M3 (additive; nothing above changed)

- `NodeHandle::open_url(&self, url: &str)`: emits `ViewEvent::Host(HostEvent { kind: "open_url",
  params: {"url": url}, .. })` (ignored while a render is applied). Markdown links and the
  YouTube placeholder use it; the SDK never opens anything itself.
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

## M0 implementation status

Implemented and tested: every method above. Built-in factories in M0: `Col`, `Row`, `Stack`,
`Card`, `Form` (boxes), `Text`, `Title` (labels), `Input` (entry), `Button`; anything else
renders a visible placeholder with a `renderer-unknown-component` diagnostic. Full component
coverage is tracked in `artifacts/coverage.json` (all entries `missing` until M1-M3 attach tests).
