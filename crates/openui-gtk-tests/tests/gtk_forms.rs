//! M2 forms, actions, queries and mutations through real GTK widgets (signal level), run under
//! `xvfb-run`. Each check drives the widget the way GTK's own input handling does (typing via
//! GtkText/GtkTextView `insert-at-cursor`, `backspace`, `clicked`, `toggled`, GtkRange
//! `change-value`/`move-slider`, GtkDropDown `selected`, GtkCalendar `day-selected`) and
//! checks the program state, host events, tool calls and the widgets.
//!
//! Real X11 keyboard/mouse input is a separate suite (`gtk_walkthrough`). Results:
//! `artifacts/test-results/gtk-forms.json`.

#[path = "common/mod.rs"]
mod common;

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use common::*;
use gtk::glib;
use gtk::prelude::*;
use openui_gtk::{
    HostEvent, Library, OpenUiView, ToolCall, ToolError, ToolOptions, ToolResponder, ViewEvent, ViewOptions, sync_tool,
};
use serde_json::{Value as J, json};

fn lib() -> Library {
    Library::intelligent_ui()
}

struct Scene {
    view: OpenUiView,
    events: Rc<RefCell<Vec<HostEvent>>>,
}

impl Scene {
    fn new(window: &gtk::Window, program: &str) -> Scene {
        let view = OpenUiView::new(lib(), ViewOptions::default());
        Self::attach(window, view, program)
    }

    fn attach(window: &gtk::Window, view: OpenUiView, program: &str) -> Scene {
        window.set_child(Some(&view.widget()));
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
        pump();
        Scene { view, events }
    }

    fn state(&self, k: &str) -> J {
        self.view.state_snapshot().get(k).cloned().unwrap_or(J::Null)
    }

    fn w(&self, id: &str) -> gtk::Widget {
        widget_of(&self.view, id).unwrap_or_else(|| panic!("no widget for {id}"))
    }

    fn entry(&self, id: &str) -> gtk::Entry {
        find::<gtk::Entry>(&self.w(id)).expect("entry")
    }

    fn click(&self, id: &str) {
        self.w(id).downcast::<gtk::Button>().expect("button").emit_clicked();
        pump();
    }

    fn label(&self, id: &str) -> String {
        visible_texts(&self.w(id)).join(" | ")
    }

    fn codes(&self) -> Vec<String> {
        self.view.diagnostics().into_iter().map(|d| d.code).collect()
    }
}

/// A JSON number as f64 (integers and floats compare alike).
fn num(v: &J) -> Option<f64> {
    v.as_f64()
}

/// The field frame's error line (last child of the frame).
fn error_text(w: &gtk::Widget) -> Option<String> {
    let l = w.last_child()?.downcast::<gtk::Label>().ok()?;
    l.is_visible().then(|| l.text().to_string())
}

/// A visible `openui-required` star anywhere inside `w` (Checkbox puts it after the check's label).
fn visible_star(w: &gtk::Widget) -> bool {
    let shown = |m: &gtk::Widget| {
        let mut at = Some(m.clone());
        while let Some(x) = at {
            if !x.is_visible() {
                return false;
            }
            if &x == w {
                return true;
            }
            at = x.parent();
        }
        false
    };
    let mut stack = vec![w.clone()];
    while let Some(x) = stack.pop() {
        if x.has_css_class("openui-required")
            && x.downcast_ref::<gtk::Label>().is_some_and(|l| l.text() == "*")
            && shown(&x)
        {
            return true;
        }
        let mut c = x.first_child();
        while let Some(ch) = c {
            c = ch.next_sibling();
            stack.push(ch);
        }
    }
    false
}

fn required_mark(w: &gtk::Widget) -> bool {
    w.first_child()
        .and_then(|h| h.last_child())
        .is_some_and(|m| m.is_visible() && m.parent().is_some_and(|p| p.is_visible()))
}

// ---------------------------------------------------------------------------------------------

fn input_text(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$q = ""
$n = 5
root = Col([q, n, lit, other, setq, setn])
q = Input($q, "Query", "text", "Type here")
n = Input($n, "Amount", "number")
lit = Input("seed", "Literal")
other = Text("q=" + $q + " n=" + $n)
setq = Button("Set", @Set($q, "from model"))
setn = Button("SetN", @Set($n, 42))
"#,
    );
    let q = s.entry("q");
    r.check(
        "Input: label, placeholder and native GtkEntry",
        s.label("q").contains("Query") && q.placeholder_text().as_deref() == Some("Type here"),
        format!("labels={:?}", s.label("q")),
    );
    r.check(
        "Input: a literal value shows without writing state (signal guard)",
        s.entry("lit").text() == "seed"
            && !s.view.state_snapshot().contains_key("Literal")
            && !s.view.state_snapshot().contains_key("lit"),
        format!("state keys={:?}", s.view.state_snapshot().keys().collect::<Vec<_>>()),
    );
    let text = "héllo 👋🏽 שלום 日本 e\u{301}";
    type_into(&q, text);
    pump();
    r.check(
        "Input: Unicode (emoji, RTL, CJK, combining) reaches state exactly",
        s.state("$q") == json!(text),
        format!("$q={}", s.state("$q")),
    );
    q.grab_focus();
    q.select_region(1, 4);
    let before = q.selection_bounds();
    s.click("setn");
    let n = s.entry("n");
    r.check(
        "Input: unrelated update keeps instance, text, selection and focus",
        s.entry("q") == q
            && q.text() == text
            && q.selection_bounds() == before
            && q.state_flags().contains(gtk::StateFlags::FOCUS_WITHIN)
            && n.text() == "42",
        format!("sel {:?} -> {:?}, n={:?}", before, q.selection_bounds(), n.text()),
    );
    q.set_position(2);
    s.click("setq");
    r.check(
        "Input: explicit state change (@Set) updates the control",
        q.text() == "from model" && s.state("$q") == json!("from model"),
        format!("text={:?}", q.text()),
    );
    type_into(&n, "1.");
    pump();
    r.check(
        "Input number: draft \"1.\" stays shown while 1 is stored",
        num(&s.state("$n")) == Some(1.0) && n.text() == "1.",
        format!("$n={} text={:?}", s.state("$n"), n.text()),
    );
    type_into(&n, "-");
    pump();
    r.check(
        "Input number: emptied stores null; \"-\" is not a number and is not stored",
        s.state("$n") == J::Null && n.text() == "-",
        format!("$n={} text={:?}", s.state("$n"), n.text()),
    );
    q.grab_focus();
    pump();
    r.check("Input number: blur shows the stored value again", n.text().is_empty(), format!("text={:?}", n.text()));
    type_into(&n, "1,200");
    pump();
    r.check(
        "Input number: \"1,200\" stores 1200",
        num(&s.state("$n")) == Some(1200.0),
        format!("$n={}", s.state("$n")),
    );
    let lit = s.entry("lit");
    type_into(&lit, "x");
    pump();
    r.check(
        "Input: an unbound field writes a page-level form field",
        s.view.state_snapshot().get("lit") == Some(&json!({"value": "x", "componentType": "input"}))
            && lit.text() == "x",
        format!("lit={:?}", s.view.state_snapshot().get("lit")),
    );
    r.check("Input: other text reflects the state", s.label("other") == "q=from model n=1200", s.label("other"));
}

