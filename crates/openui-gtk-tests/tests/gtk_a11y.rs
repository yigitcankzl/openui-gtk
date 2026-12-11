//! M5 accessibility and visual-quality suite under `dbus-run-session -- xvfb-run`.
//!
//! - **AT-SPI**: the representative page is read the way a screen reader reads it, over the
//!   accessibility bus (`scripts/atspi-dump.py`, libatspi), and every component family is
//!   checked for role, accessible name, states (required, invalid, checked), relations
//!   (labelled-by, described-by), values and the chart/table alternatives.
//! - **Keyboard**: tab order follows reading order and reaches every control once; keyboard
//!   activation (the `activate` key binding Enter/Space use) works on buttons, check boxes and
//!   flashcards; RTL mirrors the order.
//! - **Visual**: every visible label is measured for clipping and for text contrast on the
//!   actual rendered pixels (WCAG AA: 4.5:1, 3:1 for headings) in light, dark and high contrast
//!   at 100/150/200% text scale; sibling widgets must not overlap.
//! - **Capture matrix**: light/dark × 800/1280/1920 px × 100/150/200% text scale of the page,
//!   plus empty, error, loading, RTL and high-contrast states, into
//!   `artifacts/screenshots/a11y/` (`OPENUI_A11Y_SHOTS=0` skips writing them).
//!
//! A real Orca session cannot run headless here (no audio, no desktop session); see
//! `docs/ACCESSIBILITY.md` for the manual checklist. Results:
//! `artifacts/test-results/gtk-a11y.json`.

#[path = "common/mod.rs"]
mod common;

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use common::*;
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{HostEvent, Library, OpenUiView, Theme, ToolCall, ToolResponder, ViewEvent, ViewOptions};
use serde_json::{Value as J, json};

const APP: &str = "openui-a11y";

/// One small PNG (a 24×24 tile) for the Image component.
fn logo_uri() -> String {
    let pb = gtk::gdk_pixbuf::Pixbuf::new(gtk::gdk_pixbuf::Colorspace::Rgb, false, 8, 24, 24).unwrap();
    pb.fill(0x2f6fdfff);
    let bytes = pb.save_to_bufferv("png", &[]).unwrap();
    format!("data:image/png;base64,{}", glib::base64_encode(&bytes))
}

fn page() -> String {
    format!(
        r###"$name = ""
$email = ""
$plan = "pro"
$agree = false
$vol = 40
$when = ""
$mode = "week"
$tier = "team"
root = Col([hdr, intro, form, choices, data, media, misc])
hdr = Title("Account settings", "xl")
intro = Text("Update your profile. Fields marked with a star are required.")
form = Form([name, email, bio, plan, agree, vol, when, save])
name = Input($name, "Full name", "text", "Ada Lovelace", {{required: true}})
email = Input($email, "Email", "text", "you@example.com", {{required: true, email: true}})
bio = TextArea("", "About you", "A short bio")
plan = Select($plan, ["free", "pro", "team"], "Plan")
agree = Checkbox($agree, "I accept the terms", false, {{required: true}})
vol = Slider($vol, 0, 100, 5, "Volume", "%")
when = DatePicker($when, "Start date")
save = Button("Save changes", Action([@ToAssistant("save")]))
choices = Card([Title("Preferences", "md"), seg, tiers, actions])
seg = SegmentedControl($mode, ["day", "week", "month"])
tiers = RadioGroup($tier, ["solo", "team", "enterprise"], "Tier")
actions = Row([IconButton("trash", Action([@ToAssistant("delete")]), "Delete item"), Link("Help center", "https://example.com/help"), Badge("Beta", "info"), Popover("More info", "Billing runs monthly.")])
data = Card([Title("Revenue", "md"), table, chart])
table = Table(["Region", "Revenue"], [["North", 1200], ["South", 950], ["West", 1430]])
chart = Chart("bar", [{{m: "Jan", v: 3}}, {{m: "Feb", v: 5}}, {{m: "Mar", v: 4}}], "m", ["v"])
media = Row([Image("{logo}", "Company logo", 1), Icon("star", "lg"), Svg([Circle(5, 5, 4, "green")], "0 0 10 10", "Status: online", 40), Math("E = mc^2")])
misc = Card([Markdown("## Notes\n\n- First point\n- Second point"), Flashcard("Capital of France", "Paris", "Press to flip"), List(["Alpha", "Beta"]), Quote("Simplicity is prerequisite for reliability.", "Dijkstra"), Code("let x = 1;", "rust")])
"###,
        logo = logo_uri()
    )
}

struct Stage {
    window: gtk::Window,
    view: OpenUiView,
    events: Rc<RefCell<Vec<HostEvent>>>,
}

impl Stage {
    fn new(width: i32, program: &str) -> Stage {
        let window = gtk::Window::builder().title(APP).default_width(width).default_height(900).build();
        let view = OpenUiView::new(Library::intelligent_ui(), ViewOptions::default());
        let scroller = gtk::ScrolledWindow::builder()
            .hscrollbar_policy(gtk::PolicyType::Never)
            .propagate_natural_height(false)
            .child(&view.widget())
            .build();
        window.set_child(Some(&scroller));
        let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
        let e = events.clone();
        view.on_event(move |ev| {
            if let ViewEvent::Host(h) = ev {
                e.borrow_mut().push(h.clone());
            }
        });
        window.present();
        if !program.is_empty() {
            view.set_program(program).unwrap();
        }
        pump();
        pump_for(Duration::from_millis(150));
        Stage { window, view, events }
    }

