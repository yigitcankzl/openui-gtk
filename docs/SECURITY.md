# Security

The renderer shows programs written by a model. The model is treated as untrusted input: it can
ask for anything the language allows, but it can only reach what the host registered, inside
the limits below. This page covers what is enforced, how it is tested and what is not covered.
Test evidence is in `crates/openui-gtk-tests/tests/gtk_security.rs` (M5) and the M2 suites
(`gtk_forms`, `gtk_go_gate`). Results are in STATUS.md.

## Threat model

| Input | Trust | Reaches |
| --- | --- | --- |
| Program text (stream chunks, patches) | untrusted | parser, evaluator, widgets |
| Tool calls (`Query`, `Mutation`) made by the program | untrusted requests | host tool handlers, only by name |
| Tool results and errors from the host | trusted host data, rendered as text | diagnostics, UI |
| URLs and image sources in the program | untrusted | URL policy, image policy |
| LibrarySpec, registered tools, components, confirm handler | trusted host code | everything |
| MCP servers given to `openui-gtk-run --mcp` (command, environment) | trusted host choice | the tools the program references, under the SDK policy |

There is no code execution path from the program. Model text is never compiled, never run as
Rust/CSS/shell, never rendered as HTML (no WebKit), and never used as a file path or a CSS
selector.

## Tools

- **Allowlist.** A program can only call tools the host registered on that view
  (`register_tool`, `register_tool_with`). Unknown names fail with `tool-not-found` and nothing
  runs. Tools live on one view: other views never see them.
- **Query vs mutation.** `ToolOptions::queries_only()` / `mutations_only()`; a call of the wrong
  kind fails with `tool-not-allowed`.
- **Arguments.** An optional JSON Schema subset (`ToolOptions::with_input_schema`) is checked before
  the handler runs (`tool-invalid-arguments`).
- **Timeouts, concurrency, stale replies.** Per-tool timeout (`tool-timeout`) and
  `max_concurrent`; a view-wide cap `Limits::max_tool_calls_in_flight` (default 16) holds across
  all tools. Replies after `cancel()`, `reset()` or a new program are dropped
  (`tool-stale-reply`); replies after the view is dropped are ignored. `NodeHandle` calls after
  the view is dropped are no-ops.
- **Destructive mutations need confirmation.** `ToolOptions::destructive()` marks a
  mutation as destructive. Before each call the view asks the host's handler
  (`OpenUiView::set_confirm_handler`) with a `ConfirmRequest` (tool, arguments, statement,
  request id). **Default deny:** with no handler the call fails with
  `tool-confirmation-required`; a denial or a dropped `ConfirmResponder` fails it with
  `tool-confirmation-denied`. A destructive tool cannot run from a `Query`. An answer that
  arrives after `cancel()`/`reset()` is ignored; an approval for a tool that was unregistered
  meanwhile does not run anything. Double clicks while a confirmation is open do not ask twice
  or run twice. This is the only confirmation API: the earlier per-handler wrapper
  (`with_confirmation`) was removed because a host could register a destructive handler
  without it and nothing would ask (D-022). The confirmation is a property of the tool's
  registration, so the same handler code cannot be exposed unconfirmed by mistake. The
  inventory (`discontinue_item`) and triage (`close_issue`) examples and the Workbench use it,
  each host with its own dialog text.
- **Failed validation.** A form submit with invalid fields runs no action plan, asks for no
  confirmation and calls no tool.

## MCP servers (`openui-gtk-run --mcp`)

The runner can serve a screen's tools from Model Context Protocol servers
(`crates/openui-gtk-run/src/mcp.rs`, `mcp_bridge.rs`; D-024).

- **The host picks the server, never the model.** The command comes only from the person
  running `openui-gtk-run` (`--mcp "COMMAND ARGS"`). Nothing in a `.oui` file or in model
  output can name, start or change a server, its arguments or its environment. The command is
  split into words like a shell would (quotes, backslashes) but never run through a shell: no
  variables, globs, pipes or redirections.
