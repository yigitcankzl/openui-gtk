//! Deterministic system prompt generation from a LibrarySpec (spec `prompt.md`, sections 4 and 5).
//!
//! [`generate_system_prompt`] is a pure-Rust port of upstream
//! `generateSystemPrompt({ library, promptOptions })` from `@openuidev/lang-core` 1.3.0
//! (`packages/lang-core/src/parser/prompt.ts`). For the same LibrarySpec JSON and options it returns
//! the same bytes as the JavaScript; the goldens in `tests/fixtures/local/prompts/` (generated with
//! `scripts/gen-prompt-goldens.mjs`) check that.
//!
//! The generator reads JSON the way the JavaScript does: object keys in JavaScript property order
//! (integer-like keys first, ascending, then the rest in source order), JavaScript truthiness for
//! optional fields, and JavaScript string conversion for values printed into the text. Input that
//! would make the JavaScript throw (for example a `null` component) is skipped instead; this
//! function never panics.

mod sections;

use serde_json::{Map, Value};

use sections::StepGate;

/// A tool the model may call through `Query()` / `Mutation()` (upstream `ToolSpec`, or a bare
/// tool name).
///
/// A descriptor whose `description`, `input_schema`, `output_schema` and `annotations` are all
/// `None` is a bare name: the prompt lists it as `- name` before the described tools, exactly as
/// upstream does for a string entry. Any other descriptor prints as a signature line
/// `- name(args) → result`, with the description indented on the next line.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ToolDescriptor {
    /// Tool name, as used in `Query("name", ...)`.
    pub name: String,
    /// One-line description, printed under the signature when non-empty.
    pub description: Option<String>,
    /// JSON Schema of the arguments; its `properties` become the signature's parameters.
    pub input_schema: Option<Value>,
    /// JSON Schema of the result; prints as the return type and as a Query default hint.
    pub output_schema: Option<Value>,
    /// MCP-style annotations such as `{"readOnlyHint": true}`. Upstream 1.3.0 does not print
    /// them; they are carried so that hosts keep one descriptor type.
    pub annotations: Option<Value>,
}

impl ToolDescriptor {
    /// A bare tool name (upstream's string form).
    pub fn new(name: impl Into<String>) -> Self {
        Self { name: name.into(), description: None, input_schema: None, output_schema: None, annotations: None }
    }

    /// Sets the description.
    pub fn with_description(mut self, description: impl Into<String>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Sets the input JSON Schema.
    pub fn with_input_schema(mut self, schema: Value) -> Self {
        self.input_schema = Some(schema);
        self
    }

    /// Sets the output JSON Schema.
    pub fn with_output_schema(mut self, schema: Value) -> Self {
        self.output_schema = Some(schema);
        self
    }

    /// Sets the annotations object.
    pub fn with_annotations(mut self, annotations: Value) -> Self {
        self.annotations = Some(annotations);
        self
    }

    /// Reads a descriptor from upstream's JSON form: a bare name string, or
    /// `{name, description?, inputSchema?, outputSchema?, annotations?}`. Returns `None` for
    /// anything else (including an object without a string `name`).
    ///
    /// A non-string `description` is converted the way JavaScript prints it. An object with only
    /// a `name` gets an empty `input_schema` object so that it still prints as `- name()`, like
    /// upstream prints an object tool.
    pub fn from_json(value: &Value) -> Option<Self> {
        match value {
            Value::String(name) => Some(Self::new(name.clone())),
            Value::Object(map) => {
                let name = map.get("name")?.as_str()?.to_owned();
                let present = |key: &str| map.get(key).filter(|v| !v.is_null()).cloned();
                let mut tool = Self {
                    name,
                    description: map.get("description").filter(|v| !v.is_null()).map(|v| js_string(Some(v))),
                    input_schema: present("inputSchema"),
                    output_schema: present("outputSchema"),
                    annotations: present("annotations"),
                };
                if tool.is_bare() {
                    tool.input_schema = Some(Value::Object(Map::new()));
                }
                Some(tool)
            }
            _ => None,
        }
    }

    /// Upstream's JSON form of this descriptor (see [`ToolDescriptor::from_json`]).
    pub fn to_json(&self) -> Value {
        if self.is_bare() {
            return Value::String(self.name.clone());
        }
        let mut map = Map::new();
        map.insert("name".into(), Value::String(self.name.clone()));
        if let Some(description) = &self.description {
            map.insert("description".into(), Value::String(description.clone()));
        }
        for (key, value) in [
            ("inputSchema", &self.input_schema),
            ("outputSchema", &self.output_schema),
            ("annotations", &self.annotations),
        ] {
            if let Some(value) = value {
                map.insert(key.into(), value.clone());
            }
        }
        Value::Object(map)
    }

    fn is_bare(&self) -> bool {
        self.description.is_none()
            && self.input_schema.is_none()
            && self.output_schema.is_none()
            && self.annotations.is_none()
    }
}

/// Options for [`generate_system_prompt`] (upstream `SystemPromptOptions`, spec `prompt.md`
/// section 4.2).
///
/// An option left at its default is not sent, so upstream's default applies (and a same-named
/// key in the LibrarySpec JSON, which upstream merges under the options, still takes effect).
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct PromptOptions {
    /// `toolCalls`: teaches `Query`, `Mutation` and `@Run`. `None` = true when `tools` is non-empty.
    pub tool_calls: Option<bool>,
    /// `bindings`: teaches `$variables`, `@Set`, `@Reset`. `None` = the value of `tool_calls`.
    pub bindings: Option<bool>,
    /// `builtinFunctions: true`: lists the built-in functions even when tool calls and bindings
    /// are off. `false` = upstream default (listed when tool calls or bindings are on).
    pub builtin_functions: bool,
    /// `builtinFunctions: false`: hides the built-in function list even when tool calls or
    /// bindings are on (library functions are still listed). Ignored when `builtin_functions` is
    /// true. This field exists because `builtin_functions: bool` cannot say "explicitly false".
    pub disable_builtin_functions: bool,
    /// `editMode`: teaches editing by changed statements.
    pub edit_mode: bool,
    /// `inlineMode`: teaches prose plus fenced code.
    pub inline_mode: bool,
    /// `tools`: the tools the model may call.
    pub tools: Vec<ToolDescriptor>,
    /// `preamble`: replaces the default first paragraph.
    pub preamble: Option<String>,
    /// `examples`: general examples, printed under `## Examples`.
    pub examples: Vec<String>,
    /// `toolExamples`: tool examples, printed after `examples`.
    pub tool_examples: Vec<String>,
    /// `additionalRules`: extra `- rule` lines at the very end.
    pub additional_rules: Vec<String>,
}

impl PromptOptions {
    /// Sets `tools`.
    pub fn with_tools(mut self, tools: Vec<ToolDescriptor>) -> Self {
        self.tools = tools;
        self
    }