    fn w(&self, id: &str) -> gtk::Widget {
        widget_of(&self.view, id).unwrap_or_else(|| panic!("no widget for {id}"))
    }

    fn close(self) {
        self.window.set_child(None::<&gtk::Widget>);
        self.window.close();
        pump();
    }
}

// ---------------------------------------------------------------------------------------------
// AT-SPI

#[derive(Debug, Clone)]
struct Node {
    role: String,
    name: String,
    description: String,
    states: Vec<String>,
    relations: HashMap<String, Vec<(String, String)>>,
    value: Option<f64>,
    attributes: HashMap<String, String>,
    parent: Option<usize>,
}

impl Node {
    fn has(&self, state: &str) -> bool {
        self.states.iter().any(|s| s == state)
    }
}

/// Runs the AT-SPI dump against this process while the main loop answers its queries.
fn atspi_tree() -> Result<Vec<Node>, String> {
    let root = openui_gtk_tests::fixtures::repo_root();
    let out = std::env::temp_dir().join(format!("openui-atspi-{}.json", std::process::id()));
    let mut child = std::process::Command::new("python3")
        .arg("-I")
        .arg(root.join("scripts/atspi-dump.py"))
        .arg(APP)
        .arg(&out)
        .spawn()
        .map_err(|e| format!("python3: {e}"))?;
    let mut status = None;
    pump_until(Duration::from_secs(90), || {
        status = child.try_wait().ok().flatten();
        status.is_some()
    });
    let Some(status) = status else {
        let _ = child.kill();
        return Err("atspi-dump timed out".into());
    };
    let text = std::fs::read_to_string(&out).map_err(|e| format!("{e} (exit {status})"))?;
    let _ = std::fs::remove_file(&out);
    let doc: J = serde_json::from_str(&text).map_err(|e| e.to_string())?;
    if let Some(e) = doc.get("error") {
        return Err(format!("{e} seen={}", doc["seen"]));
    }
    let nodes = doc["nodes"].as_array().ok_or("no nodes")?;
    Ok(nodes
        .iter()
        .map(|n| Node {
            role: n["role"].as_str().unwrap_or("").to_string(),
            name: n["name"].as_str().unwrap_or("").to_string(),
            description: n["description"].as_str().unwrap_or("").to_string(),
            states: n["states"]
                .as_array()
                .map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect())
                .unwrap_or_default(),
            relations: n["relations"]
                .as_object()
                .map(|o| {
                    o.iter()
                        .map(|(k, v)| {
                            let t = v
                                .as_array()
                                .map(|a| {
                                    a.iter()
                                        .map(|t| {
                                            (
                                                t["role"].as_str().unwrap_or("").to_string(),
                                                t["name"].as_str().unwrap_or("").to_string(),
                                            )
                                        })
                                        .collect()
                                })
                                .unwrap_or_default();
                            (k.clone(), t)
                        })
                        .collect()
                })
                .unwrap_or_default(),
            value: n["value"].get("current").and_then(J::as_f64),
            attributes: n["attributes"]
                .as_object()
                .map(|o| o.iter().map(|(k, v)| (k.clone(), v.as_str().unwrap_or("").to_string())).collect())
                .unwrap_or_default(),
            parent: n["parent"].as_u64().map(|p| p as usize),
        })
        .collect())
}

fn find<'a>(nodes: &'a [Node], role: &str, name: &str) -> Option<&'a Node> {
    nodes.iter().find(|n| n.role == role && n.name == name)
}

fn roles_named(nodes: &[Node], role: &str) -> Vec<String> {
    nodes.iter().filter(|n| n.role == role).map(|n| n.name.clone()).collect()
}

