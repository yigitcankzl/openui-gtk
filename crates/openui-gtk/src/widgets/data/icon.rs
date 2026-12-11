//! Lucide icons drawn natively with Cairo: the single icon source of the SDK (`Icon`, `Badge`,
//! `Button`, `IconButton`, `Timer`, the image placeholder and the embed cards). [`LucideIcon`]
//! is a symbolic paintable, so a `gtk::Image` shows it in its CSS color and pixel size.
//!
//! `lucide.txt` is generated from `lucide-static` 0.575.0 (ISC, see `THIRD_PARTY_NOTICES`):
//! one line per icon, `name<TAB>d|d|...` with every element turned into SVG path data
//! (`!` marks a filled element), or `alias<TAB>=name`. Names are matched like upstream's
//! `IconWrapper`: exact, kebab-case candidates, word permutations, then shorter prefixes;
//! anything else draws `circle-dot`.

use std::collections::HashMap;
use std::sync::OnceLock;

use gtk::cairo;
use gtk::prelude::*;

use gtk::subclass::prelude::ObjectSubclassIsExt;
use gtk::{gdk, glib};

use super::paint::set_source;
use super::svg::append_path;
use super::svg_geom::parse_path;

const DATA: &str = include_str!("lucide.txt");
pub const FALLBACK: &str = "circle-dot";

struct Catalog {
    icons: HashMap<&'static str, &'static str>,
    /// Sorted words → name, for permuted names ("pin-map" → "map-pin").
    by_words: HashMap<String, &'static str>,
}

fn sorted_words(name: &str) -> String {
    let mut w: Vec<&str> = name.split('-').filter(|s| !s.is_empty()).collect();
    w.sort_unstable();
    w.join("-")
}

fn catalog() -> &'static Catalog {
    static CATALOG: OnceLock<Catalog> = OnceLock::new();
    CATALOG.get_or_init(|| {
        let mut icons = HashMap::new();
        let mut aliases = Vec::new();
        for line in DATA.lines() {
            let Some((name, body)) = line.split_once('\t') else { continue };
            match body.strip_prefix('=') {
                Some(target) => aliases.push((name, target)),
                None => {
                    icons.insert(name, body);
                }
            }
        }
        for (alias, target) in aliases {
            if let Some(body) = icons.get(target).copied() {
                icons.insert(alias, body);
            }
        }
        let mut names: Vec<&'static str> = icons.keys().copied().collect();
        names.sort_unstable();
        // Later names win a collision, as in upstream's permutation map.
        let by_words = names.iter().map(|n| (sorted_words(n), *n)).collect();
        Catalog { icons, by_words }
    })
}

/// Upstream `toKebabIconCandidates`: "MapPin", "map_pin", "map pin" → "map-pin".
pub fn kebab_candidates(name: &str) -> Vec<String> {
    let mut base = String::new();
    let chars: Vec<char> = name.trim().chars().collect();
    for (i, &c) in chars.iter().enumerate() {
        let prev = i.checked_sub(1).map(|j| chars[j]);
        let next = chars.get(i + 1).copied();
        if c.is_whitespace() || c == '_' {
            if !base.ends_with('-') {
                base.push('-');
            }
            continue;
        }
        if let Some(p) = prev {
            let boundary = (c.is_ascii_uppercase() && (p.is_ascii_lowercase() || p.is_ascii_digit()))
                || (c.is_ascii_uppercase() && p.is_ascii_uppercase() && next.is_some_and(|n| n.is_ascii_lowercase()))
                || (c.is_ascii_digit() && p.is_ascii_alphabetic());
            if boundary && !base.ends_with('-') {
                base.push('-');
            }
        }
        base.push(c.to_ascii_lowercase());
    }
    let digit_split: String = {
        let b: Vec<char> = base.chars().collect();
        let mut s = String::new();
        for (i, &c) in b.iter().enumerate() {
            s.push(c);
            if c.is_ascii_digit() && b.get(i + 1).is_some_and(|n| n.is_ascii_digit()) {
                s.push('-');
            }
        }
        s
    };
    let dims = |sep: &str| {
        let b: Vec<char> = base.chars().collect();
        let mut s = String::new();
        let mut i = 0;
        while i < b.len() {
            if b[i].is_ascii_digit()
                && b.get(i + 1) == Some(&'x')
                && b.get(i + 2) == Some(&'-')
                && b.get(i + 3).is_some_and(|c| c.is_ascii_digit())
            {
                s.push(b[i]);
                s.push_str(sep);
                i += 3;
                continue;
            }
            s.push(b[i]);
            i += 1;
        }
        s
    };
    let mut out = Vec::new();
    for c in [base.clone(), digit_split, dims("x"), dims("-x-")] {
        if !out.contains(&c) {
            out.push(c);
        }
    }
    out
}

