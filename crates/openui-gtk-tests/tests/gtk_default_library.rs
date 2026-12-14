//! OpenUI's default component library (`@openuidev/react-ui` 0.20.3, 82 components) on native
//! GTK: every component of the vendored spec is rendered from a program and checked, the six
//! upstream prompt examples render without errors, the interactive pieces work (form
//! validation, slider, chips, editable table, card clicks, modal), pending references stream as
//! placeholders that are replaced in place, and six screenshots are captured into
//! `docs/shots/default/`. Results: `artifacts/test-results/gtk-default-library.json` (the
//! coverage counts are in its `extra`).

#[path = "common/mod.rs"]
mod common;

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::Duration;

use common::*;
use gtk::glib::translate::IntoGlib;
use gtk::prelude::*;
use openui_gtk::__data_testing as data;
use openui_gtk::__default_testing as dt;
use openui_gtk::{HostEvent, Library, OpenUiView, RenderNode, ViewEvent, ViewOptions};
use serde_json::json;

const CONTENT: &str = r#"root = Stack([card, more], "column", "l")
card = Card([hdr, tc, md, call, tcall, code, ih, sep, tags, ents, tbl, steps], "card", "column", "m")
hdr = CardHeader("Quarterly review", "Q3 2026, all regions")
tc = TextContent("Revenue grew in every region this quarter.", "large")
md = MarkDownRenderer("**Bold** words, a list:\n\n- one\n- two", "sunk")
call = Callout("info", "Heads up", "The report is a *draft*.")
tcall = TextCallout("success", "Checks passed", "All 71 conformance fixtures are green.")
code = CodeBlock("rust", "fn main() {\n    println!(\"hi\");\n}")
ih = InlineHeader("Team", "Who works on it")
sep = Separator()
tags = TagBlock(["alpha", "beta", "stable"], "md")
ents = EntityList([{left: "Seats", right: "12", rightVariant: "number"}, {left: "Plan", right: "Team"}], "default", {left: "Item", right: "Value"}, {left: "Total", right: "12"})
tbl = Table([Col("Language", ["Rust", "Go"]), Col("Users (M)", [3.7, 5.2], "number"), Col("State", [Tag("stable", null, "sm", "success"), Tag("beta")])])
steps = Steps([StepsItem("Install", "Run `cargo add`."), StepsItem("Embed", "Call **set_program**.")])
more = Stack([lb, txt, btxt, it, imt, imtl, mii, mis, tag, img, imgb, gal, ico], "column", "m")
lb = ListBlock([ListItem("Ada Lovelace", "Engineer", null, "Open", @ToAssistant("Open Ada")), ListItem("Grace Hopper", "Admiral")], "number")
txt = Text("number", "1,204", "+3.4%", "metric", "md")
btxt = BoldText("text", "Pro plan", "per month")
it = IconText(Icon("users"), "info", "m", "Members", "12 active")
imt = ImageText("https://example.invalid/a.png", "Avatar", "Ada", "Engineer")
imtl = ImageTextLarge("https://example.invalid/b.png", "Cover", "Big title", "A subtitle")
mii = MetricIndicatorInline("$12k", "MRR", {direction: "up", value: 12})
mis = MetricIndicatorWithStrikethrough("$9", "per seat", "$12", {direction: "down", value: 25})
tag = Tag("New", Icon("star"), "sm", "info")
img = Image("A photo", "https://example.invalid/c.png")
imgb = ImageBlock("https://example.invalid/d.png", "Banner")
gal = ImageGallery([{src: "https://example.invalid/e.png", alt: "E"}, {src: "https://example.invalid/f.png", alt: "F", details: "The F one"}])
ico = Icon("star")
"#;

