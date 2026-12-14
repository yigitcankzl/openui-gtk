//! [`OpenUiView`]: the public entry point. One view = one OpenUI program, its state and its
//! native widget tree. Views never share state.

use std::rc::Rc;

use crate::diagnostics::Diagnostic;
use crate::effects::{QueryStatus, ToolHandler, ToolOptions, ViewEvent};
use crate::error::{Error, ErrorKind, Result};
use crate::library::Library;
use crate::limits::{Limits, SourceScan, limit_diagnostic};
use crate::node::RenderNode;
use crate::registry::ComponentFactory;
use crate::runtime_adapter::{Adapter, Phase};
use crate::session::policy::ConfirmHandler;
use crate::session::{RegisteredTool, Session};
use crate::theme::{self, Theme};

/// Options for a new view. Construct with [`ViewOptions::default`] and the `with_*` methods.
#[derive(Clone, Debug)]
#[non_exhaustive]
pub struct ViewOptions {
    /// The most program text (bytes) a view accepts; `push` beyond it fails with
    /// [`ErrorKind::LimitExceeded`]. Default 1 MiB.
    pub max_source_bytes: usize,
    /// The other resource limits (statements, nesting, nodes, list size, evaluation steps,
    /// tool calls in flight); see [`Limits`]. Added in M5.
    pub limits: Limits,
    /// The shortest time between two renders while text streams in (default 16.667 ms, one
    /// 60 Hz frame). Chunks arriving in between are coalesced into one parse and one apply;
    /// the first chunk after a quiet period renders at once. When a render took longer than
    /// this, the next waits that long instead. `Duration::ZERO` renders on every main-loop
    /// idle (no pacing). Input, tool replies, `finish` and `set_program` are never paced.
    pub frame_interval: std::time::Duration,
    /// Backpressure: when more streamed text than this (bytes) waits to be parsed, `push`
    /// parses it before returning, so a fast producer pays for its own backlog. No text is
    /// ever dropped. Default 64 KiB.
    pub max_unparsed_bytes: usize,
    /// Native motion (enter transitions, count-up numbers, sliding reorders, press feedback;
    /// see `docs/DESIGN.md`). Default: [`crate::default_motion`] (`true` unless the process
    /// called [`crate::set_default_motion`]`(false)`). Motion only ever plays when the desktop's
    /// `gtk-enable-animations` setting is on as well. Added after 0.1.0.
    pub motion: bool,
    /// Pending-reference placeholders: while the reply still streams, a statement that a list
    /// already names but that has not arrived yet (`root = Stack([title, chart])` before
    /// `chart = ...`) shows a sized shimmer placeholder in its place, replaced in place when the
    /// statement arrives. Default `true` since 0.2.0 (upstream drops such references until they
    /// arrive; `with_placeholders(false)` gives that behaviour back). The final parse never has
    /// placeholders. Added in `judge-fixes`.
    pub placeholders: bool,
    /// Benchmark baseline only: dispose every widget and create the whole tree again on each
    /// render (no keyed reuse). Never use it in an application.
    #[doc(hidden)]
    pub rebuild_all: bool,
}

impl Default for ViewOptions {
    fn default() -> Self {
        Self {
            max_source_bytes: 1 << 20,
            frame_interval: std::time::Duration::from_micros(16_667),
            max_unparsed_bytes: 64 << 10,
            rebuild_all: false,
            limits: Limits::default(),
            motion: crate::motion::default_motion(),
            placeholders: true,
        }
    }
}

impl ViewOptions {
    pub fn with_max_source_bytes(mut self, bytes: usize) -> Self {
        self.max_source_bytes = bytes;
        self
    }

    /// See [`Limits`].
    pub fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// See [`ViewOptions::frame_interval`].
    pub fn with_frame_interval(mut self, interval: std::time::Duration) -> Self {
        self.frame_interval = interval;
        self
    }

