//! A studio: one generated surface with its source/stream pane, the inspector and a status
//! bar. The Live and Recordings tabs each own one; both feed it through [`Studio::feed`], so
//! live model output and replays go through exactly the same push pipeline.
//!
//! Everything the inspector shows comes from the SDK: `openui_gtk::inspect::Inspector`
//! (per-node outcomes, changed props, totals, tool log, latency), `OpenUiView::state_snapshot`,
//! `OpenUiView::diagnostics`, `OpenUiView::widget_for_key` and `OpenUiView::mounted_count`.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use adw::prelude::*;
use gtk::glib;
use openui_gtk::inspect::{Inspector, NodeOutcome};
use openui_gtk::transport::StreamEvent;
use openui_gtk::{ConfirmRequest, ConfirmResponder, Library, OpenUiView, Severity, Theme, ViewOptions};

/// Where the stream is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StreamState {
    Idle,
    Streaming,
    Paused,
    Done,
    Cancelled,
    Failed,
}

impl StreamState {
    fn label(self) -> &'static str {
        match self {
            StreamState::Idle => "Idle",
            StreamState::Streaming => "Streaming",
            StreamState::Paused => "Paused",
            StreamState::Done => "Complete",
            StreamState::Cancelled => "Cancelled",
            StreamState::Failed => "Failed",
        }
    }

    fn css(self) -> &'static str {
        match self {
            StreamState::Streaming => "wb-state-streaming",
            StreamState::Paused => "wb-state-paused",
            StreamState::Done => "wb-state-done",
            StreamState::Cancelled | StreamState::Failed => "wb-state-failed",
            StreamState::Idle => "wb-state-idle",
        }
    }
}

struct Panels {
    tree: gtk::ListBox,
    tree_keys: RefCell<Vec<String>>,
    detail: gtk::Label,
    state: gtk::TextView,
    effects: gtk::ListBox,
    metrics: gtk::Grid,
    problems: gtk::ListBox,
    stack: adw::ViewStack,
}

type StateListener = Rc<dyn Fn(StreamState)>;

pub struct Studio {
    pub root: gtk::Widget,
    pub view: OpenUiView,
    pub inspector: Inspector,
    split: adw::OverlaySplitView,
    center_stack: gtk::Stack,
    source: gtk::TextBuffer,
    source_view: gtk::TextView,
    source_size: gtk::Label,
    progress: gtk::ProgressBar,
    stream_label: gtk::Label,
    title: gtk::Label,
    provenance: gtk::Label,
    status: gtk::Label,
    state_pill: gtk::Label,
    problems_button: gtk::Button,
    panels: Panels,
    state: Cell<StreamState>,
    chunks: Cell<usize>,
    total: Cell<Option<usize>>,
    started: Cell<Option<Instant>>,
    ended: Cell<Option<Instant>>,
    error: RefCell<Option<String>>,
    selected: RefCell<Option<String>>,
    highlighted: RefCell<Option<glib::WeakRef<gtk::Widget>>>,
    refresh_scheduled: Cell<bool>,
    on_state: RefCell<Vec<StateListener>>,
}

fn label(text: &str, classes: &[&str]) -> gtk::Label {
    let l = gtk::Label::new(Some(text));
    l.set_xalign(0.0);
    for c in classes {
        l.add_css_class(c);
    }
    l
}

fn section_header(title: &str, end: Option<&gtk::Widget>) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    b.add_css_class("wb-section-header");
    let l = label(title, &["heading"]);
    l.set_hexpand(true);
    b.append(&l);
    if let Some(e) = end {
        b.append(e);
    }
    b
}

