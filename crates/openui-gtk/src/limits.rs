//! Resource limits for one view ([`Limits`], set through [`crate::ViewOptions::with_limits`]).
//!
//! Model output is untrusted input. Every limit has a safe default, can be changed by the
//! host, and fails safely: the view keeps running, nothing panics, and a `limit-*`
//! [`crate::Diagnostic`] says what was cut.
//!
//! | Limit | Checked | When exceeded |
//! | --- | --- | --- |
//! | `ViewOptions::max_source_bytes` (1 MiB) | `push`, `set_program`, `apply_patch` | call fails with `LimitExceeded`; a stream stops as by `cancel` |
//! | [`Limits::max_statements`] (10,000) | source scan before parsing | same |
//! | [`Limits::max_source_depth`] (48) | source scan (bracket nesting) | same |
//! | [`Limits::max_eval_steps`] (1,000,000) | runtime evaluator | the rest evaluates to null, `too-large` diagnostic |
//! | [`Limits::max_depth`] (48) | render tree, before widgets | deeper nodes are not rendered, `limit-depth` |
//! | [`Limits::max_nodes`] (20,000) | render tree, before widgets | later nodes are not rendered, `limit-nodes` |
//! | [`Limits::max_list_items`] (10,000) | render tree, every list prop | the list is cut, `limit-list-size` |
//! | [`Limits::max_tool_calls_in_flight`] (16) | tool dispatch | further calls wait in order |
//! | image bytes / pixels / time | [`crate::ImagePolicy`] (8 MiB, 24 MP, 10 s, 4 fetches) | placeholder, reason in the tooltip |
//!
//! The vendored runtime has fixed inner caps of its own (parser nesting 64, materialized
//! value depth 200 and size 200,000, 10,000 effects per flush); the SDK defaults sit below them.

use crate::diagnostics::{Diagnostic, Severity};
use crate::error::{Error, ErrorKind};
use crate::node::{PropValue, RenderNode};

/// Configurable resource limits of a view; see the module docs. `0` is not "unlimited": use
/// `usize::MAX` to lift a limit.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Most statements (lines at bracket depth 0) a program may have. Default 10,000.
    pub max_statements: usize,
    /// Deepest bracket nesting (`(`, `[`, `{`) in the program text. Default 48 (the vendored
    /// parser stops at 64 and reports the rest as an error).
    pub max_source_depth: usize,
    /// Step budget of one evaluation (an `@Each` over an `@Each` adds up fast). Default
    /// 1,000,000.
    pub max_eval_steps: usize,
    /// Deepest component nesting rendered (statement references can nest deeper than the
    /// text does). Default 48.
    pub max_depth: usize,
    /// Most component nodes rendered in one view. Default 20,000.
    pub max_nodes: usize,
    /// Most items of one list prop (children, table rows, chart points). Default 10,000,
    /// the size the library functions also stop at.
    pub max_list_items: usize,
    /// Most tool calls in flight at once across all tools of the view (the view's network
    /// concurrency); further calls wait in order. Default 16.
    pub max_tool_calls_in_flight: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            max_statements: 10_000,
            max_source_depth: 48,
            max_eval_steps: 1_000_000,
            max_depth: 48,
            max_nodes: 20_000,
            max_list_items: 10_000,
            max_tool_calls_in_flight: 16,
        }
    }
}

impl Limits {
    pub fn with_max_statements(mut self, n: usize) -> Self {
        self.max_statements = n;
        self
    }
    pub fn with_max_source_depth(mut self, n: usize) -> Self {
        self.max_source_depth = n;
        self
    }
    pub fn with_max_eval_steps(mut self, n: usize) -> Self {
        self.max_eval_steps = n;
        self
    }
    pub fn with_max_depth(mut self, n: usize) -> Self {
        self.max_depth = n;
        self
    }
    pub fn with_max_nodes(mut self, n: usize) -> Self {
        self.max_nodes = n;
        self
    }
    pub fn with_max_list_items(mut self, n: usize) -> Self {
        self.max_list_items = n;
        self
    }
    pub fn with_max_tool_calls_in_flight(mut self, n: usize) -> Self {
        self.max_tool_calls_in_flight = n;
        self
    }
}