- **A server is trusted host code**, like a registered handler: it runs with the user's
  rights, and its answers are host data rendered as text. Only run servers you would run
  yourself.
- **Only referenced tools.** The runner registers the tools the program references
  (`program_tools`) that a server lists, narrowed by `--mcp-allow a,b`; every other server
  tool is unreachable from the screen. A tool offered by two servers is an error (no silent
  pick). Unknown tools keep the "not provided" banner.
- **The SDK policy still applies.** Each tool gets the server's `inputSchema` as its argument
  schema (the SDK's subset; other keywords are ignored, so validation can be looser than the
  server's own), the kind of its call site (`queries_only` / `mutations_only`), a per-call
  timeout (`--mcp-timeout`, default 30 s) and the view-wide in-flight limit.
- **Destructive tools ask first.** `destructiveHint: true`, or a name with a destructive word
  (`delete`, `remove`, `discontinue`, ..., the exporter's list) on a tool not marked
  `readOnlyHint: true`, registers the tool with `ToolOptions::destructive()`. The runner's
  dialog names the tool, the server and the (redacted, shortened) arguments; **Cancel** is
  the default button, and closing the dialog or Escape denies. Annotations are hints from the
  server: a server that wrongly marks a destructive tool read-only, with a harmless name, is
  not caught (the server is trusted).
- **Environment.** Servers start with a cleared environment: only `HOME LOGNAME PATH SHELL
  TERM USER` (the default set of the official MCP SDKs) and the variables named with
  `--mcp-env KEY`. Values are never printed; they are registered with `register_secret`, so
  view diagnostics and the server's stderr lines (echoed with a `[mcp NAME]` prefix and kept
  for error messages) show `[REDACTED]` instead.
- **Robustness.** Messages over 8 MiB are discarded (the call fails with
  `mcp-payload-too-large`); stdout lines that are not JSON-RPC are skipped and counted; a
  server that exits fails every pending call with `mcp-server-exited`; the write queue is
  bounded (`mcp-busy` instead of blocking the GTK main loop); calls the view gives up on are
  cancelled on the server (`notifications/cancelled`). On exit the runner closes the server's
  stdin, waits 1.5 s and kills it. Server-to-client requests other than `ping` (sampling,
  roots, elicitation) are refused with "method not found".
- Tested in `crates/openui-gtk-run/tests/mcp_protocol.rs` (scripted fake server) and
  `mcp_gtk.rs` (the real `inventory-mcp`, real widgets, Xvfb).

## Limits

All limits are per view, configurable with `ViewOptions::with_limits(Limits::default()...)` and
`ViewOptions::with_max_source_bytes`. Exceeding one never crashes: the view keeps its last good
UI, records an Error diagnostic with the code below and (for source limits) refuses the input
with `ErrorKind::LimitExceeded`.

| Limit | Default | Code | Effect |
| --- | --- | --- | --- |
| Source bytes (`max_source_bytes`) | 1 MiB | `limit-source-bytes` | chunk/program refused, stream cancelled |
| Statements (`max_statements`) | 10,000 | `limit-statements` | chunk/program refused |
| Bracket nesting in the source (`max_source_depth`) | 48 | `limit-source-depth` | chunk/program refused |
| Evaluation work (`max_eval_steps`) | 1,000,000 | `too-large` (runtime) | evaluation stops, last tree kept |
| Rendered depth (`max_depth`) | 48 | `limit-depth` | deeper nodes dropped |
| Rendered nodes (`max_nodes`) | 20,000 | `limit-nodes` | later nodes dropped |
| List/table items (`max_list_items`) | 10,000 | `limit-list-size` | lists truncated |
| Tool calls in flight (`max_tool_calls_in_flight`) | 16 | (queued) | later calls wait |
| Image bytes (`ImagePolicy::with_max_bytes`) | 8 MiB | image error text | image refused |
| Image pixels (`ImagePolicy::with_max_pixels`) | 24 MP | image error text | refused from the header, before decoding |
| Image fetches at once (`with_max_concurrent_fetches`) | 4 | (queued) | later fetches wait |
| Image fetch time (`with_timeout`) | 10 s | image error text | fetch abandoned |

The evaluation budget needed a patch to the vendored runtime
(`crates/openui-gtk-lang/PATCHES.md`, 0002). The source scan is incremental: streaming a program
one byte at a time costs the same as pushing it at once.

## URLs, files and images

- **Links and `@OpenUrl`.** Only `http`/`https` URLs with a host leave the view, and only as a
  host event (`open_url`); the SDK never opens a browser itself. `javascript:`, `file:`,
  `data:`, relative and malformed URLs are dropped with an `unsafe-url` warning (M5: this
  covered `Link` already; `@OpenUrl` in action plans was not filtered before).
- **Images.** By default only `data:` URIs load. Local files need
  `ImagePolicy::with_asset_dir` and must stay inside that directory after resolving symlinks
  and `..`. Web images need a host fetcher (`with_http_fetcher`); the SDK opens no sockets.
- **Image cache (M5 fix).** The shared decode cache is consulted only after the asking view's
  own policy accepted the source and is keyed by the resolved source; a cached image larger
  than the asking view's byte or pixel limit is not reused. Before M5 a view without file
  access could show a local file another view had loaded.
- **Decoder memory (M5 fix).** Pixel limits are checked from the image header before any
  pixel buffer exists; bytes are fed in 16 KiB pieces and feeding stops at the first refusal.
  Before M5 a 60000 x 60000 PNG header made the PNG loader allocate the full image (the test
  process was OOM-killed).

## Text, markup and CSS

- All model text is shown literally (GTK labels with markup off, or markup built by the SDK
  with every model string escaped). Markdown is rendered natively; HTML in it is shown as text.
  The security suite feeds markup, entities and `<a href="javascript:">` through 11 text
  components and checks nothing is interpreted and no link can open.
- CSS comes only from the SDK's own stylesheet with palette tokens. Model colors are validated
  as colors and turned into generated class names (`openui-raw-fg-<hex>`), at most 256 of them;
  model text never reaches a selector or a declaration. The suite checks every CSS class in an
  injected page matches `[a-z0-9_-]+`.

## Secrets

- `redact_secrets(text)` masks common credential shapes (OpenAI/Anthropic `sk-` keys, AWS,
  GitHub, Slack, Google, Hugging Face tokens, JWTs, PEM private keys, `Bearer`/`Basic` values,
  and `api_key=` / `"password":` style assignments) and every value registered with
  `register_secret` (process-wide).
- `OpenUiView::diagnostics()` returns redacted diagnostics, so tool error messages with keys in
  them do not reach logs or recordings through the SDK. Hosts that log their own strings should
  call `redact_secrets` themselves.
- `scripts/secret-scan.sh --history` scans tracked files and the branch history for
  credentials and tracked `.env` files (the only matches are the fake keys in the redaction
  tests, which are allowlisted by file).

## Dependencies

`scripts/license-audit.py` reads `cargo metadata` (offline) and checks every crate's license
against a permissive allowlist; the result is `artifacts/licenses.json`. cargo-deny is not
installed locally (no sudo, no network installs), so advisories are not checked locally; the
CI workflow has a `cargo-deny` job, which has not run (no remote).

## Fuzzing

`gtk_security` runs a seeded fuzz pass (240 mutated programs with hostile fragments, random
chunking and clicks, seed `0x5eed0005`) in real GTK under `catch_unwind`; the M4 parser and
stream fuzzers cover the text layer. Fuzzing is bounded and seeded, not coverage-guided.

## Not covered

- The host's own tool handlers, fetchers and confirmation UI: the SDK passes them validated
  requests; what they do is the host's responsibility.
- Denial of service through GTK itself (very large fonts, pathological Pango text) beyond the
  limits above.
- Side channels, and anything requiring a sandbox (the renderer runs in the host process).