impl Studio {
    /// Builds a studio. `driver` goes at the top of the left pane (the tab's own controls).
    /// `register` registers the host's tools on the new view.
    pub fn new(
        library: &Library,
        driver: &gtk::Widget,
        empty_text: &str,
        register: impl FnOnce(&OpenUiView),
    ) -> Rc<Studio> {
        // Statements a list names before they arrive show as sized placeholders while streaming
        // (the default).
        let view = OpenUiView::new(library.clone(), ViewOptions::default());
        register(&view);
        let inspector = Inspector::attach(&view);

        // Left pane: driver, source/stream viewer, stream status.
        let left = gtk::Box::new(gtk::Orientation::Vertical, 0);
        left.add_css_class("wb-left");
        left.set_width_request(300);
        left.append(driver);
        let copy = gtk::Button::from_icon_name("edit-copy-symbolic");
        copy.add_css_class("flat");
        copy.set_tooltip_text(Some("Copy source (Ctrl+Shift+C)"));
        copy.set_action_name(Some("win.copy-source"));
        let source_size = label("", &["dim-label", "caption", "numeric"]);
        let tools = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        tools.append(&source_size);
        tools.append(&copy);
        left.append(&section_header("Source stream", Some(tools.upcast_ref())));
        let source = gtk::TextBuffer::new(None);
        source.create_tag(Some("last"), &[("background", &"rgba(53,132,228,0.22)")]);
        source.create_tag(Some("statement"), &[("background", &"rgba(246,211,45,0.35)")]);
        let source_view = gtk::TextView::with_buffer(&source);
        source_view.set_editable(false);
        source_view.set_cursor_visible(false);
        source_view.set_monospace(true);
        source_view.set_wrap_mode(gtk::WrapMode::WordChar);
        source_view.add_css_class("wb-source");
        source_view.set_top_margin(10);
        source_view.set_bottom_margin(10);
        source_view.set_left_margin(12);
        source_view.set_right_margin(12);
        source_view.update_property(&[gtk::accessible::Property::Label("Program source as streamed")]);
        let source_scroll = gtk::ScrolledWindow::builder().vexpand(true).child(&source_view).build();
        source_scroll.add_css_class("wb-source-frame");
        left.append(&source_scroll);
        let stream_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        stream_box.add_css_class("wb-stream-box");
        let progress = gtk::ProgressBar::new();
        let stream_label = label("No stream yet", &["caption", "dim-label", "numeric"]);
        stream_box.append(&progress);
        stream_box.append(&stream_label);
        left.append(&stream_box);

        // Center: generated surface.
        let center = gtk::Box::new(gtk::Orientation::Vertical, 0);
        center.add_css_class("wb-center");
        let head = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        head.add_css_class("wb-surface-header");
        let title = label("Nothing loaded", &["heading"]);
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_hexpand(true);
        let provenance = label("", &["wb-provenance"]);
        provenance.set_visible(false);
        let native = label("Native GTK widgets", &["caption", "dim-label"]);
        head.append(&title);
        head.append(&provenance);
        head.append(&native);
        center.append(&head);
        let surface = gtk::Box::new(gtk::Orientation::Vertical, 0);
        surface.add_css_class("wb-surface");
        surface.append(&view.widget());
        let clamp = adw::Clamp::builder().maximum_size(1100).tightening_threshold(800).child(&surface).build();
        let center_scroll = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .vexpand(true)
            .child(&clamp)
            .build();
        let empty_page = adw::StatusPage::builder()
            .icon_name("applications-engineering-symbolic")
            .title("Nothing streamed yet")
            .description(empty_text)
            .build();
        let center_stack = gtk::Stack::new();
        center_stack.set_vexpand(true);
        center_stack.add_named(&empty_page, Some("empty"));
        center_stack.add_named(&center_scroll, Some("surface"));
        center_stack.set_visible_child_name("empty");
        center.append(&center_stack);

        let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
        paned.set_start_child(Some(&left));
        paned.set_end_child(Some(&center));
        paned.set_resize_start_child(false);
        paned.set_shrink_start_child(false);
        paned.set_shrink_end_child(false);
        paned.set_position(330);

        // Right: inspector.
        let (inspector_widget, panels) = build_panels();
        let split = adw::OverlaySplitView::builder()
            .sidebar_position(gtk::PackType::End)
            .min_sidebar_width(320.0)
            .max_sidebar_width(390.0)
            .sidebar_width_fraction(0.26)
            .show_sidebar(true)
            .content(&paned)
            .sidebar(&inspector_widget)
            .build();

        // Status bar.
        let bar = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        bar.add_css_class("wb-statusbar");
        let state_pill = label("Idle", &["wb-pill", "wb-state-idle"]);
        let status = label("", &["caption", "numeric"]);
        status.set_hexpand(true);
        status.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let problems_button = gtk::Button::with_label("No problems");
        problems_button.add_css_class("flat");
        problems_button.add_css_class("wb-problems");
        bar.append(&state_pill);
        bar.append(&status);
        bar.append(&problems_button);

        let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        root.append(&split);
        split.set_vexpand(true);
        root.append(&bar);

        let studio = Rc::new(Studio {
            root: root.upcast(),
            view,
            inspector,
            split,
            center_stack,
            source,
            source_view,
            source_size,
            progress,
            stream_label,
            title,
            provenance,
            status,
            state_pill,
            problems_button,
            panels,
            state: Cell::new(StreamState::Idle),
            chunks: Cell::new(0),
            total: Cell::new(None),
            started: Cell::new(None),
            ended: Cell::new(None),
            error: RefCell::new(None),
            selected: RefCell::new(None),
            highlighted: RefCell::new(None),
            refresh_scheduled: Cell::new(false),
            on_state: RefCell::new(Vec::new()),
        });
        let weak = Rc::downgrade(&studio);
        studio.inspector.connect_changed(move || {
            if let Some(s) = weak.upgrade() {
                s.schedule_refresh();
            }
        });
        let weak = Rc::downgrade(&studio);
        studio.panels.tree.connect_row_selected(move |_, row| {
            let Some(s) = weak.upgrade() else { return };
            let key = row.and_then(|r| s.panels.tree_keys.borrow().get(r.index() as usize).cloned());
            if key.is_some() || s.selected.borrow().is_none() {
                s.select(key);
            }
        });
        let weak = Rc::downgrade(&studio);
        studio.panels.stack.connect_visible_child_name_notify(move |_| {
            if let Some(s) = weak.upgrade() {
                s.refresh();
            }
        });
        let weak = Rc::downgrade(&studio);
        studio.problems_button.connect_clicked(move |_| {
            if let Some(s) = weak.upgrade() {
                s.split.set_show_sidebar(true);
                s.panels.stack.set_visible_child_name("problems");
            }
        });
        studio.refresh();
        studio
    }

