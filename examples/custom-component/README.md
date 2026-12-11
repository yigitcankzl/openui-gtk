# custom-component: host components with native factories

Extends the pinned Intelligent UI LibrarySpec with two host components and renders them with
native GTK widgets:

- `StatusPill(label: string, status?: "ok" | "degraded" | "down", action?: ActionExpression)`:
  a pill `gtk::Button` with a colored status dot. A click runs its action plan; without one it
  sends its label (`continue_conversation`). An unexpected status is shown as `unknown`.
- `ResourceMeter(label: string, value: number, max?: number, unit?: string)`: labels over a
  `gtk::LevelBar` whose fill is green, amber above 70 % and red above 90 % of `max`.

Both factories update their widgets in place when props change and never ask for `Replace`.
`src/main.rs` streams a small program that mixes them with built-in components and shows
every host event in a label outside the view (`view.on_event`).

```sh
source scripts/env.sh
cargo run -p custom-component
GSK_RENDERER=cairo dbus-run-session -- xvfb-run -a -s "-screen 0 1400x1100x24" cargo test -p custom-component --test custom_gtk
```

The GTK suite writes `artifacts/test-results/custom-component-gtk.json` and
`artifacts/screenshots/custom-component/service-health.png`.
