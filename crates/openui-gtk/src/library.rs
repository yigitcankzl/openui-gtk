//! The component library a view renders against: a `LibrarySpec` JSON (upstream
//! `spec/prompt.md`, section 2) plus the host's implementations of the library's functions.

use std::collections::HashMap;
use std::sync::Arc;

use crate::error::{Error, ErrorKind, Result};
use crate::runtime_adapter;

/// The pinned Intelligent UI `LibrarySpec` (see `UPSTREAM.md`).
const INTELLIGENT_UI_SPEC: &str = include_str!("../../../specs/intelligent-ui/library.json");
/// OpenUI's default component library: `openuiLibrary.toSpec()` from `@openuidev/react-ui`
/// 0.20.3 (82 components; see `UPSTREAM.md`).
const OPENUI_DEFAULT_SPEC: &str = include_str!("../../../specs/openui-default/library.json");
/// The prompt options upstream uses with the default library (`openuiPromptOptions`).
const OPENUI_DEFAULT_PROMPT_OPTIONS: &str = include_str!("../../../specs/openui-default/prompt-options.json");
/// Upstream's six example programs for the default library (`openuiExamples`).
const OPENUI_DEFAULT_EXAMPLES: &str = include_str!("../../../specs/openui-default/examples.json");

/// The component a streaming view shows where a referenced statement has not arrived yet (see
/// [`crate::ViewOptions::with_placeholders`]). Not part of any library spec or prompt.
pub const PENDING_COMPONENT: &str = "OpenUiPending";

/// Which built-in component set renders a library's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    /// Intelligent UI vocabulary (also used for any other spec).
    IntelligentUi,
    /// OpenUI's default library (`@openuidev/react-ui` `openuiLibrary`): names such as `Card`,
    /// `Text`, `Col`, `Table` follow its signatures.
    OpenUiDefault,
}

/// A library function implementation: arguments by parameter name, JSON in and out.
///
/// Functions are pure and synchronous; an `Err` becomes a runtime diagnostic and the call
/// evaluates to `null`, as the spec requires.
pub type FunctionImpl = Arc<
    dyn Fn(&serde_json::Map<String, serde_json::Value>) -> std::result::Result<serde_json::Value, String> + Send + Sync,
>;

/// A component library: which components, functions and actions a program may use.
///
/// Cheap to clone; views share one library.
#[derive(Clone)]
pub struct Library {
    pub(crate) inner: Arc<openui_lang::Library>,
    /// `inner` with patch 0004's `pending` set: used only to parse a stream that has not ended
    /// when the view shows placeholders.
    pub(crate) streaming_inner: Arc<openui_lang::Library>,
    pub(crate) preset: Preset,
    spec: Arc<serde_json::Value>,
    pub(crate) functions: Arc<HashMap<String, FunctionImpl>>,
}

impl std::fmt::Debug for Library {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Library")
            .field("root", &self.root())
            .field("components", &self.component_names().len())
            .field("functions", &self.functions.len())
            .finish()
    }
}

fn default_spec() -> &'static serde_json::Value {
    static SPEC: std::sync::LazyLock<serde_json::Value> =
        std::sync::LazyLock::new(|| serde_json::from_str(OPENUI_DEFAULT_SPEC).expect("valid default spec"));
    &SPEC
}

fn same_components(a: &serde_json::Value, b: &serde_json::Value) -> bool {
    match (a["components"].as_object(), b["components"].as_object()) {
        (Some(x), Some(y)) => x.len() == y.len() && x.keys().zip(y.keys()).all(|(p, q)| p == q),
        _ => false,
    }
}

impl Library {
    /// Reads a `LibrarySpec` JSON text.
    pub fn from_json_str(text: &str) -> Result<Self> {
        let spec: serde_json::Value = serde_json::from_str(text)
            .map_err(|e| Error::new(ErrorKind::InvalidLibrary, format!("LibrarySpec is not valid JSON: {e}")))?;
        if !spec.get("components").is_some_and(serde_json::Value::is_object) {
            return Err(Error::new(ErrorKind::InvalidLibrary, "LibrarySpec has no `components` object"));
        }
        let inner = openui_lang::Library::from_text(text)
            .map_err(|e| Error::new(ErrorKind::InvalidLibrary, format!("LibrarySpec rejected: {e}")))?;
        let mut streaming = inner.clone();
        streaming.pending = Some(PENDING_COMPONENT.to_string());
        // A spec with exactly the default library's components renders with its widgets.
        let preset = if same_components(&spec, default_spec()) { Preset::OpenUiDefault } else { Preset::IntelligentUi };
        Ok(Self {
            inner: Arc::new(inner),
            streaming_inner: Arc::new(streaming),
            preset,
            spec: Arc::new(spec),
            functions: Arc::new(HashMap::new()),
        })
    }

