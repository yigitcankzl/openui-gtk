//! Semantic styling. All CSS comes from this module (never from the model), is scoped to
//! `.openui-view`, and is installed once per display at application priority, so it cannot
//! restyle the host application's own widgets.

use std::cell::Cell;

use gtk::prelude::*;

/// The color scheme a view renders with.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
pub enum Theme {
    /// Follow the host / system preference.
    #[default]
    System,
    Light,
    Dark,
    /// Reserved; returns [`crate::ErrorKind::NotImplemented`] until M1.
    HighContrast,
}

const BASE_CSS: &str = "
.openui-view .openui-card { border: 1px solid alpha(currentColor, 0.15); border-radius: 12px; padding: 12px; }
.openui-view .openui-title { font-weight: 600; font-size: 1.2em; }
.openui-view .openui-unknown { color: #b54708; font-style: italic; }
";

thread_local! {
    static INSTALLED: Cell<bool> = const { Cell::new(false) };
}

/// Installs the scoped base stylesheet on the default display (idempotent).
pub(crate) fn ensure_css() {
    if INSTALLED.with(Cell::get) {
        return;
    }
    let Some(display) = gtk::gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(BASE_CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    INSTALLED.with(|i| i.set(true));
}

/// Applies the theme's CSS classes to a view's root container.
pub(crate) fn apply(container: &gtk::Widget, theme: Theme) {
    container.remove_css_class("openui-light");
    container.remove_css_class("openui-dark");
    match theme {
        Theme::Light => container.add_css_class("openui-light"),
        Theme::Dark => container.add_css_class("openui-dark"),
        Theme::System => {
            if system_prefers_dark() {
                container.add_css_class("openui-dark");
            }
        }
        Theme::HighContrast => {}
    }
}

/// With the `adwaita` feature and an initialized libadwaita, `System` follows Adwaita's
/// style manager (read when the theme is applied; live following lands in M1).
#[cfg(feature = "adwaita")]
fn system_prefers_dark() -> bool {
    adw::is_initialized() && adw::StyleManager::default().is_dark()
}

#[cfg(not(feature = "adwaita"))]
fn system_prefers_dark() -> bool {
    false
}