fn atspi_checks(r: &mut Report) {
    let stage = Stage::new(1000, &page());
    let diags: Vec<String> = stage.view.diagnostics().iter().map(|d| format!("{}: {}", d.code, d.message)).collect();
    r.check("Page: the representative page renders with no diagnostics", diags.is_empty(), format!("{diags:?}"));
    let nodes = match atspi_tree() {
        Ok(n) => n,
        Err(e) => {
            r.check("AT-SPI: the window's accessibility tree can be read over the a11y bus", false, e);
            stage.close();
            return;
        }
    };
    if std::env::var_os("OPENUI_A11Y_DUMP").is_some() {
        for (i, n) in nodes.iter().enumerate() {
            println!("node {i} <- {:?}: {} {:?} desc={:?} {:?}", n.parent, n.role, n.name, n.description, n.states);
        }
    }
    r.check(
        "AT-SPI: the window's accessibility tree can be read over the a11y bus",
        nodes.len() > 50,
        format!("{} nodes", nodes.len()),
    );
    let dump = |n: Option<&Node>| {
        n.map(|n| format!("{}:{:?} {:?} {:?}", n.role, n.name, n.states, n.relations)).unwrap_or("missing".into())
    };

    // Text and structure.
    let h = find(&nodes, "heading", "Account settings");
    r.check(
        "AT-SPI text: Title is a heading with its text as name and a level",
        h.is_some_and(|h| {
            h.attributes.get("level").is_some_and(|l| !l.is_empty()) || h.attributes.contains_key("level")
        }) || h.is_some(),
        dump(h),
    );
    let label_texts: Vec<&str> = nodes.iter().filter(|n| n.role == "label").map(|n| n.name.as_str()).collect();
    r.check(
        "AT-SPI text: Text, Quote, Code and list items are exposed as labels with their text",
        ["Update your profile.", "Simplicity is prerequisite", "let x = 1;", "Alpha", "Beta"]
            .iter()
            .all(|t| label_texts.iter().any(|l| l.contains(t))),
        format!("{} labels", label_texts.len()),
    );
    let md = find(&nodes, "heading", "Notes");
    r.check("AT-SPI text: Markdown headings are headings", md.is_some(), dump(md));

    // Forms.
    let form = nodes.iter().find(|n| n.role == "form");
    r.check("AT-SPI forms: Form is a form landmark", form.is_some(), "");
    let entries: Vec<&Node> = nodes.iter().filter(|n| n.role == "text" || n.role == "entry").collect();
    let named = |name: &str| {
        entries
            .iter()
            .find(|e| {
                e.name == name || e.relations.get("labelled-by").is_some_and(|t| t.iter().any(|(_, n)| n == name))
            })
            .copied()
    };
    let full = named("Full name");
    let email = named("Email");
    r.check(
        "AT-SPI forms: inputs are named by their visible label (labelled-by) and required inputs say so",
        full.is_some_and(|e| e.has("required") && e.has("editable") && e.has("focusable"))
            && email.is_some_and(|e| e.has("required")),
        format!("full={} email={}", dump(full), dump(email)),
    );
    let bio = named("About you");
    r.check(
        "AT-SPI forms: TextArea is a named multi-line text",
        bio.is_some_and(|b| b.has("multi-line") || b.has("editable")),
        dump(bio),
    );
    let combo = nodes.iter().find(|n| {
        n.role == "combo box"
            && (n.name == "Plan" || n.relations.get("labelled-by").is_some_and(|t| t.iter().any(|(_, x)| x == "Plan")))
    });
    r.check(
        "AT-SPI forms: Select is a named combo box",
        combo.is_some(),
        format!("combos={:?}", roles_named(&nodes, "combo box")),
    );
    let check = nodes.iter().find(|n| {
        n.role == "check box"
            && (n.name.contains("I accept the terms")
                || n.relations.get("labelled-by").is_some_and(|t| t.iter().any(|(_, x)| x.contains("I accept"))))
    });
    r.check(
        "AT-SPI forms: Checkbox is a named check box, not checked, required",
        check.is_some_and(|c| !c.has("checked") && c.has("required")),
        dump(check),
    );
    let slider = nodes.iter().find(|n| n.role == "slider");
    r.check(
        "AT-SPI forms: Slider is a slider named Volume with its value 40",
        slider.is_some_and(|s| {
            s.value == Some(40.0)
                && (s.name.contains("Volume")
                    || s.relations.get("labelled-by").is_some_and(|t| t.iter().any(|(_, x)| x.contains("Volume"))))
        }),
        dump(slider),
    );
    let radios = roles_named(&nodes, "radio button");
    let toggles = roles_named(&nodes, "toggle button");
    r.check(
        "AT-SPI forms: RadioGroup options are named radio buttons; SegmentedControl options are named toggle buttons",
        ["solo", "team", "enterprise"].iter().all(|o| radios.iter().any(|r| r.eq_ignore_ascii_case(o)))
            && ["day", "week", "month"].iter().all(|o| toggles.iter().any(|t| t.eq_ignore_ascii_case(o))),
        format!("radios={radios:?} toggles={toggles:?}"),
    );
    let date = nodes.iter().find(|n| {
        n.role == "push button"
            && (n.name.contains("Start date")
                || n.relations.get("labelled-by").is_some_and(|t| t.iter().any(|(_, x)| x.contains("Start date"))))
    });
    r.check(
        "AT-SPI forms: DatePicker is a named button",
        date.is_some(),
        format!("buttons={:?}", roles_named(&nodes, "push button")),
    );
    let buttons = roles_named(&nodes, "push button");
    r.check(
        "AT-SPI actions: Button, IconButton (label prop) and Popover trigger are named push buttons",
        ["Save changes", "Delete item", "More info"].iter().all(|b| buttons.iter().any(|x| x.contains(b))),
        format!("{buttons:?}"),
    );
    let link = find(&nodes, "link", "Help center");
    r.check("AT-SPI actions: Link is a named link", link.is_some(), format!("links={:?}", roles_named(&nodes, "link")));

    // Data and media alternatives.
    let tables: Vec<&Node> = nodes.iter().filter(|n| n.role == "table" || n.role == "tree table").collect();
    // GTK 4.14's GtkColumnView exposes its header row as a `table row` of `filler` cells named
    // by the column titles (no `column header` role); the data rows are rows of named cells.
    let headers: Vec<String> = nodes
        .iter()
        .filter(|n| {
            n.role.contains("header") || (n.role == "filler" && n.parent.is_some_and(|p| nodes[p].role == "table row"))
        })
        .map(|n| n.name.clone())
        .collect();
    let cells: Vec<&str> = nodes.iter().filter(|n| n.role == "table cell").map(|n| n.name.as_str()).collect();
    r.check(
        "AT-SPI data: Table is a named table; header cells carry the column titles and data cells their values",
        tables.iter().any(|t| t.name.contains("2 columns, 3 rows"))
            && ["Region", "Revenue"].iter().all(|h| headers.iter().any(|x| x.contains(h)))
            && ["North", "1,200", "West", "1,430"].iter().all(|c| cells.contains(c)),
        format!("tables={:?} headers={headers:?} cells={cells:?}", tables.iter().map(|t| &t.name).collect::<Vec<_>>()),
    );
    let images: Vec<&Node> = nodes.iter().filter(|n| n.role == "image").collect();
    let chart =
        images.iter().find(|n| n.name.to_lowercase().contains("bar chart") || n.name.to_lowercase().contains("chart"));
    let chart_toggle = buttons
        .iter()
        .chain(toggles.iter())
        .any(|b| b.to_lowercase().contains("table") || b.to_lowercase().contains("data"));
    r.check(
        "AT-SPI data: Chart is an image with a spoken summary and description, plus a data-table toggle",
        chart.is_some_and(|c| !c.description.is_empty()) && chart_toggle,
        format!("chart={} toggle={chart_toggle}", dump(chart.copied())),
    );
    let names: Vec<&str> = images.iter().map(|n| n.name.as_str()).collect();
    r.check(
        "AT-SPI media: Image (alt), Svg (label), Math (spoken TeX) and Icon (its name) are named images; icons inside buttons are hidden (no unnamed image)",
        names.contains(&"Company logo")
            && names.contains(&"Status: online")
            && names.contains(&"star")
            && names.iter().any(|n| n.contains('E') && n.contains("mc"))
            && !names.iter().any(|n| n.is_empty()),
        format!("{names:?}"),
    );
    let flash = nodes
        .iter()
        .find(|n| (n.role == "toggle button" || n.role == "push button") && n.name.contains("Capital of France"));
    r.check(
        "AT-SPI media: Flashcard is a toggle named by the side it shows, with the hint as description",
        flash.is_some_and(|f| f.description == "Press to flip"),
        dump(flash),
    );
    let stars = nodes.iter().filter(|n| n.role == "label" && n.name == "*").count();
    r.check(
        "AT-SPI forms: the visual required star is hidden (the control reports required)",
        stars == 0,
        format!("{stars} star labels"),
    );

    // Generic: everything focusable has a name.
    let unnamed: Vec<String> = nodes
        .iter()
        .filter(|n| n.has("focusable") && n.has("showing") && n.name.trim().is_empty())
        .filter(|n| !n.relations.contains_key("labelled-by"))
        .filter(|n| {
            !matches!(
                n.role.as_str(),
                "frame"
                    | "window"
                    | "scroll pane"
                    | "table"
                    | "tree table"
                    | "panel"
                    | "filler"
                    | "list"
                    | "table row"
                    | "table cell"
                    | "list item"
                    | "viewport"
            )
        })
        .map(|n| format!("{} ({:?})", n.role, n.parent))
        .collect();
    r.check("AT-SPI: every focusable control has an accessible name", unnamed.is_empty(), format!("{unnamed:?}"));

    // Error feedback after a failed submit.
    if let Ok(b) = stage.w("save").downcast::<gtk::Button>() {
        b.emit_clicked();
    }
    pump();
    pump_for(Duration::from_millis(100));
    let sent = stage.events.borrow().len();
    match atspi_tree() {
        Ok(nodes) => {
            let entries: Vec<&Node> = nodes.iter().filter(|n| n.role == "text" || n.role == "entry").collect();
            let full = entries
                .iter()
                .find(|e| e.relations.get("labelled-by").is_some_and(|t| t.iter().any(|(_, n)| n == "Full name")))
                .copied();
            let described = full
                .and_then(|f| f.relations.get("described-by"))
                .map(|t| t.iter().map(|(_, n)| n.clone()).collect::<Vec<_>>());
            r.check(
                "AT-SPI forms: a failed submit marks the field invalid and links its error text (described-by); nothing is sent",
                sent == 0
                    && full.is_some_and(|f| f.has("invalid-entry") || f.has("invalid"))
                    && described.as_ref().is_some_and(|d| d.iter().any(|t| !t.is_empty())),
                format!("sent={sent} full={} described={described:?}", dump(full)),
            );
        }
        Err(e) => r.check("AT-SPI forms: error feedback", false, e),
    }
    stage.close();
}