/// An incremental, allocation-free scan of program text: statements and bracket depth,
/// skipping string contents. It runs before the parser sees the text, so a hostile program
/// is refused before it can cost parse time or stack.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct SourceScan {
    /// Inside a string opened by this quote byte.
    quote: Option<u8>,
    escaped: bool,
    depth: usize,
    /// The current depth-0 line has non-blank text.
    line_used: bool,
    pub(crate) statements: usize,
    pub(crate) max_depth: usize,
}

impl SourceScan {
    /// Scans a whole text.
    pub(crate) fn of(text: &str) -> Self {
        let mut s = Self::default();
        s.feed(text);
        s
    }

    /// Continues the scan with the next chunk (any split, also inside a string).
    pub(crate) fn feed(&mut self, chunk: &str) {
        for &b in chunk.as_bytes() {
            if let Some(q) = self.quote {
                if self.escaped {
                    self.escaped = false;
                } else if b == b'\\' {
                    self.escaped = true;
                } else if b == q {
                    self.quote = None;
                }
                continue;
            }
            match b {
                b'"' | b'\'' => {
                    self.quote = Some(b);
                    self.mark_line();
                }
                b'(' | b'[' | b'{' => {
                    self.mark_line();
                    self.depth += 1;
                    self.max_depth = self.max_depth.max(self.depth);
                }
                b')' | b']' | b'}' => self.depth = self.depth.saturating_sub(1),
                b'\n' if self.depth == 0 => self.line_used = false,
                b' ' | b'\t' | b'\r' | b'\n' => {}
                _ => self.mark_line(),
            }
        }
    }

    fn mark_line(&mut self) {
        if self.depth == 0 && !self.line_used {
            self.line_used = true;
            self.statements += 1;
        }
    }

    /// The first limit this scan breaks, as an SDK error and a diagnostic.
    pub(crate) fn check(&self, limits: &Limits) -> Option<(Error, Diagnostic)> {
        let (code, message) = if self.statements > limits.max_statements {
            (
                "limit-statements",
                format!("The program has more than {} statements; the rest was refused.", limits.max_statements),
            )
        } else if self.max_depth > limits.max_source_depth {
            (
                "limit-source-depth",
                format!("The program nests brackets deeper than {}; the rest was refused.", limits.max_source_depth),
            )
        } else {
            return None;
        };
        Some((Error::new(ErrorKind::LimitExceeded, message.clone()), limit_diagnostic(code, message)))
    }
}

/// An error-severity renderer diagnostic for a broken limit.
pub(crate) fn limit_diagnostic(code: &str, message: String) -> Diagnostic {
    let mut d = Diagnostic::renderer(code, message);
    d.severity = Severity::Error;
    d
}

/// Cuts `tree` down to `limits` (depth, node count, list size) before any widget is built.
/// Returns one diagnostic per kind of cut.
pub(crate) fn prune(tree: &mut RenderNode, limits: &Limits) -> Vec<Diagnostic> {
    let mut p = Pruner { limits, nodes: 1, cut_depth: 0, cut_nodes: 0, cut_items: 0 };
    p.node(tree, 1);
    let mut out = Vec::new();
    if p.cut_depth > 0 {
        out.push(limit_diagnostic(
            "limit-depth",
            format!("{} component(s) nested deeper than {} were not rendered.", p.cut_depth, limits.max_depth),
        ));
    }
    if p.cut_nodes > 0 {
        out.push(limit_diagnostic(
            "limit-nodes",
            format!("The page has more than {} components; {} were not rendered.", limits.max_nodes, p.cut_nodes),
        ));
    }
    if p.cut_items > 0 {
        out.push(limit_diagnostic(
            "limit-list-size",
            format!("Lists longer than {} items were cut ({} items left out).", limits.max_list_items, p.cut_items),
        ));
    }
    out
}