/// The catalog name `name` resolves to (`None`: fallback).
pub fn resolve(name: &str) -> Option<&'static str> {
    let cat = catalog();
    let candidates = kebab_candidates(name);
    let exact = std::iter::once(name.to_string()).chain(candidates.iter().cloned());
    for c in exact {
        if let Some((k, _)) = cat.icons.get_key_value(c.as_str()) {
            return Some(k);
        }
        if let Some(k) = cat.by_words.get(&sorted_words(&c)) {
            return Some(k);
        }
    }
    let base = candidates.first().map(String::as_str).unwrap_or(name);
    let parts: Vec<&str> = base.split('-').collect();
    for n in (1..parts.len()).rev() {
        let prefix = parts[..n].join("-");
        if let Some((k, _)) = cat.icons.get_key_value(prefix.as_str()) {
            return Some(k);
        }
        if let Some(k) = cat.by_words.get(&sorted_words(&prefix)) {
            return Some(k);
        }
    }
    None
}

/// Draws icon `name` (already resolved) in a `size` px square at (x, y), Lucide style
/// (24-unit grid, stroke 2, round caps and joins).
pub fn draw(cr: &cairo::Context, name: &str, x: f64, y: f64, size: f64, color: &gtk::gdk::RGBA, stroke: f64) {
    let Some(body) = catalog().icons.get(name).or_else(|| catalog().icons.get(FALLBACK)) else { return };
    let _ = cr.save();
    cr.translate(x, y);
    cr.scale(size / 24.0, size / 24.0);
    set_source(cr, color, 1.0);
    cr.set_line_width(stroke);
    cr.set_line_cap(cairo::LineCap::Round);
    cr.set_line_join(cairo::LineJoin::Round);
    for elem in body.split('|') {
        let (filled, d) = match elem.strip_prefix('!') {
            Some(d) => (true, d),
            None => (false, elem),
        };
        let segs = match parse_path(d) {
            Ok(s) => s,
            Err(_) => continue,
        };
        cr.new_path();
        append_path(cr, &segs);
        if filled {
            let _ = cr.fill_preserve();
        }
        let _ = cr.stroke();
    }
    let _ = cr.restore();
}

mod imp {
    use std::cell::Cell;

    use gtk::subclass::prelude::*;

    use super::*;

    #[derive(Default)]
    pub struct LucideIcon {
        pub name: Cell<&'static str>,
        pub matched: Cell<bool>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for LucideIcon {
        const NAME: &'static str = "OpenUiLucideIcon";
        type Type = super::LucideIcon;
        type Interfaces = (gdk::Paintable, gtk::SymbolicPaintable);
    }

    impl ObjectImpl for LucideIcon {}

    impl PaintableImpl for LucideIcon {
        fn flags(&self) -> gdk::PaintableFlags {
            gdk::PaintableFlags::STATIC_CONTENTS | gdk::PaintableFlags::STATIC_SIZE
        }

        fn snapshot(&self, snapshot: &gdk::Snapshot, width: f64, height: f64) {
            self.paint(snapshot, width, height, &gdk::RGBA::BLACK);
        }
    }

    impl SymbolicPaintableImpl for LucideIcon {
        fn snapshot_symbolic(&self, snapshot: &gdk::Snapshot, width: f64, height: f64, colors: &[gdk::RGBA]) {
            self.paint(snapshot, width, height, colors.first().unwrap_or(&gdk::RGBA::BLACK));
        }
    }