    /// See [`ViewOptions::max_unparsed_bytes`].
    pub fn with_max_unparsed_bytes(mut self, bytes: usize) -> Self {
        self.max_unparsed_bytes = bytes;
        self
    }

    /// See [`ViewOptions::motion`]. `with_motion(false)` renders this view without any motion.
    pub fn with_motion(mut self, on: bool) -> Self {
        self.motion = on;
        self
    }

    /// See [`ViewOptions::placeholders`].
    pub fn with_placeholders(mut self, on: bool) -> Self {
        self.placeholders = on;
        self
    }

    #[doc(hidden)]
    pub fn with_rebuild_all(mut self, on: bool) -> Self {
        self.rebuild_all = on;
        self
    }
}

/// Identifies a listener added with [`OpenUiView::on_event`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SubscriptionId(u64);

/// A native GTK view of one OpenUI Lang program.
///
/// All methods must be called on the GTK main thread. Cloning gives another handle to the same
/// view. Rendering is asynchronous: `push`, `finish`, `set_program` and user input update the
/// program state immediately and schedule one coalesced render on the GLib main context;
/// [`OpenUiView::flush`] renders synchronously instead.
///
/// ```no_run
/// use openui_gtk::{Library, OpenUiView, ViewOptions};
/// # gtk::init().unwrap();
/// let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
/// view.push("root = Card([Text(\"Hello\")])").unwrap();
/// view.finish().unwrap();
/// let widget: gtk::Widget = view.widget(); // add it to any GTK container
/// ```
#[derive(Clone)]
pub struct OpenUiView {
    session: Rc<Session>,
}

impl std::fmt::Debug for OpenUiView {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OpenUiView").field("generation", &self.session.generation.get()).finish()
    }
}

impl OpenUiView {
    /// Creates an empty view rendering against `library`. Requires GTK to be initialized.
    pub fn new(library: Library, options: ViewOptions) -> Self {
        let mut adapter = Adapter::new(library);
        adapter.set_max_eval_steps(options.limits.max_eval_steps);
        adapter.set_placeholders(options.placeholders);
        Self { session: Session::new(adapter, options) }
    }

    /// The view's root widget (a vertical `gtk::Box` with CSS class `openui-view`). The
    /// widget stays the same for the view's whole life; add it to the host's widget tree once.
    pub fn widget(&self) -> gtk::Widget {
        use gtk::prelude::*;
        self.session.container.clone().upcast()
    }

    /// Appends a chunk of a streaming reply. Chunks may split the text anywhere (inside a
    /// string, a statement or a token). `chunk` is text: a host reading bytes uses
    /// [`OpenUiView::push_bytes`] (or its own [`crate::Utf8Decoder`]), which joins a multibyte
    /// character split across reads.
    ///
    /// The chunk is only appended here; it is parsed and rendered by the next scheduled
    /// render (at most one per [`ViewOptions::frame_interval`] while streaming), or at once by
    /// anything that reads the program (`state_snapshot`, `flush`, `finish`, input).
    pub fn push(&self, chunk: &str) -> Result<()> {
        let phase = self.session.adapter.borrow().phase();
        if phase == Phase::Complete || self.session.cancelled.get() {
            return Err(Error::new(
                ErrorKind::InvalidState,
                "the stream already ended; call reset() or set_program() to start again",
            ));
        }
        let len = self.session.adapter.borrow().source().len() + chunk.len();
        if len > self.session.options.max_source_bytes {
            let message =
                format!("program text would be {len} bytes; the limit is {}", self.session.options.max_source_bytes);
            return Err(self.refuse_chunk(Error::new(ErrorKind::LimitExceeded, message.clone()), message));
        }
        if chunk.is_empty() {
            return Ok(());
        }
        // M5 hook: statement and nesting limits, before the parser sees the text.
        let mut scan = self.session.guard.scan.get();
        scan.feed(chunk);
        if let Some((error, diagnostic)) = scan.check(&self.session.options.limits) {
            self.session.add_diagnostic(diagnostic);
            self.cancel();
            return Err(error);
        }
        self.session.guard.scan.set(scan);
        self.session.adapter.borrow_mut().push(chunk);
        self.session.stream_pushed();
        Ok(())
    }