const CHARTS: &str = r#"root = Stack([bar, line, area, radar, hbar, pie, radial, ssb, scatter, sl], "column", "l")
labels = ["Jan", "Feb", "Mar"]
sa = Series("Web", [10, 20, 15])
sb = Series("App", [5, 8, 12])
bar = BarChart(labels, [sa, sb], "stacked", "Month", "Users")
line = LineChart(labels, [sa], "step")
area = AreaChart(labels, [sa, sb], "linear")
radar = RadarChart(["Speed", "Power", "Range"], [Series("Model A", [3, 4, 5]), Series("Model B", [5, 2, 4])])
hbar = HorizontalBarChart(labels, [sa, sb], "grouped", "Users", "Month")
pie = PieChart(["Direct", "Search"], [30, 70], "donut", "semiCircular")
radial = RadialChart(["Done", "Open"], [30, 70])
ssb = SingleStackedBarChart(["Rent", "Food", "Fun"], [1200, 400, 150])
sl = Slice("Email", 20)
scatter = ScatterChart([ScatterSeries("Trial", [Point(1, 2), Point(2, 3, 4), Point(4, 1)])], "Dose", "Effect")
"#;

const FORMS: &str = r#"root = Stack([form], "column", "l")
form = Form("signup", btns, [f1, f2, f3, f4, f5, f6, f7, f8, f9, f10])
f1 = FormControl("Name", Input("name", "Your name", "text", {required: true, minLength: 2}))
f2 = FormControl("Password", Input("password", "Secret", "password"))
f3 = FormControl("About", TextArea("about", "A sentence", 3))
f4 = FormControl("Country", Select("country", [SelectItem("us", "United States"), SelectItem("de", "Germany")], "Select..."))
f5 = FormControl("Start", DatePicker("start"))
f6 = FormControl("Budget", Slider("budget", "discrete", 0, 100, 10, [40], "Budget"))
f7 = FormControl("Extras", CheckBoxGroup("extras", [CheckBoxItem("Backups", "Daily", "backups", true), CheckBoxItem("Support", "24/7", "support")]))
f8 = FormControl("Plan", RadioGroup("plan", [RadioItem("Free", "For one", "free"), RadioItem("Team", "For many", "team")], "team"))
f9 = FormControl("Alerts", SwitchGroup("alerts", [SwitchItem("Email", "Weekly digest", "email", true), SwitchItem("SMS", "Only urgent", "sms")], "card"))
f10 = FormControl("Tools", Chips("tools", "multiple", [ChipItem("figma", "Figma", Icon("figma")), ChipItem("slack", "Slack")], {required: true}), "Pick any")
btns = Buttons([Button("Create", @ToAssistant("Create"), "primary"), Button("Cancel", @ToAssistant("Cancel"), "secondary"), IconButton("more", Icon("ellipsis"), @ToAssistant("More"), "tertiary")], "row")
lbl = Label("unused")
"#;

const LAYOUT: &str = r#"root = Stack([tabs, acc, car, lab, cards], "column", "l")
tabs = Tabs([TabItem("a", "First", [TextContent("First tab")]), TabItem("b", "Second", [TextContent("Second tab")])])
acc = Accordion([AccordionItem("x", "Shipping", [TextContent("Two days.")]), AccordionItem("y", "Returns", [TextContent("Thirty days.")])])
car = Carousel([[TextContent("Slide one")], [TextContent("Slide two")]], "card")
lab = Label("A plain label")
cards = Stack([snip, ctx, vis, ovw, comp, opt], "column", "m")
snip = SnippetCardBlock([SnippetCardItem("rev", IconText(Icon("circle-dollar-sign"), "neutral", "m", "Revenue", "Month to date"), BoldText("number", "$48,200", "+8.1%", "metric"))])
comp = CompositeCardBlock([CompositeCardItem("w", IconText(Icon("package"), "neutral", "m", "Widget Pro", "Best seller", true), [MetricIndicatorInline("2,410 units", "Sold", {direction: "up", value: 12})], {price: BoldText("text", "$29.00"), button: Button("View", @ToAssistant("View Widget Pro"), "secondary")})], "carousel")
ctx = ContextCardBlock([ContextCardItem("c1", "Weekly sync", "Mondays at 10", "gray"), ContextCardItem("c2", Tag("Urgent", null, "sm", "danger"), "Fix the build")], "grid", true, @ToAssistant("Open card"))
vis = VisualCardBlock([VisualCardItem(BoldText("text", "Lisbon"), "lis", "https://example.invalid/l.png", Tag("Trip"))], "carousel")
ovw = OverviewCardBlock([OverviewCardItem("o1", Text("text", "Orders"), MetricIndicatorInline("1,024", "this week", {direction: "up", value: 5}))])
opt = OptionCards("size", "single", [OptionCard("s", "Small", "1 seat", Icon("user")), OptionCard("l", "Large", "10 seats", Image("Team", "https://example.invalid/t.png"))], null, "s")
"#;

