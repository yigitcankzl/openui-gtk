//! `Markdown(text)`: CommonMark + GFM tables, task lists and strikethrough (pulldown-cmark)
//! turned into native GTK blocks: wrapping labels with escaped Pango markup for prose and
//! headings, boxes for lists and quotes, a monospace block for code, a grid for tables and a
//! separator for rules.
//!
//! Everything the model wrote is escaped before it becomes markup. Raw HTML (block or inline)
//! is shown as text, never interpreted. Images are not fetched: their alt text shows. Links
//! are live only for absolute http(s) URLs, and following one emits an `open_url` host event
//! ([`crate::NodeHandle::open_url`]); the host decides. While streaming, an unclosed fence is
//! a code block that grows; finished blocks keep their widgets.

use std::cell::RefCell;
use std::rc::Rc;

use gtk::glib;
use gtk::prelude::*;
use pulldown_cmark::{Alignment, CodeBlockKind, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

use super::area::DataBox;
use crate::node::{PropValue, RenderNode};
use crate::registry::{ComponentFactory, NodeContext, UpdateOutcome};
use crate::session::NodeHandle;

/// Longest Markdown text rendered (the rest is cut with a note).
pub const MAX_TEXT: usize = 200_000;
/// Most blocks rendered.
pub const MAX_BLOCKS: usize = 2_000;

/// One rendered block. Markup strings are escaped Pango markup.
#[derive(Clone, Debug, PartialEq)]
pub enum Block {
    Paragraph(String),
    Heading(u8, String),
    /// A list item: nesting depth, marker ("•", "3.", task box) and content markup.
    Item {
        depth: u8,
        marker: String,
        markup: String,
        task: Option<bool>,
    },
    Quote(Vec<Block>),
    Code {
        lang: String,
        text: String,
    },
    Rule,
    Table {
        align: Vec<f32>,
        head: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

/// Whether a link target is followed: absolute http(s) only (upstream `webUrl`).
pub fn web_url(url: &str) -> Option<&str> {
    let u = url.trim();
    let lower = u.to_ascii_lowercase();
    let rest = lower.strip_prefix("https://").or_else(|| lower.strip_prefix("http://"))?;
    (!rest.is_empty() && !u.chars().any(|c| c.is_control() || c == ' ')).then_some(u)
}

fn esc(s: &str) -> String {
    glib::markup_escape_text(s).to_string()
}

/// Builds the inline markup of a run of events.
#[derive(Default)]
struct Inline {
    out: String,
    /// Open link tags, so a refused link closes nothing.
    links: Vec<bool>,
}

impl Inline {
    fn push_event(&mut self, ev: &Event<'_>) {
        match ev {
            Event::Text(t) => self.out.push_str(&esc(t)),
            Event::Code(t) => {
                self.out.push_str("<span font_family=\"monospace\" background=\"#8080803a\">");
                self.out.push_str(&esc(t));
                self.out.push_str("</span>");
            }
            Event::SoftBreak => self.out.push(' '),
            Event::HardBreak => self.out.push('\n'),
            // Raw HTML is text.
            Event::Html(t) | Event::InlineHtml(t) => self.out.push_str(&esc(t)),
            Event::InlineMath(t) | Event::DisplayMath(t) => self.out.push_str(&esc(t)),
            Event::FootnoteReference(t) => self.out.push_str(&esc(&format!("[{t}]"))),
            Event::TaskListMarker(_) | Event::Rule => {}
            Event::Start(tag) => match tag {
                Tag::Emphasis => self.out.push_str("<i>"),
                Tag::Strong => self.out.push_str("<b>"),
                Tag::Strikethrough => self.out.push_str("<s>"),
                Tag::Link { dest_url, .. } => match web_url(dest_url) {
                    Some(u) => {
                        self.out.push_str(&format!("<a href=\"{}\">", esc(u)));
                        self.links.push(true);
                    }
                    None => self.links.push(false),
                },
                Tag::Image { .. } => self.out.push_str("<i>["),
                _ => {}
            },
            Event::End(tag) => match tag {
                TagEnd::Emphasis => self.out.push_str("</i>"),
                TagEnd::Strong => self.out.push_str("</b>"),
                TagEnd::Strikethrough => self.out.push_str("</s>"),
                TagEnd::Link => {
                    if self.links.pop() == Some(true) {
                        self.out.push_str("</a>");
                    }
                }
                TagEnd::Image => self.out.push_str("]</i>"),
                _ => {}
            },
        }
    }

    fn take(&mut self) -> String {
        self.links.clear();
        std::mem::take(&mut self.out).trim().to_string()
    }
}

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS
}

/// Inline Markdown of one line (table cells, flashcard faces) as escaped Pango markup.
pub fn inline_markup(text: &str) -> String {
    let mut inline = Inline::default();
    let mut parts = Vec::new();
    for ev in Parser::new_ext(text, options()) {
        match &ev {
            Event::End(
                TagEnd::Paragraph | TagEnd::Heading(_) | TagEnd::Item | TagEnd::CodeBlock | TagEnd::TableCell,
            ) => parts.push(inline.take()),
            Event::Text(t) if inline.out.is_empty() && t.trim().is_empty() => {}
            _ => inline.push_event(&ev),
        }
    }
    parts.push(inline.take());
    parts.retain(|p| !p.is_empty());
    parts.join(" ")
}

/// Parses Markdown into blocks (pure; see the tests).
pub fn parse(text: &str) -> Vec<Block> {
    let text = if text.len() > MAX_TEXT {
        let mut cut = MAX_TEXT;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        &text[..cut]
    } else {
        text
    };
    let mut stack: Vec<Vec<Block>> = vec![Vec::new()]; // quote nesting
    let mut inline = Inline::default();
    let mut lists: Vec<Option<u64>> = Vec::new(); // ordered counters per depth
    let mut item_task: Option<bool> = None;
    let mut in_item = false;
    let mut code: Option<(String, String)> = None;
    // (column alignments, head, rows, inside the head)
    type TableAcc = (Vec<f32>, Vec<String>, Vec<Vec<String>>, bool);
    let mut table: Option<TableAcc> = None;
    let mut row: Vec<String> = Vec::new();
    let mut heading: Option<u8> = None;

    let flush_item = |stack: &mut Vec<Vec<Block>>,
                      inline: &mut Inline,
                      lists: &Vec<Option<u64>>,
                      task: &mut Option<bool>| {
        let markup = inline.take();
        let depth = lists.len().saturating_sub(1) as u8;
        let marker = match (task.take(), lists.last().copied().flatten()) {
            (Some(done), _) => {
                let m = if done { "☑" } else { "☐" };
                stack.last_mut().expect("root").push(Block::Item { depth, marker: m.into(), markup, task: Some(done) });
                return;
            }
            (None, Some(n)) => format!("{n}."),
            (None, None) => if depth == 0 { "•" } else { "◦" }.to_string(),
        };
        stack.last_mut().expect("root").push(Block::Item { depth, marker, markup, task: None });
    };

    for ev in Parser::new_ext(text, options()) {
        if let Some((_, body)) = &mut code {
            match ev {
                Event::Text(t) => {
                    body.push_str(&t);
                    continue;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let (lang, body) = code.take().expect("open code block");
                    stack
                        .last_mut()
                        .expect("root")
                        .push(Block::Code { lang, text: body.trim_end_matches('\n').to_string() });
                    continue;
                }
                _ => continue,
            }
        }
        match ev {
            Event::Start(Tag::Heading { level, .. }) => {
                heading = Some(match level {
                    HeadingLevel::H1 => 1,
                    HeadingLevel::H2 => 2,
                    HeadingLevel::H3 => 3,
                    _ => 4,
                });
            }
            Event::End(TagEnd::Heading(_)) => {
                let m = inline.take();
                stack.last_mut().expect("root").push(Block::Heading(heading.take().unwrap_or(1), m));
            }
            Event::Start(Tag::Paragraph) => {}
            Event::End(TagEnd::Paragraph) => {
                if in_item {
                    // Loose list items: paragraphs inside an item join its text.
                    inline.out.push(' ');
                } else if table.is_none() {
                    let m = inline.take();
                    if !m.is_empty() {
                        stack.last_mut().expect("root").push(Block::Paragraph(m));
                    }
                }
            }
            Event::Start(Tag::BlockQuote(_)) => stack.push(Vec::new()),
            Event::End(TagEnd::BlockQuote(_)) => {
                let m = inline.take();
                let mut inner = stack.pop().unwrap_or_default();
                if !m.is_empty() {
                    inner.push(Block::Paragraph(m));
                }
                match stack.last_mut() {
                    Some(parent) => parent.push(Block::Quote(inner)),
                    None => stack.push(vec![Block::Quote(inner)]),
                }
            }
            Event::Start(Tag::CodeBlock(kind)) => {
                let lang = match kind {
                    CodeBlockKind::Fenced(l) => l.split_whitespace().next().unwrap_or("").to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((lang, String::new()));
            }
            Event::Start(Tag::List(start)) => {
                if in_item && !inline.out.trim().is_empty() {
                    flush_item(&mut stack, &mut inline, &lists, &mut item_task);
                }
                lists.push(start);
                in_item = false;
            }
            Event::End(TagEnd::List(_)) => {
                lists.pop();
                in_item = !lists.is_empty();
            }
            Event::Start(Tag::Item) => {
                in_item = true;
                item_task = None;
            }
            Event::End(TagEnd::Item) => {
                if !inline.out.trim().is_empty() || item_task.is_some() {
                    flush_item(&mut stack, &mut inline, &lists, &mut item_task);
                }
                if let Some(Some(n)) = lists.last_mut() {
                    *n += 1;
                }
                inline.take();
            }
            Event::TaskListMarker(done) => item_task = Some(done),
            Event::Rule => stack.last_mut().expect("root").push(Block::Rule),
            Event::Start(Tag::Table(al)) => {
                let align = al
                    .iter()
                    .map(|a| match a {
                        Alignment::Right => 1.0,
                        Alignment::Center => 0.5,
                        _ => 0.0,
                    })
                    .collect();
                table = Some((align, Vec::new(), Vec::new(), false));
            }
            Event::Start(Tag::TableHead) => {
                if let Some(t) = &mut table {
                    t.3 = true;
                }
            }
            Event::End(TagEnd::TableHead) => {
                if let Some(t) = &mut table {
                    t.1 = std::mem::take(&mut row);
                    t.3 = false;
                }
            }
            Event::End(TagEnd::TableRow) => {
                if let Some(t) = &mut table {
                    t.2.push(std::mem::take(&mut row));
                }
            }
            Event::End(TagEnd::TableCell) => row.push(inline.take()),
            Event::End(TagEnd::Table) => {
                if let Some((align, head, rows, _)) = table.take() {
                    stack.last_mut().expect("root").push(Block::Table { align, head, rows });
                }
            }
            Event::Html(t) => {
                // A raw HTML block shows as its text.
                inline.out.push_str(&esc(&t));
                if t.ends_with('\n') && !in_item {
                    let m = inline.take();
                    if !m.is_empty() {
                        stack.last_mut().expect("root").push(Block::Paragraph(m));
                    }
                }
            }
            other => inline.push_event(&other),
        }
        if stack.first().map_or(0, Vec::len) >= MAX_BLOCKS {
            break;
        }
    }
    // Unclosed constructs at the end of a streaming text.
    if let Some((lang, body)) = code.take() {
        stack.last_mut().expect("root").push(Block::Code { lang, text: body.trim_end_matches('\n').to_string() });
    }
    let rest = inline.take();
    if !rest.is_empty() {
        stack.last_mut().expect("root").push(Block::Paragraph(rest));
    }
    while stack.len() > 1 {
        let inner = stack.pop().unwrap_or_default();
        stack.last_mut().expect("root").push(Block::Quote(inner));
    }
    stack.pop().unwrap_or_default()
}

/// A wrapping, selectable label showing markup, with links routed to the host.
pub fn markup_label(markup: &str, handle: &NodeHandle) -> gtk::Label {
    let l = gtk::Label::new(None);
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_xalign(0.0);
    crate::widgets::set_selectable(&l, markup.contains("<a "));
    l.set_markup(markup);
    let h = handle.clone();
    l.connect_activate_link(move |_, uri| {
        if let Some(u) = web_url(uri) {
            h.open_url(u);
        }
        glib::Propagation::Stop
    });
    l
}

fn heading_label(level: u8, markup: &str, handle: &NodeHandle) -> gtk::Label {
    let l: gtk::Label = glib::Object::builder().property("accessible-role", gtk::AccessibleRole::Heading).build();
    l.set_wrap(true);
    l.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    l.set_xalign(0.0);
    crate::widgets::set_selectable(&l, markup.contains("<a "));
    l.set_markup(markup);
    l.add_css_class("openui-md-heading");
    l.add_css_class(&format!("openui-md-h{}", level.clamp(1, 4)));
    l.update_property(&[gtk::accessible::Property::Level(level as i32 + 1)]);
    let h = handle.clone();
    l.connect_activate_link(move |_, uri| {
        if let Some(u) = web_url(uri) {
            h.open_url(u);
        }
        glib::Propagation::Stop
    });
    l
}

/// The widget of one block.
pub fn block_widget(b: &Block, handle: &NodeHandle) -> gtk::Widget {
    match b {
        Block::Paragraph(m) => {
            let l = markup_label(m, handle);
            l.add_css_class("openui-md-p");
            l.upcast()
        }
        Block::Heading(level, m) => heading_label(*level, m, handle).upcast(),
        Block::Item { depth, marker, markup, task } => {
            let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            row.add_css_class("openui-md-item");
            row.set_margin_start(4 + *depth as i32 * 22);
            let m = gtk::Label::new(Some(marker));
            m.add_css_class("openui-md-marker");
            m.set_valign(gtk::Align::Start);
            m.set_xalign(1.0);
            m.set_width_chars(if marker.ends_with('.') { 3 } else { 1 });
            if task.is_some() {
                m.update_property(&[gtk::accessible::Property::Label(if *task == Some(true) {
                    "done"
                } else {
                    "not done"
                })]);
            }
            row.append(&m);
            let l = markup_label(markup, handle);
            l.set_hexpand(true);
            row.append(&l);
            row.upcast()
        }
        Block::Quote(inner) => {
            let q = gtk::Box::new(gtk::Orientation::Vertical, 8);
            q.add_css_class("openui-md-quote");
            for b in inner {
                q.append(&block_widget(b, handle));
            }
            q.upcast()
        }
        Block::Code { lang, text } => {
            let l = gtk::Label::new(Some(text));
            l.set_xalign(0.0);
            l.set_yalign(0.0);
            crate::widgets::set_selectable(&l, false);
            l.add_css_class("openui-md-code");
            let sc = gtk::ScrolledWindow::new();
            sc.set_policy(gtk::PolicyType::Automatic, gtk::PolicyType::Never);
            sc.set_propagate_natural_height(true);
            sc.set_child(Some(&l));
            sc.add_css_class("openui-md-codeblock");
            if !lang.is_empty() {
                sc.set_tooltip_text(Some(lang));
            }
            sc.upcast()
        }
        Block::Rule => {
            let s = gtk::Separator::new(gtk::Orientation::Horizontal);
            s.add_css_class("openui-md-rule");
            s.upcast()
        }
        Block::Table { align, head, rows } => {
            let grid = gtk::Grid::new();
            grid.add_css_class("openui-md-table");
            grid.set_column_spacing(0);
            grid.set_row_spacing(0);
            let cols = head.len().max(rows.iter().map(Vec::len).max().unwrap_or(0));
            for c in 0..cols {
                let l = markup_label(head.get(c).map(String::as_str).unwrap_or(""), handle);
                l.add_css_class("openui-md-th");
                l.set_xalign(align.get(c).copied().unwrap_or(0.0));
                l.set_hexpand(true);
                grid.attach(&l, c as i32, 0, 1, 1);
            }
            for (r, row) in rows.iter().enumerate() {
                for c in 0..cols {
                    let l = markup_label(row.get(c).map(String::as_str).unwrap_or(""), handle);
                    l.add_css_class("openui-md-td");
                    l.set_xalign(align.get(c).copied().unwrap_or(0.0));
                    l.set_hexpand(true);
                    grid.attach(&l, c as i32, r as i32 + 1, 1, 1);
                }
            }
            // Cells wrap instead of scrolling sideways, so height-for-width stays exact.
            let sc = gtk::Box::new(gtk::Orientation::Vertical, 0);
            sc.set_overflow(gtk::Overflow::Hidden);
            sc.append(&grid);
            sc.add_css_class("openui-md-table-scroll");
            sc.upcast()
        }
    }
}

/// Spacing above a block (upstream `gapBefore`): more air above headings than below.
fn gap_before(prev: Option<&Block>, b: &Block) -> i32 {
    match (prev, b) {
        (None, _) => 0,
        (Some(Block::Heading(..)), _) => 8,
        (_, Block::Heading(..)) => 22,
        (Some(Block::Item { .. }), Block::Item { .. }) => 6,
        (Some(Block::Paragraph(_)), Block::Item { .. }) => 6,
        _ => 12,
    }
}

struct MdState {
    blocks: RefCell<Vec<Block>>,
}

/// `Markdown` factory.
pub struct MarkdownFactory;

fn text_of(node: &RenderNode) -> String {
    node.prop("text").and_then(PropValue::to_display_text).unwrap_or_default()
}

fn sync(outer: &DataBox, st: &MdState, blocks: Vec<Block>, handle: &NodeHandle) {
    let old = st.blocks.borrow().clone();
    let mut children = Vec::new();
    let mut c = outer.first_child();
    while let Some(w) = c {
        c = w.next_sibling();
        children.push(w);
    }
    for (i, b) in blocks.iter().enumerate() {
        let gap = gap_before(if i == 0 { None } else { blocks.get(i - 1) }, b);
        if i < children.len() && old.get(i) == Some(b) {
            children[i].set_margin_top(gap);
            continue;
        }
        // Same kind of prose block: update the label in place (keeps its selection).
        let same_kind = match (old.get(i), b) {
            (Some(Block::Paragraph(_)), Block::Paragraph(m)) => Some(m),
            (Some(Block::Heading(a, _)), Block::Heading(c, m)) if a == c => Some(m),
            _ => None,
        };
        if i < children.len()
            && let Some(m) = same_kind
            && let Some(l) = children[i].downcast_ref::<gtk::Label>()
        {
            l.set_markup(m);
            l.set_margin_top(gap);
            continue;
        }
        let w = block_widget(b, handle);
        w.set_margin_top(gap);
        if i < children.len() {
            outer.insert_child_after(&w, Some(&children[i]));
            outer.remove(&children[i]);
            children[i] = w;
        } else {
            outer.append(&w);
            children.push(w);
        }
    }
    for w in children.iter().skip(blocks.len()) {
        outer.remove(w);
    }
    *st.blocks.borrow_mut() = blocks;
}

impl ComponentFactory for MarkdownFactory {
    fn create(&self, node: &RenderNode, ctx: &NodeContext) -> gtk::Widget {
        let outer = DataBox::new(gtk::Orientation::Vertical, 0, gtk::AccessibleRole::Group);
        outer.add_css_class("openui-markdown");
        let st = Rc::new(MdState { blocks: RefCell::new(Vec::new()) });
        outer.set_state(st.clone());
        sync(&outer, &st, parse(&text_of(node)), ctx.handle());
        outer.upcast()
    }

    fn update(&self, widget: &gtk::Widget, _old: &RenderNode, new: &RenderNode, ctx: &NodeContext) -> UpdateOutcome {
        let (Some(outer), Some(st)) = (widget.downcast_ref::<DataBox>(), DataBox::state_of::<MdState>(widget)) else {
            return UpdateOutcome::Replace;
        };
        sync(outer, &st, parse(&text_of(new)), ctx.handle());
        UpdateOutcome::Updated
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prose_headings_and_inline_styles() {
        let b = parse("# Title\n\nSome **bold**, *it*, ~~gone~~ and `code`.\n\n##### Deep");
        assert_eq!(b[0], Block::Heading(1, "Title".into()));
        assert_eq!(
            b[1],
            Block::Paragraph(
                "Some <b>bold</b>, <i>it</i>, <s>gone</s> and <span font_family=\"monospace\" background=\"#8080803a\">code</span>."
                    .into()
            )
        );
        assert_eq!(b[2], Block::Heading(4, "Deep".into()), "levels 5-6 render as 4");
    }

    #[test]
    fn everything_is_escaped_and_html_is_text() {
        let b = parse("<script>alert(1)</script>\n\nA <b>tag</b> & <i>more</i>");
        let all = format!("{b:?}");
        assert!(!all.contains("<script>") && all.contains("&lt;script&gt;"), "{all}");
        assert_eq!(b.last(), Some(&Block::Paragraph("A &lt;b&gt;tag&lt;/b&gt; &amp; &lt;i&gt;more&lt;/i&gt;".into())));
        // Markup-looking text inside code spans and blocks stays text.
        let b = parse("`<span color='red'>x</span>`");
        assert!(format!("{b:?}").contains("&lt;span color=&apos;red&apos;&gt;"));
    }

    #[test]
    fn links_only_for_web_urls() {
        let b = parse(
            "[ok](https://example.com/a?b=1&c=2) [js](javascript:alert(1)) [rel](/etc/passwd) ![img](https://x/y.png)",
        );
        let Block::Paragraph(m) = &b[0] else { panic!("{b:?}") };
        assert!(m.contains("<a href=\"https://example.com/a?b=1&amp;c=2\">ok</a>"), "{m}");
        assert!(m.contains(" js ") && !m.contains("javascript"), "{m}");
        assert!(m.contains(" rel ") && !m.contains("passwd"), "{m}");
        assert!(m.contains("<i>[img]</i>") && !m.contains("y.png"), "images are not fetched: {m}");
        assert_eq!(web_url(" http://a.b "), Some("http://a.b"));
        assert_eq!(web_url("https://"), None);
        assert_eq!(web_url("file:///etc"), None);
    }

    #[test]
    fn nested_lists_and_tasks() {
        let b = parse("- one\n  - inner\n- two\n\n3. c\n4. d\n\n- [x] done\n- [ ] todo");
        assert_eq!(b[0], Block::Item { depth: 0, marker: "•".into(), markup: "one".into(), task: None });
        assert_eq!(b[1], Block::Item { depth: 1, marker: "◦".into(), markup: "inner".into(), task: None });
        assert_eq!(b[2], Block::Item { depth: 0, marker: "•".into(), markup: "two".into(), task: None });
        assert_eq!(b[3], Block::Item { depth: 0, marker: "3.".into(), markup: "c".into(), task: None });
        assert_eq!(b[4], Block::Item { depth: 0, marker: "4.".into(), markup: "d".into(), task: None });
        assert_eq!(b[5], Block::Item { depth: 0, marker: "☑".into(), markup: "done".into(), task: Some(true) });
        assert_eq!(b[6], Block::Item { depth: 0, marker: "☐".into(), markup: "todo".into(), task: Some(false) });
    }

    #[test]
    fn quotes_code_rules_tables() {
        let b = parse("> quoted *text*\n\n```rust\nfn main() {}\n```\n\n---\n\n| a | b |\n|:--|--:|\n| 1 | **2** |\n");
        assert_eq!(b[0], Block::Quote(vec![Block::Paragraph("quoted <i>text</i>".into())]));
        assert_eq!(b[1], Block::Code { lang: "rust".into(), text: "fn main() {}".into() });
        assert_eq!(b[2], Block::Rule);
        assert_eq!(
            b[3],
            Block::Table {
                align: vec![0.0, 1.0],
                head: vec!["a".into(), "b".into()],
                rows: vec![vec!["1".into(), "<b>2</b>".into()]]
            }
        );
    }

    #[test]
    fn streaming_partial_fence_is_a_growing_code_block() {
        let b = parse("Intro\n\n```py\nprint(1)\nprin");
        assert_eq!(
            b,
            vec![Block::Paragraph("Intro".into()), Block::Code { lang: "py".into(), text: "print(1)\nprin".into() }]
        );
        let b = parse("Intro\n\n```py\nprint(1)\nprint(2)\n```\nAfter");
        assert_eq!(b.len(), 3);
        // Every prefix of a document parses (no panic) and never loses the finished first block.
        let doc = "# T\n\nPara with [link](https://a.b) and `x`.\n\n- a\n- [ ] b\n\n| h |\n|---|\n| c |\n\n> q\n\n```\ncode\n```\n";
        for end in 0..=doc.len() {
            if doc.is_char_boundary(end) {
                let b = parse(&doc[..end]);
                if end > 4 {
                    assert_eq!(b.first(), Some(&Block::Heading(1, "T".into())), "prefix {end}");
                }
            }
        }
    }

    #[test]
    fn long_documents_are_bounded() {
        let doc = "Line of text with **bold**.\n\n".repeat(5_000);
        let start = std::time::Instant::now();
        let b = parse(&doc);
        assert_eq!(b.len(), MAX_BLOCKS);
        assert!(start.elapsed().as_millis() < 2_000);
        assert_eq!(parse(&"x".repeat(MAX_TEXT + 10)).len(), 1);
        assert_eq!(inline_markup("**a** <b> [l](https://x.y)"), "<b>a</b> &lt;b&gt; <a href=\"https://x.y\">l</a>");
    }
}