fn textarea(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$t = ""
root = Col([ta, ta2, set])
ta = TextArea($t, "Notes", "Write here", 5)
ta2 = TextArea("", null, "No label", 50)
set = Button("Set", @Set($t, "model text"))
"#,
    );
    let tv = find::<gtk::TextView>(&s.w("ta")).unwrap();
    let placeholder_visible = |w: &gtk::Widget| {
        find_all::<gtk::Label>(w).iter().any(|l| l.has_css_class("openui-placeholder") && l.is_visible())
    };
    let before = placeholder_visible(&s.w("ta"));
    tv.grab_focus();
    tv.emit_insert_at_cursor("line one\nline two ✓");
    pump();
    r.check(
        "TextArea: typing (GtkTextView insert-at-cursor) writes multi-line Unicode",
        s.state("$t") == json!("line one\nline two ✓"),
        format!("$t={}", s.state("$t")),
    );
    r.check(
        "TextArea: placeholder shows when empty, hides after typing",
        before && !placeholder_visible(&s.w("ta")),
        "",
    );
    let lh = |tv: &gtk::TextView| tv.pango_context().metrics(None, None).height() / gtk::pango::SCALE;
    let h = |id: &str| find::<gtk::ScrolledWindow>(&s.w(id)).unwrap().min_content_height();
    let tv2 = find::<gtk::TextView>(&s.w("ta2")).unwrap();
    r.check(
        "TextArea: rows sets the height (5 rows; 50 clamps to 20)",
        h("ta") == 5 * lh(&tv) + 16 && h("ta2") == 20 * lh(&tv2) + 16,
        format!("heights {} / {}, line {}", h("ta"), h("ta2"), lh(&tv)),
    );
    let buffer_pos = tv.buffer().cursor_position();
    s.click("set");
    let b = tv.buffer();
    r.check(
        "TextArea: @Set replaces the text in place",
        b.text(&b.start_iter(), &b.end_iter(), false) == "model text"
            && find::<gtk::TextView>(&s.w("ta")).unwrap() == tv,
        format!("cursor was {buffer_pos}"),
    );
}

fn select(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$color = "green"
$tick = 0
root = Col([sel, sel2, bump, t])
sel = Select($color, ["red", {value: "green", label: "Green"}, {value: "blue", label: "Blue"}], "Color", "Pick one")
sel2 = Select("", ["a", "b"], null, "Pick a letter")
bump = Button("Bump", @Set($tick, $tick + 1))
t = Text("tick " + $tick)
"#,
    );
    let dd = find::<gtk::DropDown>(&s.w("sel")).unwrap();
    let model = dd.model().and_downcast::<gtk::StringList>().unwrap();
    let labels: Vec<String> = (0..model.n_items()).filter_map(|i| model.string(i)).map(|s| s.to_string()).collect();
    r.check(
        "Select: native GtkDropDown with option labels and the bound value selected",
        labels == ["red", "Green", "Blue"] && dd.selected() == 1,
        format!("labels={labels:?} selected={}", dd.selected()),
    );
    let dd2 = find::<gtk::DropDown>(&s.w("sel2")).unwrap();
    r.check(
        "Select: nothing chosen shows the placeholder and writes no state",
        dd2.selected() == gtk::INVALID_LIST_POSITION
            && s.label("sel2").contains("Pick a letter")
            && !s.view.state_snapshot().contains_key("sel2"),
        s.label("sel2"),
    );
    dd.set_selected(2);
    pump();
    r.check(
        "Select: picking a row writes the option's value",
        s.state("$color") == json!("blue"),
        format!("{}", s.state("$color")),
    );
    // What a click on the dropdown does: its internal toggle button pops the list up.
    match find::<gtk::ToggleButton>(dd.upcast_ref()) {
        Some(t) => t.set_active(true),
        None => dd.emit_by_name::<()>("activate", &[]),
    }
    pump();
    let popover = find::<gtk::Popover>(dd.upcast_ref());
    let open_before = popover.as_ref().is_some_and(|p| p.is_visible());
    s.click("bump");
    s.click("bump");
    let open_after = popover.as_ref().is_some_and(|p| p.is_visible());
    r.check(
        "Select: an open dropdown stays open and keeps its selection across unrelated updates",
        open_before && open_after && dd.selected() == 2 && s.label("t") == "tick 2",
        format!("open {open_before}->{open_after}, selected={}", dd.selected()),
    );
    if let Some(p) = &popover {
        p.popdown();
    }
    pump();
    let focus = GtkWindowExt::focus(win);
    r.check(
        "Select: closing the popup returns keyboard focus to the dropdown (not a hidden row)",
        focus.as_ref().is_some_and(|f| f.is_ancestor(&dd) && f.is_visible() && f.is_mapped()),
        format!("{:?}", focus.map(|f| f.type_().name())),
    );
    s.view
        .set_program(
            r#"$color = "green"
$tick = 0
root = Col([sel, sel2, bump, t])
sel = Select($color, [{value: "blue", label: "Blue"}, "red", {value: "green", label: "Green"}], "Color")
sel2 = Select("", ["a", "b"], null, "Pick a letter")
bump = Button("Bump", @Set($tick, $tick + 1))
t = Text("tick " + $tick)
"#,
        )
        .unwrap();
    pump();
    let same = find::<gtk::DropDown>(&s.w("sel")).unwrap() == dd;
    r.check(
        "Select: reordered options keep the selected value (identity by value, same widget)",
        same && dd.selected() == 0 && s.state("$color") == json!("blue"),
        format!("same={same} selected={} $color={}", dd.selected(), s.state("$color")),
    );
    s.view.apply_patch(r#"sel = Select($color, ["red", {value: "green", label: "Green"}], "Color")"#).unwrap();
    pump();
    r.check(
        "Select: a removed selected option clears the display, not the state",
        dd.selected() == gtk::INVALID_LIST_POSITION
            && s.state("$color") == json!("blue")
            && s.label("sel").contains("Choose"),
        format!("selected={} labels={}", dd.selected(), s.label("sel")),
    );
}

