# System prompt goldens (generated, local)

Byte-exact outputs of upstream `generateSystemPrompt({ library, promptOptions })` from the
published npm package `@openuidev/lang-core` **1.3.0** (the version pinned in `UPSTREAM.md`;
`dist/index.mjs` sha256 `0cf4552a978ebbe1bca2bdda24cff292fac7a9e3f7188d0193a2c56f1754781f`).
The package's source map embeds `src/parser/prompt.ts`, which is identical to the file at the
pinned openui commit. These are generated local fixtures, not vendored upstream files.

| Folder | LibrarySpec |
| --- | --- |
| `intelligent-ui/` | `specs/intelligent-ui/library.json` |
| `openui-default/` | `specs/openui-default/library.json` (plus set `11-library-prompt-options`: upstream's `openuiPromptOptions`, `specs/openui-default/prompt-options.json`) |
| `conformance-1.0/` | `tests/fixtures/upstream/1.0/library.json` |
| `synthetic/` | `synthetic/library.json` (local: groups with duplicate/missing names, no `root`, library actions without `ActionExpression`, an integer-like component key) |

Each folder has ten option sets: `<name>.options.json` is the exact `promptOptions` object passed
to JavaScript (the script re-reads the file before the call) and `<name>.prompt.txt` the returned
string, unchanged. Sets: default, tools (three described tools, one with annotations, plus a bare
name), bindings only, builtinFunctions, editMode, inlineMode, everything at once (preamble,
examples, toolExamples, additionalRules), tool calls without bindings, built-ins explicitly off,
and JSON edge cases (integer-like keys, non-string enum members, empty description, name-only
tool, `items: false`, `__proto__` keys, a string `required`).

Regenerate (Node v24.22.2; runtime telemetry is opt-in upstream and force-disabled by the script):

```sh
npm install --prefix /tmp/promptgen @openuidev/lang-core@1.3.0
for lib in intelligent-ui:specs/intelligent-ui/library.json \
           conformance-1.0:tests/fixtures/upstream/1.0/library.json \
           synthetic:tests/fixtures/local/prompts/synthetic/library.json; do
  node scripts/gen-prompt-goldens.mjs /tmp/promptgen/node_modules/@openuidev/lang-core \
    "${lib#*:}" "tests/fixtures/local/prompts/${lib%%:*}"
done
node scripts/gen-prompt-goldens.mjs /tmp/promptgen/node_modules/@openuidev/lang-core \
  specs/openui-default/library.json tests/fixtures/local/prompts/openui-default \
  specs/openui-default/prompt-options.json
```

Re-running gives byte-identical files. `cargo test -p openui-gtk --test prompt_golden` compares
the Rust generator (`openui_gtk::prompt`) with every golden byte for byte and checks that two
calls give the same string.

Negative control (run once by hand, 2026-12-11): changing one character of the inline-mode text
in `crates/openui-gtk/src/prompt/sections.rs` (`header.` to `header!`) made exactly the six
inline-mode goldens (`06-inline-mode`, `07-everything` in each folder) fail with a first-difference
report; the change was reverted and the test passed again.
