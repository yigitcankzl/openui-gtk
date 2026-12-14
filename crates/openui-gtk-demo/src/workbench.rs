//! The OpenUI GTK Workbench window: header bar with a view switcher (Gallery / Live /
//! Recordings), the studios, the theme menu and the window actions.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use inventory::{Inventory, SharedInventory};
use openui_gtk::prompt::{PromptOptions, ToolDescriptor, generate_system_prompt};
use openui_gtk::transport::{
    ChatMessage, LiveConfig, LiveStream, PlayerState, Provenance, Recorder, ReplayPlayer, StreamEnd, StreamEvent,
    TransportErrorKind,
};
use openui_gtk::{Library, OpenUiView, Theme};
use sales::{SharedStore, Store};
use triage::{SharedTracker, Tracker};

use crate::gallery;
use crate::quota::{self, Quota};
use crate::recordings::{self, Entry};
use crate::studio::{StreamState, Studio, confirm_with_dialog};

/// Replay speeds offered in the speed menu (0 = instant).
pub const SPEEDS: &[(&str, f64)] =
    &[("0.25×", 0.25), ("0.5×", 0.5), ("1×", 1.0), ("2×", 2.0), ("4×", 4.0), ("Instant", 0.0)];

type WbAction = Box<dyn Fn(&Rc<Workbench>)>;

pub struct Workbench {
    pub root: gtk::Widget,
    pub stack: adw::ViewStack,
    pub live: Rc<Studio>,
    pub replay: Rc<Studio>,
    pub player: RefCell<Option<ReplayPlayer>>,
    pub entries: RefCell<Vec<Entry>>,
    pub recording_list: gtk::ListBox,
    pub db: SharedInventory,
    /// The triage example's demo tracker (next to the inventory database).
    pub triage: SharedTracker,
    /// The sales example's demo store: sales and ops datasets (next to the inventory database).
    pub sales: SharedStore,
    pub library: Library,
    gallery_views: Rc<RefCell<Vec<OpenUiView>>>,
    theme: Rc<Cell<Theme>>,
    speed: Cell<f64>,
    play_button: gtk::Button,
    speed_pick: gtk::DropDown,
    inspector_toggle: gtk::ToggleButton,
    toasts: adw::ToastOverlay,
    live_stream: RefCell<Option<LiveStream>>,
    recorder: RefCell<Option<Recorder>>,
    last_live: RefCell<Option<openui_gtk::transport::Recording>>,
    live_config: Option<LiveConfig>,
    live_prompt: gtk::TextBuffer,
    live_buttons: (gtk::Button, gtk::Button, gtk::Button),
    system_prompt: RefCell<String>,
    sys_note: gtk::Label,
    /// The Live tab's library menu ([`libraries`] order).
    pub library_pick: gtk::DropDown,
    /// `win.export-oui` and `win.export-app` (enabled only while something is rendered).
    pub(crate) export_oui_action: gio::SimpleAction,
    pub(crate) export_app_action: gio::SimpleAction,
    /// The header bar's Export menu button.
    pub export_button: gtk::MenuButton,
    /// Hosted demo only (`OPENUI_QUOTA_URL`): the gate's quota endpoint, the Live tab's line
    /// with what is left, and the box that offers recorded answers when nothing is.
    pub quota_url: Option<String>,
    pub quota_label: gtk::Label,
    pub limit_box: gtk::Box,
    pub limit_label: gtk::Label,
    pub last_quota: RefCell<Option<Quota>>,
}

/// The host tools the Live tab describes to the model (inventory, system, triage, sales).
pub fn tool_descriptors() -> Vec<ToolDescriptor> {
    inventory::tool_descriptors()
        .iter()
        .chain(system::tool_descriptors().iter())
        .chain(triage::tool_descriptors().iter())
        .chain(sales::tool_descriptors().iter())
        .filter_map(ToolDescriptor::from_json)
        .collect()
}

/// The system prompt the Live tab sends: generated from the pinned spec and the host's tools
/// (for the default library, with upstream's own examples and rules, `openuiPromptOptions`).
pub fn system_prompt(library: &Library) -> String {
    let options =
        if library.is_openui_default() { Library::openui_default_prompt_options() } else { PromptOptions::default() };
    generate_system_prompt(library.spec(), &options.with_tools(tool_descriptors()))
}

/// The libraries the Live tab can generate with: (menu label, recording id, library).
pub fn libraries() -> [(&'static str, &'static str, Library); 2] {
    [
        ("Intelligent UI (52 components)", "intelligent-ui", Library::intelligent_ui()),
        ("OpenUI default (82 components)", "openui-default", Library::openui_default()),
    ]
}

/// The library a recording names (`intelligent-ui` when unknown, as before recordings had one).
pub fn library_for(id: &str) -> Library {
    libraries().into_iter().find(|l| l.1 == id).map_or_else(Library::intelligent_ui, |l| l.2)
}

impl Workbench {
    /// The recording of the last finished live stream (not saved yet).
    pub fn last_live_recording(&self) -> Option<openui_gtk::transport::Recording> {
        self.last_live.borrow().clone()
    }

    /// The system prompt the Live tab sends.
    pub fn live_system_prompt(&self) -> String {
        self.system_prompt.borrow().clone()
    }