    pub fn connect_state(&self, f: impl Fn(StreamState) + 'static) {
        self.on_state.borrow_mut().push(Rc::new(f));
    }

    pub fn stream_state(&self) -> StreamState {
        self.state.get()
    }

    pub fn set_stream_state(&self, s: StreamState) {
        if self.state.replace(s) != s {
            if matches!(s, StreamState::Done | StreamState::Cancelled | StreamState::Failed) {
                self.ended.set(Some(Instant::now()));
            }
            let ls: Vec<_> = self.on_state.borrow().clone();
            for l in ls {
                l(s);
            }
            self.refresh_status();
        }
    }

    /// Starts a new stream: drops the old program, widgets, source and inspector records.
    pub fn begin(&self, title: &str, provenance: Option<&str>, total_chunks: Option<usize>) {
        self.clear_highlight();
        self.selected.replace(None);
        self.view.reset();
        self.inspector.clear();
        self.source.set_text("");
        self.title.set_text(title);
        match provenance {
            Some(p) => {
                self.provenance.set_text(p);
                self.provenance.set_visible(true);
                self.provenance.set_css_classes(&[
                    "wb-provenance",
                    if p.starts_with("Live") { "wb-provenance-live" } else { "wb-provenance-authored" },
                ]);
            }
            None => self.provenance.set_visible(false),
        }
        self.center_stack.set_visible_child_name("surface");
        self.chunks.set(0);
        self.total.set(total_chunks);
        self.started.set(Some(Instant::now()));
        self.ended.set(None);
        self.error.replace(None);
        self.set_stream_state(StreamState::Streaming);
        self.refresh();
    }

    /// The one pipeline for live and replayed text.
    pub fn feed(&self, event: StreamEvent) {
        match event {
            StreamEvent::Chunk(text) => {
                if !matches!(self.state.get(), StreamState::Streaming | StreamState::Paused) {
                    return;
                }
                self.inspector.mark_input();
                if let Err(e) = self.view.push(&text) {
                    self.error.replace(Some(e.to_string()));
                    self.set_stream_state(StreamState::Failed);
                    return;
                }
                self.chunks.set(self.chunks.get() + 1);
                let (start, end) = self.source.bounds();
                self.source.remove_tag_by_name("last", &start, &end);
                let mut end = self.source.end_iter();
                let offset = end.offset();
                self.source.insert(&mut end, &text);
                let from = self.source.iter_at_offset(offset);
                let to = self.source.end_iter();
                self.source.apply_tag_by_name("last", &from, &to);
                let mark = self.source.create_mark(None, &to, false);
                self.source_view.scroll_mark_onscreen(&mark);
                self.source.delete_mark(&mark);
            }
            StreamEvent::Done => {
                if self.state.get() == StreamState::Streaming || self.state.get() == StreamState::Paused {
                    self.inspector.mark_input();
                    if let Err(e) = self.view.finish() {
                        self.error.replace(Some(e.to_string()));
                    }
                    let (start, end) = self.source.bounds();
                    self.source.remove_tag_by_name("last", &start, &end);
                    self.set_stream_state(StreamState::Done);
                }
            }
            StreamEvent::Error(e) => {
                self.view.cancel();
                self.error.replace(Some(e.to_string()));
                self.set_stream_state(StreamState::Failed);
            }
        }
        self.refresh_status();
    }

