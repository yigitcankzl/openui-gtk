# Social post

The rules require a public post on X or LinkedIn that tags @openuidev, one post per entry. Attach
the demo video (or the GIF `artifacts/demo/openui-gtk-streaming.gif`) and post. Text is plain on purpose.

## X (about 270 characters; X counts each link as 23)

```text
openui-gtk streams OpenUI Lang into native GTK4 apps. Real GTK widgets, no browser, no WebView. Built for Burn The Chat, Renderer track @openuidev

Try it live https://openui-gtk.yigitcankzl.dev
https://youtu.be/yyW6t0bCe48
https://github.com/yigitcankzl/openui-gtk
```

## LinkedIn

```text
For the Burn The Chat buildathon I built openui-gtk, a renderer that streams OpenUI Lang straight into native GTK4 apps. No browser, no WebView, just GTK.

A GTK app embeds one view, registers the tools a generated UI may call, and pushes model text as it arrives. The SDK turns it into real GTK widgets, entries, dropdowns, a GtkColumnView table and Cairo charts, and keeps every widget alive while new statements stream in, so whatever the user is typing keeps its text, caret and focus.

Everything is measured in the repo. 59 of 59 conformance fixtures, the 12 interaction cases through real GTK widgets, 48 of 52 components complete, 10,153 fuzzed streams with zero failures, and benchmarks against a rebuild everything baseline.

The demo is an offline replay of hand written fixtures, labelled as such, because no live model calls were made for this entry.

Renderer track, built with Rust, gtk4-rs and libadwaita. Thanks @openuidev for OpenUI.

Try it live https://openui-gtk.yigitcankzl.dev
Video https://youtu.be/yyW6t0bCe48
Code https://github.com/yigitcankzl/openui-gtk
```

After posting: put the post URL into TITLE.md and the submission form.