    /// The id (`intelligent-ui` or `openui-default`) of the Live tab's library.
    pub fn live_library_id(&self) -> &'static str {
        libraries()[(self.library_pick.selected() as usize).min(1)].1
    }

    /// Switches the Live tab to library `index` of [`libraries`]: a fresh view, the matching
    /// system prompt and an example prompt for it.
    pub fn set_live_library(&self, index: usize) {
        let Some((_, id, library)) = libraries().into_iter().nth(index) else { return };
        if self.library_pick.selected() as usize != index {
            self.library_pick.set_selected(index as u32);
            return; // The notify handler calls back.
        }
        if let Some(mut s) = self.live_stream.take() {
            s.cancel();
        }
        let sys = system_prompt(&library);
        self.sys_note.set_text(&sys_note_text(&sys, id));
        self.system_prompt.replace(sys);
        self.live.view.set_library(library);
        self.live.reset();
        self.live_prompt.set_text(if id == "openui-default" {
            DEFAULT_LIBRARY_PROMPT
        } else {
            inventory::PROGRAMS[0].2
        });
    }

    pub fn set_live_prompt(&self, text: &str) {
        self.live_prompt.set_text(text);
    }

    pub fn studio(&self) -> Option<&Rc<Studio>> {
        match self.stack.visible_child_name().as_deref() {
            Some("live") => Some(&self.live),
            Some("recordings") => Some(&self.replay),
            _ => None,
        }
    }

    fn toast(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(text).timeout(3).build());
    }

    /// A toast that stays a little longer (file paths need reading time).
    pub(crate) fn toast_long(&self, text: &str) {
        self.toasts.add_toast(adw::Toast::builder().title(glib::markup_escape_text(text)).timeout(6).build());
    }

    /// The live model id, when Live mode is configured.
    pub(crate) fn live_model(&self) -> Option<String> {
        self.live_config.as_ref().map(|c| c.model.clone())
    }

    pub fn set_theme(&self, theme: Theme) {
        self.theme.set(theme);
        let scheme = match theme {
            Theme::Light => adw::ColorScheme::ForceLight,
            Theme::Dark => adw::ColorScheme::ForceDark,
            _ => adw::ColorScheme::Default,
        };
        adw::StyleManager::default().set_color_scheme(scheme);
        self.live.set_theme(theme);
        self.replay.set_theme(theme);
        for v in self.gallery_views.borrow().iter() {
            let _ = v.set_theme(theme);
        }
    }

    pub fn set_inspector_visible(&self, on: bool) {
        self.live.set_inspector_visible(on);
        self.replay.set_inspector_visible(on);
        if self.inspector_toggle.is_active() != on {
            self.inspector_toggle.set_active(on);
        }
    }

    /// Starts replaying recording `index` at the current speed.
    pub fn play_recording(self: &Rc<Self>, index: usize) {
        let Some(entry) = self.entries.borrow().get(index).cloned() else { return };
        if let Some(old) = self.player.take() {
            old.cancel();
        }
        let rec = entry.recording;
        let library = library_for(&rec.library);
        if library.is_openui_default() != self.replay.view.library().is_openui_default() {
            self.replay.view.set_library(library);
        }
        let label = match rec.provenance {
            Provenance::Live => format!("Live recording · {}", rec.model.as_deref().unwrap_or("unknown model")),
            Provenance::AuthoredFixture => "Authored fixture · not model output".to_string(),
        };
        self.replay.begin(&rec.title, Some(&label), Some(rec.chunks.len()));
        let studio = Rc::downgrade(&self.replay);
        let player = ReplayPlayer::new(rec, move |event| {
            if let Some(s) = studio.upgrade() {
                s.feed(event);
            }
        });
        let weak = Rc::downgrade(self);
        player.connect_changed(move |state, _| {
            if let Some(wb) = weak.upgrade() {
                wb.sync_player(state);
            }
        });
        player.set_speed(self.speed.get());
        self.player.replace(Some(player.clone()));
        player.play();
        if let Some(row) = self.recording_list.row_at_index(index as i32) {
            self.recording_list.select_row(Some(&row));
        }
    }

    fn sync_player(&self, state: PlayerState) {
        let (icon, tip) = match state {
            PlayerState::Playing => ("media-playback-pause-symbolic", "Pause replay (Ctrl+P)"),
            _ => ("media-playback-start-symbolic", "Resume replay (Ctrl+P)"),
        };
        self.play_button.set_icon_name(icon);
        self.play_button.set_tooltip_text(Some(tip));
        match state {
            PlayerState::Paused => self.replay.set_stream_state(StreamState::Paused),
            PlayerState::Playing if self.replay.stream_state() == StreamState::Paused => {
                self.replay.set_stream_state(StreamState::Streaming)
            }
            _ => {}
        }
    }

    pub fn toggle_pause(self: &Rc<Self>) {
        let player = self.player.borrow().clone();
        match player {
            Some(p) if p.state() == PlayerState::Playing => p.pause(),
            Some(p) if p.state() == PlayerState::Paused => p.play(),
            _ => {
                let i = self.recording_list.selected_row().map_or(0, |r| r.index().max(0) as usize);
                self.play_recording(i);
            }
        }
    }

    pub fn set_speed(&self, speed: f64) {
        self.speed.set(speed);
        if let Some(p) = self.player.borrow().as_ref() {
            p.set_speed(speed);
        }
        if let Some(i) = SPEEDS.iter().position(|(_, s)| *s == speed)
            && self.speed_pick.selected() as usize != i
        {
            self.speed_pick.set_selected(i as u32);
        }
    }

    /// Cancels the stream of the visible studio (replay or live).
    pub fn cancel_stream(&self) {
        if self.stack.visible_child_name().as_deref() == Some("live") {
            if let Some(mut s) = self.live_stream.take() {
                s.cancel();
            }
            self.live.cancel();
            self.finish_recording(StreamEnd::Cancelled);
        } else {
            if let Some(p) = self.player.borrow().as_ref() {
                p.cancel();
            }
            self.replay.cancel();
        }
    }

    pub fn reset_view(&self) {
        if let Some(studio) = self.studio() {
            if Rc::ptr_eq(studio, &self.replay)
                && let Some(p) = self.player.take()
            {
                p.cancel();
            }
            if Rc::ptr_eq(studio, &self.live)
                && let Some(mut s) = self.live_stream.take()
            {
                s.cancel();
            }
            studio.reset();
        }
    }

    pub fn copy_source(&self) {
        let Some(studio) = self.studio() else { return };
        let text = studio.source_text();
        if let Some(display) = gtk::gdk::Display::default() {
            display.clipboard().set_text(&text);
        }
        self.toast(&format!("Copied {} bytes of OpenUI Lang", text.len()));
    }

    /// Restores every demo database (inventory, triage, sales and ops) to its seed data.
    pub fn reset_database(&self) {
        let result = self.db.borrow_mut().reset().map_err(|e| e.to_string());
        let result = result.and_then(|()| self.triage.borrow_mut().reset().map_err(|e| e.to_string()));
        let result = result.and_then(|()| self.sales.borrow_mut().reset().map_err(|e| e.to_string()));
        match result {
            Ok(()) => {
                self.live.view.refresh();
                self.replay.view.refresh();
                self.toast("Demo databases restored to their seed data");
            }
            Err(e) => self.toast(&format!("Reset failed: {e}")),
        }
    }

    /// Starts a live generation (only when the environment configures a model).
    pub fn generate(self: &Rc<Self>) {
        let Some(config) = self.live_config.clone() else {
            self.toast("Live mode is off: set OPENUI_MODEL (and OPENAI_BASE_URL / OPENAI_API_KEY)");
            return;
        };
        let (start, end) = self.live_prompt.bounds();
        let prompt = self.live_prompt.text(&start, &end, false).to_string();
        if prompt.trim().is_empty() {
            return;
        }
        if let Some(q) = self.last_quota.borrow().as_ref()
            && !q.has_room()
        {
            self.show_limit(&q.text());
            return;
        }
        if let Some(mut old) = self.live_stream.take() {
            old.cancel();
        }
        self.live.begin(&truncate_title(&prompt), Some(&format!("Live · {}", config.model)), None);
        let stream = LiveStream::start(
            &config,
            &[ChatMessage::system(self.system_prompt.borrow().as_str()), ChatMessage::user(&prompt)],
        );
        self.live_stream.replace(Some(stream));
        self.recorder.replace(Some(Recorder::new()));
        self.last_live.replace(None);
        self.live_buttons.0.set_sensitive(false);
        self.live_buttons.1.set_sensitive(true);
        self.live_buttons.2.set_sensitive(false);
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(12), move || {
            let Some(wb) = weak.upgrade() else { return glib::ControlFlow::Break };
            loop {
                let event = wb.live_stream.borrow_mut().as_mut().and_then(LiveStream::try_next);
                let Some(event) = event else { break };
                if let StreamEvent::Chunk(t) = &event
                    && let Some(r) = wb.recorder.borrow_mut().as_mut()
                {
                    r.chunk(t);
                }
                let end = match &event {
                    StreamEvent::Done => Some(StreamEnd::Done),
                    StreamEvent::Error(e) => {
                        // The demo gate answers 429 when the visitor's or the day's allowance
                        // is used up; its message says which.
                        let gated = wb.quota_url.is_some() && e.kind == TransportErrorKind::Http(503);
                        if e.kind == TransportErrorKind::Http(429) || gated {
                            wb.show_limit(&e.message);
                        }
                        Some(StreamEnd::Error)
                    }
                    _ => None,
                };
                wb.live.feed(event);
                if let Some(end) = end {
                    wb.live_stream.take();
                    wb.finish_recording(end);
                    wb.refresh_quota();
                    return glib::ControlFlow::Break;
                }
            }
            if wb.live_stream.borrow().is_none() {
                return glib::ControlFlow::Break;
            }
            glib::ControlFlow::Continue
        });
    }

    /// Shows the limit box: why live answers stopped, and the way to the recorded ones.
    pub fn show_limit(&self, why: &str) {
        self.limit_label.set_text(why);
        self.limit_box.set_visible(true);
    }

    /// Asks the gate what is left (on a worker thread) and updates the Live tab. Nothing
    /// happens without `OPENUI_QUOTA_URL`.
    pub fn refresh_quota(self: &Rc<Self>) {
        let Some(url) = self.quota_url.clone() else { return };
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(quota::fetch(&url));
        });
        let weak = Rc::downgrade(self);
        glib::timeout_add_local(Duration::from_millis(50), move || {
            let Some(wb) = weak.upgrade() else { return glib::ControlFlow::Break };
            match rx.try_recv() {
                Ok(Ok(q)) => {
                    wb.quota_label.set_text(&q.text());
                    wb.quota_label.set_visible(true);
                    if q.has_room() {
                        wb.limit_box.set_visible(false);
                    } else if !wb.limit_box.is_visible() {
                        // Keep the gate's own message when a 429 already opened the box.
                        wb.show_limit(&q.text());
                    }
                    wb.last_quota.replace(Some(q));
                    glib::ControlFlow::Break
                }
                Ok(Err(e)) => {
                    wb.quota_label.set_text(&format!("Live answers left: unknown ({e})"));
                    wb.quota_label.set_visible(true);
                    glib::ControlFlow::Break
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => glib::ControlFlow::Continue,
                Err(_) => glib::ControlFlow::Break,
            }
        });
    }

    /// Opens the Recordings tab on the first live-model recording.
    pub fn open_recorded_answers(self: &Rc<Self>) {
        self.stack.set_visible_child_name("recordings");
        let first_live = self.entries.borrow().iter().position(|e| e.recording.provenance == Provenance::Live);
        if let Some(i) = first_live
            && let Some(row) = self.recording_list.row_at_index(i as i32)
        {
            self.recording_list.select_row(Some(&row));
        }
    }

    fn finish_recording(&self, end: StreamEnd) {
        self.live_buttons.0.set_sensitive(self.live_config.is_some());
        self.live_buttons.1.set_sensitive(false);
        let Some(rec) = self.recorder.take() else { return };
        if rec.is_empty() {
            return;
        }
        let (start, stop) = self.live_prompt.bounds();
        let prompt = self.live_prompt.text(&start, &stop, false).to_string();
        let model = self.live_config.as_ref().map(|c| c.model.clone());
        let id = format!(
            "live-{}",
            glib::DateTime::now_utc()
                .map(|d| d.format("%Y%m%d-%H%M%S").unwrap_or_default().to_string())
                .unwrap_or_default()
        );
        let created = glib::DateTime::now_utc()
            .ok()
            .and_then(|d| d.format("%Y-%m-%d").ok())
            .map(|s| s.to_string())
            .unwrap_or_default();
        let names = tool_descriptors().into_iter().map(|t| t.name).collect();
        let mut recording = rec.finish(&id, &truncate_title(&prompt), model.as_deref(), &prompt, names, &created, end);
        recording.library = self.live_library_id().to_string();
        self.last_live.replace(Some(recording));
        self.live_buttons.2.set_sensitive(true);
    }

    /// Saves the last live stream as a `live` recording in the user recordings directory.
    pub fn save_live_recording(self: &Rc<Self>) {
        let Some(rec) = self.last_live.borrow().clone() else { return };
        let dir = recordings::user_dir();
        let path = dir.join(format!("{}.json", rec.id));
        let result = std::fs::create_dir_all(&dir).and_then(|_| std::fs::write(&path, rec.to_json_string()));
        match result {
            Ok(()) => {
                self.toast(&format!("Saved {}", path.display()));
                self.reload_recordings();
            }
            Err(e) => self.toast(&format!("Could not save: {e}")),
        }
    }

    pub fn reload_recordings(self: &Rc<Self>) {
        let entries = recordings::load(&[recordings::repo_dir(), recordings::live_dir(), recordings::user_dir()]);
        let list = &self.recording_list;
        while let Some(c) = list.first_child() {
            list.remove(&c);
        }
        for e in &entries {
            let r = &e.recording;
            let row = adw::ActionRow::builder()
                .title(glib::markup_escape_text(&r.title))
                .subtitle(format!(
                    "{} · {} chunks · {:.1} s · {} B",
                    r.provenance.label(),
                    r.chunks.len(),
                    r.duration_ms() as f64 / 1000.0,
                    r.full_text().len()
                ))
                .activatable(true)
                .build();
            let icon = gtk::Image::from_icon_name(match r.provenance {
                Provenance::Live => "network-wireless-symbolic",
                Provenance::AuthoredFixture => "document-edit-symbolic",
            });
            icon.set_tooltip_text(Some(r.provenance.label()));
            row.add_prefix(&icon);
            row.set_tooltip_text(Some(&format!("Prompt: {}", r.prompt)));
            list.append(&row);
        }
        self.entries.replace(entries);
    }
}