    /// Stops the stream where it is (what rendered stays).
    pub fn cancel(&self) {
        if matches!(self.state.get(), StreamState::Streaming | StreamState::Paused) {
            self.view.cancel();
            self.set_stream_state(StreamState::Cancelled);
        }
    }

    /// Clears everything (program, widgets, state, source, records).
    pub fn reset(&self) {
        self.clear_highlight();
        self.selected.replace(None);
        self.view.reset();
        self.inspector.clear();
        self.source.set_text("");
        self.title.set_text("Nothing loaded");
        self.center_stack.set_visible_child_name("empty");
        self.provenance.set_visible(false);
        self.chunks.set(0);
        self.total.set(None);
        self.started.set(None);
        self.error.replace(None);
        self.set_stream_state(StreamState::Idle);
        self.refresh();
    }

    /// Named parts of the studio, for the story capture (`--story`) to crop: `left` (driver,
    /// source and stream status), `source` (the source stream panel), `surface` (the visible
    /// generated surface), `inspector` and `statusbar`.
    pub fn regions(&self) -> Vec<(&'static str, gtk::Widget)> {
        let mut out = vec![("surface", self.center_stack.clone().upcast::<gtk::Widget>())];
        if let Some(scroll) = self.source_view.parent() {
            if let Some(left) = scroll.parent() {
                out.push(("left", left));
            }
            out.push(("source", scroll));
        }
        if let Some(sidebar) = self.split.sidebar() {
            out.push(("inspector", sidebar));
        }
        if let Some(bar) = self.status.parent() {
            out.push(("statusbar", bar));
        }
        out
    }

    pub fn source_text(&self) -> String {
        self.view.source()
    }

    pub fn set_inspector_visible(&self, on: bool) {
        self.split.set_show_sidebar(on);
    }

    pub fn inspector_visible(&self) -> bool {
        self.split.shows_sidebar()
    }

    pub fn set_theme(&self, theme: Theme) {
        let _ = self.view.set_theme(theme);
    }

    /// Shows inspector page `name` (`tree`, `state`, `effects`, `metrics`, `problems`).
    pub fn show_page(&self, name: &str) {
        self.panels.stack.set_visible_child_name(name);
    }

    /// Selects a node by key: highlights its native widget and its statement in the source.
    pub fn select(&self, key: Option<String>) {
        self.clear_highlight();
        let (start, end) = self.source.bounds();
        self.source.remove_tag_by_name("statement", &start, &end);
        self.selected.replace(key.clone());
        if let Some(k) = &key {
            if let Some(w) = self.view.widget_for_key(k) {
                w.add_css_class("wb-highlight");
                self.highlighted.replace(Some(w.downgrade()));
            }
            if let Some(stmt) = self.inspector.node(k).and_then(|n| n.statement)
                && let Some((line, _)) = statement_line(&self.view.source(), &stmt)
                && let Some(from) = self.source.iter_at_line(line as i32)
            {
                let mut to = from;
                to.forward_to_line_end();
                self.source.apply_tag_by_name("statement", &from, &to);
                let mark = self.source.create_mark(None, &from, true);
                self.source_view.scroll_to_mark(&mark, 0.1, false, 0.0, 0.0);
                self.source.delete_mark(&mark);
            }
        }
        self.refresh_detail();
    }

    pub fn selected(&self) -> Option<String> {
        self.selected.borrow().clone()
    }

    fn clear_highlight(&self) {
        if let Some(w) = self.highlighted.take().and_then(|w| w.upgrade()) {
            w.remove_css_class("wb-highlight");
        }
    }

    fn schedule_refresh(self: &Rc<Self>) {
        if self.refresh_scheduled.replace(true) {
            return;
        }
        let weak = Rc::downgrade(self);
        glib::timeout_add_local_once(Duration::from_millis(60), move || {
            if let Some(s) = weak.upgrade() {
                s.refresh_scheduled.set(false);
                s.refresh();
            }
        });
    }

    /// Updates the status bar and the visible inspector page.
    pub fn refresh(&self) {
        self.refresh_status();
        match self.panels.stack.visible_child_name().as_deref() {
            Some("state") => self.refresh_state(),
            Some("effects") => self.refresh_effects(),
            Some("metrics") => self.refresh_metrics(),
            Some("problems") => self.refresh_problems(),
            _ => self.refresh_tree(),
        }
        // A re-rendered selection may have a new widget (replaced) or be gone.
        if let Some(k) = self.selected() {
            let current = self.view.widget_for_key(&k);
            let old = self.highlighted.borrow().as_ref().and_then(|w| w.upgrade());
            if current != old {
                self.clear_highlight();
                if let Some(w) = current {
                    w.add_css_class("wb-highlight");
                    self.highlighted.replace(Some(w.downgrade()));
                }
            }
        }
    }