fn choices(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$mode = "week"
$size = "m"
$plan = ""
$done = false
root = Col([seg, rad, pills, cards, cb])
seg = SegmentedControl($mode, ["day", "week", {value: "month", label: "Month"}], true)
rad = RadioGroup($size, ["s", "m", "l"], "Size")
pills = RadioGroup($size, ["s", "m", "l"], "Size pills", "pills")
cards = RadioGroup($plan, [{value: "free", label: "Free", description: "For one person"}, {value: "pro", label: "Pro", description: "For teams"}], "Plan", "cards")
cb = Checkbox($done, "Buy milk", true)
"#,
    );
    let seg = find_all::<gtk::ToggleButton>(&s.w("seg"));
    let active: Vec<bool> = seg.iter().map(|t| t.is_active()).collect();
    r.check(
        "SegmentedControl: grouped toggle buttons, bound value active, block is homogeneous",
        seg.len() == 3 && active == [false, true, false] && s.w("seg").downcast::<gtk::Box>().unwrap().is_homogeneous(),
        format!("{active:?}"),
    );
    seg[2].set_active(true);
    pump();
    let active: Vec<bool> = seg.iter().map(|t| t.is_active()).collect();
    r.check(
        "SegmentedControl: clicking an option writes its value",
        s.state("$mode") == json!("month") && active == [false, false, true],
        format!("{} {active:?}", s.state("$mode")),
    );
    let radios = find_all::<gtk::CheckButton>(&s.w("rad"));
    r.check("RadioGroup list: radio check buttons, bound value active", radios.len() == 3 && radios[1].is_active(), "");
    radios[2].set_active(true);
    pump();
    let pills = find_all::<gtk::ToggleButton>(&s.w("pills"));
    r.check(
        "RadioGroup: a pick writes the value and the other control bound to it follows",
        s.state("$size") == json!("l") && pills.len() == 3 && pills[2].is_active() && !pills[1].is_active(),
        format!("$size={}", s.state("$size")),
    );
    let cards = find_all::<gtk::ToggleButton>(&s.w("cards"));
    let texts = s.label("cards");
    r.check(
        "RadioGroup cards: option descriptions shown, none active for an empty value",
        cards.len() == 2 && texts.contains("For teams") && cards.iter().all(|c| !c.is_active()),
        texts,
    );
    cards[1].set_active(true);
    pump();
    r.check("RadioGroup cards: click writes the value", s.state("$plan") == json!("pro"), "");
    let cb = find::<gtk::CheckButton>(&s.w("cb")).unwrap();
    let label = cb.child().and_then(|row| row.first_child()).and_downcast::<gtk::Label>().unwrap();
    cb.set_active(true);
    pump();
    let struck = label.has_css_class("openui-strike");
    cb.set_active(false);
    pump();
    r.check(
        "Checkbox: toggling writes a boolean; lineThrough strikes the label only while checked",
        struck
            && !label.has_css_class("openui-strike")
            && s.state("$done") == json!(false)
            && label.text() == "Buy milk",
        format!("struck={struck}"),
    );
}

fn slider(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$v = 3
$p = 40
$f = 0
root = Col([s1, s2, s3, s4, set])
s1 = Slider($v, 0, 10, 0.5, "Volume", null, [{value: 0, label: "Low <b>"}, {value: 10, label: "High"}, {value: 99, label: "out"}])
s2 = Slider($p, 0, 100, 5, "Share", "%")
s3 = Slider(500, 0, 1000, 10, "Budget", "$")
s4 = Slider($f, 0, 1, 0.1)
set = Button("Set", @Set($v, 2))
"#,
    );
    let sc = |id: &str| find::<gtk::Scale>(&s.w(id)).unwrap();
    let s1 = sc("s1");
    r.check(
        "Slider: native GtkScale with range, value and readout",
        s1.value() == 3.0
            && s1.adjustment().upper() == 10.0
            && s.label("s1").contains("Volume")
            && s.label("s1").contains('3'),
        s.label("s1"),
    );
    let _: bool = s1.emit_by_name("change-value", &[&gtk::ScrollType::Jump, &7.3f64]);
    pump();
    r.check(
        "Slider: pointer value snaps to the step (7.3 -> 7.5)",
        num(&s.state("$v")) == Some(7.5) && s1.value() == 7.5,
        format!("{}", s.state("$v")),
    );
    s1.emit_by_name::<()>("move-slider", &[&gtk::ScrollType::StepForward]);
    pump();
    r.check(
        "Slider: keyboard step (move-slider) adds one step",
        num(&s.state("$v")) == Some(8.0),
        format!("{}", s.state("$v")),
    );
    let _: bool = s1.emit_by_name("change-value", &[&gtk::ScrollType::Jump, &99f64]);
    pump();
    r.check("Slider: values clamp to max", num(&s.state("$v")) == Some(10.0), format!("{}", s.state("$v")));
    let s4 = sc("s4");
    let _: bool = s4.emit_by_name("change-value", &[&gtk::ScrollType::Jump, &0.30000000000000004f64]);
    pump();
    r.check(
        "Slider: no float noise (0.1 steps store 0.3)",
        num(&s.state("$f")) == Some(0.3),
        format!("{}", s.state("$f")),
    );
    r.check(
        "Slider: unit readouts (45% style, $ prefix) and literal values do not write state",
        s.label("s2").contains("40%")
            && s.label("s3").contains("$500")
            && !s.view.state_snapshot().contains_key("Budget"),
        format!("{} / {}", s.label("s2"), s.label("s3")),
    );
    s.click("set");
    r.check(
        "Slider: explicit @Set moves the same scale",
        s1.value() == 2.0 && sc("s1") == s1,
        format!("{}", s1.value()),
    );
}

fn date_picker(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$d = "2028-02-28"
$bad = "2026-02-30"
root = Col([dp, dp2, dp3])
dp = DatePicker($d, "Arrival", "2028-02-01", "2028-02-29")
dp2 = DatePicker($bad, "Bad")
dp3 = DatePicker("", "Unset")
"#,
    );
    let cal = find::<gtk::Calendar>(&s.w("dp")).unwrap();
    let d = cal.date();
    r.check(
        "DatePicker: shows the bound date and selects it in the GtkCalendar",
        s.label("dp").contains("Feb 28, 2028") && (d.year(), d.month(), d.day_of_month()) == (2028, 2, 28),
        s.label("dp"),
    );
    let pick = |y: i32, m: i32, day: i32| {
        cal.select_day(&glib::DateTime::from_local(y, m, day, 12, 0, 0.0).unwrap());
        cal.emit_by_name::<()>("day-selected", &[]);
        pump();
    };
    pick(2028, 2, 29);
    r.check(
        "DatePicker: leap day 2028-02-29 is stored as YYYY-MM-DD",
        s.state("$d") == json!("2028-02-29") && s.label("dp").contains("Feb 29, 2028"),
        format!("{} {}", s.state("$d"), s.label("dp")),
    );
    pick(2028, 3, 1);
    r.check(
        "DatePicker: a pick after max is refused with upstream's message",
        s.state("$d") == json!("2028-02-29")
            && error_text(&s.w("dp")).as_deref() == Some("Choose Feb 29, 2028 or earlier"),
        format!("{:?}", error_text(&s.w("dp"))),
    );
    pick(2028, 1, 31);
    r.check(
        "DatePicker: a pick before min is refused",
        s.state("$d") == json!("2028-02-29")
            && error_text(&s.w("dp")).as_deref() == Some("Choose Feb 1, 2028 or later"),
        format!("{:?}", error_text(&s.w("dp"))),
    );
    pick(2028, 2, 10);
    r.check(
        "DatePicker: a valid pick clears the range message",
        s.state("$d") == json!("2028-02-10") && error_text(&s.w("dp")).is_none(),
        format!("{}", s.state("$d")),
    );
    r.check(
        "DatePicker: an impossible stored date (2026-02-30) and empty show no date",
        s.label("dp2").contains("Pick a date")
            && s.label("dp3").contains("Pick a date")
            && s.state("$bad") == json!("2026-02-30"),
        format!("{} / {}", s.label("dp2"), s.label("dp3")),
    );
}