    impl LucideIcon {
        fn paint(&self, snapshot: &gdk::Snapshot, width: f64, height: f64, color: &gdk::RGBA) {
            let Some(snapshot) = snapshot.downcast_ref::<gtk::Snapshot>() else { return };
            let size = width.min(height);
            if size <= 0.0 {
                return;
            }
            let rect = gtk::graphene::Rect::new(0.0, 0.0, width as f32, height as f32);
            let cr = snapshot.append_cairo(&rect);
            draw(&cr, self.name.get(), (width - size) / 2.0, (height - size) / 2.0, size, color, 2.0);
        }
    }
}

glib::wrapper! {
    /// A Lucide icon as a symbolic paintable: `gtk::Image` and buttons draw it in their CSS
    /// color at their pixel size, like a symbolic theme icon (no icon files involved).
    pub struct LucideIcon(ObjectSubclass<imp::LucideIcon>)
        @implements gdk::Paintable, gtk::SymbolicPaintable;
}

impl LucideIcon {
    /// The icon for a model-written name; unknown names give `circle-dot` (`matched` false).
    pub fn new(name: &str) -> Self {
        let resolved = if name.trim().is_empty() { None } else { resolve(name) };
        let icon: Self = glib::Object::new();
        icon.imp().name.set(resolved.unwrap_or(FALLBACK));
        icon.imp().matched.set(resolved.is_some());
        icon
    }

    pub fn name(&self) -> &'static str {
        self.imp().name.get()
    }

    pub fn matched(&self) -> bool {
        self.imp().matched.get()
    }
}

/// Shows Lucide icon `name` in `img` (the fallback glyph for unknown names); `None` or an
/// empty name clears it. Keeps the paintable when the resolved icon is unchanged.
pub fn set_image(img: &gtk::Image, name: Option<&str>) {
    let Some(name) = name.filter(|n| !n.trim().is_empty()) else {
        img.clear();
        return;
    };
    let icon = LucideIcon::new(name);
    let same = img.paintable().and_downcast::<LucideIcon>().is_some_and(|p| p.name() == icon.name());
    if !same {
        img.set_paintable(Some(&icon));
    }
}

/// Like [`set_image`] but only for names that resolve (buttons show text otherwise).
/// Returns whether an icon is shown.
pub fn set_image_if_known(img: &gtk::Image, name: Option<&str>) -> bool {
    let known = name.and_then(resolve).is_some();
    set_image(img, if known { name } else { None });
    known
}

/// Test hook: the Lucide icon an image (or the first image inside a widget) shows, and
/// whether the requested name matched.
pub fn info(widget: &gtk::Widget) -> Option<(&'static str, bool)> {
    if let Some(img) = widget.downcast_ref::<gtk::Image>() {
        let p = img.paintable().and_downcast::<LucideIcon>()?;
        return Some((p.name(), p.matched()));
    }
    let mut c = widget.first_child();
    while let Some(w) = c {
        if let Some(found) = info(&w) {
            return Some(found);
        }
        c = w.next_sibling();
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_loads_with_aliases() {
        let c = catalog();
        assert!(c.icons.len() > 1900, "{}", c.icons.len());
        for d in c.icons.values() {
            for e in d.split('|') {
                assert!(parse_path(e.trim_start_matches('!')).is_ok(), "{e}");
            }
        }
        assert_eq!(c.icons.get("play-circle"), c.icons.get("circle-play"));
    }

    #[test]
    fn names_resolve_like_upstream() {
        assert_eq!(kebab_candidates("MapPin")[0], "map-pin");
        assert_eq!(kebab_candidates("map_pin")[0], "map-pin");
        assert_eq!(kebab_candidates("map pin")[0], "map-pin");
        assert_eq!(kebab_candidates("ArrowUp10"), vec!["arrow-up-10", "arrow-up-1-0"]);
        assert!(kebab_candidates("Grid2x2").contains(&"grid-2x2".to_string()));
        assert_eq!(resolve("map-pin"), Some("map-pin"));
        assert_eq!(resolve("MapPin"), Some("map-pin"));
        assert_eq!(resolve("pin-map"), Some("map-pin"));
        // Exact names beat permutations.
        assert_eq!(resolve("arrow-down-up"), Some("arrow-down-up"));
        // Unknown suffixes fall back to the longest known prefix.
        assert_eq!(resolve("calendar-super-special"), Some("calendar"));
        assert_eq!(resolve("definitely-not-an-icon"), None);
    }
}