    /// Sets `toolCalls` explicitly.
    pub fn with_tool_calls(mut self, on: bool) -> Self {
        self.tool_calls = Some(on);
        self
    }

    /// Sets `bindings` explicitly.
    pub fn with_bindings(mut self, on: bool) -> Self {
        self.bindings = Some(on);
        self
    }

    /// Sets `builtinFunctions` explicitly (`true` or `false`).
    pub fn with_builtin_functions(mut self, on: bool) -> Self {
        self.builtin_functions = on;
        self.disable_builtin_functions = !on;
        self
    }

    /// Sets `editMode`.
    pub fn with_edit_mode(mut self, on: bool) -> Self {
        self.edit_mode = on;
        self
    }

    /// Sets `inlineMode`.
    pub fn with_inline_mode(mut self, on: bool) -> Self {
        self.inline_mode = on;
        self
    }

    /// Sets `preamble`.
    pub fn with_preamble(mut self, preamble: impl Into<String>) -> Self {
        self.preamble = Some(preamble.into());
        self
    }

    /// Sets `examples`.
    pub fn with_examples(mut self, examples: Vec<String>) -> Self {
        self.examples = examples;
        self
    }

    /// Sets `toolExamples`.
    pub fn with_tool_examples(mut self, examples: Vec<String>) -> Self {
        self.tool_examples = examples;
        self
    }

    /// Sets `additionalRules`.
    pub fn with_additional_rules(mut self, rules: Vec<String>) -> Self {
        self.additional_rules = rules;
        self
    }

    /// Reads upstream's `promptOptions` JSON object. Unknown keys and values of the wrong type
    /// are ignored; non-string entries of the string lists are skipped.
    pub fn from_json(value: &Value) -> Self {
        let mut options = Self::default();
        let Some(map) = value.as_object() else { return options };
        let flag = |key: &str| map.get(key).and_then(Value::as_bool);
        let strings = |key: &str| -> Vec<String> {
            map.get(key)
                .and_then(Value::as_array)
                .map(|items| items.iter().filter_map(Value::as_str).map(str::to_owned).collect())
                .unwrap_or_default()
        };
        options.tool_calls = flag("toolCalls");
        options.bindings = flag("bindings");
        match flag("builtinFunctions") {
            Some(true) => options.builtin_functions = true,
            Some(false) => options.disable_builtin_functions = true,
            None => {}
        }
        options.edit_mode = flag("editMode").unwrap_or(false);
        options.inline_mode = flag("inlineMode").unwrap_or(false);
        options.tools = map
            .get("tools")
            .and_then(Value::as_array)
            .map(|items| items.iter().filter_map(ToolDescriptor::from_json).collect())
            .unwrap_or_default();
        options.preamble = map.get("preamble").and_then(Value::as_str).map(str::to_owned);
        options.examples = strings("examples");
        options.tool_examples = strings("toolExamples");
        options.additional_rules = strings("additionalRules");
        options
    }

