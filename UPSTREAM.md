# Upstream pins

Everything this project takes from other repositories, with the exact version, date, license
and file hashes. Vendored files are byte-identical to the pinned sources unless a patch is
listed. `cargo test -p openui-gtk-tests --test fixture_hashes` fails if a vendored spec or
fixture file changes.

## thesysdev/openui (spec, conformance fixtures, Intelligent UI library)

- Repository: https://github.com/thesysdev/openui
- Commit: `1d57534909714a1006ad5614444a6bfb3532dc1d`
- Commit date: 2026-12-10T19:41:11Z ("docs(cookbooks): add Nebius Token Factory cookbook (#1922)")
- Checked out: 2026-12-11
- License: MIT, Copyright (c) 2011-2024 Thesys Inc. (copied next to every vendored folder as `LICENSE`)
- Last commit touching `spec/`: `eaac2468cb7248f69bcd2097c017a40ac5280868` (2026-11-04)
- Package versions at the pin: `@openuidev/lang-core` 1.3.0, `@openuidev/react-lang` 1.3.0
  (reference renderer), `@openuidev/intelligent-ui-library` 0.0.6, `@openuidev/react-ui` 0.20.3.

| Vendored path | Upstream source | Notes |
| --- | --- | --- |
| `specs/openui-1.1/language.md`, `prompt.md`, `overview.md` | `spec/*.md` | OpenUI Lang **1.1** (language.md header) |
| `tests/fixtures/upstream/1.0/` | `spec/fixtures/1.0/` | 59 case folders (12 with `interactions.json`), unchanged |
| `specs/intelligent-ui/library.json` | generated from `packages/libraries/intelligent-ui` | `library.toSpec()` at the pin, see below |
| `specs/openui-default/` | generated from the npm package `@openuidev/react-ui` **0.20.3** | `openuiLibrary.toSpec()`, `openuiPromptOptions`, the six examples and the MIT LICENSE, see below |

Hashes: `tests/fixtures/upstream/SHA256SUMS` (144 files + LICENSE) and `specs/SHA256SUMS`.
`specs/intelligent-ui/library.json` sha256 = `eb8c71421366003797b163cf38a75ba7cafd583d25f37669de16ecffbe66b219`.

### How `specs/intelligent-ui/library.json` was produced

Upstream does not commit the Intelligent UI `LibrarySpec` JSON; the Swift and Kotlin ports keep
`expected-spec.json` files that drop the two web-view components and were last written on
2026-12-06, before later library commits. To pin the exact current spec, the library was built
at the pinned commit and `library.toSpec()` was written unchanged with
`scripts/gen-intelligent-ui-spec.cjs` (the file header lists the commands). Re-running it gave
a byte-identical file. Cross-check: removing `YouTube` and `HtmlView` from it gives exactly
upstream's `packages/libraries/intelligent-ui-swift/.../expected-spec.json` (and the identical
Kotlin copy), so the library spec did not change between 2026-12-06 and the pin.

Counts at the pin (from `cargo run -p openui-gtk-tests --bin spec-inventory`, written to
`artifacts/coverage.json`): **52 components** (50 + the web-only `YouTube` and `HtmlView`),
**214 component props**, **59 library functions**, **0 library actions**; the language spec adds
**14 built-in functions** (section 3.4) and **5 built-in actions** (section 6.3).

### How `specs/openui-default/` was produced

OpenUI's default component library (`openuiLibrary`, 82 components, the library upstream's chat
uses) ships in the published `@openuidev/react-ui` package, version **0.20.3** (the version at the
pin). `scripts/gen-default-spec.mjs` (header lists the commands) loads that package and writes
`library.toSpec()`, `openuiPromptOptions` and the example programs unchanged. Re-running it gives
byte-identical files. sha256: `library.json` `a7b88441a4917b3fbf1eeec45f6fabf1f2b2d82bbd9e0ab1440500e86a63fcfe`,
`prompt-options.json` `09aa50647e40f0e50420619c650b4d03170e321bf1b2dd034ecd1ca030ee6695`,
`examples.json` `b0d0f2bb6eb4305c6087e523847d9ecdc7a5a6af22ad6d64ad65e016f8889e01`. The 11 prompt
goldens in `tests/fixtures/local/prompts/openui-default/` come from `generateSystemPrompt` over
this spec (set 11 uses `openuiPromptOptions`). The widget mapping is `docs/DEFAULT-LIBRARY.md`.

## openui-lang (Rust runtime), forked as `openui-gtk-lang`

- Crate: https://crates.io/crates/openui-lang/0.1.1 (unofficial Rust port of
  `@openuidev/lang-core` 1.2.0 by wenod; not affiliated with Thesys)