struct Pruner<'a> {
    limits: &'a Limits,
    nodes: usize,
    cut_depth: usize,
    cut_nodes: usize,
    cut_items: usize,
}

impl Pruner<'_> {
    fn node(&mut self, n: &mut RenderNode, depth: usize) {
        for v in n.props.values_mut() {
            self.value(v, depth);
        }
    }

    fn value(&mut self, v: &mut PropValue, depth: usize) {
        match v {
            PropValue::Node(child) => {
                if depth + 1 > self.limits.max_depth {
                    self.cut_depth += 1;
                    *v = PropValue::Null;
                } else if self.nodes >= self.limits.max_nodes {
                    self.cut_nodes += count_nodes(child);
                    *v = PropValue::Null;
                } else {
                    self.nodes += 1;
                    self.node(child, depth + 1);
                }
            }
            PropValue::List(items) => {
                if items.len() > self.limits.max_list_items {
                    self.cut_items += items.len() - self.limits.max_list_items;
                    items.truncate(self.limits.max_list_items);
                }
                // A cut child becomes null in place (`RenderNode::children` skips it).
                items.iter_mut().for_each(|i| self.value(i, depth));
            }
            PropValue::Map(m) => m.values_mut().for_each(|i| self.value(i, depth)),
            _ => {}
        }
    }
}