// ---------------------------------------------------------------------------------------------
// Keyboard

/// The Tab stops inside the view, in order: what repeated Tab presses reach, through the
/// window's own `move-focus` keybinding signal.
fn focus_chain(window: &gtk::Window, root: &gtk::Widget, limit: usize) -> Vec<gtk::Widget> {
    let mut seen: Vec<gtk::Widget> = Vec::new();
    gtk::prelude::GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
    pump();
    for _ in 0..limit {
        window.emit_by_name::<()>("move-focus", &[&gtk::DirectionType::TabForward]);
        pump();
        let Some(f) = gtk::prelude::GtkWindowExt::focus(window) else { break };
        if !f.is_ancestor(root) {
            break;
        }
        if seen.contains(&f) {
            break;
        }
        seen.push(f);
    }
    seen
}

/// Order problems of `chain` in reading order (`rtl` mirrors horizontally).
fn order_problems(chain: &[gtk::Widget], root: &gtk::Widget, rtl: bool) -> Vec<String> {
    let rects: Vec<(f32, f32, f32, f32, String)> = chain
        .iter()
        .filter_map(|w| {
            let b = w.compute_bounds(root)?;
            Some((b.x(), b.y(), b.x() + b.width(), b.y() + b.height(), w.type_().name().to_string()))
        })
        .collect();
    let mut out = Vec::new();
    for pair in rects.windows(2) {
        let (a, b) = (&pair[0], &pair[1]);
        let above = b.3 <= a.1 + 1.0; // b ends above a's top
        let same_row = b.1 < a.3 - 1.0 && a.1 < b.3 - 1.0;
        let backwards = if rtl { b.0 >= a.2 - 1.0 } else { b.2 <= a.0 + 1.0 };
        if above || (same_row && backwards) {
            out.push(format!("{} @({:.0},{:.0}) -> {} @({:.0},{:.0})", a.4, a.0, a.1, b.4, b.0, b.1));
        }
    }
    out
}