/// The Live tab's starting prompt for the default library.
pub const DEFAULT_LIBRARY_PROMPT: &str = "Compare three laptops for a student: a short intro, a table of price, weight and battery, a bar chart of battery life, and a form to pick one with a budget slider.";

fn sys_note_text(sys: &str, library: &str) -> String {
    format!(
        "System prompt: {} characters, generated from the pinned {library} spec and {} tool descriptors.",
        sys.chars().count(),
        tool_descriptors().len()
    )
}

fn truncate_title(s: &str) -> String {
    let line = s.lines().next().unwrap_or("").trim();
    if line.chars().count() > 70 {
        format!("{}…", line.chars().take(70).collect::<String>())
    } else {
        line.to_string()
    }
}

fn section(title: &str) -> gtk::Label {
    let l = gtk::Label::new(Some(title));
    l.set_xalign(0.0);
    l.add_css_class("heading");
    l
}

/// The triage demo tracker used with the inventory database at `db_path`: the triage
/// example's default file next to the default inventory database, else `<stem>-triage.sqlite`
/// beside `db_path` (so a test database never touches the user's demo files).
pub fn triage_path(db_path: &Path) -> PathBuf {
    if db_path == inventory::db::default_path() {
        return triage::db::default_path();
    }
    let stem = db_path.file_stem().and_then(|s| s.to_str()).unwrap_or("inventory-demo");
    db_path.with_file_name(format!("{stem}-triage.sqlite"))
}

