//! "Export and use": the Workbench's Export menu (Save program (.oui)…, Export as Rust app…)
//! and its headless command line (`--replay ID --export-oui FILE --export-app DIR --dump-tree FILE`).
//!
//! The file formats and the project generator live in `openui-gtk-run` (the runner crate);
//! this module only picks what to export and adds the provenance.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use adw::prelude::*;
use gtk::{gio, glib};
use openui_gtk::transport::{Provenance, Recording};
use openui_gtk::{Library, OpenUiView, ViewOptions};
use openui_gtk_run::{app, oui};

use crate::pump_until;
use crate::studio::StreamState;
use crate::workbench::{self, Workbench};

/// What the visible studio would export.
#[derive(Clone, Debug)]
pub struct Exportable {
    /// The program text, as the view holds it.
    pub program: String,
    pub header: oui::Header,
    /// A file-name stem (recording id, or `live-<date>`).
    pub stem: String,
}

fn provenance_text(rec: &Recording) -> String {
    match rec.provenance {
        Provenance::Live => {
            format!("recording {} (live model output, model {})", rec.id, rec.model.as_deref().unwrap_or("unknown"))
        }
        Provenance::AuthoredFixture => format!("recording {} (authored fixture, not model output)", rec.id),
    }
}

impl Workbench {
    /// The program of the visible studio when it can be exported: something rendered and the
    /// stream not running (done, cancelled, paused or failed with a program). `None` otherwise.
    pub fn exportable(&self) -> Option<Exportable> {
        let studio = self.studio()?;
        if studio.stream_state() == StreamState::Streaming || studio.view.render_tree().is_none() {
            return None;
        }
        // ponytail: openui-gtk-run and exported apps render the Intelligent UI library only;
        // add a library header to `.oui` when they should run default-library programs too.
        if studio.view.library().is_openui_default() {
            return None;
        }
        let program = studio.source_text();
        if program.trim().is_empty() {
            return None;
        }
        let is_replay = Rc::ptr_eq(studio, &self.replay);
        let (title, source, stem) = if is_replay {
            let rec = self.player.borrow().as_ref().map(|p| p.recording().clone());
            match rec {
                Some(r) => (r.title.clone(), provenance_text(&r), r.id.clone()),
                None => ("OpenUI screen".to_string(), "recording (unknown)".to_string(), "screen".to_string()),
            }
        } else {
            let model = self.live_model().unwrap_or_else(|| "unknown".into());
            let title = self.last_live_recording().map(|r| r.title).unwrap_or_else(|| "Live screen".into());
            (title, format!("live (model output, model {model})"), format!("live-{}", openui_gtk_run::today()))
        };
        let header = oui::Header {
            title: Some(title),
            generated_by: Some(openui_gtk_run::generated_by("openui-gtk-demo", "Workbench")),
            source: Some(source),
            date: Some(openui_gtk_run::today()),
            tools: openui_gtk_run::tool_list(&program),
            extra: Vec::new(),
        };
        Some(Exportable { program, header, stem })
    }

    /// Enables the Export actions exactly when [`Workbench::exportable`] has something.
    pub fn sync_export_actions(&self) {
        let on = self.exportable().is_some();
        for a in [&self.export_oui_action, &self.export_app_action] {
            if a.is_enabled() != on {
                a.set_enabled(on);
            }
        }
    }

    /// Whether the Export actions are enabled.
    pub fn export_enabled(&self) -> bool {
        self.export_oui_action.is_enabled() && self.export_app_action.is_enabled()
    }

    /// Writes the visible program as a `.oui` file (with its provenance header).
    pub fn export_oui_to(&self, path: &Path) -> Result<PathBuf, String> {
        let e = self.exportable().ok_or("nothing rendered to export")?;
        let mut path = path.to_path_buf();
        if path.extension().is_none() {
            path.set_extension(oui::EXTENSION);
        }
        std::fs::write(&path, oui::write(&e.program, Some(&e.header))).map_err(|err| err.to_string())?;
        Ok(path)
    }

    /// Generates a Cargo project for the visible program in `dir` (new or empty).
    pub fn export_app_to(&self, dir: &Path) -> Result<PathBuf, String> {
        let e = self.exportable().ok_or("nothing rendered to export")?;
        let name = dir.file_name().and_then(|s| s.to_str()).map(String::from).unwrap_or_else(|| e.stem.clone());
        let options = app::AppOptions {
            name,
            title: e.header.title.clone().unwrap_or_else(|| e.stem.clone()),
            sdk: app::default_sdk(),
            header: Some(e.header),
        };
        app::write(dir, &e.program, &options).map_err(|err| err.to_string())?;
        Ok(dir.to_path_buf())
    }

    /// [`Workbench::export_oui_to`], then a toast with the result path (or the error).
    pub fn export_oui_with_toast(&self, path: &Path) {
        match self.export_oui_to(path) {
            Ok(p) => self.toast_long(&format!("Saved {} · open it with openui-gtk-run", p.display())),
            Err(err) => self.toast_long(&format!("Could not save: {err}")),
        }
    }

    /// [`Workbench::export_app_to`], then a toast with the result path (or the error).
    pub fn export_app_with_toast(&self, dir: &Path) {
        match self.export_app_to(dir) {
            Ok(p) => self.toast_long(&format!("Exported a Cargo project to {} · cargo run inside it", p.display())),
            Err(err) => self.toast_long(&format!("Could not export: {err}")),
        }
    }

    fn parent_window(&self) -> Option<gtk::Window> {
        self.root.root().and_downcast::<gtk::Window>()
    }