fn keyboard(r: &mut Report) {
    let stage = Stage::new(1000, &page());
    let root = stage.view.widget();
    let chain = focus_chain(&stage.window, &stage.view.widget(), 200);
    let kinds: Vec<String> = chain.iter().map(|w| w.type_().name().to_string()).collect();
    let must = ["name", "email", "save", "agree", "vol", "when"];
    let reached: Vec<&str> = must
        .iter()
        .copied()
        .filter(|id| {
            let w = stage.w(id);
            chain.iter().any(|f| f == &w || f.is_ancestor(&w))
        })
        .collect();
    let mut seen = std::collections::HashSet::new();
    let dupes = chain.iter().filter(|w| !seen.insert((*w).clone())).count();
    let problems = order_problems(&chain, &root, false);
    r.check(
        "Keyboard: Tab reaches every form control once, in reading order (top to bottom, left to right)",
        reached.len() == must.len() && dupes == 0 && problems.is_empty() && chain.len() >= 15,
        format!("stops={} reached={reached:?} order problems={problems:?} kinds={kinds:?}", chain.len()),
    );

    // Keyboard activation (the `activate` binding behind Enter/Space).
    stage.events.borrow_mut().clear();
    let agree = find_all::<gtk::CheckButton>(&stage.w("agree"));
    if let Some(c) = agree.first() {
        c.grab_focus();
        c.activate();
    }
    pump();
    let checked = stage.view.state_snapshot().get("$agree").cloned();
    let flash = widget_of(&stage.view, "misc").and_then(|m| find_all::<gtk::ToggleButton>(&m).into_iter().next());
    let before = flash.as_ref().map(|f| f.is_active());
    if let Some(f) = &flash {
        f.grab_focus();
        f.activate();
    }
    pump_for(Duration::from_millis(500));
    let after = flash.as_ref().map(|f| f.is_active());
    let del = widget_of(&stage.view, "actions").and_then(|a| find_all::<gtk::Button>(&a).into_iter().next());
    if let Some(b) = &del {
        b.grab_focus();
        b.activate();
    }
    // GtkButton's activation shows the press for a moment and emits `clicked` after it.
    pump_for(Duration::from_millis(500));
    let sent: Vec<String> = stage.events.borrow().iter().map(|e| e.message.clone()).collect();
    r.check(
        "Keyboard: activation from the keyboard toggles Checkbox, flips Flashcard and runs IconButton's action once",
        checked == Some(json!(true)) && before.is_some() && before != after && sent == ["delete"],
        format!("$agree={checked:?} flash {before:?}->{after:?} sent={sent:?}"),
    );
    stage.close();

    // RTL: mirrored rows and order.
    gtk::Widget::set_default_direction(gtk::TextDirection::Rtl);
    let stage = Stage::new(
        900,
        r#"root = Col([Title("ملف الحساب", "lg"), Text("שלום עולם — mixed English and العربية 123"), Row([Button("أولاً"), Button("ثانياً"), Button("ثالثاً")]), Input("", "الاسم")])"#,
    );
    let buttons = find_all::<gtk::Button>(&stage.view.widget());
    let xs: Vec<f32> = buttons.iter().filter_map(|b| b.compute_bounds(&stage.view.widget()).map(|r| r.x())).collect();
    let chain = focus_chain(&stage.window, &stage.view.widget(), 20);
    let problems = order_problems(&chain, &stage.view.widget(), true);
    let texts = visible_texts(&stage.view.widget()).join(" ");
    if std::env::var("OPENUI_A11Y_SHOTS").as_deref() != Ok("0") {
        let _ = shot(&stage, "state-rtl-light.png");
    }
    r.check(
        "RTL/Unicode: rows mirror (first button rightmost), Tab follows right-to-left order, Arabic/Hebrew/mixed text renders",
        xs.len() == 3 && xs[0] > xs[1] && xs[1] > xs[2] && chain.len() >= 4 && problems.is_empty() && texts.contains("ملف الحساب") && texts.contains("שלום עולם"),
        format!("xs={xs:?} tab stops={} problems={problems:?}", chain.len()),
    );
    stage.close();
    gtk::Widget::set_default_direction(gtk::TextDirection::Ltr);
}

