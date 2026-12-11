//! The normalized render tree handed to component factories. No GTK types live here.
//!
//! # Widget keys
//!
//! Every node has a [`WidgetKey`] that decides whether an existing native widget is reused.
//! Keys come from **statement identity and occurrence path**, never from text or prop hashes:
//!
//! - The root is `@<statement>` (usually `@root`).
//! - A child written as its own statement (`title = Text(...)`, referenced as `title`) gets
//!   `<parent>/<prop>/@<statement>`; the n-th (n > 0) use of the same statement inside the
//!   same prop gets a `#n` suffix, so a shared reference never collapses into one widget.
//!   Inserting or removing siblings does not change such a key.
//! - An anonymous inline child (`Text("x")` written inside a list) falls back to its
//!   positional path: `<parent>/<prop>.<index>[.<nested index or field>...]`. Inserting a
//!   sibling *before* an anonymous child shifts its key; this is the documented positional
//!   fallback for children with no identity of their own.

use std::fmt;
use std::rc::Rc;

use indexmap::IndexMap;

/// Stable identity of a rendered node; see the module docs for how it is built.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct WidgetKey(Rc<str>);

impl WidgetKey {
    pub(crate) fn new(s: impl Into<Rc<str>>) -> Self {
        Self(s.into())
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// The key of a child of this node.
    pub(crate) fn child(&self, segment: &str) -> Self {
        Self::new(format!("{}/{}", self.0, segment))
    }
}

impl fmt::Display for WidgetKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// An action prop's plan (spec section 6.3). Opaque: widgets trigger it through
/// [`crate::NodeHandle::activate`], never by interpreting the steps themselves.
#[derive(Clone, Debug, PartialEq)]
pub struct ActionPlan(pub(crate) Rc<openui_lang::Plan>);

impl ActionPlan {
    /// A short English description of each step, for inspectors and logs.
    pub fn describe(&self) -> Vec<String> {
        use openui_lang::Step;
        self.0
            .steps
            .iter()
            .map(|s| match s {
                Step::Run { statement, mutation } => {
                    format!("Run({statement}{})", if *mutation { ", mutation" } else { "" })
                }
                Step::ToAssistant { message, .. } => format!("ToAssistant({message:?})"),
                Step::OpenUrl { url } => format!("OpenUrl({url:?})"),
                Step::Set { target, .. } => format!("Set({target})"),
                Step::Reset { targets } => format!("Reset({})", targets.join(", ")),
                Step::Custom { name, .. } => format!("{name}(...)"),
            })
            .collect()
    }
}

/// A prop value after evaluation.
#[derive(Clone, Debug, PartialEq)]
pub enum PropValue {
    Null,
    Bool(bool),
    Number(f64),
    String(String),
    List(Vec<PropValue>),
    Map(IndexMap<String, PropValue>),
    /// A child component.
    Node(Box<RenderNode>),
    /// A two-way binding to a `$name`, with the state value it holds right now.
    Binding {
        target: String,
        value: serde_json::Value,
    },
    /// An action prop.
    Action(ActionPlan),
}

impl PropValue {
    pub fn as_str(&self) -> Option<&str> {
        match self {
            PropValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_f64(&self) -> Option<f64> {
        match self {
            PropValue::Number(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> Option<bool> {
        match self {
            PropValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    /// The value as display text, the way JavaScript's `String(x)` would print a scalar.
    /// Bindings print their current value. Lists, maps, nodes and actions give `None`.
    pub fn to_display_text(&self) -> Option<String> {
        match self {
            PropValue::Null => Some(String::new()),
            PropValue::Bool(b) => Some(b.to_string()),
            PropValue::Number(n) => Some(format_number(*n)),
            PropValue::String(s) => Some(s.clone()),
            PropValue::Binding { value, .. } => Some(match value {
                serde_json::Value::Null => String::new(),
                serde_json::Value::String(s) => s.clone(),
                serde_json::Value::Number(n) => n.as_f64().map(format_number).unwrap_or_default(),
                other => other.to_string(),
            }),
            _ => None,
        }
    }
}

/// Formats a number as JavaScript prints it for common cases (integers without `.0`).
pub(crate) fn format_number(n: f64) -> String {
    if n.is_nan() {
        "NaN".into()
    } else if n.is_infinite() {
        if n > 0.0 { "Infinity".into() } else { "-Infinity".into() }
    } else if n.fract() == 0.0 && n.abs() < 1e21 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// One component instance in the evaluated tree.
#[derive(Clone, Debug, PartialEq)]
pub struct RenderNode {
    pub key: WidgetKey,
    /// The component type (`Card`, `Input`, ...).
    pub component: String,
    /// The statement this node was written as, when it has one.
    pub statement: Option<String>,
    /// Props in the library's positional order; absent props are not listed.
    pub props: IndexMap<String, PropValue>,
    /// Parsed from text that is still streaming and was auto-closed.
    pub partial: bool,
}

/// A child node and the prop (slot) it came from.
#[derive(Clone, Copy, Debug)]
pub struct ChildRef<'a> {
    pub slot: &'a str,
    pub node: &'a RenderNode,
}

impl RenderNode {
    pub fn prop(&self, name: &str) -> Option<&PropValue> {
        self.props.get(name)
    }

    pub fn str_prop(&self, name: &str) -> Option<&str> {
        self.prop(name).and_then(PropValue::as_str)
    }

    pub fn f64_prop(&self, name: &str) -> Option<f64> {
        self.prop(name).and_then(PropValue::as_f64)
    }

    pub fn bool_prop(&self, name: &str) -> Option<bool> {
        self.prop(name).and_then(PropValue::as_bool)
    }

    /// Every child node in prop order (lists and maps are walked depth-first).
    pub fn children(&self) -> Vec<ChildRef<'_>> {
        fn walk<'a>(slot: &'a str, v: &'a PropValue, out: &mut Vec<ChildRef<'a>>) {
            match v {
                PropValue::Node(n) => out.push(ChildRef { slot, node: n }),
                PropValue::List(items) => items.iter().for_each(|i| walk(slot, i, out)),
                PropValue::Map(m) => m.values().for_each(|i| walk(slot, i, out)),
                _ => {}
            }
        }
        let mut out = Vec::new();
        for (slot, v) in &self.props {
            walk(slot, v, &mut out);
        }
        out
    }

    /// Finds a node by key in this subtree.
    pub fn find(&self, key: &WidgetKey) -> Option<&RenderNode> {
        if &self.key == key {
            return Some(self);
        }
        self.children().into_iter().find_map(|c| c.node.find(key))
    }

    /// Whether this node's own props equal `other`'s, comparing child nodes by key only.
    /// The reconciler uses this to skip `update` for nodes whose own props did not change.
    pub fn same_own_props(&self, other: &RenderNode) -> bool {
        fn eq(a: &PropValue, b: &PropValue) -> bool {
            match (a, b) {
                (PropValue::Node(x), PropValue::Node(y)) => x.key == y.key && x.component == y.component,
                (PropValue::List(x), PropValue::List(y)) => {
                    x.len() == y.len() && x.iter().zip(y).all(|(a, b)| eq(a, b))
                }
                (PropValue::Map(x), PropValue::Map(y)) => {
                    x.len() == y.len() && x.iter().zip(y).all(|((ka, a), (kb, b))| ka == kb && eq(a, b))
                }
                _ => a == b,
            }
        }
        self.component == other.component
            && self.partial == other.partial
            && self.props.len() == other.props.len()
            && self.props.iter().zip(&other.props).all(|((ka, a), (kb, b))| ka == kb && eq(a, b))
    }
}