    /// Appends raw bytes of a streaming reply (UTF-8). A character split across calls is
    /// held until its last byte arrives; invalid bytes become U+FFFD. `finish` turns an
    /// incomplete character left at the end into U+FFFD.
    pub fn push_bytes(&self, bytes: &[u8]) -> Result<()> {
        let text = self.session.decoder.borrow_mut().decode(bytes);
        self.push(&text)
    }

    /// Ends the stream: the final parse is rendered and queries start.
    pub fn finish(&self) -> Result<()> {
        if self.session.cancelled.get() {
            return Err(Error::new(ErrorKind::InvalidState, "the stream was cancelled"));
        }
        if self.session.adapter.borrow().phase() == Phase::Complete {
            return Err(Error::new(ErrorKind::InvalidState, "the stream already ended"));
        }
        let tail = self.session.decoder.borrow_mut().finish();
        if !tail.is_empty() {
            self.session.adapter.borrow_mut().push(&tail);
        }
        let fx = self.session.timed_runtime(|a| a.finish());
        self.session.enqueue(fx);
        Ok(())
    }

    /// Replaces the program with a complete text (no streaming). Values the user changed are
    /// kept; widgets whose keys survive are reused.
    pub fn set_program(&self, source: &str) -> Result<()> {
        self.check_whole(source)?;
        self.session.cancelled.set(false);
        self.session.guard.scan.set(SourceScan::of(source));
        *self.session.decoder.borrow_mut() = crate::decoder::Utf8Decoder::new();
        let fx = self.session.timed_runtime(|a| a.set_program(source));
        self.session.enqueue(fx);
        Ok(())
    }

    /// Merges an edit (only the changed statements, spec section 7) into the current program.
    pub fn apply_patch(&self, patch: &str) -> Result<()> {
        if self.session.adapter.borrow().phase() == Phase::Streaming {
            return Err(Error::new(ErrorKind::InvalidState, "finish() the stream before applying a patch"));
        }
        let merged = openui_lang::merge::merge(self.session.adapter.borrow().source(), patch);
        self.check_whole(&merged)?;
        self.session.guard.scan.set(SourceScan::of(&merged));
        let fx = self.session.timed_runtime(|a| a.apply_patch(patch));
        self.session.enqueue(fx);
        Ok(())
    }

    /// Drops program, state, widgets and pending requests. Replies to earlier tool calls are
    /// ignored from now on.
    pub fn reset(&self) {
        self.session.generation.set(self.session.generation.get() + 1);
        self.session.cancelled.set(false);
        self.session.adapter.borrow_mut().reset();
        self.session.adapter.borrow_mut().set_max_eval_steps(self.session.options.limits.max_eval_steps);
        self.session.guard.scan.set(SourceScan::default());
        self.session.clear();
    }

    /// Switches the component library (for example between [`Library::intelligent_ui`] and
    /// [`Library::openui_default`]): like [`OpenUiView::reset`], then the view renders against
    /// `library` with that library's factories. Components added with
    /// [`OpenUiView::register_component`] are dropped; register them again. Tools and event
    /// listeners stay.
    pub fn set_library(&self, library: Library) {
        self.reset();
        let mut adapter = Adapter::new(library);
        adapter.set_max_eval_steps(self.session.options.limits.max_eval_steps);
        adapter.set_placeholders(self.session.options.placeholders);
        *self.session.registry.borrow_mut() = crate::registry::Registry::for_library(adapter.library());
        *self.session.adapter.borrow_mut() = adapter;
    }

    /// The component library this view renders against.
    pub fn library(&self) -> Library {
        self.session.adapter.borrow().library().clone()
    }

