//! The component library a view renders against: a `LibrarySpec` JSON (upstream
//! `spec/prompt.md`, section 2) plus the host's implementations of the library's functions.

use std::collections::HashMap;
use std::sync::Arc;

use crate::error::{Error, ErrorKind, Result};
use crate::runtime_adapter;

/// The pinned Intelligent UI `LibrarySpec` (see `UPSTREAM.md`).
const INTELLIGENT_UI_SPEC: &str = include_str!("../../../specs/intelligent-ui/library.json");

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
        Ok(Self { inner: Arc::new(inner), spec: Arc::new(spec), functions: Arc::new(HashMap::new()) })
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