    /// OpenUI's default component library, the one openui.com and `@openuidev/react-ui`
    /// 0.20.3 use (`openuiLibrary`: 82 components such as `Stack`, `Card`, `TextContent`,
    /// `BarChart`, `Form`, `Tabs`). Names it shares with Intelligent UI (`Card`, `Text`, `Col`,
    /// `Table`, `Button`, ...) follow the default library's signatures in views using it. The
    /// library declares no functions.
    pub fn openui_default() -> Self {
        Self::from_json_str(OPENUI_DEFAULT_SPEC).expect("the pinned default library spec is valid")
    }

    /// Whether this library is OpenUI's default library (see [`Library::openui_default`]).
    pub fn is_openui_default(&self) -> bool {
        self.preset == Preset::OpenUiDefault
    }

    /// The prompt options upstream uses with the default library (`openuiPromptOptions`: its
    /// six examples and fifteen additional rules), for [`Library::system_prompt`]. Turn on
    /// tool calls or bindings with the usual builders.
    pub fn openui_default_prompt_options() -> crate::prompt::PromptOptions {
        let v: serde_json::Value =
            serde_json::from_str(OPENUI_DEFAULT_PROMPT_OPTIONS).expect("the pinned prompt options are valid JSON");
        crate::prompt::PromptOptions::from_json(&v)
    }

    /// Upstream's example programs for the default library, as `(title, program)` pairs.
    pub fn openui_default_examples() -> Vec<(String, String)> {
        let v: serde_json::Value =
            serde_json::from_str(OPENUI_DEFAULT_EXAMPLES).expect("the pinned examples are valid JSON");
        v["examples"]
            .as_array()
            .map(|a| {
                a.iter()
                    .map(|e| {
                        (
                            e["title"].as_str().unwrap_or_default().to_string(),
                            e["program"].as_str().unwrap_or_default().to_string(),
                        )
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    /// The pinned upstream Intelligent UI library spec with the implementations of its 59
    /// library functions (system clock, time zone and random source; see
    /// [`FunctionEnv`](crate::functions::FunctionEnv) to inject others).
    pub fn intelligent_ui() -> Self {
        Self::intelligent_ui_spec_only().with_intelligent_ui_functions(crate::functions::FunctionEnv::system())
    }

    /// The pinned upstream Intelligent UI library spec without function implementations.
    pub fn intelligent_ui_spec_only() -> Self {
        Self::from_json_str(INTELLIGENT_UI_SPEC).expect("the pinned Intelligent UI spec is valid")
    }

    /// Adds (or replaces) the implementation of the library function `name` (without `@`).
    pub fn with_function(
        mut self,
        name: impl Into<String>,
        f: impl Fn(&serde_json::Map<String, serde_json::Value>) -> std::result::Result<serde_json::Value, String>
        + Send
        + Sync
        + 'static,
    ) -> Self {
        Arc::make_mut(&mut self.functions).insert(name.into(), Arc::new(f));
        self
    }

    /// The `root` component the spec names, if any.
    pub fn root(&self) -> Option<&str> {
        self.spec.get("root").and_then(serde_json::Value::as_str)
    }

    /// Component names in spec order.
    pub fn component_names(&self) -> Vec<&str> {
        self.spec["components"].as_object().map(|m| m.keys().map(String::as_str).collect()).unwrap_or_default()
    }

    /// Function names declared by the spec, in spec order.
    pub fn function_names(&self) -> Vec<&str> {
        self.spec
            .get("functions")
            .and_then(serde_json::Value::as_object)
            .map(|m| m.keys().map(String::as_str).collect())
            .unwrap_or_default()
    }

    /// The raw spec JSON.
    pub fn spec(&self) -> &serde_json::Value {
        &self.spec
    }

    /// The system prompt for this library (upstream `generateSystemPrompt({ library, promptOptions })`,
    /// see [`crate::prompt::generate_system_prompt`]).
    pub fn system_prompt(&self, options: &crate::prompt::PromptOptions) -> String {
        crate::prompt::generate_system_prompt(&self.spec, options)
    }

    pub(crate) fn function_table(&self) -> openui_lang::runtime::Functions {
        runtime_adapter::function_table(self.functions.clone())
    }
}