    /// Stops the current stream where it is: what was rendered stays, later chunks are
    /// rejected, queries of the unfinished program never start, and replies to tool calls
    /// already in flight are ignored. `reset` or `set_program` start again.
    pub fn cancel(&self) {
        // Text accepted before the cancel is part of what stays.
        self.session.sync_source();
        self.session.schedule_now();
        self.session.generation.set(self.session.generation.get() + 1);
        self.session.cancelled.set(true);
        self.session.drop_pending_replies();
    }

    /// The state store: `$name` values and form values, as JSON.
    pub fn state_snapshot(&self) -> serde_json::Map<String, serde_json::Value> {
        self.session.sync_source();
        self.session.adapter.borrow().state_snapshot()
    }

    /// Current problems: parser/runtime errors of the last render, renderer fallbacks, and
    /// recent tool diagnostics.
    pub fn diagnostics(&self) -> Vec<Diagnostic> {
        self.session.diagnostics()
    }

    /// Allows the program to call tool `name` from `Query`/`Mutation` statements, with the
    /// default [`ToolOptions`] (both kinds, no timeout, no concurrency limit, no argument
    /// schema). Unregistered tools never run.
    pub fn register_tool(&self, name: &str, handler: impl ToolHandler) -> Result<()> {
        self.register_tool_with(name, handler, ToolOptions::default())
    }

    /// Allows the program to call tool `name` under a policy: which statement kinds may call
    /// it, an argument schema, a timeout and a concurrency limit (see [`ToolOptions`]).
    /// Registering a name again replaces the handler and policy for later calls.
    pub fn register_tool_with(&self, name: &str, handler: impl ToolHandler, options: ToolOptions) -> Result<()> {
        if name.is_empty() {
            return Err(Error::new(ErrorKind::InvalidArgument, "tool name is empty"));
        }
        let tool = RegisteredTool { handler: Rc::new(handler), options };
        self.session.tools.borrow_mut().insert(name.to_string(), Rc::new(tool));
        Ok(())
    }

    /// The fetch state of query `statement` (loading, last error, whether a result arrived);
    /// `None` when the program has no such query.
    pub fn query_status(&self, statement: &str) -> Option<QueryStatus> {
        self.session.query_status(statement)
    }

    /// Fetches every query again (a host "refresh" button); failed queries retry. Does
    /// nothing while streaming.
    pub fn refresh(&self) {
        self.session.refresh();
    }

    /// Tool calls handed to handlers and not answered yet, plus calls waiting for a slot.
    pub fn pending_tool_calls(&self) -> usize {
        self.session.pending_tool_calls()
    }

    /// Renders component `name` with `factory`, replacing a built-in one. Mounted widgets of
    /// that type are recreated on the next render.
    pub fn register_component(&self, name: &str, factory: impl ComponentFactory) -> Result<()> {
        if name.is_empty() {
            return Err(Error::new(ErrorKind::InvalidArgument, "component name is empty"));
        }
        self.session.registry.borrow_mut().insert(name, Rc::new(factory));
        Ok(())
    }

    /// Adds a listener for host events and render passes.
    pub fn on_event(&self, f: impl Fn(&ViewEvent) + 'static) -> SubscriptionId {
        let id = self.session.next_listener.get();
        self.session.next_listener.set(id + 1);
        self.session.listeners.borrow_mut().push((id, Rc::new(f)));
        SubscriptionId(id)
    }

    /// Removes a listener added with [`OpenUiView::on_event`].
    pub fn remove_event_listener(&self, id: SubscriptionId) {
        self.session.listeners.borrow_mut().retain(|(i, _)| *i != id.0);
    }

    /// Switches the color scheme without recreating widgets.
    pub fn set_theme(&self, theme: Theme) -> Result<()> {
        self.session.theme.set(theme);
        theme::apply(&self.widget(), theme);
        Ok(())
    }

    /// Ends every running animation of this view at once (exact final text, opacity and
    /// position). For hosts that take a screenshot or need a settled layout right now; tests
    /// usually build views with motion off instead.
    pub fn finish_motion(&self) {
        self.session.animator.finish_all();
    }