- Repository: https://github.com/wenod/openui-lang, commit
  `ae21983c2754a44d7ef02f576227cadeedf58559` (2026-12-03, tag-equivalent of 0.1.1; the crate's
  `.cargo_vcs_info.json` names the same commit and its `src/` is identical to the repository's)
- License: MIT (`crates/openui-gtk-lang/LICENSE`), plus Thesys' MIT license for the ported code
  (`crates/openui-gtk-lang/LICENSE-openui`)
- Forked at `crates/openui-gtk-lang/` (sources, licenses, the original README as
  `README-upstream.md`; the crate's own tests and its copy of the fixtures are not included: this
  project runs its own runner on the pinned fixtures). Until 0.1.0 it lived at
  `vendor/openui-lang` as `0.1.1+openui-gtk.1`; since 0.2.0 it is its own publishable crate,
  `openui-gtk-lang` 0.2.0 (D-025), so `openui-gtk` can go to crates.io. openui-gtk depends on it
  under the name `openui-lang`, so the code still reads `openui_lang::`.
- Patches: see `crates/openui-gtk-lang/PATCHES.md`.
- Why a fork instead of the crates.io dependency: `docs/DECISIONS.md` (D-003, D-025).

## Library function goldens (generated, local)

`tests/fixtures/local/functions/` holds input -> output goldens for the 59 Intelligent UI library
functions, generated from the **same pinned commit** (`1d57534909714a1006ad5614444a6bfb3532dc1d`)
by running the upstream TypeScript functions (`packages/libraries/intelligent-ui/src/lib/functions`)
through the upstream parser and evaluator (`@openuidev/lang-core` 1.3.0) with Node v24.22.2 (ICU
78.3), `TZ=America/New_York`, a fixed clock and a fixed `Math.random` sequence:
`node scripts/gen-function-goldens.cjs /tmp/fn-upstream tests/fixtures/local/functions
crates/openui-gtk/src/functions/currency_prefixes.rs` (the header of the script lists the build
steps). The script refuses to run if the built library's `functions` differ from
`specs/intelligent-ui/library.json`. Re-running it gives byte-identical files. These are generated
local fixtures, not vendored upstream files; they are not part of `SHA256SUMS`.

Since M8 the same script also writes Infinity/NaN argument sweeps for all 59 functions,
overflowing sums and 1,199 date strings (6,989 cases in all). The 14 language built-ins have their
own goldens in `tests/fixtures/local/builtins/` (1,172 cases), generated from the same checkout and
the upstream evaluator with `LC_ALL=en_US.UTF-8 node scripts/gen-builtin-goldens.cjs /tmp/fn-upstream
tests/fixtures/local/builtins` (seed 20261212; it reuses and checks the functions' probe library).

## KaTeX tables (generated, local)

Upstream's `Math` renders with KaTeX; the checkout above resolves `katex` 0.16.44.
`node scripts/gen-katex-symbols.cjs <katex dir> crates/openui-gtk/src/widgets/data/math_symbols.rs`
writes the native layout's symbol table (444 math-mode symbols and renaming macros), and
`node scripts/gen-katex-commands.cjs <katex dir> tests/fixtures/local/katex/commands.json` lists the
925 commands that KaTeX renders on their own, which the Math unit tests count against.

## Rust crates (crates.io)

Exact versions are pinned by the committed `Cargo.lock`. Direct dependencies: `gtk4` 0.11.5
(feature `v4_14` only), `libadwaita` 0.9.2 (optional, feature `v1_5` only), `serde_json` 1,
`indexmap` 2, `regex` 1 (`@Capitalize`), `pulldown-cmark` 0.13 (Markdown, default features off),
`pangocairo` 0.22 (Math, chart and SVG text), `sha2` 0.10 (tests, and the optional `transport`
feature), `native-tls` 0.2 (optional `live` feature only). The vendored runtime brings `regex`, `url`,
`icu_collator` 2, `serde`.

## System prompt goldens (generated, local)

`tests/fixtures/local/prompts/` holds byte-exact outputs of `generateSystemPrompt({ library,
promptOptions })` from the npm package `@openuidev/lang-core` **1.3.0** (whose embedded
`src/parser/prompt.ts` is identical to the pinned commit's), for the Intelligent UI spec, the
conformance library and a small local library, ten option sets each. Generated with Node v24.22.2
by `scripts/gen-prompt-goldens.mjs` (exact commands and the negative control in the folder's
`README.md`). Not part of `SHA256SUMS`.

## Lucide icons (vendored path data)

`crates/openui-gtk/src/widgets/data/lucide.txt` is generated from the npm package
`lucide-static@0.575.0` (`icon-nodes.json` plus the alias SVGs in `icons/`): 1,688 icons and
248 aliases, each element converted to SVG path data. License: ISC
(`crates/openui-gtk/src/widgets/data/lucide.LICENSE`). Upstream Intelligent UI uses
`lucide-react` ^0.575 through `IconWrapper`.