const MODAL: &str = r#"root = Stack([Modal("Details", null, [TextContent("Inside the modal")], "md")])
"#;

const EDIT: &str = r#"root = EditableTable("roster", [{type: "text", key: "name", header: "Name"}, {type: "select", key: "role", header: "Role", options: [{value: "eng", label: "Engineering"}, {value: "design", label: "Design"}]}, {type: "number", key: "age", header: "Age"}], [{id: "1", values: ["Alex Kim", "eng", 31]}, {id: "2", values: ["Jamie Lee", "design", 28]}])
"#;

/// The default library's component names, from the vendored spec.
fn spec_components() -> Vec<String> {
    let path = openui_gtk_tests::fixtures::repo_root().join("specs/openui-default/library.json");
    let spec: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    spec["components"].as_object().unwrap().keys().cloned().collect()
}

/// Components named in a program (`Name(` where `Name` is a spec component).
fn named(program: &str, spec: &[String]) -> BTreeSet<String> {
    spec.iter().filter(|c| program.contains(&format!("{c}("))).cloned().collect()
}

fn walk<'a>(n: &'a RenderNode, out: &mut Vec<&'a RenderNode>) {
    out.push(n);
    for c in n.children() {
        walk(c.node, out);
    }
}

struct Scene {
    view: OpenUiView,
    events: Rc<RefCell<Vec<HostEvent>>>,
}

impl Scene {
    fn new(window: &gtk::Window, program: &str, options: ViewOptions) -> Scene {
        let view = OpenUiView::new(Library::openui_default(), options);
        let scroller = gtk::ScrolledWindow::builder().hscrollbar_policy(gtk::PolicyType::Never).build();
        let page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        page.set_margin_top(24);
        page.set_margin_bottom(24);
        page.set_margin_start(24);
        page.set_margin_end(24);
        page.append(&view.widget());
        scroller.set_child(Some(&page));
        window.set_child(Some(&scroller));
        let events: Rc<RefCell<Vec<HostEvent>>> = Rc::default();
        let e = events.clone();
        view.on_event(move |ev| {
            if let ViewEvent::Host(h) = ev {
                e.borrow_mut().push(h.clone());
            }
        });
        if !program.is_empty() {
            view.set_program(program).unwrap();
        }
        pump_for(Duration::from_millis(250));
        Scene { view, events }
    }

    /// Mounted widgets per component name in the rendered tree.
    fn mounted(&self) -> Vec<(String, gtk::Widget)> {
        let Some(tree) = self.view.render_tree() else { return Vec::new() };
        let mut nodes = Vec::new();
        walk(&tree, &mut nodes);
        nodes
            .into_iter()
            .filter_map(|n| self.view.widget_for_key(&n.key.to_string()).map(|w| (n.component.clone(), w)))
            .collect()
    }

    fn first(&self, component: &str) -> Option<gtk::Widget> {
        self.mounted().into_iter().find(|(c, _)| c == component).map(|(_, w)| w)
    }

    fn errors(&self) -> Vec<String> {
        self.view
            .diagnostics()
            .into_iter()
            .filter(|d| d.severity == openui_gtk::Severity::Error || d.code.contains("unknown"))
            .map(|d| format!("{}: {}", d.code, d.message))
            .collect()
    }
}