fn timer(r: &mut Report, win: &gtk::Window) {
    let program = r#"$left = 3
root = Col([tm, done])
tm = Timer($left, "Tea")
done = Text($left == 0 ? "done" : "waiting")
"#;
    let s = Scene::new(win, program);
    let buttons = || find_all::<gtk::Button>(&s.w("tm"));
    let btn_text = |b: &gtk::Button| visible_texts(b.upcast_ref()).join("");
    let (toggle, reset) = (buttons()[0].clone(), buttons()[1].clone());
    r.check(
        "Timer: shows m:ss and label; Start enabled, Reset disabled",
        s.label("tm").contains("0:03")
            && s.label("tm").contains("Tea")
            && btn_text(&toggle) == "Start"
            && !reset.is_sensitive(),
        s.label("tm"),
    );
    toggle.emit_clicked();
    let ticked = pump_until(Duration::from_millis(1600), || num(&s.state("$left")) == Some(2.0));
    r.check(
        "Timer: Start counts the bound seconds down once a second",
        ticked && btn_text(&toggle) == "Pause",
        format!("{}", s.state("$left")),
    );
    toggle.emit_clicked();
    pump_for(Duration::from_millis(1300));
    r.check(
        "Timer: Pause stops the countdown",
        num(&s.state("$left")) == Some(2.0) && btn_text(&toggle) == "Resume",
        format!("{} {}", s.state("$left"), btn_text(&toggle)),
    );
    toggle.emit_clicked();
    let finished = pump_until(Duration::from_millis(3500), || num(&s.state("$left")) == Some(0.0));
    pump();
    r.check(
        "Timer: Resume runs to 0, then stops; other statements react ($left == 0)",
        finished && !toggle.is_sensitive() && s.label("done") == "done" && s.w("tm").has_css_class("openui-timer-done"),
        format!("{} {}", s.state("$left"), s.label("done")),
    );
    reset.emit_clicked();
    pump();
    r.check(
        "Timer: Reset restores the value it started from",
        num(&s.state("$left")) == Some(3.0) && !reset.is_sensitive(),
        format!("{}", s.state("$left")),
    );
    toggle.emit_clicked();
    pump_until(Duration::from_millis(1600), || num(&s.state("$left")) == Some(2.0));
    s.view.set_program("$left = 3\nroot = Col([done])\ndone = Text(\"gone\")").unwrap();
    pump();
    let at_removal = s.state("$left");
    pump_for(Duration::from_millis(1500));
    r.check(
        "Timer teardown: removing a running timer stops its ticks",
        s.state("$left") == at_removal,
        format!("{at_removal} -> {}", s.state("$left")),
    );

    // Dropping the whole view while a timer runs: the source stops, the widget is freed.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let s2 = Scene::attach(win, view, program);
    let root_weak = s2.w("tm").downgrade();
    find_all::<gtk::Button>(&s2.w("tm"))[0].emit_clicked();
    pump();
    win.set_child(None::<&gtk::Widget>);
    drop(s2);
    pump_for(Duration::from_millis(1300));
    r.check(
        "Timer teardown: dropping the view while running frees the widget, no tick panics",
        root_weak.upgrade().is_none(),
        "",
    );
}

fn forms(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$name = ""
root = Col([f, outside])
f = Form([name, email, age, bio, code, plan, agree, news, when, send, plus])
name = Input($name, "Name", "text", null, {required: true, minLength: 2})
email = Input("", "Email", "text", "you@example.com", {required: true, email: true})
age = Input("", "Age", "number", null, {min: 18, max: 120})
bio = TextArea("", "Bio", null, 3, {maxLength: 10})
code = Input("", "Code", "text", null, {pattern: "^[A-Z]{3}$"})
plan = Select("", ["free", "pro"], "Plan", null, {required: true})
agree = Checkbox(false, "I agree", false, {required: true})
news = Checkbox(false, "Send me news")
when = DatePicker("", "When", null, null, {required: true})
send = Button("Send", @ToAssistant("Submit form"))
plus = Button("+", @Set($name, $name + "x"))
outside = Input("", "Outside", "text", null, {required: true})
"#,
    );
    r.check(
        "Form: required fields inside a form show the marker; outside a form they do not",
        required_mark(&s.w("name"))
            && required_mark(&s.w("email"))
            && !required_mark(&s.w("age"))
            && !required_mark(&s.w("outside")),
        "",
    );
    r.check(
        "Form: a required Checkbox shows the star after its label; an optional one does not",
        visible_star(&s.w("agree")) && !visible_star(&s.w("news")),
        "",
    );
    r.check(
        "Form: native container has the form accessible role",
        s.w("f").accessible_role() == gtk::AccessibleRole::Form,
        format!("{:?}", s.w("f").accessible_role()),
    );
    s.click("send");
    let errs: Vec<Option<String>> =
        ["name", "email", "age", "plan", "agree", "when", "code"].iter().map(|id| error_text(&s.w(id))).collect();
    r.check(
        "Form: a send with failing fields sends nothing and shows each first failing rule",
        s.events.borrow().is_empty()
            && errs[0].as_deref() == Some("This field is required")
            && errs[1].as_deref() == Some("This field is required")
            && errs[2].is_none()
            && errs[3].as_deref() == Some("This field is required")
            && errs[4].as_deref() == Some("This field is required")
            && errs[5].as_deref() == Some("This field is required")
            && errs[6].is_none(),
        format!("{errs:?}"),
    );
    r.check("Form: a failing entry gets the error style", s.entry("email").has_css_class("error"), "");
    s.click("plus");
    r.check(
        "Form: a @Set-only button runs without validating",
        s.state("$name") == json!("x") && s.events.borrow().is_empty(),
        format!("$name={}", s.state("$name")),
    );
    r.check("Form: running a @Set plan keeps the other fields' errors", error_text(&s.w("email")).is_some(), "");
    let email = s.entry("email");
    type_into(&email, "nope");
    pump();
    r.check("Form: editing a field clears its error at once", error_text(&s.w("email")).is_none(), "");
    s.entry("name").grab_focus();
    pump();
    r.check(
        "Form: leaving a field checks it (blur)",
        error_text(&s.w("email")).as_deref() == Some("Please enter a valid email"),
        format!("{:?}", error_text(&s.w("email"))),
    );
    // Fill everything valid.
    type_into(&s.entry("name"), "Ada");
    type_into(&email, "ada@x.io");
    type_into(&s.entry("age"), "10");
    let bio = find::<gtk::TextView>(&s.w("bio")).unwrap();
    bio.emit_insert_at_cursor("short");
    type_into(&s.entry("code"), "abc");
    find::<gtk::DropDown>(&s.w("plan")).unwrap().set_selected(1);
    find::<gtk::CheckButton>(&s.w("agree")).unwrap().set_active(true);
    let cal = find::<gtk::Calendar>(&s.w("when")).unwrap();
    cal.select_day(&glib::DateTime::from_local(2027, 3, 14, 12, 0, 0.0).unwrap());
    cal.emit_by_name::<()>("day-selected", &[]);
    pump();
    s.click("send");
    r.check(
        "Form: number min and pattern rules block the send",
        s.events.borrow().is_empty()
            && error_text(&s.w("age")).as_deref() == Some("Must be at least 18")
            && error_text(&s.w("code")).as_deref() == Some("Invalid format"),
        format!("{:?} {:?}", error_text(&s.w("age")), error_text(&s.w("code"))),
    );
    type_into(&s.entry("age"), "30");
    type_into(&s.entry("code"), "ABC");
    pump();
    s.click("send");
    let ev = s.events.borrow().first().cloned();
    let fs = ev.as_ref().map(|e| e.form_state.clone()).unwrap_or(J::Null);
    r.check(
        "Form: a valid send emits one event with the form's fields as {value, componentType}",
        s.events.borrow().len() == 1
            && ev.as_ref().is_some_and(|e| e.message == "Submit form" && e.form_name.as_deref() == Some("f"))
            && fs["f"]["email"] == json!({"value": "ada@x.io", "componentType": "input"})
            && fs["f"]["age"] == json!({"value": 30, "componentType": "input"})
            && fs["f"]["plan"] == json!({"value": "pro", "componentType": "select"})
            && fs["f"]["agree"] == json!({"value": true, "componentType": "checkbox"})
            && fs["f"]["when"] == json!({"value": "2027-03-14", "componentType": "date-picker"})
            && fs["f"]["bio"] == json!({"value": "short", "componentType": "textarea"})
            && fs["f"].get("name").is_none(),
        format!("{fs}"),
    );
    r.check(
        "Form: all errors cleared after a valid send",
        ["name", "email", "age", "plan", "agree", "when", "code", "bio"]
            .iter()
            .all(|id| error_text(&s.w(id)).is_none()),
        "",
    );
    email.emit_activate();
    pump();
    email.emit_activate();
    pump();
    r.check(
        "Form: Enter in a field submits through the form's send button, once per Enter",
        s.events.borrow().len() == 3,
        format!("{} events", s.events.borrow().len()),
    );
    let outside = s.entry("outside");
    outside.emit_activate();
    pump();
    r.check(
        "Form: Enter outside a form sends nothing; rules outside a form never show",
        s.events.borrow().len() == 3 && error_text(&s.w("outside")).is_none(),
        "",
    );
}

