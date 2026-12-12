//! Native motion suite with real GTK widgets under Xvfb: enter transitions (fade, rise,
//! stagger), count-up numbers, sliding reorders, press feedback scoping, motion off per view /
//! per process / by the desktop's reduced-motion setting, focus, caret and scroll preservation
//! while things move, no re-render caused by motion, the fast-forward hook and no animation
//! left behind after a view is dropped (instrumentation counters).
//! Results: `artifacts/test-results/gtk-motion.json`.

mod common;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use common::*;
use gtk::prelude::*;
use openui_gtk::instrumentation::counters;
use openui_gtk::{Library, OpenUiView, ViewEvent, ViewOptions};
use serde_json::json;

fn lib() -> Library {
    Library::intelligent_ui()
}

/// A mapped window showing `view` at 720 px.
fn show(view: &OpenUiView) -> gtk::Window {
    let window = gtk::Window::builder().default_width(720).default_height(640).build();
    let scroller = gtk::ScrolledWindow::new();
    scroller.set_child(Some(&view.widget()));
    window.set_child(Some(&scroller));
    window.present();
    pump_until(Duration::from_secs(3), || view.widget().is_mapped() && view.widget().width() > 0);
    window
}

fn moving_view() -> (OpenUiView, gtk::Window) {
    let view = OpenUiView::new(lib(), ViewOptions::default().with_motion(true));
    let window = show(&view);
    (view, window)
}

/// Runs the main loop until the view has no animation left (at most `secs`).
fn settle(view: &OpenUiView, secs: u64) -> bool {
    pump_until(Duration::from_secs(secs), || view.running_animations() == 0)
}

fn label_text(w: &gtk::Widget) -> String {
    find::<gtk::Label>(w).map(|l| l.label().to_string()).unwrap_or_default()
}

/// The drawn (transformed) y of `w` relative to its parent.
fn drawn_y(w: &gtk::Widget) -> f32 {
    w.parent().and_then(|p| w.compute_bounds(&p)).map(|b| b.y()).unwrap_or(f32::NAN)
}

/// The first number in `s` with grouping commas removed.
fn number_in(s: &str) -> Option<f64> {
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let tail: String = s[start..].chars().take_while(|c| c.is_ascii_digit() || *c == ',' || *c == '.').collect();
    tail.replace(',', "").trim_end_matches('.').parse().ok()
}

/// Renders `widget` to a PNG (the same path GTK paints; no X grab needed).
fn snapshot_png(widget: &gtk::Widget, path: &std::path::Path) -> bool {
    let (w, h) = (widget.width(), widget.height());
    if w <= 0 || h <= 0 {
        return false;
    }
    let snapshot = gtk::Snapshot::new();
    gtk::WidgetPaintable::new(Some(widget)).snapshot(&snapshot, w as f64, h as f64);
    let (Some(node), Some(renderer)) = (snapshot.to_node(), widget.native().and_then(|n| n.renderer())) else {
        return false;
    };
    let texture = renderer.render_texture(node, Some(&gtk::graphene::Rect::new(0.0, 0.0, w as f32, h as f32)));
    texture.save_to_png(path).is_ok()
}