    /// Upstream's `promptOptions` JSON object; options at their default are left out.
    pub fn to_json(&self) -> Value {
        let mut map = Map::new();
        if !self.tools.is_empty() {
            map.insert("tools".into(), Value::Array(self.tools.iter().map(ToolDescriptor::to_json).collect()));
        }
        if let Some(on) = self.tool_calls {
            map.insert("toolCalls".into(), Value::Bool(on));
        }
        if let Some(on) = self.bindings {
            map.insert("bindings".into(), Value::Bool(on));
        }
        if self.builtin_functions {
            map.insert("builtinFunctions".into(), Value::Bool(true));
        } else if self.disable_builtin_functions {
            map.insert("builtinFunctions".into(), Value::Bool(false));
        }
        if self.edit_mode {
            map.insert("editMode".into(), Value::Bool(true));
        }
        if self.inline_mode {
            map.insert("inlineMode".into(), Value::Bool(true));
        }
        if let Some(preamble) = &self.preamble {
            map.insert("preamble".into(), Value::String(preamble.clone()));
        }
        let strings = |items: &[String]| Value::Array(items.iter().cloned().map(Value::String).collect());
        for (key, items) in [
            ("examples", &self.examples),
            ("toolExamples", &self.tool_examples),
            ("additionalRules", &self.additional_rules),
        ] {
            if !items.is_empty() {
                map.insert(key.into(), strings(items));
            }
        }
        Value::Object(map)
    }
}

/// Renders the system prompt for a LibrarySpec JSON (`library.toSpec()` output) and options.
///
/// Port of upstream `generateSystemPrompt({ library, promptOptions })` (`@openuidev/lang-core`
/// 1.3.0): the options are merged over the spec's top-level keys, then the prompt is assembled
/// in upstream's order (syntax rules, component signatures, built-in functions, Query/Mutation,
/// actions, filters, tool workflow, tools, streaming, examples, edit mode, inline mode, final
/// verification, additional rules). Deterministic: equal inputs give equal bytes. A spec that is
/// not a JSON object is treated as an empty library.
pub fn generate_system_prompt(spec: &Value, options: &PromptOptions) -> String {
    let mut merged = spec.as_object().cloned().unwrap_or_default();
    if let Value::Object(extra) = options.to_json() {
        merged.extend(extra);
    }
    generate_prompt(&merged)
}

// ─── JavaScript value semantics ─────────────────────────────────────────────

/// JavaScript truthiness of a JSON value (`undefined` = `None`).
fn truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(_) | Value::Object(_)) => true,
    }
}

/// `value ?? default`, then truthiness.
fn flag_or(value: Option<&Value>, default: bool) -> bool {
    match value {
        None | Some(Value::Null) => default,
        Some(v) => truthy(Some(v)),
    }
}

/// JavaScript `String(value)` as used by template literals (`undefined` = `None`).
fn js_string(value: Option<&Value>) -> String {
    match value {
        None => "undefined".into(),
        Some(Value::Null) => "null".into(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => js_number(n),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Array(items)) => items.iter().map(js_join_item).collect::<Vec<_>>().join(","),
        Some(Value::Object(_)) => "[object Object]".into(),
    }
}

/// How `Array.prototype.join` prints an element: `null` and `undefined` become empty.
fn js_join_item(value: &Value) -> String {
    if value.is_null() { String::new() } else { js_string(Some(value)) }
}