fn buttons(r: &mut Report, win: &gtk::Window) {
    let s = Scene::new(
        win,
        r#"$c = 0
root = Col([b1, b2, b3, b4, ib, ib2, pr, pr2, pr3, pr4, pr5])
b1 = Button("Save", null, "solid", "primary", "lg", "check")
b2 = Button("Delete", @Set($c, $c + 1), "outline", "danger", "sm", null, false, true)
b3 = Button("Off", @Set($c, 100), "soft", null, null, null, true)
b4 = Button("Ghost", @Set($c, $c + 10), "ghost", "success")
ib = IconButton("plus", @Set($c, $c + 1), "Add one")
ib2 = IconButton("nonexistent-icon", null, "Mystery")
pr = Pressable([Text("Tile A"), Text("12 items")], @ToAssistant("picked"), true, 2, "info", "lg")
pr2 = Pressable([Text("Tile B")])
pr3 = Pressable([Text("Swatch")], null, false, 1, "rgb(253, 230, 138)", 20)
pr4 = Pressable([Text("Dark")], null, false, 1, "rgb(20, 30, 60)", "18px")
pr5 = Pressable([Text("Bad")], null, false, 1, "red; } * { color: red", "1e9; }")
"#,
    );
    let b = |id: &str| s.w(id).downcast::<gtk::Button>().unwrap();
    let icon = find::<gtk::Image>(b("b1").upcast_ref());
    r.check(
        "Button: solid primary is the suggested action; size lg; Lucide icon shown",
        b("b1").has_css_class("suggested-action")
            && b("b1").has_css_class("openui-size-lg")
            && icon.is_some_and(|i| {
                openui_gtk::__data_testing::icon_info(i.upcast_ref()) == Some(("check", true)) && i.is_visible()
            }),
        format!("{:?}", b("b1").css_classes()),
    );
    s.click("b1");
    r.check(
        "Button: without an action it sends its label",
        s.events.borrow().last().is_some_and(|e| e.kind == "continue_conversation" && e.message == "Save"),
        "",
    );
    r.check(
        "Button: outline danger sm block",
        b("b2").has_css_class("openui-btn-outline")
            && b("b2").has_css_class("openui-color-danger")
            && !b("b2").has_css_class("destructive-action")
            && b("b2").hexpands()
            && b("b2").has_css_class("openui-size-sm"),
        format!("{:?}", b("b2").css_classes()),
    );
    r.check(
        "Button: disabled is insensitive; ghost is flat",
        !b("b3").is_sensitive() && b("b4").has_css_class("flat"),
        "",
    );
    s.click("b2");
    for _ in 0..3 {
        s.click("ib");
    }
    r.check(
        "Button/IconButton: each click runs its plan exactly once",
        num(&s.state("$c")) == Some(4.0),
        format!("$c={}", s.state("$c")),
    );
    let ib = b("ib");
    r.check(
        "IconButton: round, icon, tooltip and accessible label",
        ib.has_css_class("circular")
            && openui_gtk::__data_testing::icon_info(ib.upcast_ref()) == Some(("plus", true))
            && ib.tooltip_text().as_deref() == Some("Add one"),
        "",
    );
    let n = s.events.borrow().len();
    s.click("ib2");
    s.click("pr2");
    r.check(
        "IconButton/Pressable without an action do nothing; unknown icon shows its label",
        s.events.borrow().len() == n && b("ib2").label().as_deref() == Some("Mystery"),
        format!("label={:?}", b("ib2").label()),
    );
    let pr = b("pr");
    let inner = pr.child().unwrap();
    s.click("pr");
    r.check(
        "Pressable: selected/background/radius/padding styling and its plan runs",
        pr.has_css_class("openui-selected")
            && pr.has_css_class("openui-bg-info")
            && pr.has_css_class("openui-radius-lg")
            && inner.margin_top() == 8
            && s.events.borrow().last().is_some_and(|e| e.message == "picked"),
        format!("{:?}", pr.css_classes()),
    );
    let (pr3, pr4, pr5) = (b("pr3"), b("pr4"), b("pr5"));
    let ink = |w: &gtk::Button| {
        let c = w.color();
        (c.red() + c.green() + c.blue()) / 3.0
    };
    r.check(
        "Pressable: a CSS color background and a numeric radius become generated rules, with readable ink",
        pr3.has_css_class("openui-raw-bg-fde68aff")
            && pr3.has_css_class("openui-raw-radius-20")
            && pr3.has_css_class("openui-on-light")
            && ink(&pr3) < 0.2
            && pr4.has_css_class("openui-raw-bg-141e3cff")
            && pr4.has_css_class("openui-raw-radius-18")
            && pr4.has_css_class("openui-on-dark")
            && ink(&pr4) > 0.8,
        format!("{:?} {:?} ink {} {}", pr3.css_classes(), pr4.css_classes(), ink(&pr3), ink(&pr4)),
    );
    r.check(
        "Pressable: text that is not a color or a length adds no class (no model text reaches CSS)",
        !pr5.css_classes()
            .iter()
            .any(|c| c.starts_with("openui-raw-") || c.starts_with("openui-bg-") || c.starts_with("openui-radius-")),
        format!("{:?}", pr5.css_classes()),
    );
}