    fn refresh_status(&self) {
        let st = self.state.get();
        self.state_pill.set_text(st.label());
        self.state_pill.set_css_classes(&["wb-pill", st.css()]);
        let src_len = self.source.char_count();
        let bytes = self.view.source().len();
        self.source_size.set_text(&format!("{} B", fmt_int(bytes as u64)));
        let chunks = self.chunks.get();
        let elapsed = match (self.started.get(), self.ended.get()) {
            (Some(s), Some(e)) => e - s,
            (Some(s), None) => s.elapsed(),
            _ => Duration::ZERO,
        };
        let stream_text = match (self.total.get(), st) {
            (_, StreamState::Idle) => "No stream yet".to_string(),
            (Some(t), _) => format!("{} · {chunks}/{t} chunks · {:.1} s", st.label(), elapsed.as_secs_f64()),
            (None, _) => format!("{} · {chunks} chunks · {:.1} s", st.label(), elapsed.as_secs_f64()),
        };
        let stream_text = match &*self.error.borrow() {
            Some(e) => format!("{stream_text} · {e}"),
            None => stream_text,
        };
        self.stream_label.set_text(&stream_text);
        match (self.total.get(), st) {
            (Some(t), _) if t > 0 => self.progress.set_fraction(chunks as f64 / t as f64),
            (_, StreamState::Done) => self.progress.set_fraction(1.0),
            (_, StreamState::Streaming) => self.progress.pulse(),
            _ => self.progress.set_fraction(0.0),
        }
        let totals = self.inspector.totals();
        let lat = self.inspector.latency();
        let ms = |d: Option<Duration>| d.map_or("–".to_string(), |d| format!("{:.1} ms", d.as_secs_f64() * 1000.0));
        self.status.set_text(&format!(
            "{} widgets · {} renders · created {} · updated {} · reused {} · chunk→widgets p50 {} · {} chars",
            self.view.mounted_count(),
            totals.renders,
            totals.created,
            totals.updated,
            totals.reused,
            ms(lat.p50),
            fmt_int(src_len as u64),
        ));
        let diags = self.view.diagnostics();
        let errors = diags.iter().filter(|d| d.severity == Severity::Error).count();
        let text = match diags.len() {
            0 => "No problems".to_string(),
            1 => "1 problem".to_string(),
            n => format!("{n} problems"),
        };
        self.problems_button.set_label(&text);
        if errors > 0 {
            self.problems_button.add_css_class("error");
        } else {
            self.problems_button.remove_css_class("error");
        }
    }

    fn refresh_tree(&self) {
        let list = &self.panels.tree;
        while let Some(c) = list.first_child() {
            list.remove(&c);
        }
        let nodes = self.inspector.nodes();
        let mut keys = Vec::with_capacity(nodes.len());
        let selected = self.selected();
        let mut select_row = None;
        for (i, n) in nodes.iter().enumerate() {
            let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
            row.set_margin_start(8 + 14 * n.depth.min(12) as i32);
            row.set_margin_end(8);
            row.set_margin_top(4);
            row.set_margin_bottom(4);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let name = label(&n.component, &["wb-node-name"]);
            let stmt = label(
                n.statement.as_deref().map(|s| format!("{s} =")).as_deref().unwrap_or(""),
                &["caption", "wb-mono"],
            );
            let native = label(n.native_type.as_deref().unwrap_or("–"), &["caption", "dim-label"]);
            native.set_hexpand(true);
            native.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let pill = label(n.outcome.as_str(), &["wb-pill", outcome_css(n.outcome)]);
            line.append(&stmt);
            line.append(&name);
            line.append(&native);
            line.append(&pill);
            row.append(&line);
            if !n.changed_props.is_empty() && n.outcome != NodeOutcome::Created {
                let changed: Vec<&str> = n
                    .changed_props
                    .iter()
                    .map(|p| if p == "(partial)" { "streaming → complete" } else { p.as_str() })
                    .collect();
                let c = label(&format!("changed: {}", changed.join(", ")), &["caption", "dim-label"]);
                c.set_ellipsize(gtk::pango::EllipsizeMode::End);
                row.append(&c);
            }
            row.set_tooltip_text(Some(&n.key));
            list.append(&row);
            if selected.as_deref() == Some(n.key.as_str()) {
                select_row = Some(i);
            }
            keys.push(n.key.clone());
        }
        self.panels.tree_keys.replace(keys);
        if let Some(i) = select_row
            && let Some(r) = list.row_at_index(i as i32)
        {
            list.select_row(Some(&r));
        }
        if nodes.is_empty() {
            let empty = label("The tree appears as the program streams in.", &["dim-label"]);
            empty.set_margin_top(16);
            empty.set_margin_start(12);
            list.append(&empty);
        }
        self.refresh_detail();
    }