/// JavaScript `Number.prototype.toString()` for a JSON number.
fn js_number(n: &serde_json::Number) -> String {
    if n.is_i64() || n.is_u64() {
        return n.to_string();
    }
    let Some(f) = n.as_f64() else { return n.to_string() };
    if f == 0.0 {
        return "0".into();
    }
    // Shortest round-trip digits and exponent, then JavaScript's choice of notation.
    let sci = format!("{:e}", f.abs());
    let (mantissa, exp) = sci.split_once('e').unwrap_or((sci.as_str(), "0"));
    let exp: i32 = exp.parse().unwrap_or(0);
    let digits: String = mantissa.chars().filter(char::is_ascii_digit).collect();
    let k = digits.len() as i32;
    let n_exp = exp + 1;
    let body = if k <= n_exp && n_exp <= 21 {
        format!("{digits}{}", "0".repeat((n_exp - k) as usize))
    } else if 0 < n_exp && n_exp <= 21 {
        format!("{}.{}", &digits[..n_exp as usize], &digits[n_exp as usize..])
    } else if -6 < n_exp && n_exp <= 0 {
        format!("0.{}{digits}", "0".repeat((-n_exp) as usize))
    } else {
        let sign = if n_exp - 1 < 0 { '-' } else { '+' };
        let e = (n_exp - 1).abs();
        if k == 1 { format!("{digits}e{sign}{e}") } else { format!("{}.{}e{sign}{e}", &digits[..1], &digits[1..]) }
    };
    if f < 0.0 { format!("-{body}") } else { body }
}

/// Object keys in JavaScript property order: array-index keys ascending, then the others in
/// insertion order.
fn js_keys(map: &Map<String, Value>) -> Vec<&String> {
    fn array_index(key: &str) -> Option<u32> {
        if key.is_empty() || (key.len() > 1 && key.starts_with('0')) || !key.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        key.parse::<u32>().ok().filter(|&i| i != u32::MAX)
    }
    let mut indexed: Vec<(u32, &String)> = map.keys().filter_map(|k| array_index(k).map(|i| (i, k))).collect();
    indexed.sort_by_key(|&(i, _)| i);
    let mut keys: Vec<&String> = indexed.into_iter().map(|(_, k)| k).collect();
    keys.extend(map.keys().filter(|k| array_index(k).is_none()));
    keys
}

/// `Object.values(obj)` of an object field, skipping non-object values.
fn object_values(map: Option<&Value>) -> Vec<&Map<String, Value>> {
    map.and_then(Value::as_object)
        .map(|m| js_keys(m).into_iter().filter_map(|k| m[k.as_str()].as_object()).collect())
        .unwrap_or_default()
}

/// `required.includes(key)` for a JSON Schema `required` value.
fn is_required(required: Option<&Value>, key: &str) -> bool {
    match required {
        Some(Value::Array(items)) => items.iter().any(|v| v.as_str() == Some(key)),
        Some(Value::String(s)) => s.contains(key),
        _ => false,
    }
}

// ─── JSON Schema helpers ────────────────────────────────────────────────────

/// `{name: type, other?: type}` field list of an object schema, or `None` without properties.
fn schema_fields(schema: &Map<String, Value>) -> Option<String> {
    let props = schema.get("properties")?.as_object().filter(|p| !p.is_empty())?;
    let required = schema.get("required");
    let fields: Vec<String> = js_keys(props)
        .into_iter()
        .map(|k| {
            let opt = if is_required(required, k) { "" } else { "?" };
            format!("{k}{opt}: {}", json_schema_type_str(&props[k.as_str()]))
        })
        .collect();
    Some(fields.join(", "))
}

/// Upstream `jsonSchemaTypeStr`: a compact TypeScript-like type for a JSON Schema.
fn json_schema_type_str(schema: &Value) -> String {
    let Some(map) = schema.as_object() else { return "any".into() };
    match map.get("type").and_then(Value::as_str) {
        Some("string") => match map.get("enum") {
            Some(Value::Array(values)) => {
                values.iter().map(|v| format!("\"{}\"", js_string(Some(v)))).collect::<Vec<_>>().join(" | ")
            }
            _ => "string".into(),
        },
        Some("number" | "integer") => "number".into(),
        Some("boolean") => "boolean".into(),
        Some("array") => match map.get("items") {
            items if truthy(items) => format!("{}[]", items.map(json_schema_type_str).unwrap_or_default()),
            _ => "any[]".into(),
        },
        Some("object") => schema_fields(map).map_or_else(|| "object".into(), |fields| format!("{{{fields}}}")),
        _ => "any".into(),
    }
}

/// Upstream `defaultForSchema`: an empty value of the schema's shape.
fn default_for_schema(schema: &Value) -> Value {
    let Some(map) = schema.as_object() else { return Value::Null };
    match map.get("type").and_then(Value::as_str) {
        Some("string") => Value::String(String::new()),
        Some("number" | "integer") => Value::from(0),
        Some("boolean") => Value::Bool(false),
        Some("array") => Value::Array(Vec::new()),
        Some("object") => {
            let mut result = Map::new();
            if let Some(props) = map.get("properties").and_then(Value::as_object) {
                for k in js_keys(props) {
                    // `result["__proto__"] = v` sets the prototype in JavaScript, so
                    // JSON.stringify never prints that key.
                    if k != "__proto__" {
                        result.insert(k.clone(), default_for_schema(&props[k.as_str()]));
                    }
                }
            }
            Value::Object(result)
        }
        _ => Value::Null,
    }
}

