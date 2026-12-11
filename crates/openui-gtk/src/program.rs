//! Program introspection without a view: which host tools an OpenUI Lang program calls.
//!
//! Exporters and hosts use this to list the `Query`/`Mutation` tools a generated program needs
//! before it runs (to register stubs, to warn about tools the host does not provide, or to
//! write a provenance header). It parses the text with the same pinned parser the view uses
//! and never evaluates anything.

use indexmap::IndexMap;
use openui_lang::Node;
use openui_lang::parse::{Statement, insert, statements};
use openui_lang::source::{auto_close, prepare};
use serde_json::Value;

use crate::effects::ToolKind;

/// One host tool a program calls, with every statement that calls it with this kind.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ProgramTool {
    /// The tool name, as written in the program (the first `Query`/`Mutation` argument).
    pub name: String,
    /// `Query` or `Mutation`. A tool called both ways is listed once per kind.
    pub kind: ToolKind,
    /// The statements that call it, in program order.
    pub statements: Vec<String>,
    /// The argument keys of every call site (union, first-seen order).
    pub args: Vec<ProgramToolArg>,
    /// A query's declared defaults (third argument) when they are a literal; `None` for
    /// mutations and for defaults computed from other values.
    pub defaults: Option<Value>,
}

/// One argument key of a tool call.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct ProgramToolArg {
    /// The key in the call's argument map.
    pub key: String,
    /// A sample value: the literal written at a call site, or the initial value of the
    /// `$state` passed there. `None` when every call site computes it.
    pub sample: Option<Value>,
}

/// The host tools `source` calls through `Query` and `Mutation` statements, in first-use order.
///
/// The text is read like the view reads it (code fences and comments ignored, an unfinished
/// tail closed, a later definition of a statement replacing an earlier one). Tool names that
/// are not string literals (computed at run time) are not listed. Never fails.
///
/// ```
/// use openui_gtk::{ToolKind, program_tools};
/// let tools = program_tools(
///     "root = Text(items.count)\n$q = \"\"\nitems = Query(\"list_items\", {search: $q, limit: 5}, {count: 0})\n",
/// );
/// assert_eq!(tools[0].name, "list_items");
/// assert_eq!(tools[0].kind, ToolKind::Query);
/// assert_eq!(tools[0].args.iter().map(|a| a.key.as_str()).collect::<Vec<_>>(), ["search", "limit"]);
/// assert_eq!(tools[0].defaults, Some(serde_json::json!({"count": 0})));
/// ```
pub fn program_tools(source: &str) -> Vec<ProgramTool> {
    let prepared = prepare(source);
    if prepared.is_empty() {
        return Vec::new();
    }
    let (text, _) = auto_close(&prepared);
    let mut map = IndexMap::new();
    for s in statements(&text) {
        insert(&mut map, s);
    }
    let program = Program { map: &map };
    let mut out: Vec<ProgramTool> = Vec::new();
    for (id, s) in &map {
        let (kind, args) = match s {
            Statement::Query { args, .. } => (ToolKind::Query, args),
            Statement::Mutation { args, .. } => (ToolKind::Mutation, args),
            _ => continue,
        };
        let Some(Value::String(name)) = args.first().and_then(|n| program.literal(n, 0)) else { continue };
        let call_args = args.get(1).map(|n| program.resolve(n, 0)).and_then(|n| match n {
            Node::Map(entries) => Some(entries),
            _ => None,
        });
        let defaults = match kind {
            ToolKind::Query => args.get(2).and_then(|n| program.literal(n, 0)),
            ToolKind::Mutation => None,
        };
        let i = match out.iter().position(|t| t.name == name && t.kind == kind) {
            Some(i) => i,
            None => {
                out.push(ProgramTool { name, kind, statements: Vec::new(), args: Vec::new(), defaults: None });
                out.len() - 1
            }
        };
        let tool = &mut out[i];
        tool.statements.push(id.clone());
        if tool.defaults.is_none() {
            tool.defaults = defaults;
        }
        for (key, value) in call_args.into_iter().flatten() {
            let sample = program.sample(value);
            match tool.args.iter_mut().find(|a| a.key == *key) {
                Some(a) if a.sample.is_none() => a.sample = sample,
                Some(_) => {}
                None => tool.args.push(ProgramToolArg { key: key.clone(), sample }),
            }
        }
    }
    out
}

const MAX_REF_DEPTH: usize = 16;

struct Program<'a> {
    map: &'a IndexMap<String, Statement>,
}