    fn refresh_detail(&self) {
        let Some(key) = self.selected() else {
            self.panels
                .detail
                .set_markup("<span alpha=\"60%\">Select a node to highlight its widget and statement.</span>");
            return;
        };
        let Some(n) = self.inspector.node(&key) else {
            self.panels
                .detail
                .set_markup(&format!("<b>{}</b>\nnot in the current tree", glib::markup_escape_text(&key)));
            return;
        };
        let src = self.view.source();
        let stmt = n.statement.as_deref().map_or("anonymous (positional key)".to_string(), |s| {
            match statement_line(&src, s) {
                Some((line, text)) => format!("{s}, line {}: {}", line + 1, truncate(text, 90)),
                None => s.to_string(),
            }
        });
        let changed = if n.changed_props.is_empty() { "none".to_string() } else { n.changed_props.join(", ") };
        let esc = |s: &str| glib::markup_escape_text(s).to_string();
        self.panels.detail.set_markup(&format!(
            "<b>{}</b>  <span alpha=\"70%\">{}</span>\n<tt>{}</tt>\nstatement: {}\nlast pass: {} · changed: {} · reused {} passes in a row",
            esc(&n.component),
            esc(n.native_type.as_deref().unwrap_or("not mounted")),
            esc(&n.key),
            esc(&stmt),
            n.outcome.as_str(),
            esc(&changed),
            n.reuse_streak,
        ));
    }

    fn refresh_state(&self) {
        let snap = mask_secrets(serde_json::Value::Object(self.view.state_snapshot()));
        let text = serde_json::to_string_pretty(&snap).unwrap_or_default();
        self.panels.state.buffer().set_text(&text);
    }

    fn refresh_effects(&self) {
        let list = &self.panels.effects;
        while let Some(c) = list.first_child() {
            list.remove(&c);
        }
        let records = self.inspector.activity();
        if records.is_empty() {
            let empty = label("Tool calls appear here once queries run (after the stream ends).", &["dim-label"]);
            empty.set_wrap(true);
            empty.set_margin_top(16);
            empty.set_margin_start(12);
            list.append(&empty);
        }
        for a in records.iter().rev().take(80) {
            let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
            row.set_margin_start(10);
            row.set_margin_end(10);
            row.set_margin_top(6);
            row.set_margin_bottom(6);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            line.append(&label(&format!("{:>6.2} s", a.at.as_secs_f64()), &["caption", "numeric", "dim-label"]));
            line.append(&label(a.phase, &["wb-pill", phase_css(a.phase)]));
            let kind = match a.kind {
                Some(openui_gtk::ToolKind::Mutation) => "mutation",
                Some(openui_gtk::ToolKind::Query) => "query",
                _ => "",
            };
            let name = label(&a.tool, &["wb-node-name"]);
            line.append(&name);
            let what = label(
                &format!("{kind}{}", a.statement.as_deref().map(|s| format!(" · {s}")).unwrap_or_default()),
                &["caption", "dim-label"],
            );
            what.set_hexpand(true);
            line.append(&what);
            if let Some(d) = a.duration {
                line.append(&label(&format!("{:.1} ms", d.as_secs_f64() * 1000.0), &["caption", "numeric"]));
            }
            row.append(&line);
            let body = match &a.code {
                Some(c) if a.payload.is_empty() => c.clone(),
                Some(c) => format!("{c}: {}", a.payload),
                None => a.payload.clone(),
            };
            if !body.is_empty() {
                let p = label(&body, &["caption", "wb-mono"]);
                p.set_wrap(true);
                p.set_wrap_mode(gtk::pango::WrapMode::WordChar);
                p.set_lines(3);
                p.set_ellipsize(gtk::pango::EllipsizeMode::End);
                row.append(&p);
            }
            list.append(&row);
        }
    }