// ─── Sections with parameters ───────────────────────────────────────────────

#[derive(Clone, Copy)]
struct Flags {
    tool_calls: bool,
    bindings: bool,
    supports_expressions: bool,
}

/// `@signature — description`, or `@signature` without a (truthy) description.
fn function_line(f: &Map<String, Value>) -> String {
    let signature = js_string(f.get("signature"));
    if truthy(f.get("description")) {
        format!("@{signature} — {}", js_string(f.get("description")))
    } else {
        format!("@{signature}")
    }
}

/// Upstream's restricted action slot test `/[:|] @[A-Z]/`.
fn has_restricted_slot(signature: &str) -> bool {
    signature
        .as_bytes()
        .windows(4)
        .any(|w| matches!(w[0], b':' | b'|') && w[1] == b' ' && w[2] == b'@' && w[3].is_ascii_uppercase())
}

fn signature_of(component: &Map<String, Value>) -> &str {
    component.get("signature").and_then(Value::as_str).unwrap_or("")
}

fn builtin_steps(flags: Flags) -> impl Iterator<Item = &'static (&'static str, &'static str, &'static str, StepGate)> {
    sections::BUILTIN_STEPS.iter().filter(move |(_, _, _, gate)| match gate {
        StepGate::Always => true,
        StepGate::ToolCalls => flags.tool_calls,
        StepGate::Bindings => flags.bindings,
    })
}

fn syntax_rules(root: &str, flags: Flags) -> String {
    let mut lines: Vec<String> = vec![
        "## Syntax Rules".into(),
        String::new(),
        "1. Each statement is on its own line: `identifier = Expression`".into(),
        format!("2. `root` is the entry point — every program must define `root = {root}(...)`"),
        "3. Expressions are: strings (\"...\"), numbers, booleans (true/false), null, arrays ([...]), objects ({...}), or component calls TypeName(arg1, arg2, ...)".into(),
        "4. Use references for readability: define `name = ...` on one line, then use `name` later".into(),
        "5. EVERY variable (except root) MUST be referenced by at least one other variable. Unreferenced variables are silently dropped and will NOT render. Always include defined variables in their parent's children/items array.".into(),
        "6. Arguments are POSITIONAL (order matters, not names). Write `SomeComp([children], \"row\", \"l\")` NOT `SomeComp([children], direction: \"row\", gap: \"l\")` — colon syntax is NOT supported and silently breaks".into(),
        "7. Optional arguments can be omitted from the end".into(),
    ];
    let mut rules: Vec<&str> = Vec::new();
    if flags.bindings {
        rules.push("Declare mutable state with `$varName = defaultValue`. Components marked with `$binding` can read/write these. Undeclared $variables are auto-created with null default.");
    }
    if flags.supports_expressions {
        rules.extend([
            "String concatenation: `\"text\" + $var + \"more\"`",
            "Dot member access: `query.field` reads a field; on arrays it extracts that field from every element",
            "Index access: `arr[0]`, `data[index]`",
            "Arithmetic operators: +, -, *, /, % (work on numbers; + is string concat when either side is a string)",
            "Comparison: ==, !=, >, <, >=, <=",
            "Logical: &&, ||, ! (prefix)",
            "Ternary: `condition ? valueIfTrue : valueIfFalse`",
            "Parentheses for grouping: `(a + b) * c`",
        ]);
    }
    lines.extend(rules.iter().enumerate().map(|(i, rule)| format!("{}. {rule}", i + 8)));
    lines.push("- Strings use double quotes with backslash escaping".into());
    lines.join("\n")
}

fn action_section(flags: Flags, custom: &[String]) -> String {
    let mut steps: Vec<String> = builtin_steps(flags).map(|(_, sig, desc, _)| format!("- @{sig} — {desc}")).collect();
    steps.extend(custom.iter().cloned());

    let mut examples = Vec::new();
    if flags.tool_calls {
        examples.push(sections::ACTION_EXAMPLE_MUTATION);
    }
    examples.push(sections::ACTION_EXAMPLE_NAV);

    let mut rules = vec![
        "- An action can be assigned to a variable or inlined: Button(\"Go\", onSubmit) and Button(\"Go\", Action([...])) both work",
    ];
    if flags.tool_calls {
        rules.push("- If a @Run(mutation) step fails, remaining steps are skipped (halt on failure)");
        rules.push("- @Run(queryRef) re-fetches the query (fire-and-forget, cannot fail)");
    }

    format!(
        "{}\n\n{}\n\nAvailable steps:\n{}\n\n{}\n\n{}",
        sections::ACTION_HEADER,
        sections::ACTION_INTRO,
        steps.join("\n"),
        examples.join("\n\n"),
        rules.join("\n")
    )
}