/// A filmstrip of one real motion sequence (KPI count-up, new rows entering, a reorder) for
/// `artifacts/screenshots/design/`: frames are written to `motion-frames/` and joined into a
/// strip by `scripts/design-sheet.py`.
fn filmstrip(r: &mut Report) {
    let view = OpenUiView::new(lib(), ViewOptions::default().with_motion(true));
    view.set_theme(openui_gtk::Theme::Light).unwrap();
    let window = gtk::Window::builder().default_width(520).default_height(196).decorated(false).build();
    window.set_child(Some(&view.widget()));
    window.present();
    pump_until(Duration::from_secs(3), || view.widget().is_mapped());
    let base = "root = Card([head, kpi, list])\nhead = Title(\"Revenue this week\", \"sm\")\nlist = Col([r1], 2)\nr1 = Row([Text(\"Orders\"), Spacer(), Badge(\"12\", \"info\")])\n";
    view.set_program(&format!("{base}kpi = Title(\"$0\", \"2xl\")")).unwrap();
    view.flush();
    pump_for(Duration::from_millis(200));
    settle(&view, 3);
    let dir = openui_gtk_tests::fixtures::repo_root().join("artifacts/screenshots/design/motion-frames");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    view.set_program(&format!(
        "{}kpi = Title(\"$48,213.40\", \"2xl\")\nr0 = Row([Text(\"Refunds\"), Spacer(), Badge(\"3\", \"warning\")])\nr2 = Row([Text(\"New customers\"), Spacer(), Badge(\"41\", \"success\")])\nr3 = Row([Text(\"Churned\"), Spacer(), Badge(\"2\", \"danger\")])",
        base.replace("list = Col([r1], 2)", "list = Col([r0, r1, r2, r3], 2)")
    ))
    .unwrap();
    view.flush();
    let start = std::time::Instant::now();
    let marks = [16u64, 50, 100, 160, 240, 340, 480, 900];
    let mut saved = 0;
    for (i, ms) in marks.iter().enumerate() {
        pump_until(Duration::from_millis(1500), || start.elapsed() >= Duration::from_millis(*ms));
        if snapshot_png(window.upcast_ref(), &dir.join(format!("{i:02}-{ms:04}ms.png"))) {
            saved += 1;
        }
    }
    settle(&view, 3);
    r.check(
        "filmstrip: frames of a real count-up + enter + slide sequence saved for the design sheet",
        saved == marks.len(),
        format!("{saved} frames in artifacts/screenshots/design/motion-frames"),
    );
    window.destroy();
}