impl Program<'_> {
    /// `node`, following references to plain value statements.
    fn resolve<'n>(&'n self, node: &'n Node, depth: usize) -> &'n Node {
        if depth < MAX_REF_DEPTH
            && let Node::Ref(name) = node
            && let Some(Statement::Value { expr, .. }) = self.map.get(name)
        {
            return self.resolve(expr, depth + 1);
        }
        node
    }

    fn state_init(&self, name: &str) -> Option<&Node> {
        let bare = name.trim_start_matches('$');
        [bare.to_string(), format!("${bare}")].iter().find_map(|k| match self.map.get(k) {
            Some(Statement::State { init, .. }) => Some(init),
            _ => None,
        })
    }

    /// An argument's sample value: a literal, or a `$state`'s literal initial value.
    fn sample(&self, node: &Node) -> Option<Value> {
        match self.resolve(node, 0) {
            Node::State(name) => self.state_init(name).and_then(|n| self.literal(n, 0)),
            other => self.literal(other, 0),
        }
    }

    /// The JSON value of a literal expression (strings, numbers, booleans, null, lists and
    /// maps of literals, references to such values).
    fn literal(&self, node: &Node, depth: usize) -> Option<Value> {
        if depth > MAX_REF_DEPTH {
            return None;
        }
        Some(match self.resolve(node, depth) {
            Node::Str(s) => Value::String(s.clone()),
            Node::Num(n) => number(*n)?,
            Node::Neg(inner) => match inner.as_ref() {
                Node::Num(n) => number(-*n)?,
                _ => return None,
            },
            Node::Bool(b) => Value::Bool(*b),
            Node::Null => Value::Null,
            Node::List(items) => {
                Value::Array(items.iter().map(|n| self.literal(n, depth + 1)).collect::<Option<Vec<_>>>()?)
            }
            Node::Map(entries) => Value::Object(
                entries
                    .iter()
                    .map(|(k, v)| Some((k.clone(), self.literal(v, depth + 1)?)))
                    .collect::<Option<serde_json::Map<_, _>>>()?,
            ),
            _ => return None,
        })
    }
}

/// A JSON number; integral values within ±2^53 stay integers (`25`, not `25.0`).
fn number(n: f64) -> Option<Value> {
    if n.fract() == 0.0 && n.abs() <= 9_007_199_254_740_992.0 {
        return Some(Value::from(n as i64));
    }
    serde_json::Number::from_f64(n).map(Value::Number)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn lists_queries_and_mutations_with_arg_samples() {
        let src = "root = Col([Text(items.count), Button(\"Go\", Action([@Run(save)]))])\n\
                   $sku = \"A-1\"\n$qty = 25\n\
                   items = Query(\"list_items\", {category: \"all\", sku: $sku}, {rows: [], count: 0})\n\
                   save = Mutation(\"restock_item\", {sku: $sku, quantity: $qty, note: $sku + \"!\"})\n\
                   again = Query(\"list_items\", {limit: -5}, {rows: []})\n";
        let tools = program_tools(src);
        assert_eq!(tools.len(), 2);
        let q = &tools[0];
        assert_eq!((q.name.as_str(), q.kind), ("list_items", ToolKind::Query));
        assert_eq!(q.statements, ["items", "again"]);
        let args: Vec<_> = q.args.iter().map(|a| (a.key.as_str(), a.sample.clone())).collect();
        assert_eq!(args, [("category", Some(json!("all"))), ("sku", Some(json!("A-1"))), ("limit", Some(json!(-5)))]);
        assert_eq!(q.defaults, Some(json!({"rows": [], "count": 0})));
        let m = &tools[1];
        assert_eq!((m.name.as_str(), m.kind), ("restock_item", ToolKind::Mutation));
        let args: Vec<_> = m.args.iter().map(|a| (a.key.as_str(), a.sample.clone())).collect();
        assert_eq!(args, [("sku", Some(json!("A-1"))), ("quantity", Some(json!(25))), ("note", None)]);
        assert_eq!(m.defaults, None);
    }

    #[test]
    fn ignores_computed_names_comments_and_garbage() {
        assert!(program_tools("").is_empty());
        assert!(program_tools("not a program at all").is_empty());
        let src =
            "# header comment\n$t = \"x\"\nq = Query($t, {})\nroot = Text(\"a\")\n// q2 = Query(\"hidden\", {})\n";
        assert!(program_tools(src).is_empty());
        // An unfinished stream still lists the tool.
        let tools = program_tools("root = Text(q.a)\nq = Query(\"partial_tool\", {a: 1");
        assert_eq!(tools[0].name, "partial_tool");
        assert_eq!(tools[0].args[0].sample, Some(json!(1)));
    }
}