fn streaming_rules(root: &str, flags: Flags) -> String {
    let mut steps = vec![format!("1. `root = {root}(...)` — UI shell appears immediately")];
    if flags.supports_expressions {
        steps.push("2. $variable declarations — state ready for bindings".into());
        if flags.tool_calls {
            steps.push("3. Query statements — defaults resolve immediately so components render with data".into());
        }
        let n = steps.len();
        steps.push(format!("{}. Component definitions — fill in with data already available", n + 1));
        steps.push(format!("{}. Data values — leaf content last", n + 2));
    } else {
        steps.push("2. Component definitions — fill in as they stream".into());
        steps.push("3. Data values — leaf content last".into());
    }
    sections::streaming_rules(root, &steps.join("\n"))
}

fn important_rules(root: &str, flags: Flags) -> String {
    let mut verify = vec![
        format!("1. root = {root}(...) is the FIRST line (for optimal streaming)."),
        "2. Every referenced name is defined. Every defined name (other than root) is reachable from root.".into(),
    ];
    if flags.tool_calls {
        verify.push("3. Every Query result is referenced by at least one component.".into());
    }
    if flags.bindings {
        let n = if flags.tool_calls { "4" } else { "3" };
        verify.push(format!("{n}. Every $binding appears in at least one component or expression."));
    }
    if flags.tool_calls && flags.bindings {
        verify.push("5. Every visible filter $binding appears in at least one Query args object.".into());
    }
    format!(
        "## Important Rules\n- Choose components that best represent the content (tables for comparisons, charts for trends, forms for input, etc.)\n\n## Final Verification\nBefore finishing, walk your output and verify:\n{}",
        verify.join("\n")
    )
}

fn render_tool_signature(tool: &Map<String, Value>) -> String {
    let args = tool
        .get("inputSchema")
        .filter(|v| truthy(Some(v)))
        .and_then(Value::as_object)
        .and_then(schema_fields)
        .unwrap_or_default();
    let return_type = match tool.get("outputSchema") {
        output if truthy(output) => format!(" → {}", output.map(json_schema_type_str).unwrap_or_default()),
        _ => String::new(),
    };
    let mut line = format!("- {}({args}){return_type}", js_string(tool.get("name")));
    if truthy(tool.get("description")) {
        line.push_str("\n  ");
        line.push_str(&js_string(tool.get("description")));
    }
    line
}

fn render_tools_section(tools: &[Value]) -> String {
    let string_tools: Vec<&str> = tools.iter().filter_map(Value::as_str).collect();
    let spec_tools: Vec<&Map<String, Value>> = tools.iter().filter_map(Value::as_object).collect();

    let mut lines: Vec<String> =
        vec!["## Available Tools".into(), String::new(), sections::TOOLS_INTRO.into(), String::new()];
    lines.extend(string_tools.iter().map(|t| format!("- {t}")));
    lines.extend(spec_tools.iter().map(|t| render_tool_signature(t)));

    let with_output: Vec<&&Map<String, Value>> = spec_tools.iter().filter(|t| truthy(t.get("outputSchema"))).collect();
    if !with_output.is_empty() {
        lines.push(String::new());
        lines.push("### Default values for Query results".into());
        lines.push(String::new());
        lines.push("Use these shapes as minimal Query defaults:".into());
        for t in with_output {
            let defaults = t.get("outputSchema").map(default_for_schema).unwrap_or(Value::Null);
            let json = serde_json::to_string(&defaults).unwrap_or_default();
            lines.push(format!("- {}: `{json}`", js_string(t.get("name"))));
        }
    }

    lines.push(String::new());
    lines.push(sections::TOOLS_CRITICAL.into());
    lines.join("\n")
}