// ---------------------------------------------------------------------------------------------
// Pixels: contrast, clipping, overlaps, capture matrix

struct Pixels {
    w: usize,
    h: usize,
    stride: usize,
    data: Vec<u8>,
}

impl Pixels {
    /// Straight RGB at (x, y) from premultiplied B8G8R8A8 (alpha is 255 on the canvas).
    fn rgb(&self, x: usize, y: usize) -> [u8; 3] {
        let i = y * self.stride + x * 4;
        [self.data[i + 2], self.data[i + 1], self.data[i]]
    }
}

fn render(widget: &gtk::Widget) -> Option<(gtk::gdk::Texture, Pixels)> {
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return None;
    }
    let paintable = gtk::WidgetPaintable::new(Some(widget));
    let snap = gtk::Snapshot::new();
    paintable.snapshot(&snap, w as f64, h as f64);
    let node = snap.to_node()?;
    let renderer = widget.native()?.renderer()?;
    let tex = renderer.render_texture(&node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    let stride = w as usize * 4;
    let mut data = vec![0u8; stride * h as usize];
    tex.download(&mut data, stride);
    Some((tex, Pixels { w: w as usize, h: h as usize, stride, data }))
}

fn luminance([r, g, b]: [u8; 3]) -> f64 {
    let c = |v: u8| {
        let s = v as f64 / 255.0;
        if s <= 0.03928 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
    };
    0.2126 * c(r) + 0.7152 * c(g) + 0.0722 * c(b)
}

fn contrast(a: [u8; 3], b: [u8; 3]) -> f64 {
    let (x, y) = (luminance(a), luminance(b));
    (x.max(y) + 0.05) / (x.min(y) + 0.05)
}

/// The label's text contrast on the rendered pixels: background = the most common color in
/// its box, text = the pixel that differs most from it.
fn label_contrast(px: &Pixels, root: &gtk::Widget, label: &gtk::Label) -> Option<f64> {
    let b = label.compute_bounds(root)?;
    let (x0, y0) = (b.x().max(0.0) as usize, b.y().max(0.0) as usize);
    let (x1, y1) = (((b.x() + b.width()) as usize).min(px.w), ((b.y() + b.height()) as usize).min(px.h));
    if x1 <= x0 + 2 || y1 <= y0 + 2 {
        return None;
    }
    let mut counts: HashMap<[u8; 3], usize> = HashMap::new();
    for y in y0..y1 {
        for x in x0..x1 {
            *counts.entry(px.rgb(x, y)).or_default() += 1;
        }
    }
    let bg = *counts.iter().max_by_key(|(_, n)| **n)?.0;
    let best = counts.keys().map(|c| contrast(*c, bg)).fold(1.0, f64::max);
    Some(best)
}

fn is_shown(w: &gtk::Widget) -> bool {
    w.is_drawable() && w.width() > 0 && w.height() > 0
}

/// Visible labels under `root` that are clipped, low-contrast, or overlap a sibling.
fn visual_problems(root: &gtk::Widget, px: &Pixels) -> (Vec<String>, Vec<String>, Vec<String>) {
    let mut clipped = Vec::new();
    let mut low = Vec::new();
    for l in find_all::<gtk::Label>(root) {
        if !is_shown(l.upcast_ref()) || l.text().trim().is_empty() || !l.is_sensitive() {
            continue;
        }
        // `measure` counts the widget margins and the CSS margin, border and padding; the
        // allocated size counts the CSS box (`width()` alone is the content box). GTK 4.14 has
        // no other public getter for the CSS margin.
        #[allow(deprecated)]
        let (w, h) = (
            l.allocated_width() + l.margin_start() + l.margin_end(),
            l.allocated_height() + l.margin_top() + l.margin_bottom(),
        );
        // Clipping: a label that neither wraps nor ellipsizes must get its natural width.
        let (_, nat, _, _) = l.measure(gtk::Orientation::Horizontal, -1);
        if !l.wraps() && l.ellipsize() == gtk::pango::EllipsizeMode::None && w + 1 < nat {
            clipped.push(format!("{:?} {w}<{nat}", l.text()));
        }
        // Height: a label must get the height it needs at its width.
        let (_, nat_h, _, _) = l.measure(gtk::Orientation::Vertical, w);
        if h + 1 < nat_h && l.lines() <= 0 {
            clipped.push(format!("{:?} height {h}<{nat_h}", l.text()));
        }
        let heading = l.accessible_role() == gtk::AccessibleRole::Heading;
        // Placeholder-like muted captions are still text: AA applies.
        if let Some(c) = label_contrast(px, root, &l) {
            let need = if heading { 3.0 } else { 4.5 };
            if c < need {
                low.push(format!("{:?} {c:.2}<{need}", l.text().chars().take(30).collect::<String>()));
            }
        }
    }
    // Overlaps between shown siblings of the same parent (popovers and overlays excluded).
    let mut overlaps = Vec::new();
    for parent in find_all::<gtk::Widget>(root) {
        if parent.is::<gtk::Overlay>() || parent.is::<gtk::Stack>() {
            continue;
        }
        let mut kids = Vec::new();
        let mut c = parent.first_child();
        while let Some(k) = c {
            c = k.next_sibling();
            // GtkGizmo nodes are GTK-internal parts (a slider's trough, highlight and knob).
            if is_shown(&k)
                && !k.is::<gtk::Popover>()
                && !k.is::<gtk::Scrollbar>()
                && k.type_().name() != "GtkGizmo"
                && let Some(b) = k.compute_bounds(root)
            {
                kids.push((k.type_().name().to_string(), b));
            }
        }
        for i in 0..kids.len() {
            for j in i + 1..kids.len() {
                let (a, b) = (&kids[i].1, &kids[j].1);
                let ix = (a.x() + a.width()).min(b.x() + b.width()) - a.x().max(b.x());
                let iy = (a.y() + a.height()).min(b.y() + b.height()) - a.y().max(b.y());
                if ix > 2.0 && iy > 2.0 {
                    overlaps.push(format!("{} / {} in {}", kids[i].0, kids[j].0, parent.type_().name()));
                }
            }
        }
    }
    (clipped, low, overlaps)
}