fn main() {
    init_gtk();
    adw::init().expect("libadwaita init");
    adw::StyleManager::default().set_color_scheme(adw::ColorScheme::ForceLight);
    let mut r = Report::new("gtk-default-library");
    let spec = spec_components();
    r.check("the vendored spec has 82 components", spec.len() == 82, format!("{}", spec.len()));
    let window =
        gtk::Window::builder().title("OpenUI default library").default_width(1000).default_height(1100).build();
    window.present();

    // Which components each page proves: mounted with their own widget, or (data children)
    // folded into a parent that shows their data.
    let mut rendered: BTreeSet<String> = BTreeSet::new();
    let pages = [
        ("content", CONTENT),
        ("charts", CHARTS),
        ("forms", FORMS),
        ("layout", LAYOUT),
        ("modal", MODAL),
        ("edit", EDIT),
    ];
    let mut all_named: BTreeSet<String> = BTreeSet::new();
    for (name, program) in pages {
        let scene = Scene::new(&window, program, ViewOptions::default());
        let errors = scene.errors();
        r.check(&format!("{name}: renders without errors"), errors.is_empty(), format!("{errors:?}"));
        let mounted: BTreeSet<String> = scene.mounted().into_iter().map(|(c, _)| c).collect();
        let names = named(program, &spec);
        all_named.extend(names.iter().cloned());
        for c in &names {
            if mounted.contains(c) {
                rendered.insert(c.clone());
            }
        }
        match name {
            "content" => content_checks(&mut r, &scene, &mut rendered),
            "charts" => chart_checks(&mut r, &scene, &mut rendered),
            "forms" => form_checks(&mut r, &scene, &mut rendered),
            "layout" => layout_checks(&mut r, &scene, &mut rendered),
            "modal" => modal_checks(&mut r, &scene),
            "edit" => edit_checks(&mut r, &scene),
            _ => {}
        }
        scene.view.reset();
        pump();
    }
    // `Label` is in the forms page only as an unused statement; LAYOUT mounts it.
    let missing: Vec<&String> = spec.iter().filter(|c| !rendered.contains(*c)).collect();
    let not_named: Vec<&String> = spec.iter().filter(|c| !all_named.contains(*c)).collect();
    r.check("every spec component is used by a test page", not_named.is_empty(), format!("{not_named:?}"));
    r.check(&format!("{}/82 components rendered", rendered.len()), missing.is_empty(), format!("missing: {missing:?}"));

    // The six upstream prompt examples, as a model would write them.
    for (title, program) in Library::openui_default_examples() {
        let scene = Scene::new(&window, &program, ViewOptions::default());
        let errors = scene.errors();
        let n = scene.view.mounted_count();
        r.check(&format!("example renders: {title}"), errors.is_empty() && n > 2, format!("{n} widgets {errors:?}"));
        if title.contains("Form with validation") {
            // A send with empty required fields is refused and shows the rules' messages.
            let submit = find_all::<gtk::Button>(&scene.view.widget())
                .into_iter()
                .find(|b| visible_texts(b.upcast_ref()).iter().any(|t| t == "Submit"));
            if let Some(b) = submit {
                b.emit_clicked();
            }
            pump();
            let shown: Vec<String> = find_all::<gtk::Label>(&scene.view.widget())
                .into_iter()
                .filter(|l| l.has_css_class("openui-field-error") && l.is_visible() && l.is_mapped())
                .map(|l| l.text().to_string())
                .collect();
            r.check(
                "form example: an empty send is refused with field errors",
                shown.len() >= 3 && scene.events.borrow().is_empty(),
                format!("{shown:?}"),
            );
            capture_shot(&mut r, &window, &scene, "docs/shots/default/form-validation.png");
        }
        if title.contains("KPI") {
            capture_shot(&mut r, &window, &scene, "docs/shots/default/kpi-cards.png");
        }
        if title.contains("Tabs") {
            capture_shot(&mut r, &window, &scene, "docs/shots/default/tabs.png");
        }
        if title.contains("Editable table") {
            capture_shot(&mut r, &window, &scene, "docs/shots/default/editable-table.png");
        }
        scene.view.reset();
        pump();
    }

    placeholder_checks(&mut r, &window);

    window.close();
    pump();
    // The mapping table is the source of the full/partial counts; it must list all 82.
    let table =
        std::fs::read_to_string(openui_gtk_tests::fixtures::repo_root().join("docs/DEFAULT-LIBRARY.md")).unwrap();
    let rows: Vec<(String, String)> = table
        .lines()
        .filter_map(|l| {
            let cells: Vec<&str> = l.split('|').map(str::trim).collect();
            let name = cells.get(1)?.strip_prefix('`')?.strip_suffix('`')?;
            Some((name.to_string(), cells.get(3)?.to_string()))
        })
        .collect();
    let listed: BTreeSet<&str> = rows.iter().map(|r| r.0.as_str()).collect();
    r.check(
        "docs/DEFAULT-LIBRARY.md lists every component once",
        rows.len() == 82 && spec.iter().all(|c| listed.contains(c.as_str())),
        format!("{} rows", rows.len()),
    );
    let full = rows.iter().filter(|r| r.1 == "full").count();
    let partial = rows.iter().filter(|r| r.1 == "partial").count();
    r.check(&format!("mapping table: {full} full, {partial} partial"), full + partial == 82, "");
    r.finish(json!({
        "components": spec.len(),
        "rendered": rendered.len(),
        "full": full,
        "partial": partial,
        "mapping": "docs/DEFAULT-LIBRARY.md",
        "shots": ["docs/shots/default/content.png", "docs/shots/default/charts.png", "docs/shots/default/form-validation.png", "docs/shots/default/kpi-cards.png", "docs/shots/default/tabs.png", "docs/shots/default/editable-table.png"],
    }));
}