fn component_signatures(
    components: &Map<String, Value>,
    spec: &Map<String, Value>,
    flags: Flags,
    uses_action_expression: bool,
) -> String {
    let mut lines: Vec<String> = vec![
        "## Component Signatures".into(),
        String::new(),
        "Arguments marked with ? are optional. Sub-components can be inline or referenced; prefer references for better streaming.".into(),
    ];
    let values: Vec<&Map<String, Value>> =
        js_keys(components).into_iter().filter_map(|k| components[k.as_str()].as_object()).collect();
    if uses_action_expression {
        let mut steps: Vec<String> = builtin_steps(flags).map(|(name, ..)| format!("@{name}")).collect();
        if let Some(actions) = spec.get("actions").and_then(Value::as_object) {
            steps.extend(js_keys(actions).into_iter().map(|name| format!("@{name}")));
        }
        lines.push(format!(
            "Props typed `ActionExpression` accept one @step, or Action([@steps...]) for several. See the Action section for available steps ({}).",
            steps.join(", ")
        ));
        if values.iter().any(|c| has_restricted_slot(signature_of(c))) {
            lines.push("Props typed like `@OpenUrl | @ToAssistant` accept only the steps listed.".into());
        }
    }
    if flags.bindings || values.iter().any(|c| signature_of(c).contains("$binding")) {
        lines.push("Props marked `$binding<type>` accept a `$variable` reference for two-way binding.".into());
    }

    // `formatSig`; a missing signature without a description prints as an empty line, like
    // `[undefined].join()`.
    let format_sig = |comp: &Map<String, Value>| -> String {
        if truthy(comp.get("description")) {
            format!("{} — {}", js_string(comp.get("signature")), js_string(comp.get("description")))
        } else {
            comp.get("signature").map(js_join_item).unwrap_or_default()
        }
    };

    let groups = spec.get("componentGroups").and_then(Value::as_array).filter(|g| !g.is_empty());
    if let Some(groups) = groups {
        let mut grouped: Vec<&str> = Vec::new();
        for group in groups.iter().filter_map(Value::as_object) {
            lines.push(String::new());
            lines.push(format!("### {}", js_string(group.get("name"))));
            for name in
                group.get("components").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str)
            {
                if grouped.contains(&name) {
                    continue;
                }
                let Some(comp) = components.get(name).filter(|c| truthy(Some(c))) else { continue };
                grouped.push(name);
                if let Some(comp) = comp.as_object() {
                    lines.push(format_sig(comp));
                }
            }
            if let Some(notes) = group.get("notes").and_then(Value::as_array) {
                lines.extend(notes.iter().map(js_join_item));
            }
        }
        let ungrouped: Vec<&String> =
            js_keys(components).into_iter().filter(|n| !grouped.contains(&n.as_str())).collect();
        if !ungrouped.is_empty() {
            lines.push(String::new());
            lines.push("### Other".into());
            for name in ungrouped {
                if let Some(comp) = components[name.as_str()].as_object() {
                    lines.push(format_sig(comp));
                }
            }
        }
    } else {
        lines.push(String::new());
        lines.extend(values.iter().map(|c| format_sig(c)));
    }
    lines.join("\n")
}

// ─── Prompt assembly ────────────────────────────────────────────────────────

