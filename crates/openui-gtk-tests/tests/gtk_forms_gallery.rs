//! Forms gallery: every form control on one libadwaita-styled page, captured in light and dark
//! under Xvfb to `artifacts/screenshots/forms/`. The page shows filled, empty (placeholder),
//! required, error (after a refused send), disabled and selected states. Layout gaps and
//! paddings are in the library's 4 px steps.

#[path = "common/mod.rs"]
mod common;

use std::time::Duration;

use common::*;
use gtk::prelude::*;
use openui_gtk::{Library, OpenUiView, Theme, ViewOptions};
use serde_json::json;

const PAGE: &str = r#"$name = "Ada Lovelace"
$email = "ada@"
$bio = ""
$plan = "pro"
$start = "2028-02-29"
$agree = false
$view = "week"
$size = "m"
$tier = "team"
$volume = 65
$budget = 1200
$notify = true
$left = 300
root = Row([left, right], 5, "start")
left = Col([account, timer], 5)
right = Col([prefs, actions], 5)
account = Card([Title("Create account", "md"), form], "outline", 3, 5)
form = Form([name, email, bio, Row([plan, start], 3), agree, Row([send, cancel], 2)])
name = Input($name, "Full name", "text", "Your name", {required: true})
email = Input($email, "Email", "text", "you@example.com", {required: true, email: true})
bio = TextArea($bio, "About you", "A sentence or two", 3, {maxLength: 280})
plan = Select($plan, [{value: "free", label: "Free"}, {value: "pro", label: "Pro"}, {value: "team", label: "Team"}], "Plan")
start = DatePicker($start, "Start date", "2028-01-01", "2028-12-31")
agree = Checkbox($agree, "I agree to the terms", false, {required: true})
send = Button("Create account", @ToAssistant("Create account"), "solid", "primary", "md", "send")
cancel = Button("Cancel", @Reset($name, $email), "ghost")
prefs = Card([Title("Preferences", "md"), seg, sizes, tiers, vol, budget, notify], "outline", 4, 5)
seg = SegmentedControl($view, [{value: "day", label: "Day"}, {value: "week", label: "Week"}, {value: "month", label: "Month"}], true)
sizes = RadioGroup($size, [{value: "s", label: "Small"}, {value: "m", label: "Medium"}, {value: "l", label: "Large"}], "Text size", "pills")
tiers = RadioGroup($tier, [{value: "solo", label: "Solo", description: "One person, local history"}, {value: "team", label: "Team", description: "Shared projects and review"}], "Workspace", "cards")
vol = Slider($volume, 0, 100, 5, "Volume", "%", [{value: 0, label: "Mute"}, {value: 100, label: "Max"}])
budget = Slider($budget, 0, 5000, 100, "Monthly budget", "$")
notify = Checkbox($notify, "Email me a weekly summary")
timer = Card([Title("Focus timer", "md"), Timer($left, "Deep work")], "outline", 3, 5)
actions = Card([Title("Actions", "md"), buttons], "outline", 3, 5)
buttons = Col([Row([Button("Save", null, "solid", "success", "sm", "check"), Button("Outline", null, "outline"), Button("Soft", null, "soft"), Button("Delete", null, "soft", "danger", "sm", "trash-2"), Button("Off", null, "solid", null, null, null, true)], 2, "center", "start", true), Row([IconButton("plus", @Set($left, $left + 60), "Add a minute"), IconButton("settings", @Set($left, 300), "Settings", "ghost"), IconButton("heart", @Set($left, 0), "Like", "solid"), Pressable([Title("12", "md"), Text("open tasks", "sm")], @Set($view, "day"), true, 3, "info", "lg"), Pressable([Title("3", "md"), Text("reviews", "sm")], @Set($view, "month"), false, 3, "rgb(253, 230, 138)", 20)], 3, "center")], 3)
"#;

fn main() {
    init_gtk();
    // Deterministic renders: no motion under test (the motion suite turns it on).
    openui_gtk::set_default_motion(false);
    adw::init().expect("libadwaita init");
    let mut r = Report::new("gtk-forms-gallery");
    let window = gtk::Window::builder().title("OpenUI forms").default_width(780).default_height(1000).build();
    let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
    let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
    page.set_margin_top(24);
    page.set_margin_bottom(24);
    page.set_margin_start(24);
    page.set_margin_end(24);
    page.append(&view.widget());
    scroller.set_child(Some(&page));
    let header = gtk::HeaderBar::new();
    window.set_titlebar(Some(&header));
    window.set_child(Some(&scroller));
    view.set_program(PAGE).unwrap();
    window.present();
    pump_for(Duration::from_millis(300));

    // The error state: a send that the form's rules refuse (bad email, terms not accepted).
    let key = key_of(&view, "send").unwrap();
    view.widget_for_key(&key).unwrap().downcast::<gtk::Button>().unwrap().emit_clicked();
    pump();
    let errors: Vec<String> = ["email", "agree"]
        .iter()
        .filter_map(|id| widget_of(&view, id))
        .filter_map(|w| {
            w.last_child().and_downcast::<gtk::Label>().filter(|l| l.is_visible()).map(|l| l.text().to_string())
        })
        .collect();
    r.check("gallery shows the refused send's errors", errors.len() == 2, format!("{errors:?}"));
    // Nothing focused, so no focus ring decides the look.
    GtkWindowExt::set_focus(&window, None::<&gtk::Widget>);

    let style = adw::StyleManager::default();
    for (scheme, theme, file) in [
        (adw::ColorScheme::ForceLight, Theme::Light, "artifacts/screenshots/forms/gallery-light.png"),
        (adw::ColorScheme::ForceDark, Theme::Dark, "artifacts/screenshots/forms/gallery-dark.png"),
    ] {
        style.set_color_scheme(scheme);
        view.set_theme(theme).unwrap();
        pump_for(Duration::from_millis(300));
        r.check(&format!("captured {file}"), capture(&window, file), "");
    }
    window.close();
    pump();
    r.finish(json!({"theme": "libadwaita", "files": ["artifacts/screenshots/forms/gallery-light.png", "artifacts/screenshots/forms/gallery-dark.png"]}));
}