    fn refresh_metrics(&self) {
        let g = &self.panels.metrics;
        while let Some(c) = g.first_child() {
            g.remove(&c);
        }
        let t = self.inspector.totals();
        let lat = self.inspector.latency();
        let last = self.inspector.last_render_stats().unwrap_or_default();
        let ms = |d: Option<Duration>| d.map_or("–".to_string(), |d| format!("{:.2} ms", d.as_secs_f64() * 1000.0));
        let touched = t.created + t.updated + t.reused + t.replaced;
        let reuse =
            if touched > 0 { format!("{:.0} %", 100.0 * t.reused as f64 / touched as f64) } else { "–".into() };
        let rows: Vec<(&str, String)> = vec![
            ("Mounted widgets", self.view.mounted_count().to_string()),
            ("Render passes", t.renders.to_string()),
            ("Created", t.created.to_string()),
            ("Updated in place", t.updated.to_string()),
            ("Reused untouched", t.reused.to_string()),
            ("Replaced", t.replaced.to_string()),
            ("Disposed", t.disposed.to_string()),
            ("Reuse ratio", reuse),
            (
                "Last pass (SDK stats)",
                format!("+{} ~{} ={} ×{} −{}", last.created, last.updated, last.reused, last.replaced, last.disposed),
            ),
            ("Chunk → widgets, last", ms(lat.last)),
            ("Chunk → widgets, p50", ms(lat.p50)),
            ("Chunk → widgets, p95", ms(lat.p95)),
            ("Chunk → widgets, max", ms(lat.max)),
            ("Latency samples", lat.samples.to_string()),
            ("Chunks", self.chunks.get().to_string()),
            ("Source bytes", fmt_int(self.view.source().len() as u64)),
            ("Tool calls", t.tool_calls.to_string()),
            ("Tool failures/refusals", t.tool_failures.to_string()),
            ("Pending tool calls", self.view.pending_tool_calls().to_string()),
        ];
        for (i, (k, v)) in rows.iter().enumerate() {
            let kl = label(k, &["dim-label"]);
            kl.set_hexpand(true);
            let vl = label(v, &["numeric", "wb-metric"]);
            vl.set_xalign(1.0);
            g.attach(&kl, 0, i as i32, 1, 1);
            g.attach(&vl, 1, i as i32, 1, 1);
        }
    }

    fn refresh_problems(&self) {
        let list = &self.panels.problems;
        while let Some(c) = list.first_child() {
            list.remove(&c);
        }
        let diags = self.view.diagnostics();
        if diags.is_empty() {
            let empty = label("No problems: the parser, runtime, renderer and tools are quiet.", &["dim-label"]);
            empty.set_wrap(true);
            empty.set_margin_top(16);
            empty.set_margin_start(12);
            list.append(&empty);
        }
        for d in diags {
            let row = gtk::Box::new(gtk::Orientation::Vertical, 2);
            row.set_margin_start(10);
            row.set_margin_end(10);
            row.set_margin_top(6);
            row.set_margin_bottom(6);
            let line = gtk::Box::new(gtk::Orientation::Horizontal, 6);
            let sev = match d.severity {
                Severity::Error => "error",
                Severity::Warning => "warning",
            };
            line.append(&label(sev, &["wb-pill", if sev == "error" { "wb-state-failed" } else { "wb-state-paused" }]));
            let code = label(&d.code, &["wb-node-name"]);
            code.set_hexpand(true);
            line.append(&code);
            if let Some(s) = &d.statement {
                line.append(&label(s, &["caption", "wb-mono"]));
            }
            row.append(&line);
            let m = label(&d.message, &["caption"]);
            m.set_wrap(true);
            row.append(&m);
            list.append(&row);
        }
    }
}