fn capture_shot(r: &mut Report, window: &gtk::Window, _scene: &Scene, file: &str) {
    if std::env::var_os("DISPLAY").is_none() {
        r.skip(&format!("captured {file}"), "no X display");
        return;
    }
    GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
    pump_for(Duration::from_millis(300));
    r.check(&format!("captured {file}"), capture(window, file), "");
}

fn content_checks(r: &mut Report, scene: &Scene, rendered: &mut BTreeSet<String>) {
    let texts = visible_texts(&scene.view.widget());
    // StepsItem is data for Steps: its title and Markdown details show in the step list.
    let steps = texts.iter().any(|t| t == "Install") && texts.iter().any(|t| t.contains("set_program"));
    r.check("Steps shows each StepsItem's title and details", steps, "");
    if steps {
        rendered.insert("StepsItem".into());
    }
    r.check(
        "EntityList shows header, rows and footer",
        ["Item", "Seats", "Total"].iter().all(|w| texts.iter().any(|t| t == w)),
        "",
    );
    // Col is data for Table: its labels are the column headers, its data the cells.
    let cols = ["Language", "Users (M)", "Rust", "5.2"].iter().all(|w| texts.iter().any(|t| t == w));
    r.check("Table shows each Col's header and cells", cols, "");
    if cols {
        rendered.insert("Col".into());
    }
    r.check("Callout description is Markdown", texts.iter().any(|t| t.contains("draft")), "");
    // ListItem action sends its plan.
    let open = find_all::<gtk::Button>(&scene.view.widget())
        .into_iter()
        .find(|b| visible_texts(b.upcast_ref()).iter().any(|t| t == "Open"));
    if let Some(b) = open {
        b.emit_clicked();
    }
    pump();
    let sent = scene.events.borrow().iter().any(|e| e.message == "Open Ada");
    r.check("ListItem action reaches the host", sent, format!("{:?}", scene.events.borrow().len()));
    capture_shot(
        r,
        &scene.view.widget().root().and_downcast::<gtk::Window>().unwrap(),
        scene,
        "docs/shots/default/content.png",
    );
}