    /// "Save program (.oui)…": a save dialog, then a toast with the path.
    pub fn export_oui_dialog(self: &Rc<Self>) {
        let Some(e) = self.exportable() else { return };
        let filter = gtk::FileFilter::new();
        filter.set_name(Some("OpenUI Lang program (.oui)"));
        filter.add_suffix(oui::EXTENSION);
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        let dialog = gtk::FileDialog::builder()
            .title("Save program")
            .accept_label("Save")
            .initial_name(format!("{}.{}", e.stem, oui::EXTENSION))
            .filters(&filters)
            .modal(true)
            .build();
        let weak = Rc::downgrade(self);
        dialog.save(self.parent_window().as_ref(), None::<&gio::Cancellable>, move |res| {
            let (Some(wb), Ok(file)) = (weak.upgrade(), res) else { return };
            let Some(path) = file.path() else { return };
            wb.export_oui_with_toast(&path);
        });
    }

    /// "Export as Rust app…": a save dialog naming the new project folder, then a toast.
    pub fn export_app_dialog(self: &Rc<Self>) {
        let Some(e) = self.exportable() else { return };
        let dialog = gtk::FileDialog::builder()
            .title("Export as Rust app (new project folder)")
            .accept_label("Export")
            .initial_name(format!("{}-app", e.stem))
            .modal(true)
            .build();
        let weak = Rc::downgrade(self);
        dialog.save(self.parent_window().as_ref(), None::<&gio::Cancellable>, move |res| {
            let (Some(wb), Ok(file)) = (weak.upgrade(), res) else { return };
            let Some(path) = file.path() else { return };
            wb.export_app_with_toast(&path);
        });
    }
}

/// The render tree of `program` in a fresh view of `library` with no host tools registered
/// (queries keep their declared defaults), as [`openui_gtk_run::runner::tree_dump`] text.
/// This is what any host without those tools renders; the runner must render the same.
pub fn reference_tree(library: &Library, program: &str) -> String {
    let view = OpenUiView::new(library.clone(), ViewOptions::default());
    let window = gtk::Window::builder().default_width(1100).default_height(800).child(&view.widget()).build();
    window.present();
    let _ = view.set_program(program);
    openui_gtk_run::runner::settle(&view, Duration::from_secs(10));
    let dump = openui_gtk_run::runner::tree_dump(&view);
    window.destroy();
    dump
}

/// Command-line export options.
#[derive(Default, Debug)]
pub struct CliExport {
    /// A recording id from the Recordings list, or a path to a recording file.
    pub replay: String,
    pub oui: Option<PathBuf>,
    pub app: Option<PathBuf>,
    pub tree: Option<PathBuf>,
}

/// Headless export: replays a recording at instant speed in the real Workbench (real tools,
/// real database), then writes the requested files. Needs a display (run under Xvfb).
pub fn run_cli(db: &Path, opts: &CliExport) -> glib::ExitCode {
    if let Err(e) = adw::init() {
        eprintln!("libadwaita init failed: {e}");
        return glib::ExitCode::FAILURE;
    }
    let wb = match workbench::build(db) {
        Ok(wb) => wb,
        Err(e) => {
            eprintln!("{e}");
            return glib::ExitCode::FAILURE;
        }
    };
    let window = adw::Window::builder().default_width(1480).default_height(920).content(&wb.root).build();
    window.present();
    let index = {
        let mut entries = wb.entries.borrow_mut();
        match entries.iter().position(|e| e.recording.id == opts.replay) {
            Some(i) => Some(i),
            None => match std::fs::read_to_string(&opts.replay)
                .map_err(|e| e.to_string())
                .and_then(|t| Recording::from_json_str(&t))
            {
                Ok(recording) => {
                    entries.push(crate::recordings::Entry { recording, path: PathBuf::from(&opts.replay) });
                    Some(entries.len() - 1)
                }
                Err(_) => None,
            },
        }
    };
    let Some(index) = index else {
        eprintln!("--replay: no recording with id {:?} and no readable recording file there", opts.replay);
        return glib::ExitCode::FAILURE;
    };
    wb.stack.set_visible_child_name("recordings");
    wb.set_speed(0.0);
    wb.play_recording(index);
    let done = pump_until(Duration::from_secs(30), || {
        matches!(wb.replay.stream_state(), StreamState::Done | StreamState::Failed | StreamState::Cancelled)
    });
    openui_gtk_run::runner::settle(&wb.replay.view, Duration::from_secs(10));
    if !done || wb.replay.stream_state() != StreamState::Done {
        eprintln!("the replay did not finish ({:?})", wb.replay.stream_state());
        return glib::ExitCode::FAILURE;
    }
    let mut failed = false;
    if let Some(path) = &opts.oui {
        match wb.export_oui_to(path) {
            Ok(p) => println!("wrote {}", p.display()),
            Err(e) => {
                eprintln!("--export-oui: {e}");
                failed = true;
            }
        }
    }
    if let Some(dir) = &opts.app {
        match wb.export_app_to(dir) {
            Ok(p) => println!("wrote a Cargo project in {}", p.display()),
            Err(e) => {
                eprintln!("--export-app: {e}");
                failed = true;
            }
        }
    }
    if let Some(path) = &opts.tree {
        let dump = reference_tree(&wb.library, &wb.replay.source_text());
        match std::fs::write(path, dump) {
            Ok(()) => println!("wrote {}", path.display()),
            Err(e) => {
                eprintln!("--dump-tree: {e}");
                failed = true;
            }
        }
    }
    window.destroy();
    if failed { glib::ExitCode::FAILURE } else { glib::ExitCode::SUCCESS }
}
