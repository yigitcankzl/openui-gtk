# Local streaming fixtures (M4)

Programs written for this project (not upstream) that exercise chunk-boundary cases with the
Intelligent UI library. Each is streamed by the stream fuzz test
(`crates/openui-gtk/src/stream_fuzz.rs`) under many seeded splits, and
`stream_fixture_expectations` checks one specific property of each:

| File | Property |
| --- | --- |
| `multibyte.oui` | multibyte UTF-8 split at every byte (through `Utf8Decoder`) gives the batch tree |
| `crlf.oui` | CRLF line ends give the same tree as LF |
| `escaped-quotes.oui` | escaped quotes and backslashes survive any split |
| `fence.oui` | a fenced program with prose around it renders only the fenced statements |
| `duplicate-assignment.oui` | the later definition of a statement wins (in place of the first) |
| `forward-refs.oui` | statements referenced before they are defined render once defined |
| `multiline.oui` | multiline list and ternary statements complete only when closed |
| `truncated-eof.oui` | the stream ends inside a string: the tree is `incomplete`, text is kept |
| `form-state.oui` | state defaults and bound inputs equal the batch state |
| `comments.oui` | `#`/`//` comments are ignored at any split |
| `unknown-components.oui` | unknown components are dropped with a diagnostic, never a panic |
| `deep-nesting.oui` | nine levels of nesting |

`regressions.json` holds inputs and seeds of any fuzz failure found so far; they are
replayed on every run.