fn streaming_guard(r: &mut Report, win: &gtk::Window) {
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let calls = Rc::new(Cell::new(0));
    let c = calls.clone();
    view.register_tool(
        "save",
        sync_tool(move |_| {
            c.set(c.get() + 1);
            Ok(json!({"ok": true}))
        }),
    )
    .unwrap();
    let s = Scene::attach(win, view, "");
    s.view.push("$x = 0\nroot = Col([go, run])\ngo = Button(\"Go\", @Set($x, 1))\nrun = Button(\"Run\", @Run(m))\nm = Mutation(\"save\", {})\n").unwrap();
    pump();
    let go = s.w("go").downcast::<gtk::Button>().unwrap();
    let insensitive = !go.is_sensitive();
    go.emit_clicked();
    s.w("run").downcast::<gtk::Button>().unwrap().emit_clicked();
    pump();
    r.check(
        "Streaming: action controls are disabled and refuse actions; no speculative mutation",
        insensitive
            && num(&s.state("$x")) == Some(0.0)
            && calls.get() == 0
            && s.codes().iter().any(|c| c == "action-while-streaming"),
        format!("calls={} codes={:?}", calls.get(), s.codes()),
    );
    s.view.finish().unwrap();
    pump();
    go.emit_clicked();
    s.w("run").downcast::<gtk::Button>().unwrap().emit_clicked();
    pump();
    r.check(
        "Streaming: after the stream ends the same buttons work",
        go.is_sensitive() && num(&s.state("$x")) == Some(1.0) && calls.get() == 1,
        format!("calls={}", calls.get()),
    );
}

type Held = Rc<RefCell<Vec<(ToolCall, ToolResponder)>>>;

fn holding_tool(view: &OpenUiView, name: &str, options: ToolOptions) -> Held {
    let held: Held = Rc::default();
    let h = held.clone();
    view.register_tool_with(name, move |c: ToolCall, resp: ToolResponder| h.borrow_mut().push((c, resp)), options)
        .unwrap();
    held
}

fn take(held: &Held) -> Option<(ToolCall, ToolResponder)> {
    let mut v = held.borrow_mut();
    if v.is_empty() { None } else { Some(v.remove(0)) }
}

fn action_order(r: &mut Report, win: &gtk::Window) {
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let save = holding_tool(&view, "save", ToolOptions::default());
    let loads: Rc<RefCell<Vec<J>>> = Rc::default();
    let l = loads.clone();
    view.register_tool(
        "load",
        sync_tool(move |c| {
            l.borrow_mut().push(c.args.clone());
            Ok(json!({"n": 1}))
        }),
    )
    .unwrap();
    let s = Scene::attach(
        win,
        view,
        r#"$a = 1
$b = "x"
root = Col([go, t])
go = Button("Go", Action([@Set($a, 2), @ToAssistant("first", {k: $a}), @Run(save), @Set($b, "after"), @OpenUrl("https://example.com/" + $a), @Reset($a), @ToAssistant("last")]))
save = Mutation("save", {a: $a})
q = Query("load", {b: $b}, {n: 0})
t = Text("n=" + q.n + " b=" + $b)
"#,
    );
    s.click("go");
    let first_events = s.events.borrow().len();
    let pending = take(&save);
    r.check(
        "Actions: steps before a mutation run at once (@ToAssistant context as rendered); the mutation gets args evaluated when it runs; the rest waits",
        first_events == 1
            && s.events.borrow()[0].params == json!({"context": {"k": 1}})
            && pending.as_ref().is_some_and(|(c, _)| c.args == json!({"a": 2}))
            && s.state("$b") == json!("x"),
        format!("events={first_events} params={} args={:?}", s.events.borrow()[0].params, pending.as_ref().map(|(c, _)| c.args.clone())),
    );
    if let Some((_, resp)) = pending {
        glib::timeout_add_local_once(Duration::from_millis(30), move || resp.resolve(Ok(json!({"id": 1}))));
    }
    pump_until(Duration::from_secs(2), || s.events.borrow().len() >= 3);
    pump();
    let ev = s.events.borrow().clone();
    let kinds: Vec<(String, String)> = ev.iter().map(|e| (e.kind.clone(), e.message.clone())).collect();
    r.check(
        "Actions: after the async reply the rest run in order (@Set, @OpenUrl, @Reset, @ToAssistant)",
        kinds
            == [
                ("continue_conversation".into(), "first".into()),
                ("open_url".into(), String::new()),
                ("continue_conversation".into(), "last".into()),
            ]
            && ev[1].params == json!({"url": "https://example.com/1"})
            && num(&s.state("$a")) == Some(1.0)
            && s.state("$b") == json!("after"),
        format!("{kinds:?} url params={} $a={} $b={}", ev[1].params, s.state("$a"), s.state("$b")),
    );
    r.check(
        "Actions: the query re-runs once for the changed state",
        *loads.borrow() == vec![json!({"b": "x"}), json!({"b": "after"})] && s.label("t") == "n=1 b=after",
        format!("{:?}", loads.borrow()),
    );
}