/// Upstream `generatePrompt(spec)` over the merged library + options object.
fn generate_prompt(spec: &Map<String, Value>) -> String {
    let root = match spec.get("root") {
        None | Some(Value::Null) => "Root".to_owned(),
        value => js_string(value),
    };
    let tools: &[Value] = spec.get("tools").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let has_tools = !tools.is_empty();
    let tool_calls = flag_or(spec.get("toolCalls"), has_tools);
    let bindings = flag_or(spec.get("bindings"), tool_calls);
    let flags = Flags { tool_calls, bindings, supports_expressions: tool_calls || bindings };

    let empty = Map::new();
    let components = spec.get("components").and_then(Value::as_object).unwrap_or(&empty);
    let uses_action_expression = components.values().filter_map(Value::as_object).any(|c| {
        let signature = signature_of(c);
        signature.contains("ActionExpression") || has_restricted_slot(signature)
    });

    let preamble = match spec.get("preamble") {
        None | Some(Value::Null) => sections::PREAMBLE.to_owned(),
        Some(value) => js_join_item(value),
    };
    let mut parts: Vec<String> = vec![preamble, String::new()];
    parts.push(syntax_rules(&root, flags));
    parts.push(String::new());
    parts.push(component_signatures(components, spec, flags, uses_action_expression));

    let custom_functions: Vec<String> = object_values(spec.get("functions")).into_iter().map(function_line).collect();
    if flag_or(spec.get("builtinFunctions"), flags.supports_expressions) {
        let lines: Vec<String> = sections::BUILTIN_FUNCTIONS
            .iter()
            .map(|(sig, desc)| format!("@{sig} — {desc}"))
            .chain(custom_functions.iter().cloned())
            .collect();
        parts.push(String::new());
        parts.push(sections::builtin_functions_section(&lines.join("\n"), flags.tool_calls));
    } else if !custom_functions.is_empty() {
        parts.push(String::new());
        parts.push(format!("## Built-in Functions\n\n{}", custom_functions.join("\n")));
    }

    if flags.tool_calls {
        parts.push(String::new());
        parts.push(sections::QUERY_SECTION.into());
        parts.push(String::new());
        parts.push(sections::MUTATION_SECTION.into());
    }

    let custom_actions: Vec<String> =
        object_values(spec.get("actions")).into_iter().map(|a| format!("- {}", function_line(a))).collect();
    if uses_action_expression {
        parts.push(String::new());
        parts.push(action_section(flags, &custom_actions));
    } else if !custom_actions.is_empty() {
        parts.push(String::new());
        parts.push(format!(
            "{}\n\nPass one step, or Action([...]) with several steps, as a button's action.\n\nAvailable steps:\n{}",
            sections::ACTION_HEADER,
            custom_actions.join("\n")
        ));
    }

    if flags.tool_calls && flags.bindings {
        parts.push(String::new());
        parts.push(sections::INTERACTIVE_FILTERS_SECTION.into());
    }
    if flags.tool_calls {
        parts.push(String::new());
        parts.push(sections::TOOL_WORKFLOW_SECTION.into());
    }
    if has_tools {
        parts.push(String::new());
        parts.push(render_tools_section(tools));
    }

    parts.push(String::new());
    parts.push(streaming_rules(&root, flags));

    let list = |key: &str| spec.get(key).and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let examples: Vec<&Value> = list("examples").iter().chain(list("toolExamples")).collect();
    if !examples.is_empty() {
        parts.push(String::new());
        parts.push("## Examples".into());
        parts.push(String::new());
        for example in examples {
            parts.push(js_join_item(example));
            parts.push(String::new());
        }
    }

    if truthy(spec.get("editMode")) {
        parts.push(String::new());
        parts.push(sections::EDIT_MODE_SECTION.into());
    }
    if truthy(spec.get("inlineMode")) {
        parts.push(String::new());
        parts.push(sections::INLINE_MODE_SECTION.into());
    }

    parts.push(important_rules(&root, flags));

    let rules = list("additionalRules");
    if !rules.is_empty() {
        parts.push(String::new());
        parts.extend(rules.iter().map(|rule| format!("- {}", js_string(Some(rule)))));
    }

    parts.join("\n")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn prompt_tool_signature_line_shape() {
        let tool = json!({
            "name": "list_orders",
            "description": "List orders",
            "inputSchema": {"type": "object", "properties": {
                "status": {"type": "string", "enum": ["open", "closed"]},
                "limit": {"type": "integer"}
            }, "required": ["status"]},
            "outputSchema": {"type": "array", "items": {"type": "object", "properties": {"id": {"type": "string"}}}}
        });
        assert_eq!(
            render_tool_signature(tool.as_object().unwrap()),
            "- list_orders(status: \"open\" | \"closed\", limit?: number) → {id?: string}[]\n  List orders"
        );
    }

    #[test]
    fn prompt_component_line_uses_em_dash_separator() {
        let spec = json!({
            "root": "Card",
            "components": {
                "Card": {"signature": "Card(children: any[], title?: string)", "description": "A card"},
                "Plain": {"signature": "Plain()"}
            }
        });
        let prompt = generate_system_prompt(&spec, &PromptOptions::default());
        assert!(prompt.contains("\nCard(children: any[], title?: string) — A card\nPlain()\n"));
        assert!(prompt.contains("`root = Card(...)`"));
    }

    #[test]
    fn prompt_js_key_order_and_numbers() {
        let map = json!({"b": 1, "10": 2, "2": 3, "a": 4, "01": 5}).as_object().cloned().unwrap();
        let keys: Vec<&str> = js_keys(&map).into_iter().map(String::as_str).collect();
        assert_eq!(keys, ["2", "10", "b", "a", "01"]);
        let num = |v: f64| js_number(&serde_json::Number::from_f64(v).unwrap());
        assert_eq!(num(2.5), "2.5");
        assert_eq!(num(1.0), "1");
        assert_eq!(num(1e21), "1e+21");
        assert_eq!(num(1.5e-7), "1.5e-7");
        assert_eq!(num(0.000001), "0.000001");
        assert_eq!(num(-123.456), "-123.456");
    }

    #[test]
    fn prompt_odd_spec_does_not_panic() {
        for spec in [json!(null), json!({}), json!({"components": {"A": null, "B": 3}, "componentGroups": [null, {}]})]
        {
            let prompt = generate_system_prompt(&spec, &PromptOptions::default().with_edit_mode(true));
            assert!(prompt.contains("## Final Verification"));
        }
    }
}