/// The sales demo store used with the inventory database at `db_path` (like [`triage_path`]:
/// the example's default file next to the default inventory database, else
/// `<stem>-sales.sqlite` beside `db_path`).
pub fn sales_path(db_path: &Path) -> PathBuf {
    if db_path == inventory::db::default_path() {
        return sales::db::default_path();
    }
    let stem = db_path.file_stem().and_then(|s| s.to_str()).unwrap_or("inventory-demo");
    db_path.with_file_name(format!("{stem}-sales.sqlite"))
}

/// Builds the Workbench content (header bar included). `db_path` is the inventory demo
/// database; the triage tracker and the sales store live next to it ([`triage_path`],
/// [`sales_path`]).
pub fn build(db_path: &Path) -> Result<Rc<Workbench>, String> {
    crate::chrome::install();
    let library = Library::intelligent_ui();
    let db: SharedInventory = Rc::new(RefCell::new(Inventory::open(db_path).map_err(|e| e.to_string())?));
    let tracker: SharedTracker =
        Rc::new(RefCell::new(Tracker::open(&triage_path(db_path)).map_err(|e| e.to_string())?));
    let store: SharedStore = Rc::new(RefCell::new(Store::open(&sales_path(db_path)).map_err(|e| e.to_string())?));

    // Recordings driver.
    let rec_driver = gtk::Box::new(gtk::Orientation::Vertical, 8);
    rec_driver.add_css_class("wb-driver");
    rec_driver.append(&section("Recordings"));
    let recording_list = gtk::ListBox::new();
    recording_list.add_css_class("boxed-list");
    recording_list.set_selection_mode(gtk::SelectionMode::Single);
    let list_scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .min_content_height(150)
        .max_content_height(250)
        .propagate_natural_height(true)
        .child(&recording_list)
        .build();
    rec_driver.append(&list_scroll);
    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    controls.add_css_class("wb-controls");
    let play_button = gtk::Button::from_icon_name("media-playback-start-symbolic");
    play_button.set_action_name(Some("win.play-pause"));
    play_button.add_css_class("suggested-action");
    play_button.add_css_class("circular");
    let restart = gtk::Button::from_icon_name("media-skip-backward-symbolic");
    restart.set_tooltip_text(Some("Replay from the start"));
    restart.set_action_name(Some("win.restart"));
    restart.add_css_class("flat");
    let stop = gtk::Button::from_icon_name("media-playback-stop-symbolic");
    stop.set_tooltip_text(Some("Cancel the stream (Escape)"));
    stop.set_action_name(Some("win.cancel-stream"));
    stop.add_css_class("flat");
    let speed_names: Vec<&str> = SPEEDS.iter().map(|s| s.0).collect();
    let speed_pick = gtk::DropDown::from_strings(&speed_names);
    speed_pick.set_selected(2);
    speed_pick.set_tooltip_text(Some("Replay speed (recorded timing = 1×)"));
    let spacer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);
    let speed_label = gtk::Label::new(Some("Speed"));
    speed_label.add_css_class("dim-label");
    controls.append(&play_button);
    controls.append(&restart);
    controls.append(&stop);
    controls.append(&spacer);
    controls.append(&speed_label);
    controls.append(&speed_pick);
    rec_driver.append(&controls);
    let note = gtk::Label::new(Some(
        "Replays use the recorded chunks and timing through the same push pipeline as live mode. Authored fixtures are hand-written programs, not model output.",
    ));
    note.set_wrap(true);
    note.set_xalign(0.0);
    note.add_css_class("caption");
    note.add_css_class("dim-label");
    rec_driver.append(&note);

    // Live driver.
    let live_config = LiveConfig::from_env();
    let live_driver = gtk::Box::new(gtk::Orientation::Vertical, 8);
    live_driver.add_css_class("wb-driver");
    live_driver.append(&section("Live model"));
    let endpoint = gtk::Label::new(None);
    endpoint.set_xalign(0.0);
    endpoint.set_wrap(true);
    endpoint.add_css_class("caption");
    match &live_config {
        Some(c) => endpoint.set_text(&format!(
            "{} at {} · key {}",
            c.model,
            c.endpoint_host(),
            if c.api_key.is_some() { "set (never shown or recorded)" } else { "not set" }
        )),
        None => {
            endpoint.set_text("Off. Set OPENUI_MODEL, OPENAI_BASE_URL and OPENAI_API_KEY to stream from an OpenAI-compatible server. Replays need no key.");
            endpoint.add_css_class("dim-label");
        }
    }
    live_driver.append(&endpoint);
    // Hosted demo: what is left of the live allowance, and recorded answers when it is used up.
    let quota_url = quota::url_from_env();
    let quota_label = gtk::Label::new(None);
    quota_label.set_xalign(0.0);
    quota_label.set_wrap(true);
    quota_label.add_css_class("caption");
    quota_label.set_visible(false);
    live_driver.append(&quota_label);
    let limit_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    limit_box.add_css_class("card");
    limit_box.set_visible(false);
    let limit_label = gtk::Label::new(None);
    limit_label.set_xalign(0.0);
    limit_label.set_wrap(true);
    limit_label.set_margin_top(8);
    limit_label.set_margin_start(10);
    limit_label.set_margin_end(10);
    let recorded = gtk::Button::with_label("Open recorded answers");
    recorded.set_tooltip_text(Some("Answers the same model gave earlier, replayed with their recorded timing"));
    recorded.set_margin_start(10);
    recorded.set_margin_end(10);
    recorded.set_margin_bottom(8);
    recorded.set_halign(gtk::Align::Start);
    limit_box.append(&limit_label);
    limit_box.append(&recorded);
    live_driver.append(&limit_box);
    let live_prompt = gtk::TextBuffer::new(None);
    live_prompt.set_text(inventory::PROGRAMS[0].2);
    let prompt_view = gtk::TextView::with_buffer(&live_prompt);
    prompt_view.set_wrap_mode(gtk::WrapMode::WordChar);
    prompt_view.set_top_margin(8);
    prompt_view.set_bottom_margin(8);
    prompt_view.set_left_margin(10);
    prompt_view.set_right_margin(10);
    prompt_view.update_property(&[gtk::accessible::Property::Label("Prompt")]);
    let prompt_frame = gtk::ScrolledWindow::builder().min_content_height(84).child(&prompt_view).build();
    prompt_frame.add_css_class("wb-prompt");
    live_driver.append(&prompt_frame);
    let live_row = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    let generate = gtk::Button::with_label("Generate");
    generate.add_css_class("suggested-action");
    generate.set_sensitive(live_config.is_some());
    let live_stop = gtk::Button::with_label("Stop");
    live_stop.set_sensitive(false);
    let save = gtk::Button::with_label("Save recording");
    save.set_sensitive(false);
    live_row.append(&generate);
    live_row.append(&live_stop);
    live_row.append(&save);
    live_driver.append(&live_row);
    let library_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let library_label = gtk::Label::new(Some("Library"));
    library_label.add_css_class("dim-label");
    let library_names: Vec<&str> = libraries().iter().map(|l| l.0).collect();
    let library_pick = gtk::DropDown::from_strings(&library_names);
    library_pick.set_hexpand(true);
    library_pick.set_tooltip_text(Some("The component library the model writes for and the view renders"));
    library_pick.update_property(&[gtk::accessible::Property::Label("Component library")]);
    library_row.append(&library_label);
    library_row.append(&library_pick);
    live_driver.append(&library_row);
    let sys = system_prompt(&library);
    let sys_note = gtk::Label::new(Some(&sys_note_text(&sys, "intelligent-ui")));
    sys_note.set_wrap(true);
    sys_note.set_xalign(0.0);
    sys_note.add_css_class("caption");
    sys_note.add_css_class("dim-label");
    live_driver.append(&sys_note);

    // Studios: both register the same host tools and the same confirm handler.
    let register = |db: &SharedInventory| {
        let (db, tracker, store) = (db.clone(), tracker.clone(), store.clone());
        move |view: &OpenUiView| {
            inventory::register_tools(view, &db).expect("inventory tools");
            system::register_tools(view).expect("system tools");
            triage::register_tools(view, &tracker).expect("triage tools");
            sales::register_tools(view, &store).expect("sales tools");
            view.set_confirm_handler(confirm_with_dialog(&view.widget()));
        }
    };
    let live = Studio::new(
        &library,
        live_driver.upcast_ref(),
        "Write a prompt and press Generate. The model's OpenUI Lang streams into native widgets here.",
        register(&db),
    );
    let replay = Studio::new(
        &library,
        rec_driver.upcast_ref(),
        "Pick a recording on the left. It replays with its recorded chunks and timing.",
        register(&db),
    );

    // Gallery tab.
    let gallery_views: Rc<RefCell<Vec<OpenUiView>>> = Rc::default();
    let theme = Rc::new(Cell::new(Theme::System));
    let gallery_widget = build_gallery(&library, &gallery_views, &theme);

    let stack = adw::ViewStack::new();
    stack.add_titled_with_icon(&gallery_widget, Some("gallery"), "Gallery", "view-grid-symbolic");
    stack.add_titled_with_icon(&live.root, Some("live"), "Live", "network-wireless-symbolic");
    stack.add_titled_with_icon(&replay.root, Some("recordings"), "Recordings", "media-playlist-repeat-symbolic");

    let header = adw::HeaderBar::new();
    let switcher = adw::ViewSwitcher::builder().stack(&stack).policy(adw::ViewSwitcherPolicy::Wide).build();
    header.set_title_widget(Some(&switcher));
    let inspector_toggle = gtk::ToggleButton::builder()
        .icon_name("sidebar-show-right-symbolic")
        .active(true)
        .tooltip_text("Show or hide the inspector (F9)")
        .build();
    let theme_menu = gio::Menu::new();
    for (label, id) in
        [("Follow system", "system"), ("Light", "light"), ("Dark", "dark"), ("High contrast surface", "high-contrast")]
    {
        theme_menu.append(Some(label), Some(&format!("win.theme::{id}")));
    }
    let theme_button = gtk::MenuButton::builder()
        .icon_name("display-brightness-symbolic")
        .menu_model(&theme_menu)
        .tooltip_text("Theme")
        .build();
    let main_menu = gio::Menu::new();
    main_menu.append(Some("Copy source"), Some("win.copy-source"));
    main_menu.append(Some("Reset view"), Some("win.reset-view"));
    main_menu.append(Some("Reset demo database"), Some("win.reset-db"));
    main_menu.append(Some("Reload recordings"), Some("win.reload-recordings"));
    let menu_button = gtk::MenuButton::builder()
        .icon_name("open-menu-symbolic")
        .menu_model(&main_menu)
        .tooltip_text("Main menu")
        .build();
    let copy_button = gtk::Button::from_icon_name("edit-copy-symbolic");
    copy_button.set_tooltip_text(Some("Copy source (Ctrl+Shift+C)"));
    copy_button.set_action_name(Some("win.copy-source"));
    let reset_button = gtk::Button::from_icon_name("edit-clear-symbolic");
    reset_button.set_tooltip_text(Some("Reset view (Ctrl+R)"));
    reset_button.set_action_name(Some("win.reset-view"));
    header.pack_start(&copy_button);
    header.pack_start(&reset_button);
    let export_menu = gio::Menu::new();
    export_menu.append(Some("Save program (.oui)…"), Some("win.export-oui"));
    export_menu.append(Some("Export as Rust app…"), Some("win.export-app"));
    let export_button = gtk::MenuButton::builder()
        .label("Export")
        .always_show_arrow(true)
        .menu_model(&export_menu)
        .tooltip_text("Export the rendered program: a .oui file for openui-gtk-run, or a ready Cargo project")
        .build();
    header.pack_start(&export_button);
    let export_oui_action = gio::SimpleAction::new("export-oui", None);
    let export_app_action = gio::SimpleAction::new("export-app", None);
    export_oui_action.set_enabled(false);
    export_app_action.set_enabled(false);
    header.pack_end(&menu_button);
    header.pack_end(&inspector_toggle);
    header.pack_end(&theme_button);

    let toasts = adw::ToastOverlay::new();
    toasts.set_child(Some(&stack));
    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);
    toolbar.set_content(Some(&toasts));

    let wb = Rc::new(Workbench {
        root: toolbar.upcast(),
        stack,
        live,
        replay,
        player: RefCell::new(None),
        entries: RefCell::new(Vec::new()),
        recording_list,
        db,
        triage: tracker,
        sales: store,
        library,
        gallery_views,
        theme,
        speed: Cell::new(1.0),
        play_button,
        speed_pick,
        inspector_toggle,
        toasts,
        live_stream: RefCell::new(None),
        recorder: RefCell::new(None),
        last_live: RefCell::new(None),
        live_config,
        live_prompt,
        live_buttons: (generate.clone(), live_stop, save.clone()),
        system_prompt: RefCell::new(sys),
        sys_note: sys_note.clone(),
        library_pick: library_pick.clone(),
        export_oui_action,
        export_app_action,
        export_button,
        quota_url,
        quota_label,
        limit_box,
        limit_label,
        last_quota: RefCell::new(None),
    });
    wb.reload_recordings();
    install_actions(&wb);
    wb.refresh_quota();
    let weak = Rc::downgrade(&wb);
    recorded.connect_clicked(move |_| {
        if let Some(wb) = weak.upgrade() {
            wb.open_recorded_answers();
        }
    });

    let weak = Rc::downgrade(&wb);
    wb.recording_list.connect_row_activated(move |_, row| {
        if let Some(wb) = weak.upgrade() {
            wb.play_recording(row.index().max(0) as usize);
        }
    });
    let weak = Rc::downgrade(&wb);
    wb.library_pick.connect_selected_notify(move |d| {
        if let Some(wb) = weak.upgrade() {
            wb.set_live_library(d.selected() as usize);
        }
    });
    let weak = Rc::downgrade(&wb);
    wb.speed_pick.connect_selected_notify(move |d| {
        if let Some(wb) = weak.upgrade() {
            wb.set_speed(SPEEDS.get(d.selected() as usize).map_or(1.0, |s| s.1));
        }
    });
    let weak = Rc::downgrade(&wb);
    wb.inspector_toggle.connect_toggled(move |b| {
        if let Some(wb) = weak.upgrade() {
            wb.set_inspector_visible(b.is_active());
        }
    });
    let weak = Rc::downgrade(&wb);
    generate.connect_clicked(move |_| {
        if let Some(wb) = weak.upgrade() {
            wb.generate();
        }
    });
    let weak = Rc::downgrade(&wb);
    wb.live_buttons.1.connect_clicked(move |_| {
        if let Some(wb) = weak.upgrade() {
            wb.cancel_stream();
        }
    });
    let weak = Rc::downgrade(&wb);
    save.connect_clicked(move |_| {
        if let Some(wb) = weak.upgrade() {
            wb.save_live_recording();
        }
    });
    // The Export actions follow the visible studio: its stream state and its renders.
    for studio in [&wb.live, &wb.replay] {
        let weak = Rc::downgrade(&wb);
        studio.connect_state(move |_| {
            if let Some(wb) = weak.upgrade() {
                wb.sync_export_actions();
            }
        });
        let weak = Rc::downgrade(&wb);
        studio.view.on_event(move |e| {
            if matches!(e, openui_gtk::ViewEvent::Rendered(_))
                && let Some(wb) = weak.upgrade()
            {
                wb.sync_export_actions();
            }
        });
    }
    let weak = Rc::downgrade(&wb);
    wb.stack.connect_visible_child_name_notify(move |_| {
        if let Some(wb) = weak.upgrade() {
            wb.sync_export_actions();
        }
    });
    wb.stack.set_visible_child_name("recordings");
    wb.sync_export_actions();
    // Kiosks: OPENUI_GTK_WORKBENCH_START=<recording id> (file stem, e.g. sales-dashboard)
    // plays that recording on launch. Unknown ids are ignored.
    if let Ok(id) = std::env::var("OPENUI_GTK_WORKBENCH_START") {
        let index = wb.entries.borrow().iter().position(|e| e.path.file_stem().is_some_and(|s| s == id.as_str()));
        match index {
            Some(i) => wb.play_recording(i),
            None => eprintln!("OPENUI_GTK_WORKBENCH_START: no recording named {id:?}"),
        }
    }
    Ok(wb)
}