fn tool_policy(r: &mut Report, win: &gtk::Window) {
    // Timeout + late reply.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let slow = holding_tool(&view, "slow", ToolOptions::default().with_timeout(Duration::from_millis(100)));
    let s = Scene::attach(win, view, "root = Text(\"v=\" + q.v)\nq = Query(\"slow\", {}, {v: \"default\"})");
    let timed_out = pump_until(Duration::from_secs(2), || s.codes().iter().any(|c| c == "tool-timeout"));
    let held = take(&slow);
    let cancelled = held.as_ref().is_some_and(|(_, r)| r.is_cancelled());
    let status = s.view.query_status("q");
    if let Some((_, resp)) = held {
        resp.resolve(Ok(json!({"v": "late"})));
    }
    pump();
    r.check(
        "Tools: timeout fails the call, marks it cancelled, ignores the late reply",
        timed_out
            && cancelled
            && status.as_ref().is_some_and(|st| st.error.is_some() && !st.loading)
            && s.codes().iter().any(|c| c == "tool-late-reply")
            && visible_texts(&s.view.widget()).join("") == "v=default",
        format!("codes={:?} status={status:?} text={:?}", s.codes(), visible_texts(&s.view.widget())),
    );

    // Concurrency limit.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let in_flight = Rc::new(Cell::new(0usize));
    let max_seen = Rc::new(Cell::new(0usize));
    let done = Rc::new(Cell::new(0usize));
    let (f, m, d) = (in_flight.clone(), max_seen.clone(), done.clone());
    view.register_tool_with(
        "lim",
        move |c: ToolCall, resp: ToolResponder| {
            f.set(f.get() + 1);
            m.set(m.get().max(f.get()));
            let (f, d) = (f.clone(), d.clone());
            glib::timeout_add_local_once(Duration::from_millis(40), move || {
                f.set(f.get() - 1);
                d.set(d.get() + 1);
                resp.resolve(Ok(json!({"v": c.args["i"]})));
            });
        },
        ToolOptions::default().with_max_concurrent(1),
    )
    .unwrap();
    let s = Scene::attach(
        win,
        view,
        "root = Text(a.v + \",\" + b.v + \",\" + c.v)\na = Query(\"lim\", {i: 1}, {v: 0})\nb = Query(\"lim\", {i: 2}, {v: 0})\nc = Query(\"lim\", {i: 3}, {v: 0})",
    );
    let all = pump_until(Duration::from_secs(3), || done.get() == 3);
    pump();
    r.check(
        "Tools: concurrency limit 1 runs three queries one at a time, all answered",
        all && max_seen.get() == 1 && visible_texts(&s.view.widget()).join("") == "1,2,3",
        format!("max in flight={} text={:?}", max_seen.get(), visible_texts(&s.view.widget())),
    );

    // Typed input, unauthorized mutation, unregistered mutation, structured error.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let ran = Rc::new(RefCell::new(Vec::<String>::new()));
    let rr = ran.clone();
    view.register_tool_with(
        "typed",
        sync_tool(move |c| {
            rr.borrow_mut().push(format!("typed {}", c.args));
            Ok(json!({"ok": true}))
        }),
        ToolOptions::default().with_input_schema(
            json!({"type": "object", "required": ["qty"], "properties": {"qty": {"type": "integer", "minimum": 1}}}),
        ),
    )
    .unwrap();
    let rr = ran.clone();
    view.register_tool_with(
        "read",
        sync_tool(move |_| {
            rr.borrow_mut().push("read".into());
            Ok(json!({"rows": []}))
        }),
        ToolOptions::default().queries_only(),
    )
    .unwrap();
    let rr = ran.clone();
    view.register_tool("deny", move |_c: ToolCall, resp: ToolResponder| {
        rr.borrow_mut().push("deny".into());
        resp.reject(ToolError::new("forbidden", "not allowed for this user"));
    })
    .unwrap();
    let s = Scene::attach(
        win,
        view,
        r#"$after = "no"
root = Col([b1, b2, b3, b4, b5, t])
m1 = Mutation("typed", {qty: "two"})
m2 = Mutation("read", {})
m3 = Mutation("rm_rf", {})
m4 = Mutation("deny", {})
m5 = Mutation("typed", {qty: 2})
b1 = Button("1", Action([@Run(m1), @Set($after, "m1")]))
b2 = Button("2", Action([@Run(m2), @Set($after, "m2")]))
b3 = Button("3", Action([@Run(m3), @Set($after, "m3")]))
b4 = Button("4", Action([@Run(m4), @Set($after, "m4")]))
b5 = Button("5", Action([@Run(m5), @Set($after, "m5")]))
t = Text(m1.status + "/" + m2.status + "/" + m3.status + "/" + m4.status + ":" + m4.error)
"#,
    );
    for b in ["b1", "b2", "b3", "b4"] {
        s.click(b);
    }
    pump();
    let codes = s.codes();
    r.check(
        "Tools: invalid typed args, a query-only tool used as a Mutation (unauthorized), an unregistered tool and a rejected call never run (or fail) and stop their plans",
        ran.borrow().as_slice() == ["deny"]
            && s.state("$after") == json!("no")
            && codes.iter().any(|c| c == "tool-invalid-arguments")
            && codes.iter().any(|c| c == "tool-not-allowed")
            && codes.iter().any(|c| c == "tool-not-registered")
            && codes.iter().any(|c| c == "forbidden")
            && s.label("t") == "error/error/error/error:not allowed for this user",
        format!("ran={:?} codes={codes:?} t={}", ran.borrow(), s.label("t")),
    );
    s.click("b5");
    r.check(
        "Tools: valid typed args run and the plan continues",
        s.state("$after") == json!("m5") && ran.borrow().len() == 2,
        format!("{:?}", ran.borrow()),
    );

    // Duplicate clicks while a mutation is pending; re-entrant handler.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let save = holding_tool(&view, "save", ToolOptions::default());
    let probe = view.clone();
    let reentered = Rc::new(Cell::new(false));
    let re = reentered.clone();
    view.register_tool(
        "peek",
        sync_tool(move |_| {
            // Calling back into the view from a handler must not hit a RefCell borrow.
            let _ = probe.state_snapshot();
            let _ = probe.diagnostics();
            let _ = probe.render_tree();
            re.set(true);
            Ok(json!({"n": 1}))
        }),
    )
    .unwrap();
    let s = Scene::attach(
        win,
        view,
        "root = Col([go, t])\nm = Mutation(\"save\", {})\np = Query(\"peek\", {}, {n: 0})\ngo = Button(\"Save\", @Run(m))\nt = Text(m.status + \" \" + p.n)",
    );
    for _ in 0..3 {
        s.click("go");
    }
    let n_calls = save.borrow().len();
    if let Some((_, resp)) = take(&save) {
        resp.resolve(Ok(json!({})));
    }
    pump();
    r.check(
        "Tools: three clicks while a mutation is pending run it once (no duplicate mutation)",
        n_calls == 1 && s.label("t") == "success 1",
        format!("calls={n_calls} t={}", s.label("t")),
    );
    r.check("Tools: a handler may call back into the view (no borrow held across callbacks)", reentered.get(), "");

    // Superseded query: the older in-flight fetch is cancelled and its reply ignored.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let get = holding_tool(&view, "get", ToolOptions::default());
    let s = Scene::attach(
        win,
        view,
        "$s = \"a\"\nroot = Col([f, t])\nf = Input($s, \"S\")\nq = Query(\"get\", {s: $s}, {v: \"default\"})\nt = Text(\"v=\" + q.v)",
    );
    let first = take(&get).expect("first fetch");
    type_into(&s.entry("f"), "b");
    pump();
    let second = take(&get).expect("second fetch");
    let first_cancelled = first.1.is_cancelled();
    first.1.resolve(Ok(json!({"v": "stale"})));
    pump();
    let after_stale = s.label("t");
    second.1.resolve(Ok(json!({"v": "fresh"})));
    pump();
    r.check(
        "Query: a dependency change cancels the in-flight fetch; its stale reply never renders",
        first_cancelled
            && second.0.args == json!({"s": "b"})
            && after_stale == "v=default"
            && s.label("t") == "v=fresh"
            && !s.codes().iter().any(|c| c == "tool-late-reply"),
        format!("cancelled={first_cancelled} stale->{after_stale} final={}", s.label("t")),
    );

    // Cross-view isolation: same tool name, different hosts.
    let a = OpenUiView::new(lib(), ViewOptions::default());
    let b = OpenUiView::new(lib(), ViewOptions::default());
    a.register_tool("who", sync_tool(|_| Ok(json!({"v": "A"})))).unwrap();
    b.register_tool("who", sync_tool(|_| Ok(json!({"v": "B"})))).unwrap();
    let prog = "root = Text(\"v=\" + q.v)\nq = Query(\"who\", {}, {v: \"-\"})";
    a.set_program(prog).unwrap();
    b.set_program(prog).unwrap();
    pump();
    let text = |v: &OpenUiView| visible_texts(&v.widget()).join("");
    r.check(
        "Tools: two views with the same tool name get their own results",
        text(&a) == "v=A" && text(&b) == "v=B",
        format!("{} {}", text(&a), text(&b)),
    );
}