fn build_panels() -> (gtk::Widget, Panels) {
    let stack = adw::ViewStack::new();
    let scrolled = |child: &gtk::Widget| {
        gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).child(child).build()
    };
    let list = || {
        let l = gtk::ListBox::new();
        l.add_css_class("wb-list");
        l.set_selection_mode(gtk::SelectionMode::None);
        l
    };
    // Tree page: list + detail.
    let tree = list();
    tree.set_selection_mode(gtk::SelectionMode::Single);
    tree.update_property(&[gtk::accessible::Property::Label("Widget tree")]);
    let detail = label("", &["wb-detail"]);
    detail.set_wrap(true);
    detail.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    detail.set_selectable(true);
    let tree_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    tree_page.append(&scrolled(tree.upcast_ref()));
    tree_page.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
    tree_page.append(&detail);
    stack.add_titled_with_icon(&tree_page, Some("tree"), "Tree", "view-list-symbolic");

    let state = gtk::TextView::new();
    state.set_editable(false);
    state.set_monospace(true);
    state.set_wrap_mode(gtk::WrapMode::WordChar);
    state.set_left_margin(12);
    state.set_top_margin(10);
    state.add_css_class("wb-state-json");
    stack.add_titled_with_icon(&scrolled(state.upcast_ref()), Some("state"), "State", "document-properties-symbolic");

    let effects = list();
    stack.add_titled_with_icon(
        &scrolled(effects.upcast_ref()),
        Some("effects"),
        "Effects",
        "network-transmit-receive-symbolic",
    );

    let metrics =
        gtk::Grid::builder().column_spacing(12).row_spacing(6).margin_start(14).margin_end(14).margin_top(12).build();
    stack.add_titled_with_icon(
        &scrolled(metrics.upcast_ref()),
        Some("metrics"),
        "Metrics",
        "power-profile-performance-symbolic",
    );

    let problems = list();
    stack.add_titled_with_icon(
        &scrolled(problems.upcast_ref()),
        Some("problems"),
        "Problems",
        "dialog-warning-symbolic",
    );

    let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Narrow).build();
    let header = gtk::Box::new(gtk::Orientation::Vertical, 6);
    header.add_css_class("wb-inspector-header");
    let title = label("Inspector", &["heading"]);
    header.append(&title);
    header.append(&switcher);
    let root = gtk::Box::new(gtk::Orientation::Vertical, 0);
    root.add_css_class("wb-inspector");
    root.append(&header);
    root.append(&stack);
    stack.set_vexpand(true);
    (
        root.upcast(),
        Panels { tree, tree_keys: RefCell::new(Vec::new()), detail, state, effects, metrics, problems, stack },
    )
}

fn outcome_css(o: NodeOutcome) -> &'static str {
    match o {
        NodeOutcome::Created => "wb-created",
        NodeOutcome::Updated => "wb-updated",
        NodeOutcome::Reused => "wb-reused",
        NodeOutcome::Replaced => "wb-replaced",
    }
}

fn phase_css(p: &str) -> &'static str {
    match p {
        "succeeded" => "wb-created",
        "started" | "queued" => "wb-updated",
        "ignored" => "wb-reused",
        _ => "wb-replaced",
    }
}

/// The 0-based line where statement `name` is defined, and its text.
pub fn statement_line<'a>(source: &'a str, name: &str) -> Option<(usize, &'a str)> {
    let mut found = None;
    for (i, line) in source.lines().enumerate() {
        if let Some(rest) = line.strip_prefix(name)
            && rest.trim_start().starts_with('=')
            && !rest.trim_start().starts_with("==")
        {
            found = Some((i, line)); // the last definition wins (spec 2.4)
        }
    }
    found
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max).collect::<String>()) }
}

fn fmt_int(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// The view's confirm handler: a dialog for destructive tools, parented to `widget`'s window.
/// The text comes from the host example that owns the tool.
pub fn confirm_with_dialog(widget: &gtk::Widget) -> impl Fn(ConfirmRequest, ConfirmResponder) + 'static {
    let widget = widget.downgrade();
    move |request: ConfirmRequest, answer: ConfirmResponder| {
        let (heading, body, approve) = inventory::confirmation_text(&request.tool, &request.args)
            .or_else(|| triage::confirmation_text(&request.tool, &request.args))
            .unwrap_or_else(|| {
                (format!("Run {}?", request.tool), "The program asked to run a destructive tool.".into(), "Run".into())
            });
        let dialog = adw::AlertDialog::new(
            Some(&heading),
            Some(&format!("{body}\nRequested by the `{}` statement.", request.statement)),
        );
        dialog.add_responses(&[("cancel", "Cancel"), ("approve", approve.as_str())]);
        dialog.set_response_appearance("approve", adw::ResponseAppearance::Destructive);
        dialog.set_default_response(Some("cancel"));
        dialog.set_close_response("cancel");
        let answer = RefCell::new(Some(answer));
        dialog.connect_response(None, move |_, response| {
            if let Some(a) = answer.borrow_mut().take() {
                if response == "approve" { a.approve() } else { a.deny() }
            }
        });
        dialog.present(widget.upgrade().as_ref());
    }
}

/// The state with values under secret-looking keys masked (`inspect::is_secret_key`).
fn mask_secrets(v: serde_json::Value) -> serde_json::Value {
    use serde_json::Value as J;
    match v {
        J::Object(m) => J::Object(
            m.into_iter()
                .map(|(k, v)| {
                    let v = if openui_gtk::inspect::is_secret_key(&k) {
                        J::String("[redacted]".into())
                    } else {
                        mask_secrets(v)
                    };
                    (k, v)
                })
                .collect(),
        ),
        J::Array(a) => J::Array(a.into_iter().map(mask_secrets).collect()),
        other => other,
    }
}