fn install_actions(wb: &Rc<Workbench>) {
    let group = gio::SimpleActionGroup::new();
    let add = |name: &str, f: WbAction| {
        let a = gio::SimpleAction::new(name, None);
        let weak = Rc::downgrade(wb);
        a.connect_activate(move |_, _| {
            if let Some(wb) = weak.upgrade() {
                f(&wb);
            }
        });
        group.add_action(&a);
    };
    add("copy-source", Box::new(|wb| wb.copy_source()));
    add("reset-view", Box::new(|wb| wb.reset_view()));
    add("reset-db", Box::new(|wb| wb.reset_database()));
    add("reload-recordings", Box::new(|wb| wb.reload_recordings()));
    add("play-pause", Box::new(|wb| wb.toggle_pause()));
    add("cancel-stream", Box::new(|wb| wb.cancel_stream()));
    add(
        "restart",
        Box::new(|wb| {
            let i = wb.recording_list.selected_row().map_or(0, |r| r.index().max(0) as usize);
            wb.play_recording(i);
        }),
    );
    add("toggle-inspector", Box::new(|wb| wb.set_inspector_visible(!wb.inspector_toggle.is_active())));
    for (action, run) in [
        (&wb.export_oui_action, Workbench::export_oui_dialog as fn(&Rc<Workbench>)),
        (&wb.export_app_action, Workbench::export_app_dialog as fn(&Rc<Workbench>)),
    ] {
        let weak = Rc::downgrade(wb);
        action.connect_activate(move |_, _| {
            if let Some(wb) = weak.upgrade() {
                run(&wb);
            }
        });
        group.add_action(action);
    }
    let theme = gio::SimpleAction::new_stateful("theme", Some(glib::VariantTy::STRING), &"system".to_variant());
    let weak = Rc::downgrade(wb);
    theme.connect_activate(move |a, param| {
        let Some(id) = param.and_then(|p| p.get::<String>()) else { return };
        a.set_state(&id.to_variant());
        if let Some(wb) = weak.upgrade() {
            wb.set_theme(match id.as_str() {
                "light" => Theme::Light,
                "dark" => Theme::Dark,
                "high-contrast" => Theme::HighContrast,
                _ => Theme::System,
            });
        }
    });
    group.add_action(&theme);
    wb.root.insert_action_group("win", Some(&group));

    let shortcuts = gtk::ShortcutController::new();
    shortcuts.set_scope(gtk::ShortcutScope::Global);
    for (accel, action) in [
        ("<Control><Shift>c", "win.copy-source"),
        ("<Control>r", "win.reset-view"),
        ("<Control>p", "win.play-pause"),
        ("Escape", "win.cancel-stream"),
        ("F9", "win.toggle-inspector"),
    ] {
        shortcuts.add_shortcut(gtk::Shortcut::new(
            gtk::ShortcutTrigger::parse_string(accel),
            Some(gtk::NamedAction::new(action)),
        ));
    }
    wb.root.add_controller(shortcuts);
}

