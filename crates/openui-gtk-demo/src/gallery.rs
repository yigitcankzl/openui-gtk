//! The component gallery, generated from the pinned Intelligent UI spec.
//!
//! Every page is built from the spec (group, signature and description of a component) and
//! from the example programs in `crates/openui-gtk-demo/gallery/<Component>.oui`. Nothing on a
//! page is a hand-made stand-in: the page header and every example are OpenUI Lang programs
//! rendered by their own [`OpenUiView`] through the real renderer path. The only native chrome
//! is the frame around each example.
//!
//! Example file format: a line `--- <kind>: <title>` starts an example (kind is `normal`,
//! `optional`, `edge` or `nested`); the lines until the next marker are its program.

use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, Theme, ViewOptions};

/// Components with a gallery page, and their example programs.
pub const PAGES: &[(&str, &str)] = &[
    ("Col", include_str!("../gallery/Col.oui")),
    ("Row", include_str!("../gallery/Row.oui")),
    ("Box", include_str!("../gallery/Box.oui")),
    ("Grid", include_str!("../gallery/Grid.oui")),
    ("Card", include_str!("../gallery/Card.oui")),
    ("Carousel", include_str!("../gallery/Carousel.oui")),
    ("Popover", include_str!("../gallery/Popover.oui")),
    ("Divider", include_str!("../gallery/Divider.oui")),
    ("Spacer", include_str!("../gallery/Spacer.oui")),
    ("Title", include_str!("../gallery/Title.oui")),
    ("Text", include_str!("../gallery/Text.oui")),
    ("Caption", include_str!("../gallery/Caption.oui")),
    ("Label", include_str!("../gallery/Label.oui")),
    ("Badge", include_str!("../gallery/Badge.oui")),
    ("Link", include_str!("../gallery/Link.oui")),
    ("List", include_str!("../gallery/List.oui")),
    ("ListItem", include_str!("../gallery/ListItem.oui")),
    ("Quote", include_str!("../gallery/Quote.oui")),
    ("Code", include_str!("../gallery/Code.oui")),
    ("Icon", include_str!("../gallery/Icon.oui")),
];

#[derive(Clone, Debug)]
pub struct Example {
    pub kind: String,
    pub title: String,
    pub source: String,
}

pub fn parse_examples(text: &str) -> Vec<Example> {
    let mut out: Vec<Example> = Vec::new();
    for line in text.lines() {
        if let Some(head) = line.strip_prefix("--- ") {
            let (kind, title) = head.split_once(':').unwrap_or((head, ""));
            out.push(Example { kind: kind.trim().into(), title: title.trim().into(), source: String::new() });
        } else if let Some(ex) = out.last_mut() {
            ex.source.push_str(line);
            ex.source.push('\n');
        }
    }
    out
}

/// A string as an OpenUI Lang string literal.
fn lit(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// The page header program, generated from the component's spec entry.
pub fn header_program(library: &Library, component: &str) -> String {
    let spec = library.spec();
    let meta = &spec["components"][component];
    let group = spec["componentGroups"]
        .as_array()
        .and_then(|gs| gs.iter().find(|g| g["components"].as_array().is_some_and(|c| c.iter().any(|n| n == component))))
        .and_then(|g| g["name"].as_str())
        .unwrap_or("Components");
    format!(
        "root = Col([Caption({}), Title({}, \"2xl\"), Text({}, \"md\", \"muted\"), Text({}, \"sm\")], 2)\n",
        lit(&group.to_uppercase()),
        lit(component),
        lit(meta["description"].as_str().unwrap_or("")),
        lit(&format!("`{}`", meta["signature"].as_str().unwrap_or(""))),
    )
}

fn example_header_program(ex: &Example) -> String {
    let tone = match ex.kind.as_str() {
        "normal" => "info",
        "optional" => "purple",
        "edge" => "warning",
        "nested" => "success",
        _ => "neutral",
    };
    format!("root = Row([Badge({}, \"{tone}\"), Text({}, \"sm\", \"muted\")], 2)\n", lit(&ex.kind), lit(&ex.title))
}

/// A view rendering `source` with `theme`.
pub fn view_for(library: &Library, source: &str, theme: Theme) -> OpenUiView {
    let view = OpenUiView::new(library.clone(), ViewOptions::default());
    let _ = view.set_theme(theme);
    if let Err(e) = view.set_program(source) {
        eprintln!("gallery: program rejected: {e}");
    }
    view.flush();
    view
}

/// One gallery page: the spec header and every example. Returns the page and its views.
pub fn page(library: &Library, component: &str, theme: Theme) -> (gtk::Widget, Vec<OpenUiView>) {
    let text = PAGES.iter().find(|(c, _)| *c == component).map_or("", |(_, t)| t);
    let page = gtk::Box::new(gtk::Orientation::Vertical, 18);
    page.add_css_class("gallery-page");
    page.set_margin_top(28);
    page.set_margin_bottom(36);
    page.set_margin_start(28);
    page.set_margin_end(28);
    let mut views = Vec::new();
    let header = view_for(library, &header_program(library, component), theme);
    page.append(&header.widget());
    views.push(header);
    for ex in parse_examples(text) {
        let block = gtk::Box::new(gtk::Orientation::Vertical, 8);
        let head = view_for(library, &example_header_program(&ex), theme);
        block.append(&head.widget());
        views.push(head);
        let frame = gtk::Box::new(gtk::Orientation::Vertical, 0);
        frame.add_css_class("gallery-frame");
        let view = view_for(library, &ex.source, theme);
        let w = view.widget();
        w.add_css_class("gallery-example");
        frame.append(&w);
        block.append(&frame);
        views.push(view);
        page.append(&block);
    }
    (page.upcast(), views)
}

/// Demo chrome CSS (the frame around examples). The views here sit on the window's own
/// background, whose color the demo keeps in step with the view theme.
pub const CHROME_CSS: &str = "
.gallery-page .openui-view { background-color: transparent; }
.gallery-frame { border: 1px solid alpha(currentColor, 0.12); border-radius: 12px; }
.gallery-example { padding: 20px; border-radius: 12px; }
";

pub fn install_chrome_css() {
    if let Some(display) = gtk::gdk::Display::default() {
        let provider = gtk::CssProvider::new();
        provider.load_from_string(CHROME_CSS);
        gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    }
}