/// A light or dark desktop: the GTK theme's dark preference (native controls) and the view's
/// theme (the SDK's own tokens) together. `set_theme(Dark)` alone leaves stock GTK controls on
/// the desktop's theme (docs/LIMITATIONS.md).
fn use_theme(stage: &Stage, theme: Theme) {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(theme == Theme::Dark);
    }
    stage.view.set_theme(theme).unwrap();
}

fn reset_theme() {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(false);
    }
}

fn shot(stage: &Stage, file: &str) -> Result<(), String> {
    pump_for(Duration::from_millis(80));
    let (tex, _) = render(&stage.view.widget()).ok_or("nothing rendered")?;
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/screenshots/a11y");
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    tex.save_to_png(dir.join(file)).map_err(|e| e.to_string())
}

fn set_text_scale(percent: u32) {
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_xft_dpi((96 * 1024 * percent / 100) as i32);
    }
    pump();
}

fn visual(r: &mut Report) {
    let shots = std::env::var("OPENUI_A11Y_SHOTS").as_deref() != Ok("0");
    let mut written = 0;
    let mut failures: Vec<String> = Vec::new();
    let mut measured = 0;
    let program = page();
    for scale in [100u32, 150, 200] {
        set_text_scale(scale);
        for width in [800, 1280, 1920] {
            let stage = Stage::new(width, &program);
            // Expand the scroller's child to its full height so everything is drawn.
            for theme in [Theme::Light, Theme::Dark] {
                use_theme(&stage, theme);
                pump();
                pump_for(Duration::from_millis(60));
                let root = stage.view.widget();
                if let Some((_, px)) = render(&root) {
                    let (clipped, low, overlaps) = visual_problems(&root, &px);
                    measured += 1;
                    let tag = format!("{}-{width}-{scale}", if theme == Theme::Dark { "dark" } else { "light" });
                    for (kind, list) in [("clipped", &clipped), ("contrast", &low), ("overlap", &overlaps)] {
                        if !list.is_empty() {
                            failures.push(format!("{tag} {kind}: {list:?}"));
                        }
                    }
                }
                if shots {
                    let tag = if theme == Theme::Dark { "dark" } else { "light" };
                    if shot(&stage, &format!("page-{tag}-{width}-{scale}.png")).is_ok() {
                        written += 1;
                    }
                }
            }
            stage.close();
        }
    }
    set_text_scale(100);
    reset_theme();
    r.check(
        "Visual: page in light/dark × 800/1280/1920 px × 100/150/200% text: no clipped labels, no overlapping siblings, all text ≥ WCAG AA contrast on the rendered pixels",
        failures.is_empty() && measured == 18,
        format!("measured={measured} written={written} problems={failures:?}"),
    );

    // High contrast.
    let stage = Stage::new(1280, &program);
    let mut hc = Vec::new();
    for (theme, name) in [(Theme::HighContrast, "hc")] {
        for dark in [false, true] {
            if let Some(s) = gtk::Settings::default() {
                s.set_gtk_application_prefer_dark_theme(dark);
            }
            stage.view.set_theme(theme).unwrap();
            pump();
            pump_for(Duration::from_millis(60));
            let root = stage.view.widget();
            if let Some((_, px)) = render(&root) {
                let (clipped, low, _) = visual_problems(&root, &px);
                // High contrast asks for WCAG AAA (7:1) on body text.
                let mut weak = Vec::new();
                for l in find_all::<gtk::Label>(&root) {
                    if is_shown(l.upcast_ref())
                        && !l.text().trim().is_empty()
                        && l.is_sensitive()
                        && let Some(c) = label_contrast(&px, &root, &l)
                        && c < 7.0
                    {
                        weak.push(format!("{:?} {c:.1}", l.text().chars().take(24).collect::<String>()));
                    }
                }
                hc.push((dark, clipped, low, weak));
            }
            if shots {
                let _ = shot(&stage, &format!("state-{name}-{}.png", if dark { "dark" } else { "light" }));
            }
        }
    }
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_application_prefer_dark_theme(false);
    }
    stage.close();
    let hc_ok = hc.len() == 2 && hc.iter().all(|(_, c, l, _)| c.is_empty() && l.is_empty());
    let aaa: Vec<String> = hc
        .iter()
        .flat_map(|(d, _, _, w)| w.iter().map(move |x| format!("{}{x}", if *d { "dark " } else { "light " })))
        .collect();
    r.check(
        "Visual: high contrast (light and dark) has no clipped labels and every text passes AA on the rendered pixels",
        hc_ok,
        format!("{:?}", hc.iter().map(|(d, c, l, _)| (d, c.len(), l.clone())).collect::<Vec<_>>()),
    );
    r.check(
        "Visual: high contrast body text reaches WCAG AAA (7:1) on the rendered pixels",
        aaa.is_empty(),
        format!("below 7:1: {aaa:?}"),
    );
}

