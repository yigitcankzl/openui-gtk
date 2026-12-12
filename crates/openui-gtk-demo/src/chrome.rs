//! Workbench chrome CSS (host shell only; the generated surface is styled by the SDK theme).
//! Colors come from libadwaita's named colors, so light, dark and high contrast follow the
//! desktop. In light and dark the named colors are re-pointed at the SDK's design tokens (warm
//! stone neutrals, iris accent; `docs/DESIGN.md`) so the shell and the generated surface read
//! as one product; high contrast keeps libadwaita's own colors.

pub const CSS: &str = "
.wb-left { background-color: @sidebar_bg_color; }
.wb-section-header { padding: 10px 12px 6px 14px; }
.wb-source-frame { margin: 0 10px; border-radius: 10px; background-color: @view_bg_color; border: 1px solid @borders; }
.wb-source { font-size: 0.86em; background-color: transparent; }
.wb-stream-box { padding: 10px 14px 12px 14px; }
.wb-driver { padding: 12px 10px 4px 10px; }
.wb-center { background-color: @window_bg_color; }
.wb-surface-header { padding: 10px 18px; border-bottom: 1px solid @borders; background-color: @headerbar_bg_color; }
.wb-surface { margin: 22px 18px 36px 18px; border-radius: 20px; border: 1px solid alpha(currentColor, 0.08);
  box-shadow: 0 1px 2px alpha(black, 0.05), 0 12px 32px -10px alpha(black, 0.14); }
.wb-surface > .openui-view { padding: 28px; border-radius: 20px; }
.wb-inspector { background-color: @sidebar_bg_color; border-left: 1px solid @borders; }
.wb-inspector-header { padding: 10px 10px 6px 12px; }
.wb-list { background-color: transparent; }
.wb-list > row { border-radius: 10px; margin: 1px 6px; }
.wb-detail { padding: 10px 12px 12px 12px; font-size: 0.9em; }
.wb-node-name { font-weight: 600; }
.wb-mono { font-family: monospace; }
.wb-metric { font-weight: 600; }
.wb-state-json { font-size: 0.86em; background-color: transparent; }
.wb-statusbar { padding: 5px 12px; border-top: 1px solid @borders; background-color: @headerbar_bg_color; }
.wb-pill { font-size: 0.78em; font-weight: 700; padding: 1px 8px; border-radius: 999px; }
.wb-created { background-color: alpha(@success_color, 0.18); color: @success_color; }
.wb-updated { background-color: alpha(@accent_color, 0.18); color: @accent_color; }
.wb-reused { background-color: alpha(currentColor, 0.10); }
.wb-replaced { background-color: alpha(@warning_color, 0.22); color: @warning_color; }
.wb-state-idle { background-color: alpha(currentColor, 0.10); }
.wb-state-streaming { background-color: alpha(@accent_color, 0.18); color: @accent_color; }
.wb-state-paused { background-color: alpha(@warning_color, 0.22); color: @warning_color; }
.wb-state-done { background-color: alpha(@success_color, 0.18); color: @success_color; }
.wb-state-failed { background-color: alpha(@error_color, 0.18); color: @error_color; }
.wb-provenance { font-size: 0.8em; font-weight: 700; padding: 2px 10px; border-radius: 999px; }
.wb-provenance-authored { background-color: alpha(@warning_color, 0.20); color: @warning_color; }
.wb-provenance-live { background-color: alpha(@success_color, 0.18); color: @success_color; }
.wb-highlight { outline: 2px solid @accent_color; outline-offset: 2px; border-radius: 6px; }
.wb-problems.error { color: @error_color; }
.wb-recording-list { background-color: transparent; }
.wb-controls { padding: 6px 10px 8px 10px; }
.wb-prompt { border-radius: 10px; border: 1px solid @borders; background-color: @view_bg_color; }
.wb-prompt text { background-color: transparent; }
.gallery-page .openui-view { background-color: transparent; }
.gallery-frame { border: 1px solid alpha(currentColor, 0.09); border-radius: 18px; }
.gallery-example { padding: 22px; border-radius: 18px; }
";

/// libadwaita named colors re-pointed at the SDK tokens (light).
const LIGHT: &str = "
@define-color accent_bg_color #5b3fd6;
@define-color accent_color #5133c9;
@define-color accent_fg_color #ffffff;
@define-color window_bg_color #f6f5f2;
@define-color view_bg_color #ffffff;
@define-color headerbar_bg_color #f6f5f2;
@define-color headerbar_backdrop_color #f6f5f2;
@define-color sidebar_bg_color #efede8;
@define-color sidebar_backdrop_color #efede8;
@define-color card_bg_color #ffffff;
@define-color popover_bg_color #ffffff;
@define-color dialog_bg_color #f6f5f2;
";

/// libadwaita named colors re-pointed at the SDK tokens (dark).
const DARK: &str = "
@define-color accent_bg_color #6d52e6;
@define-color accent_color #b4a5ff;
@define-color accent_fg_color #ffffff;
@define-color window_bg_color #151412;
@define-color view_bg_color #1f1d1a;
@define-color headerbar_bg_color #1b1a17;
@define-color headerbar_backdrop_color #1b1a17;
@define-color sidebar_bg_color #1b1a17;
@define-color sidebar_backdrop_color #1b1a17;
@define-color card_bg_color #1f1d1a;
@define-color popover_bg_color #26241f;
@define-color dialog_bg_color #1f1d1a;
";

pub fn install() {
    let Some(display) = gtk::gdk::Display::default() else { return };
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    gtk::style_context_add_provider_for_display(&display, &provider, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    // Named colors follow the style manager (light, dark; nothing in high contrast).
    let colors = gtk::CssProvider::new();
    gtk::style_context_add_provider_for_display(&display, &colors, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1);
    let sm = adw::StyleManager::default();
    let apply = move |sm: &adw::StyleManager| {
        let css = if sm.is_high_contrast() {
            ""
        } else if sm.is_dark() {
            DARK
        } else {
            LIGHT
        };
        colors.load_from_string(css);
    };
    apply(&sm);
    let apply = std::rc::Rc::new(apply);
    let a = apply.clone();
    sm.connect_dark_notify(move |sm| a(sm));
    sm.connect_high_contrast_notify(move |sm| apply(sm));
}
