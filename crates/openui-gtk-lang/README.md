# openui-gtk-lang

The OpenUI Lang parser, streaming parser, evaluator and runtime used by
[openui-gtk](https://github.com/yigitcankzl/openui-gtk).

**This crate is a fork.** The code is [`openui-lang`](https://github.com/wenod/openui-lang)
0.1.1 by **Vinod Ponmanadiyil (wenod)**, MIT licensed (`LICENSE`), at commit `ae21983`. That
crate is an unofficial Rust port of OpenUI's `@openuidev/lang-core` (MIT, Copyright Thesys Inc.;
`LICENSE-openui`). The original README is kept as `README-upstream.md`. Neither wenod nor Thesys
maintains or endorses this fork; please send issues about it to openui-gtk.

openui-gtk adds four small patches, each listed with its reason and evidence in `PATCHES.md`
(the patch files are in `patches/`):

1. `Runtime::set_functions`: library functions inside a running page.
2. `Runtime::set_max_steps`: a configurable evaluation step budget.
3. The 14 built-in functions match upstream lang-core 1.3.0 (1,172 goldens).
4. Pending-reference elements: a streaming parse can keep a placeholder for a statement that
   a list names before it arrives.

```toml
[dependencies]
openui-gtk-lang = "0.2"
```

```rust,ignore
use openui_gtk_lang::{Library, Stream};
```

Checked in the openui-gtk repository: OpenUI's 59 L1 and 12 L2 conformance fixtures, and a
differential test against the upstream lang-core reference.

If the patches are accepted upstream, openui-gtk will go back to `openui-lang`.