fn chart_checks(r: &mut Report, scene: &Scene, rendered: &mut BTreeSet<String>) {
    let bar = scene.first("BarChart").and_then(|w| dt::titled_chart(&w));
    let model = bar.as_ref().and_then(data::chart_model);
    let ok = model.as_ref().is_some_and(|(l, s)| l == &["Jan", "Feb", "Mar"] && s == &["Web", "App"]);
    r.check("BarChart draws its Series as chart series", ok, format!("{model:?}"));
    if ok {
        rendered.insert("Series".into());
    }
    // `Slice` has no parent in the 0.20.3 signatures (PieChart values are numbers): written on
    // its own it renders a one-line summary.
    let texts = visible_texts(&scene.view.widget());
    r.check("a lone Slice renders its summary", texts.iter().any(|t| t.contains("Email") && t.contains("20")), "");
    let scatter = scene.first("ScatterChart").and_then(|w| dt::titled_chart(&w)).as_ref().and_then(data::chart_model);
    let ok = scatter.as_ref().is_some_and(|(l, s)| l.len() == 3 && s == &["Trial"]);
    r.check("ScatterChart plots ScatterSeries points", ok, format!("{scatter:?}"));
    if ok {
        rendered.insert("ScatterSeries".into());
        rendered.insert("Point".into());
    }
    for (c, want) in
        [("HorizontalBarChart", 2usize), ("RadarChart", 2), ("RadialChart", 1), ("SingleStackedBarChart", 1)]
    {
        let d = scene.first(c).as_ref().and_then(dt::drawn_chart_data);
        r.check(
            &format!("{c} draws its data"),
            d.as_ref().is_some_and(|(l, s, v)| !l.is_empty() && s.len() == want && v.len() == want),
            format!("{d:?}"),
        );
    }
    let titles = visible_texts(&scene.view.widget());
    r.check("axis titles show", titles.iter().any(|t| t == "Month") && titles.iter().any(|t| t == "Users"), "");
    capture_shot(
        r,
        &scene.view.widget().root().and_downcast::<gtk::Window>().unwrap(),
        scene,
        "docs/shots/default/charts.png",
    );
}

fn form_checks(r: &mut Report, scene: &Scene, rendered: &mut BTreeSet<String>) {
    let root = scene.view.widget();
    let dropdown = find::<gtk::DropDown>(&root);
    let n = dropdown.as_ref().and_then(|d| d.model()).map_or(0, |m| m.n_items());
    r.check("Select lists its SelectItems", n >= 2, format!("{n}"));
    if n >= 2 {
        rendered.insert("SelectItem".into());
    }
    let checks: Vec<gtk::CheckButton> = find_all(&root);
    let labels = visible_texts(&root);
    let ok = labels.iter().any(|t| t == "Backups") && labels.iter().any(|t| t == "Team") && checks.len() >= 4;
    r.check("CheckBoxGroup and RadioGroup show their items", ok, format!("{} check buttons", checks.len()));
    if ok {
        rendered.insert("CheckBoxItem".into());
        rendered.insert("RadioItem".into());
    }
    let switches: Vec<gtk::Switch> = find_all(&root);
    r.check("SwitchGroup has one switch per SwitchItem", switches.len() == 2, format!("{}", switches.len()));
    if switches.len() == 2 {
        rendered.insert("SwitchItem".into());
    }
    let chips = scene.first("Chips").map(|w| dt::choice_buttons(&w)).unwrap_or_default();
    r.check("Chips has one toggle per ChipItem", chips.len() == 2, format!("{}", chips.len()));
    if chips.len() == 2 {
        rendered.insert("ChipItem".into());
    }
    let password = find_all::<gtk::Entry>(&root).into_iter().any(|e| !e.property::<bool>("visibility"));
    r.check("Input type password hides its text", password, "");
    // Defaults reach the form state (upstream seeds them): checked box, switch, slider value.
    pump_for(Duration::from_millis(100));
    let state = serde_json::to_string(&scene.view.state_snapshot()).unwrap_or_default();
    r.check("defaults are seeded into the form", state.contains("backups") && state.contains("40"), state.clone());
    // Required chips: a send with none picked is refused; pick one and it goes.
    let create = find_all::<gtk::Button>(&root)
        .into_iter()
        .find(|b| visible_texts(b.upcast_ref()).iter().any(|t| t == "Create"));
    let name = find_all::<gtk::Entry>(&root).into_iter().next();
    if let Some(e) = &name {
        type_into(e, "Ada");
    }
    if let Some(b) = &create {
        b.emit_clicked();
    }
    pump();
    let refused = scene.events.borrow().is_empty();
    if let Some((_, b)) = chips.first() {
        b.set_active(true);
    }
    pump();
    if let Some(b) = &create {
        b.emit_clicked();
    }
    pump();
    let sent = scene.events.borrow().iter().find(|e| e.message == "Create").map(|e| e.form_state.to_string());
    r.check(
        "form send is refused until the required chips are picked, then carries every field",
        refused && sent.as_ref().is_some_and(|s| s.contains("figma") && s.contains("Ada") && s.contains("budget")),
        format!("{sent:?}"),
    );
    let scales = scene.first("Slider").map(|w| dt::slider_scales(&w)).unwrap_or_default();
    if let Some(s) = scales.first() {
        s.set_value(70.0);
    }
    pump();
    let state = serde_json::to_string(&scene.view.state_snapshot()).unwrap_or_default();
    r.check("Slider writes a number list", scales.len() == 1 && state.contains("[70"), state);
}