fn query_lifecycle(r: &mut Report, win: &gtk::Window) {
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let get = holding_tool(&view, "get", ToolOptions::default());
    let make = holding_tool(&view, "make", ToolOptions::default());
    let s = Scene::attach(
        win,
        view,
        r#"$s = "a"
root = Col([t, st, go, setb])
t = Text("v=" + q.v)
q = Query("get", {s: $s}, {v: "default"})
m = Mutation("make", {s: $s})
st = Text(m.status + ":" + m.data.id)
go = Button("Make", Action([@Run(m), @Run(q)]))
setb = Button("B", @Set($s, "b"))
"#,
    );
    let st0 = s.view.query_status("q").unwrap_or_default();
    r.check(
        "Query: runs at once (complete program), loading, defaults shown",
        st0.loading && !st0.has_result && s.label("t") == "v=default" && s.view.pending_tool_calls() == 1,
        format!("{st0:?}"),
    );
    take(&get).unwrap().1.resolve(Ok(json!({"v": "A1"})));
    pump();
    let st1 = s.view.query_status("q").unwrap_or_default();
    r.check(
        "Query: success renders the result",
        !st1.loading && st1.has_result && s.label("t") == "v=A1",
        format!("{st1:?}"),
    );
    s.view.refresh();
    pump();
    let refetch = take(&get);
    r.check(
        "Query: refresh() fetches again",
        refetch.is_some() && s.view.query_status("q").is_some_and(|q| q.loading),
        "",
    );
    refetch.unwrap().1.reject(ToolError::new("unavailable", "backend down").retryable(true));
    pump();
    let st2 = s.view.query_status("q").unwrap_or_default();
    r.check(
        "Query: an error keeps the previous result and reports it",
        st2.error.as_deref() == Some("backend down")
            && s.label("t") == "v=A1"
            && s.codes().iter().any(|c| c == "unavailable"),
        format!("{st2:?} codes={:?}", s.codes()),
    );
    s.click("setb");
    let dep = take(&get);
    r.check(
        "Query: a dependency change fetches with the new args; the old result stays visible meanwhile",
        dep.as_ref().is_some_and(|(c, _)| c.args == json!({"s": "b"})) && s.label("t") == "v=A1",
        format!("{:?}", dep.as_ref().map(|(c, _)| c.args.clone())),
    );
    dep.unwrap().1.resolve(Ok(json!({"v": "B1"})));
    pump();
    r.check("Mutation: idle before it runs", s.label("st").starts_with("idle:"), s.label("st"));
    s.click("go");
    r.check(
        "Mutation: pending while in flight",
        s.label("st").starts_with("loading:") && take(&get).is_none(),
        s.label("st"),
    );
    take(&make).unwrap().1.resolve(Ok(json!({"id": 7})));
    pump();
    let invalidated = take(&get);
    r.check(
        "Mutation: success binds the result; @Run(query) after it invalidates (refetches) the query",
        s.label("st") == "success:7" && invalidated.as_ref().is_some_and(|(c, _)| c.args == json!({"s": "b"})),
        s.label("st"),
    );
    if let Some((_, resp)) = invalidated {
        resp.resolve(Ok(json!({"v": "B2"})));
    }
    pump();
    r.check("Query: invalidated query shows the new result", s.label("t") == "v=B2", s.label("t"));

    // Polling: refreshSeconds re-runs the query on a timer.
    let view = OpenUiView::new(lib(), ViewOptions::default());
    let n = Rc::new(Cell::new(0));
    let c = n.clone();
    view.register_tool(
        "tick",
        sync_tool(move |_| {
            c.set(c.get() + 1);
            Ok(json!({"n": c.get()}))
        }),
    )
    .unwrap();
    let s = Scene::attach(win, view, "root = Text(\"n=\" + q.n)\nq = Query(\"tick\", {}, {n: 0}, 1)");
    let polled = pump_until(Duration::from_millis(2600), || n.get() >= 2);
    r.check(
        "Query: refreshSeconds polls the tool again",
        polled && visible_texts(&s.view.widget()).join("").starts_with("n="),
        format!("calls={}", n.get()),
    );
    s.view.reset();
    let after = n.get();
    pump_for(Duration::from_millis(1300));
    r.check("Query: reset stops polling", n.get() == after, format!("{after} -> {}", n.get()));
}

fn main() {
    init_gtk();
    let mut r = Report::new("gtk-forms");
    let window = gtk::Window::builder().title("openui-gtk-forms").default_width(560).default_height(720).build();
    window.present();
    pump();
    type Section = fn(&mut Report, &gtk::Window);
    let sections: [(&str, Section); 13] = [
        ("input", input_text),
        ("textarea", textarea),
        ("select", select),
        ("choices", choices),
        ("slider", slider),
        ("date", date_picker),
        ("timer", timer),
        ("forms", forms),
        ("buttons", buttons),
        ("streaming", streaming_guard),
        ("actions", action_order),
        ("tools", tool_policy),
        ("queries", query_lifecycle),
    ];
    // OPENUI_FORMS_ONLY=select,choices runs a subset (for debugging one area).
    let only = std::env::var("OPENUI_FORMS_ONLY").ok();
    for (name, run) in sections {
        if only.as_deref().is_none_or(|o| o.split(',').any(|x| x == name)) {
            run(&mut r, &window);
        }
    }
    window.set_child(None::<&gtk::Widget>);
    pump();
    window.close();
    r.finish(
        json!({"mode": "signal level (GTK signals on real widgets); real X11 input: gtk-walkthrough-xdotool.json"}),
    );
}