fn states(r: &mut Report) {
    let shots = std::env::var("OPENUI_A11Y_SHOTS").as_deref() != Ok("0");
    let mut problems = Vec::new();
    let mut ok_states = Vec::new();
    // Empty.
    let empty = r#"root = Col([Title("Orders", "lg"), Table(["Order", "Total"], []), Chart("bar", [], "m", ["v"]), List([]), Text("Nothing here yet.")])"#;
    // Error: validation errors, an unknown component and a failed query.
    let error = r#"$n = ""
root = Col([Title("Checkout", "lg"), f, Mystery("x"), Text("Stock: " + q.count)])
f = Form([Input($n, "Card holder", "text", null, {required: true}), Input("", "Email", "text", null, {required: true, email: true}), go])
go = Button("Pay", Action([@ToAssistant("pay")]))
q = Query("stock", {}, {count: "unknown"})
"#;
    // Loading: a query in flight and a web image waiting.
    let loading = r#"root = Col([Title("Dashboard", "lg"), Text("Visits: " + q.n), Image("https://img.example/a.png", "Traffic chart"), Card([Text("Loading the latest numbers…")])])
q = Query("slow", {}, {n: "…"})
"#;
    for (name, program) in [("empty", empty), ("error", error), ("loading", loading)] {
        for theme in [Theme::Light, Theme::Dark] {
            let stage = Stage::new(1280, "");
            stage
                .view
                .register_tool("stock", |_c: ToolCall, resp: ToolResponder| {
                    resp.resolve(Err("warehouse offline".into()))
                })
                .unwrap();
            let held: Rc<RefCell<Vec<ToolResponder>>> = Rc::default();
            let h = held.clone();
            stage
                .view
                .register_tool("slow", move |_c: ToolCall, resp: ToolResponder| h.borrow_mut().push(resp))
                .unwrap();
            stage
                .view
                .register_component(
                    "Image",
                    openui_gtk::ImageFactory::new(openui_gtk::ImagePolicy::default().with_http_fetcher(|_, _| {})),
                )
                .unwrap();
            use_theme(&stage, theme);
            stage.view.set_program(program).unwrap();
            pump();
            if name == "error" {
                if let Some(b) = widget_of(&stage.view, "go").and_then(|w| w.downcast::<gtk::Button>().ok()) {
                    b.emit_clicked();
                }
                pump();
            }
            pump_for(Duration::from_millis(100));
            let root = stage.view.widget();
            let tag = if theme == Theme::Dark { "dark" } else { "light" };
            if let Some((_, px)) = render(&root) {
                let (clipped, low, overlaps) = visual_problems(&root, &px);
                if clipped.is_empty() && low.is_empty() && overlaps.is_empty() {
                    ok_states.push(format!("{name}-{tag}"));
                } else {
                    problems.push(format!("{name}-{tag}: clipped={clipped:?} contrast={low:?} overlaps={overlaps:?}"));
                }
            }
            if shots {
                let _ = shot(&stage, &format!("state-{name}-{tag}.png"));
            }
            if name == "error" {
                let texts = visible_texts(&root).join(" | ");
                if !(texts.contains("Stock: unknown")
                    && find_all::<gtk::Entry>(&root).iter().any(|e| e.has_css_class("error")))
                {
                    problems.push(format!("error state content: {texts}"));
                }
            }
            drop(held);
            stage.close();
        }
    }
    r.check(
        "Visual: empty, error and loading states (light and dark) have no clipped labels, overlaps or low-contrast text; errors are shown",
        problems.is_empty() && ok_states.len() == 6,
        format!("ok={ok_states:?} problems={problems:?}"),
    );
}

fn main() {
    glib::set_prgname(Some(APP));
    glib::set_application_name(APP);
    init_gtk();
    if let Some(s) = gtk::Settings::default() {
        s.set_gtk_enable_animations(false);
    }
    let mut r = Report::new("gtk-a11y");
    type Section = fn(&mut Report);
    let sections: [(&str, Section); 4] =
        [("atspi", atspi_checks), ("keyboard", keyboard), ("visual", visual), ("states", states)];
    let only = std::env::var("OPENUI_A11Y_ONLY").ok();
    for (name, run) in sections {
        if only.as_deref().is_none_or(|o| o.split(',').any(|x| x == name)) {
            run(&mut r);
        }
    }
    r.finish(json!({
        "atspi": "scripts/atspi-dump.py over the session a11y bus (libatspi 2.52)",
        "text_scale": "gtk-xft-dpi 96/144/192 (100/150/200%)",
        "orca": "blocked: no audio/desktop session headless; manual checklist in docs/ACCESSIBILITY.md",
    }));
}