    /// Animations of this view running or waiting for their stagger delay.
    pub fn running_animations(&self) -> usize {
        self.session.animator.len()
    }

    /// Runs queued effects and renders now instead of on the next main-loop idle.
    pub fn flush(&self) {
        self.session.flush();
    }

    /// The program text received so far.
    pub fn source(&self) -> String {
        self.session.adapter.borrow().source().to_string()
    }

    /// The normalized tree last rendered (for inspectors and tests).
    pub fn render_tree(&self) -> Option<RenderNode> {
        self.session.tree()
    }

    /// The native widget mounted for a [`crate::WidgetKey`] string, if any.
    pub fn widget_for_key(&self, key: &str) -> Option<gtk::Widget> {
        self.session.widget_for(key)
    }

    /// How many nodes have a mounted widget.
    pub fn mounted_count(&self) -> usize {
        self.session.mounted_count()
    }

    /// Sets how the view asks the user before a [`crate::ToolOptions::destructive`] tool
    /// runs (usually a dialog in the host's UI). Without a handler such calls are refused.
    /// The handler runs with no SDK borrow held and may answer now or later.
    ///
    /// ```no_run
    /// # use openui_gtk::{ConfirmRequest, ConfirmResponder, Library, OpenUiView, ViewOptions, ToolOptions, sync_tool};
    /// # gtk::init().unwrap();
    /// let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    /// view.register_tool_with("delete_item", sync_tool(|_| Ok(serde_json::json!({}))),
    ///     ToolOptions::default().destructive()).unwrap();
    /// view.set_confirm_handler(|request: ConfirmRequest, responder: ConfirmResponder| {
    ///     // show a dialog naming request.tool and request.args, then:
    ///     responder.deny();
    /// });
    /// ```
    pub fn set_confirm_handler(&self, handler: impl ConfirmHandler) {
        *self.session.guard.confirm.borrow_mut() = Some(Rc::new(handler));
    }

    /// Removes the confirm handler: destructive tools are refused again.
    pub fn clear_confirm_handler(&self) {
        *self.session.guard.confirm.borrow_mut() = None;
    }

    /// M5: checks a whole program text against the byte, statement and nesting limits.
    fn check_whole(&self, source: &str) -> Result<()> {
        let limits = &self.session.options;
        if source.len() > limits.max_source_bytes {
            let message = format!("program text is {} bytes; the limit is {}", source.len(), limits.max_source_bytes);
            self.session.add_diagnostic(limit_diagnostic("limit-source-bytes", message.clone()));
            return Err(Error::new(ErrorKind::LimitExceeded, message));
        }
        if let Some((error, diagnostic)) = SourceScan::of(source).check(&limits.limits) {
            self.session.add_diagnostic(diagnostic);
            return Err(error);
        }
        Ok(())
    }

    /// M5: a streamed chunk broke the byte limit: the stream stops as by `cancel`.
    fn refuse_chunk(&self, error: Error, message: String) -> Error {
        self.session.add_diagnostic(limit_diagnostic("limit-source-bytes", message));
        self.cancel();
        error
    }

    pub(crate) fn session(&self) -> &Rc<Session> {
        &self.session
    }

    pub(crate) fn from_session(session: Rc<Session>) -> Self {
        Self { session }
    }

    /// Whether a render is scheduled and has not run yet (tests wait for this to clear).
    pub fn render_scheduled(&self) -> bool {
        self.session.render_scheduled()
    }

    /// Streamed bytes received and not parsed yet (a transport can throttle on it).
    pub fn unparsed_bytes(&self) -> usize {
        self.session.adapter.borrow().unparsed_bytes()
    }

    /// Chunks received in the current stream (the stream sequence number).
    pub fn stream_sequence(&self) -> u64 {
        self.session.adapter.borrow().sequence()
    }
}