fn layout_checks(r: &mut Report, scene: &Scene, rendered: &mut BTreeSet<String>) {
    let root = scene.view.widget();
    let switcher = find::<gtk::StackSwitcher>(&root);
    r.check("Tabs has a native tab switcher", switcher.is_some(), "");
    let expanders: Vec<gtk::Expander> = find_all(&root);
    r.check("Accordion has one expander per item", expanders.len() == 2, format!("{}", expanders.len()));
    let opt = scene.first("OptionCards").map(|w| dt::choice_buttons(&w)).unwrap_or_default();
    let selected = opt.iter().filter(|(_, b)| b.is_active()).map(|(v, _)| v.clone()).collect::<Vec<_>>();
    r.check(
        "OptionCards show OptionCard items with the default picked",
        opt.len() == 2 && selected == ["s"],
        format!("{selected:?}"),
    );
    if opt.len() == 2 {
        rendered.insert("OptionCard".into());
    }
    // A card block with an action: clicking an item sends the plan with the item's context.
    let item = scene.first("ContextCardItem");
    if let Some(w) = &item {
        // Keyboard: Enter on the focused card.
        w.grab_focus();
        let ctl = w
            .observe_controllers()
            .into_iter()
            .filter_map(|c| c.ok())
            .find_map(|c| c.downcast::<gtk::EventControllerKey>().ok());
        if let Some(k) = ctl {
            k.emit_by_name::<bool>(
                "key-pressed",
                &[&gtk::gdk::Key::Return.into_glib(), &36u32, &gtk::gdk::ModifierType::empty()],
            );
        }
    }
    pump();
    let ev = scene.events.borrow().iter().find(|e| e.message == "Open card").map(|e| e.params.to_string());
    r.check(
        "card item activation sends the block action with the item context",
        ev.as_ref().is_some_and(|p| p.contains("c1") && p.contains("Weekly sync")),
        format!("{ev:?}"),
    );
}

fn modal_checks(r: &mut Report, scene: &Scene) {
    let modal = scene.first("Modal").and_then(|w| dt::modal_window(&w));
    let open = modal.as_ref().is_some_and(|w| w.is_visible() && w.is_modal());
    r.check("Modal opens a native modal window", open, "");
    let texts = modal.as_ref().map(|w| visible_texts(w.upcast_ref())).unwrap_or_default();
    r.check("Modal shows its children", texts.iter().any(|t| t == "Inside the modal"), format!("{texts:?}"));
    if let Some(w) = &modal {
        w.close();
    }
    pump();
    r.check("Modal closes", modal.as_ref().is_some_and(|w| !w.is_visible()), "");
}