fn count_nodes(n: &RenderNode) -> usize {
    1 + n.children().iter().map(|c| count_nodes(c.node)).sum::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::node::WidgetKey;
    use indexmap::IndexMap;

    #[test]
    fn scan_counts_statements_and_depth_outside_strings() {
        let s = SourceScan::of("root = Col([a, b])\n\na = Text(\"x = ((( [\")\nb = Text('it\\'s (')\n");
        assert_eq!(s.statements, 3);
        assert_eq!(s.max_depth, 2);
        // Multi-line statement: inner lines are at depth > 0.
        let s = SourceScan::of("root = Col([\n  Text(\"a\"),\n  Text(\"b\")\n])\n");
        assert_eq!(s.statements, 1);
    }

    #[test]
    fn scan_is_split_invariant() {
        let text = "root = Card([t, Text(\"a\\\"(b\")])\nt = Title('x[')\n";
        let whole = SourceScan::of(text);
        for cut in 0..text.len() {
            if !text.is_char_boundary(cut) {
                continue;
            }
            let mut s = SourceScan::default();
            s.feed(&text[..cut]);
            s.feed(&text[cut..]);
            assert_eq!(s, whole, "split at {cut}");
        }
    }

    #[test]
    fn scan_check_reports_the_broken_limit() {
        let deep = format!("root = {}1{}", "[".repeat(60), "]".repeat(60));
        let (e, d) = SourceScan::of(&deep).check(&Limits::default()).expect("too deep");
        assert_eq!(e.kind(), ErrorKind::LimitExceeded);
        assert_eq!(d.code, "limit-source-depth");
        let many: String = (0..20).map(|i| format!("s{i} = {i}\n")).collect();
        let (_, d) = SourceScan::of(&many).check(&Limits::default().with_max_statements(10)).expect("too many");
        assert_eq!(d.code, "limit-statements");
        assert!(SourceScan::of(&many).check(&Limits::default()).is_none());
    }

    fn node(key: &str, children: Vec<RenderNode>) -> RenderNode {
        let mut props = IndexMap::new();
        props.insert(
            "children".to_string(),
            PropValue::List(children.into_iter().map(|c| PropValue::Node(Box::new(c))).collect()),
        );
        RenderNode { key: WidgetKey::new(key), component: "Col".into(), statement: None, props, partial: false }
    }

    fn chain(depth: usize) -> RenderNode {
        let mut n = node("leaf", vec![]);
        for i in 0..depth {
            n = node(&format!("n{i}"), vec![n]);
        }
        n
    }

    fn total(n: &RenderNode) -> usize {
        count_nodes(n)
    }

    #[test]
    fn prune_cuts_depth_nodes_and_lists() {
        let mut t = chain(100);
        let d = prune(&mut t, &Limits::default().with_max_depth(10));
        assert_eq!(total(&t), 10);
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, "limit-depth");

        let mut wide = node("root", (0..50).map(|i| node(&format!("c{i}"), vec![])).collect());
        let d = prune(&mut wide, &Limits::default().with_max_nodes(21));
        assert_eq!(total(&wide), 21);
        assert_eq!(d[0].code, "limit-nodes");

        let mut wide = node("root", (0..50).map(|i| node(&format!("c{i}"), vec![])).collect());
        let d = prune(&mut wide, &Limits::default().with_max_list_items(5));
        assert_eq!(total(&wide), 6);
        assert_eq!(d[0].code, "limit-list-size");

        let mut ok = chain(5);
        assert!(prune(&mut ok, &Limits::default()).is_empty());
        assert_eq!(total(&ok), 6);
    }

    /// Hostile programs through the real runtime (no GTK): nothing panics or overflows the
    /// stack, and what the limits cut is reported.
    mod hostile {
        use super::*;
        use crate::library::Library;
        use crate::runtime_adapter::Adapter;

        fn render(program: &str, limits: &Limits) -> (Option<RenderNode>, Vec<String>) {
            let mut a = Adapter::new(Library::intelligent_ui());
            a.set_max_eval_steps(limits.max_eval_steps);
            a.set_program(program);
            let (mut tree, diags) = a.tree();
            let mut codes: Vec<String> = diags.into_iter().map(|d| d.code).collect();
            if let Some(t) = tree.as_mut() {
                codes.extend(prune(t, limits).into_iter().map(|d| d.code));
            }
            (tree, codes)
        }

        fn depth(n: &RenderNode) -> usize {
            1 + n.children().iter().map(|c| depth(c.node)).max().unwrap_or(0)
        }

        #[test]
        fn a_long_reference_chain_is_cut_at_max_depth() {
            let mut p = String::from("root = Col([s0])\n");
            for i in 0..3000 {
                p.push_str(&format!("s{i} = Col([s{}])\n", i + 1));
            }
            p.push_str("s3000 = Text(\"end\")\n");
            let (tree, codes) = render(&p, &Limits::default());
            let tree = tree.expect("a tree");
            assert!(depth(&tree) <= Limits::default().max_depth, "depth {}", depth(&tree));
            assert!(codes.iter().any(|c| c == "limit-depth" || c == "too-large" || c.contains("depth")), "{codes:?}");
        }

        #[test]
        fn reference_cycles_terminate() {
            let (tree, codes) = render("root = Col([a])\na = Col([b])\nb = Col([a])\n", &Limits::default());
            // The runtime breaks the cycle; whatever is left stays within the depth limit.
            assert!(tree.as_ref().is_none_or(|t| depth(t) <= Limits::default().max_depth), "{codes:?}");
        }

        #[test]
        fn nested_each_stops_at_the_step_budget() {
            let p = "root = Col(@Each(@Range(0, 3000), \"i\", Col(@Each(@Range(0, 3000), \"j\", Text(j)))))\n";
            let limits = Limits::default().with_max_eval_steps(200_000);
            let t = std::time::Instant::now();
            let (_, codes) = render(p, &limits);
            assert!(codes.iter().any(|c| c == "too-large"), "{codes:?}");
            assert!(t.elapsed() < std::time::Duration::from_secs(20), "{:?}", t.elapsed());
        }

        #[test]
        fn huge_lists_are_cut() {
            let p = "root = Col([Table([\"n\"], @Each(@Range(0, 10000), \"i\", [i]))])\n";
            let limits = Limits::default().with_max_list_items(100);
            let (tree, codes) = render(p, &limits);
            assert!(tree.is_some());
            assert!(codes.iter().any(|c| c == "limit-list-size"), "{codes:?}");
        }
    }
}