/// The spec-driven component gallery (the M1 gallery, embedded as a tab).
fn build_gallery(library: &Library, views: &Rc<RefCell<Vec<OpenUiView>>>, theme: &Rc<Cell<Theme>>) -> gtk::Widget {
    let content_scroller = gtk::ScrolledWindow::new();
    content_scroller.set_hscrollbar_policy(gtk::PolicyType::Never);
    let clamp = adw::Clamp::builder().maximum_size(900).tightening_threshold(700).build();
    content_scroller.set_child(Some(&clamp));
    let list = gtk::ListBox::new();
    list.add_css_class("navigation-sidebar");
    for (name, _) in gallery::PAGES {
        let row = gtk::Label::new(Some(name));
        row.set_xalign(0.0);
        list.append(&row);
    }
    let library = library.clone();
    let views = views.clone();
    let theme = theme.clone();
    list.connect_row_selected(move |_, row| {
        if let Some(i) = row.map(|r| r.index()) {
            let (page, page_views) = gallery::page(&library, gallery::PAGES[i as usize].0, theme.get());
            clamp.set_child(Some(&page));
            *views.borrow_mut() = page_views;
        }
    });
    let sidebar_scroller = gtk::ScrolledWindow::new();
    sidebar_scroller.set_child(Some(&list));
    sidebar_scroller.set_width_request(200);
    let paned = gtk::Paned::new(gtk::Orientation::Horizontal);
    paned.set_start_child(Some(&sidebar_scroller));
    paned.set_end_child(Some(&content_scroller));
    paned.set_resize_start_child(false);
    paned.set_shrink_start_child(false);
    paned.set_position(220);
    list.select_row(list.row_at_index(0).as_ref());
    paned.upcast()
}
