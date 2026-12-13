//! # openui-gtk
//!
//! Stream AI-generated interfaces directly into native GTK4 applications. No browser, no
//! WebView, just GTK.
//!
//! The host supplies a component [`Library`] (an OpenUI `LibrarySpec`), the OpenUI Lang text
//! (whole or streamed in chunks) and the tools the program may call. [`OpenUiView`] turns
//! them into native, interactive GTK widgets and keeps each widget's identity while the
//! program streams in, so typing, caret and focus survive later chunks.
//!
//! ```no_run
//! use openui_gtk::{Library, OpenUiView, ViewOptions, sync_tool};
//! # gtk::init().unwrap();
//! let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
//! view.register_tool("list_items", sync_tool(|_call| Ok(serde_json::json!({ "rows": [] })))).unwrap();
//! for chunk in ["root = Card([Text(\"Hel", "lo\"), Input($name, \"Name\")])\n$name = \"\""] {
//!     view.push(chunk).unwrap();
//! }
//! view.finish().unwrap();
//! // window.set_child(Some(&view.widget()));
//! ```
//!
//! A whole application with OpenUI's default component library (the README's git-dependency
//! example, compiled by this doctest; `openui_gtk::gtk` is the re-exported `gtk4` crate):
//!
//! ```no_run
//! use openui_gtk::gtk::{self, prelude::*};
//! use openui_gtk::{Library, OpenUiView, ViewOptions};
//!
//! fn main() -> gtk::glib::ExitCode {
//!     let app = gtk::Application::builder().application_id("org.example.Embed").build();
//!     app.connect_activate(|app| {
//!         let view = OpenUiView::new(Library::openui_default(), ViewOptions::default());
//!         view.set_program(r#"root = Card([CardHeader("Hello"), TextContent("Native GTK.")])"#).unwrap();
//!         gtk::ApplicationWindow::builder().application(app).child(&view.widget()).build().present();
//!     });
//!     app.run()
//! }
//! ```
//!
//! Pipeline: text chunks → pinned OpenUI Lang runtime (vendored `openui-lang`, see
//! `UPSTREAM.md`) → keyed [`RenderNode`] tree → [`ComponentFactory`] per component → GTK
//! widgets. User input flows back through [`NodeHandle`]; `Query`/`Mutation` calls go only to
//! tools registered with [`OpenUiView::register_tool`].

mod bindings;
mod decoder;
mod diagnostics;
mod effects;
mod error;
pub mod functions;
pub mod inspect;
pub mod instrumentation;
mod library;
mod limits;
mod motion;
mod node;
mod program;
pub mod prompt;
mod reconcile;
mod redact;
mod registry;
mod runtime_adapter;
mod session;
#[cfg(test)]
mod stream_fuzz;
mod theme;
#[cfg(feature = "transport")]
pub mod transport;
mod view;
mod widgets;

pub use bindings::{ERROR_PROP, FORM_PROP, STREAMING_PROP};
pub use decoder::Utf8Decoder;
pub use diagnostics::{Diagnostic, DiagnosticSource, Severity};
pub use effects::{
    HostEvent, QueryStatus, RenderStats, ToolActivity, ToolCall, ToolError, ToolHandler, ToolKind, ToolOptions,
    ToolPhase, ToolResponder, ViewEvent, sync_tool,
};
pub use error::{Error, ErrorKind, Result};
pub use library::{FunctionImpl, Library, PENDING_COMPONENT};
pub use limits::Limits;
pub use motion::{default_motion, set_default_motion};
pub use node::{ActionPlan, ChildRef, PropValue, RenderNode, WidgetKey};
pub use program::{ProgramTool, ProgramToolArg, program_tools};
pub use redact::{REDACTED, redact_secrets, register_secret};
pub use registry::{ComponentFactory, MountedChild, NodeContext, UpdateOutcome, sync_box_children};
pub use session::NodeHandle;
pub use session::policy::{ConfirmHandler, ConfirmRequest, ConfirmResponder};
pub use theme::Theme;
pub use view::{OpenUiView, SubscriptionId, ViewOptions};
pub use widgets::data::image::{ImageFactory, ImageFetchDone, ImagePolicy};

/// Test hooks for the data widgets (not a stable API).
#[doc(hidden)]
pub use widgets::data::testing as __data_testing;
#[doc(hidden)]
pub use widgets::openui_default::testing as __default_testing;

/// Re-export of the `gtk4` crate version this SDK is built against.
pub use gtk;