fn edit_checks(r: &mut Report, scene: &Scene) {
    let w = scene.first("EditableTable");
    let cells = w.as_ref().map(dt::editable_cells).unwrap_or_default();
    r.check("EditableTable builds native cells", cells.len() == 2 && cells[0].len() == 3, format!("{}", cells.len()));
    if let Some(e) = cells.first().and_then(|row| row.first()).and_then(|c| c.downcast_ref::<gtk::Entry>()) {
        e.set_text("Alex Q. Kim");
    }
    pump();
    let save = w
        .as_ref()
        .map(find_all::<gtk::Button>)
        .unwrap_or_default()
        .into_iter()
        .find(|b| b.label().as_deref() == Some("Save Changes"));
    r.check("an edit shows Save Changes", save.as_ref().is_some_and(|b| b.is_visible() && b.is_mapped()), "");
    if let Some(b) = save {
        b.emit_clicked();
    }
    pump();
    let state = serde_json::to_string(&scene.view.state_snapshot()).unwrap_or_default();
    let sent = scene.events.borrow().iter().any(|e| e.message.contains("Save Changes"));
    r.check("Save Changes writes the rows and sends", sent && state.contains("Alex Q. Kim"), state);
}

/// Pending references while streaming: a list names `chart` and `notes` before they are
/// written; each shows a sized placeholder that the real widget replaces in place, and a
/// focused input keeps its widget and focus through the re-parses.
fn placeholder_checks(r: &mut Report, window: &gtk::Window) {
    let src = "root = Stack([name, chart, notes], \"column\", \"m\")\nname = Input(\"name\", \"Your name\")\nchart = BarChart([\"A\", \"B\"], [Series(\"x\", [1, 2])])\nnotes = TextContent(\"All done.\")\n";
    let scene = Scene::new(window, "", ViewOptions::default());
    let pending_seen = Rc::new(RefCell::new(0usize));
    let cut = src.find("chart =").unwrap();
    for ch in src[..cut].chars() {
        scene.view.push(&ch.to_string()).unwrap();
    }
    pump_for(Duration::from_millis(100));
    let placeholders = |s: &Scene| s.mounted().into_iter().filter(|(c, _)| c == openui_gtk::PENDING_COMPONENT).count();
    *pending_seen.borrow_mut() = placeholders(&scene);
    r.check(
        "two pending references stream as placeholders",
        *pending_seen.borrow() == 2,
        format!("{}", pending_seen.borrow()),
    );
    let input = scene.first("Input");
    let entry = input.as_ref().and_then(find::<gtk::Entry>);
    if let Some(e) = &entry {
        e.grab_focus();
        type_into(e, "Ada");
    }
    pump();
    for ch in src[cut..].chars() {
        scene.view.push(&ch.to_string()).unwrap();
    }
    scene.view.finish().unwrap();
    pump_for(Duration::from_millis(150));
    r.check(
        "placeholders are replaced by the real widgets",
        placeholders(&scene) == 0 && scene.first("BarChart").is_some(),
        "",
    );
    let same = scene.first("Input").zip(input).is_some_and(|(a, b)| a == b);
    // The window's focus widget (Xvfb has no window manager, so `has-focus` needs an active
    // window; the focus widget is what GTK restores).
    let focused = entry.as_ref().is_some_and(|e| {
        GtkWindowExt::focus(window).is_some_and(|f| &f == e.upcast_ref::<gtk::Widget>() || f.is_ancestor(e))
    });
    let text = entry.as_ref().map(|e| e.text().to_string()).unwrap_or_default();
    r.check(
        "the input keeps its widget, text and focus through the stream",
        same && focused && text == "Ada",
        format!("{same} {focused} {text:?}"),
    );
    // Placeholders are on by default (0.2.0); `with_placeholders(false)` gives upstream's
    // behaviour back: the same stream shows no placeholder.
    let plain = Scene::new(window, "", ViewOptions::default().with_placeholders(false));
    plain.view.push(&src[..cut]).unwrap();
    pump();
    r.check("placeholders can be turned off", placeholders(&plain) == 0, "");
}