fn main() {
    init_gtk();
    let mut r = Report::new("gtk-motion");
    let settings = gtk::Settings::default().expect("GTK settings");
    settings.set_gtk_enable_animations(true);

    // ---------------------------------------------------------------------------------------
    // Defaults and switches
    let default_off = !ViewOptions::default().motion;
    openui_gtk::set_default_motion(true);
    let default_on = ViewOptions::default().motion;
    openui_gtk::set_default_motion(false);
    r.check(
        "switch: set_default_motion sets ViewOptions::default().motion; with_motion overrides per view",
        default_off && default_on && ViewOptions::default().with_motion(true).motion,
        format!("off={default_off} on={default_on}"),
    );

    // ---------------------------------------------------------------------------------------
    // Enter: fade + rise + stagger, settles exactly where the motion-off layout puts it
    let (view, window) = moving_view();
    let started0 = counters().animations_started;
    view.push("root = Col([a, b, c, d])\na = Text(\"First\")\n").unwrap();
    view.flush();
    pump_for(Duration::from_millis(500));
    settle(&view, 3);
    let renders = Rc::new(RefCell::new(0usize));
    let rc = renders.clone();
    view.on_event(move |ev| {
        if matches!(ev, ViewEvent::Rendered(_)) {
            *rc.borrow_mut() += 1;
        }
    });
    view.push("b = Card([Title(\"Second\")])\nc = Text(\"Third\")\nd = Badge(\"Fourth\")\n").unwrap();
    view.flush();
    let renders_after_push = *renders.borrow();
    let (b, c, d) = (widget_of(&view, "b").unwrap(), widget_of(&view, "c").unwrap(), widget_of(&view, "d").unwrap());
    let running = view.running_animations();
    let started_now = counters().animations_started - started0;
    let (ob, oc, od) = (b.opacity(), c.opacity(), d.opacity());
    r.check(
        "enter: widgets created by a streamed chunk start transparent and animate (one per new sibling)",
        running == 3 && ob < 0.05 && oc < 0.05 && od < 0.05 && started_now >= 4,
        format!("running={running} started={started_now} opacity=({ob:.2},{oc:.2},{od:.2})"),
    );
    // Stagger: on every frame, a later sibling is never ahead of an earlier one.
    let mut ordered = true;
    let mut samples = 0;
    let mut c_max_y = f32::MIN;
    pump_until(Duration::from_secs(3), || {
        let (x, y, z) = (b.opacity(), c.opacity(), d.opacity());
        if view.running_animations() > 0 {
            samples += 1;
            ordered &= x + 1e-6 >= y && y + 1e-6 >= z;
        }
        if view.running_animations() > 0 {
            c_max_y = c_max_y.max(drawn_y(&c));
        }
        view.running_animations() == 0
    });
    r.check(
        "enter: siblings of one render are staggered (earlier sibling always at least as visible)",
        ordered && samples > 0,
        format!("samples={samples}"),
    );
    let settled_opacity = [b.opacity(), c.opacity(), d.opacity()];
    // The rise: drawn lower than its settled place while entering.
    let saw_rise = c_max_y > drawn_y(&c) + 1.0;
    // The same program without motion, same width: positions must match exactly.
    let still = OpenUiView::new(lib(), ViewOptions::default().with_motion(false));
    let still_window = show(&still);
    still.set_program(&view.source()).unwrap();
    still.flush();
    pump_for(Duration::from_millis(300));
    let ys: Vec<(f32, f32)> = ["a", "b", "c", "d"]
        .iter()
        .map(|id| (drawn_y(&widget_of(&view, id).unwrap()), drawn_y(&widget_of(&still, id).unwrap())))
        .collect();
    r.check(
        "enter: after settling, opacity is 1 and every widget sits exactly where the motion-off layout puts it",
        settled_opacity.iter().all(|o| (*o - 1.0).abs() < 1e-9)
            && ys.iter().all(|(m, s)| (m - s).abs() < 0.5)
            && saw_rise,
        format!("opacity={settled_opacity:?} y(motion, still)={ys:?} rise_seen={saw_rise}"),
    );
    r.check(
        "budget: motion never re-renders (no render pass while animations ran) and creates no tick when idle",
        *renders.borrow() == renders_after_push && view.running_animations() == 0,
        format!("renders during motion={}", *renders.borrow() - renders_after_push),
    );
    still_window.destroy();
    drop(still);
    view.finish().unwrap();
    pump();

    // ---------------------------------------------------------------------------------------
    // Count-up
    view.set_program("root = Col([t, h, g])\nt = Text(\"0 units\")\nh = Title(\"$1,200.50\")\ng = Badge(\"3 low\")")
        .unwrap();
    view.flush();
    settle(&view, 3);
    view.set_program(
        "root = Col([t, h, g])\nt = Text(\"25 units\")\nh = Title(\"$135,997.36\")\ng = Badge(\"12 low\")",
    )
    .unwrap();
    view.flush();
    let (t, h, g) = (widget_of(&view, "t").unwrap(), widget_of(&view, "h").unwrap(), widget_of(&view, "g").unwrap());
    let counting = view.running_animations();
    let mut seq_t: Vec<String> = vec![label_text(&t)];
    let mut seq_h: Vec<String> = vec![label_text(&h)];
    let mut restarted_ok = true;
    let mut restarted = false;
    pump_until(Duration::from_secs(4), || {
        let (st, sh) = (label_text(&t), label_text(&h));
        if seq_t.last() != Some(&st) {
            seq_t.push(st.clone());
        }
        if seq_h.last() != Some(&sh) {
            seq_h.push(sh);
        }
        // Re-sending the same props mid-count must not restart or cut it.
        if !restarted && seq_t.len() > 2 {
            restarted = true;
            view.set_program(
                "root = Col([t, h, g])\nt = Text(\"25 units\")\nh = Title(\"$135,997.36\")\ng = Badge(\"12 low\")",
            )
            .unwrap();
            view.flush();
            restarted_ok = number_in(&label_text(&t)).is_some_and(|n| n >= number_in(&st).unwrap_or(0.0));
        }
        view.running_animations() == 0
    });
    let nums: Vec<f64> = seq_t.iter().filter_map(|s| number_in(s)).collect();
    let monotonic = nums.windows(2).all(|w| w[1] >= w[0]);
    let shape_ok = seq_t.iter().all(|s| s.ends_with(" units")) && seq_h.iter().all(|s| s.starts_with('$'));
    let decimals_ok = seq_h.iter().skip(1).all(|s| s.rsplit_once('.').is_some_and(|(_, f)| f.len() == 2));
    r.check(
        "count-up: Text/Title/Badge numbers tween through intermediate values (monotonic, same words, same format)",
        counting == 3 && seq_t.len() >= 3 && monotonic && shape_ok && decimals_ok,
        format!(
            "running={counting} text steps={} title steps={} sample={:?}",
            seq_t.len(),
            seq_h.len(),
            &seq_t[..seq_t.len().min(5)]
        ),
    );
    r.check(
        "count-up: the final text is exact (25 units, $135,997.36, 12 low)",
        label_text(&t) == "25 units" && label_text(&h) == "$135,997.36" && label_text(&g) == "12 low",
        format!("t={} h={} g={}", label_text(&t), label_text(&h), label_text(&g)),
    );
    r.check(
        "count-up: unchanged props during a count neither restart nor cut it",
        restarted && restarted_ok,
        format!("resent={restarted}"),
    );
    // Words changed: no tween, set at once.
    view.set_program("root = Col([t, h, g])\nt = Text(\"25 issues\")\nh = Title(\"Total\")\ng = Badge(\"12 low\")")
        .unwrap();
    view.flush();
    r.check(
        "count-up: a text whose words change (or has no number) is set at once",
        label_text(&t) == "25 issues" && label_text(&h) == "Total" && view.running_animations() == 0,
        format!("t={} h={}", label_text(&t), label_text(&h)),
    );

    // Fast-forward hook.
    view.set_program("root = Col([t, h, g])\nt = Text(\"25 issues\")\nh = Title(\"Total\")\ng = Badge(\"40 low\")")
        .unwrap();
    view.flush();
    let was = view.running_animations();
    view.finish_motion();
    r.check(
        "fast-forward: finish_motion() ends every animation with the exact final value",
        was == 1 && view.running_animations() == 0 && label_text(&g) == "40 low",
        format!("running before={was} badge={}", label_text(&g)),
    );

    // Streaming: digits of a literal arriving chunk by chunk never count.
    let stream = OpenUiView::new(lib(), ViewOptions::default().with_motion(true));
    let stream_window = show(&stream);
    stream.push("root = Col([n])\nn = Title(\"1").unwrap();
    stream.flush();
    pump_for(Duration::from_millis(100));
    settle(&stream, 2);
    stream.push("25\")\n").unwrap();
    stream.flush();
    let n = widget_of(&stream, "n").unwrap();
    r.check(
        "count-up: never while the program streams (a literal's digits are shown as they arrive)",
        label_text(&n) == "125",
        format!("title={} running={}", label_text(&n), stream.running_animations()),
    );
    stream_window.destroy();
    drop(stream);

    // ---------------------------------------------------------------------------------------
    // Reorder slide (FLIP)
    view.set_program(
        "root = Col([a, b, c])\na = Card([Text(\"A\")])\nb = Card([Text(\"B\")])\nc = Card([Text(\"C\")])",
    )
    .unwrap();
    view.flush();
    pump_for(Duration::from_millis(200));
    settle(&view, 3);
    let (wa, wc) = (widget_of(&view, "a").unwrap(), widget_of(&view, "c").unwrap());
    let (ya0, yc0) = (drawn_y(&wa), drawn_y(&wc));
    let moves0 = counters().child_moves;
    view.set_program(
        "root = Col([c, a, b])\na = Card([Text(\"A\")])\nb = Card([Text(\"B\")])\nc = Card([Text(\"C\")])",
    )
    .unwrap();
    view.flush();
    // The first layout after the reorder draws children at their old places.
    let mut first: Option<(f32, f32)> = None;
    pump_until(Duration::from_millis(500), || {
        if view.running_animations() > 0 && first.is_none() {
            first = Some((drawn_y(&wa), drawn_y(&wc)));
        }
        first.is_some()
    });
    let same_widgets = widget_of(&view, "a").as_ref() == Some(&wa) && widget_of(&view, "c").as_ref() == Some(&wc);
    settle(&view, 3);
    let (ya1, yc1) = (drawn_y(&wa), drawn_y(&wc));
    let slid = first.is_some_and(|(fa, fc)| (fa - ya0).abs() < 2.0 && (fc - yc0).abs() < 2.0);
    r.check(
        "slide: reordered children keep identity and start drawn at their old place, then slide to the new one",
        same_widgets && slid && counters().child_moves > moves0 && yc1 < ya1 && (yc1 - 0.0).abs() < 0.5,
        format!("before a={ya0} c={yc0}; first frame={first:?}; after a={ya1} c={yc1}"),
    );

    // ---------------------------------------------------------------------------------------
    // Focus, caret, selection and scroll while things enter
    let (fview, fwindow) = moving_view();
    let mut src = String::from("root = Col([form, list])\nform = Card([Input($name, \"Name\")])\n$name = \"\"\n");
    src.push_str("list = Col([");
    src.push_str(&(0..30).map(|i| format!("r{i}")).collect::<Vec<_>>().join(", "));
    src.push_str("])\n");
    for i in 0..30 {
        src.push_str(&format!("r{i} = Card([Text(\"Row {i}\")])\n"));
    }
    fview.push(&src).unwrap();
    fview.flush();
    pump_for(Duration::from_millis(200));
    settle(&fview, 3);
    let entry = find::<gtk::Entry>(&fview.widget()).expect("entry");
    type_into(&entry, "Ada Lovelace");
    entry.set_position(3);
    pump();
    let text = text_of_entry(&entry);
    let focused =
        || gtk::prelude::GtkWindowExt::focus(&fwindow).is_some_and(|f| f == text.clone().upcast::<gtk::Widget>());
    let scroller = fview.widget().parent().and_then(|p| p.parent()).and_downcast::<gtk::ScrolledWindow>();
    let vadj = scroller.as_ref().map(|s| s.vadjustment());
    if let Some(a) = &vadj {
        a.set_value(40.0);
    }
    pump();
    let before = (focused(), entry.text().to_string(), entry.position(), vadj.as_ref().map(|a| a.value()));
    // New rows stream in at the top of the list and at the end: everything below slides,
    // new rows fade in.
    fview.push("list = Col([n1, r0, r1, r2, r3, r4, r5, r6, r7, r8, r9, r10, r11, r12, r13, r14, r15, r16, r17, r18, r19, r20, r21, r22, r23, r24, r25, r26, r27, r28, r29, n2])\nn1 = Card([Text(\"New first\")])\nn2 = Card([Text(\"New last\")])\n").unwrap();
    fview.flush();
    let mut steady = true;
    let mut moving_samples = 0;
    pump_until(Duration::from_secs(3), || {
        if fview.running_animations() > 0 {
            moving_samples += 1;
            steady &= focused() && entry.text() == "Ada Lovelace" && entry.position() == 3;
        }
        fview.running_animations() == 0
    });
    let after = (focused(), entry.text().to_string(), entry.position(), vadj.as_ref().map(|a| a.value()));
    r.check(
        "preservation: enter and slide never steal focus or move the caret (sampled every frame while moving)",
        steady && moving_samples > 0 && before.0 && after.0 && before.1 == after.1 && before.2 == after.2,
        format!("frames={moving_samples} before={before:?} after={after:?}"),
    );
    r.check(
        "preservation: the scroll position is not changed by motion",
        before.3 == after.3 && before.3.is_some(),
        format!("scroll before={:?} after={:?}", before.3, after.3),
    );
    r.check(
        "preservation: bound state is untouched by motion",
        fview.state_snapshot().get("$name") == Some(&json!("Ada Lovelace")),
        format!("{:?}", fview.state_snapshot().get("$name")),
    );
    fwindow.destroy();
    drop(fview);

    // ---------------------------------------------------------------------------------------
    // Motion off: per view, and by the desktop (reduced motion)
    let off = OpenUiView::new(lib(), ViewOptions::default().with_motion(false));
    let off_window = show(&off);
    let s0 = counters().animations_started;
    off.push("root = Col([x, y])\nx = Text(\"0 items\")\ny = Card([Text(\"Y\")])\n").unwrap();
    off.flush();
    off.finish().unwrap();
    pump();
    off.set_program("root = Col([x, y, z])\nx = Text(\"9 items\")\ny = Card([Text(\"Y\")])\nz = Text(\"Z\")").unwrap();
    off.flush();
    let z = widget_of(&off, "z").unwrap();
    r.check(
        "off: with_motion(false) starts no animation; new widgets are opaque and numbers final at once",
        counters().animations_started == s0
            && off.running_animations() == 0
            && (z.opacity() - 1.0).abs() < 1e-9
            && label_text(&widget_of(&off, "x").unwrap()) == "9 items"
            && !off.widget().has_css_class("openui-motion"),
        format!("started={} class={}", counters().animations_started - s0, off.widget().has_css_class("openui-motion")),
    );
    off_window.destroy();
    drop(off);

    let (rview, rwindow) = moving_view();
    let class_on = rview.widget().has_css_class("openui-motion");
    rview.set_program("root = Col([x])\nx = Text(\"1 item\")").unwrap();
    rview.flush();
    settle(&rview, 3);
    // Something is moving when the desktop turns animations off: it ends at once.
    rview.set_program("root = Col([x, y])\nx = Text(\"7 item\")\ny = Text(\"new\")").unwrap();
    rview.flush();
    let moving = rview.running_animations();
    settings.set_gtk_enable_animations(false);
    pump_for(Duration::from_millis(100));
    let after_off = rview.running_animations();
    let class_off = rview.widget().has_css_class("openui-motion");
    let s1 = counters().animations_started;
    rview.set_program("root = Col([x, y, z])\nx = Text(\"9 item\")\ny = Text(\"new\")\nz = Text(\"newer\")").unwrap();
    rview.flush();
    let reduced_ok = counters().animations_started == s1
        && label_text(&widget_of(&rview, "x").unwrap()) == "9 item"
        && (widget_of(&rview, "z").unwrap().opacity() - 1.0).abs() < 1e-9
        && (widget_of(&rview, "y").unwrap().opacity() - 1.0).abs() < 1e-9;
    settings.set_gtk_enable_animations(true);
    pump();
    r.check(
        "reduced motion: gtk-enable-animations=false ends running motion at once, starts none and drops press feedback (followed live)",
        class_on && moving > 0 && after_off == 0 && !class_off && reduced_ok && rview.widget().has_css_class("openui-motion"),
        format!("class on/off/back={class_on}/{class_off}/{} running before/after={moving}/{after_off}", rview.widget().has_css_class("openui-motion")),
    );
    // Hidden views appear without motion.
    rwindow.set_visible(false);
    pump();
    let s2 = counters().animations_started;
    rview.set_program("root = Col([x, y, z, w])\nx = Text(\"10 item\")\ny = Text(\"new\")\nz = Text(\"newer\")\nw = Text(\"hidden\")").unwrap();
    rview.flush();
    r.check(
        "off: a view that is not mapped renders without motion",
        counters().animations_started == s2 && label_text(&widget_of(&rview, "x").unwrap()) == "10 item",
        format!("started={}", counters().animations_started - s2),
    );
    rwindow.destroy();
    drop(rview);

    // ---------------------------------------------------------------------------------------
    // Press feedback is CSS scoped to the motion class
    let (pview, pwindow) = moving_view();
    pview.set_program("root = Col([b])\nb = Button(\"Save\")").unwrap();
    pview.flush();
    pump();
    let button = find::<gtk::Button>(&pview.widget()).expect("button");
    r.check(
        "press: buttons sit under the motion class (scale-on-press rules only apply there)",
        pview.widget().has_css_class("openui-motion") && button.has_css_class("openui-button"),
        "",
    );
    pwindow.destroy();
    drop(pview);

    filmstrip(&mut r);

    // ---------------------------------------------------------------------------------------
    // No animation leaks
    view.set_program("root = Col([a, b, c, k])\na = Card([Text(\"A\")])\nb = Card([Text(\"B\")])\nc = Card([Text(\"C\")])\nk = Text(\"1 left\")").unwrap();
    view.flush();
    settle(&view, 3);
    view.set_program("root = Col([k, c, b, a, e1, e2])\na = Card([Text(\"A\")])\nb = Card([Text(\"B\")])\nc = Card([Text(\"C\")])\nk = Text(\"99 left\")\ne1 = Text(\"x\")\ne2 = Text(\"y\")").unwrap();
    view.flush();
    pump_for(Duration::from_millis(30));
    let live_before_drop = counters().animations;
    let sessions_before = counters().live_sessions;
    let root = view.widget();
    drop(view);
    let live_after_drop = counters().animations;
    window.destroy();
    drop(root);
    pump_for(Duration::from_millis(300));
    let c = counters();
    r.check(
        "leaks: dropping a view while things move ends its animations at once (live animation counter 0)",
        live_before_drop > 0 && live_after_drop == 0 && c.animations == 0,
        format!("live before={live_before_drop} after drop={live_after_drop} later={}", c.animations),
    );
    r.check(
        "leaks: no view, render or animation is left after every view and window is gone",
        c.live_sessions + 1 == sessions_before && c.live_sessions == 0 && c.scheduled_renders == 0 && c.animations == 0,
        format!("{c:?}"),
    );

    r.finish(json!({
        "enter_ms": 320, "stagger_ms": 35, "count_ms": 650, "slide_ms": 380,
        "animations_started": counters().animations_started,
    }));
}
