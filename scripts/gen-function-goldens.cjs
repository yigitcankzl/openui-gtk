// Generates golden input -> output fixtures for the 59 Intelligent UI library functions by
// running the pinned upstream TypeScript implementation through the real OpenUI Lang parser and
// evaluator (thesysdev/openui, commit in UPSTREAM.md).
//
//   git clone https://github.com/thesysdev/openui /tmp/fn-upstream && cd /tmp/fn-upstream
//   git checkout <commit from UPSTREAM.md>
//   npx pnpm@10.33.0 install --frozen-lockfile --ignore-scripts --filter "@openuidev/intelligent-ui-library..."
//   for p in observability lang-core react-lang react-components libraries/intelligent-ui; do
//     (cd packages/$p && npx pnpm@10.33.0 run build); done
//   node scripts/gen-function-goldens.cjs /tmp/fn-upstream tests/fixtures/local/functions \
//     crates/openui-gtk/src/functions/currency_prefixes.rs
//
// Writes into the output directory:
//   goldens.json  cases: program text, fixed clock / RNG, resulting value and runtime errors
//   library.json  a LibrarySpec with a `Probe(value: any)` root plus the 59 functions (so the Rust
//                 runner evaluates exactly the same programs)
//   currency-prefixes.json  en-US currency prefix per ISO 4217 code
//   (optional 3rd argument) the same table as Rust source for `@Format(..., "currency")`
//
// Fixed environment: time zone America/New_York, clock 2026-12-11T21:30:45.123Z (unless a case
// sets its own), Math.random replaced by a per-case cycling list. Nothing here is random.
const path = require("path");
const fs = require("fs");
const { createRequire } = require("module");

const [root, outDir, rustTable] = process.argv.slice(2);
if (!root || !outDir) {
  console.error("usage: node gen-function-goldens.cjs <openui checkout> <output dir> [currency_prefixes.rs]");
  process.exit(2);
}
process.env.TZ = "America/New_York";
const TZ = process.env.TZ;
const DEFAULT_CLOCK = Date.UTC(2026, 11, 11, 21, 30, 45, 123);

// Fixed clock: `new Date()` and `Date.now()` read `clock.ms`.
const RealDate = Date;
const clock = { ms: DEFAULT_CLOCK };
globalThis.Date = class extends RealDate {
  constructor(...a) {
    if (a.length === 0) super(clock.ms);
    else super(...a);
  }
  static now() {
    return clock.ms;
  }
};
let rng = [0.5];
let rngPos = 0;
Math.random = () => {
  const v = rng[rngPos % rng.length];
  rngPos += 1;
  return v;
};

const reqFrom = (dir) => createRequire(path.join(path.resolve(root, dir), "x.js"));
const core = reqFrom("packages/lang-core")(path.resolve(root, "packages/lang-core/dist/index.cjs"));
const { z } = reqFrom("packages/lang-core")("zod/v4");
const { library } = reqFrom("packages/libraries/intelligent-ui")(
  path.resolve(root, "packages/libraries/intelligent-ui/dist/index.cjs"),
);
const { createLibrary, defineComponent, createParser, evaluateElementProps } = core;

const Probe = defineComponent({
  name: "Probe",
  description: "Shows the value of a function call",
  props: z.object({ value: z.any() }),
  component: null,
});
const functions = Object.values(library.functions);
const lib = createLibrary({ root: "Probe", components: [Probe], functions });
const schema = lib.toJSONSchema();
const fnTable = Object.fromEntries(
  Object.entries(schema.functions).map(([name, s]) => [name, { ...s, fn: lib.functions[name].fn }]),
);
const pinnedSpec = JSON.parse(fs.readFileSync(path.join(__dirname, "../specs/intelligent-ui/library.json"), "utf8"));
const probeSpec = lib.toSpec();
if (JSON.stringify(probeSpec.functions) !== JSON.stringify(pinnedSpec.functions)) {
  console.error("library functions differ from specs/intelligent-ui/library.json: wrong upstream commit?");
  process.exit(1);
}

// ---- cases -------------------------------------------------------------------------------
const cases = [];
const ts = (y, mo, d, h = 0, mi = 0, s = 0, ms = 0) => Date.UTC(y, mo - 1, d, h, mi, s, ms);
// New York wall time to a timestamp (EDT/EST), for readable inputs.
const OCT9_2130_LOCAL = ts(2026, 10, 10, 1, 30); // 2026-10-09 21:30 EDT
function C(fn, args, opts = {}) {
  cases.push({ fn, program: `root = Probe(@${fn}(${args}))`, ...opts });
}
function P(fn, program, opts = {}) {
  cases.push({ fn, program: `root = Probe(${program})`, ...opts });
}
const many = (fn, list, opts) => list.forEach((a) => C(fn, a, opts));

const rows = `[{"n":"a","v":3,"d":"2026-01-15","g":"x"},{"n":"b","v":"5","d":"2026-01-20","g":"y"},{"n":"c","v":2.5,"d":"2026-02-03","g":"x"},{"n":"d","v":null,"d":"2026-02-03","g":"y"},{"n":"e","d":"2026-04-01","g":"x"}]`;
const nested = `[{"id":1,"u":{"name":"Ann","tags":["a","b"]}},{"id":"2","u":{"name":"Bo"}},{"id":3}]`;

// lists
many("Append", ["[1,2], 3", "[], 1", `[1], "a"`, "[1], [2]", `[{"a":1}], {"b":2}`, "[1], null", "$x, 1", "[1], $x", `"abc", 1`, "{}, 1", "[null], null"]);
many("Prepend", ["[1,2], 3", "[], 1", `["a"], {"k":1}`, "$x, 1", "[1], null"]);
many("Concat", ["[1], [2,3]", "[], []", `[1], "a"`, "[[1]], [[2]]", "$x, [1]", `[1], {"a":1}`]);
many("Remove", [
  `[1,2,3,2], "", 2`, `["1",2,"x"], "", 1`, `[1,"1",2], "", "1"`, `${rows}, "g", "x"`, `${rows}, "v", 5`,
  `${nested}, "u.name", "Ann"`, `${nested}, "id", 2`, `[[1,2],[1,2],[3]], "", [1,2]`,
  `[{"a":1,"b":2},{"b":2,"a":1},{"a":1}], "", {"a":1,"b":2}`, `[], "x", 1`, `[1,2], "x", 1`, `[1,2], "", null`, `[null,1], "", 1`,
  `${nested}, "u.tags.0", "a"`, `${nested}, "u.tags.length", 2`,
]);
many("RemoveAt", ["[1,2,3], 1", "[1,2,3], -1", "[1,2,3], 5", "[1,2,3], -5", "[1,2,3], 1.9", "[1,2,3], -1.9", "[], 0", "[1,2,3], 0", `[1,2], "1"`, "[1,2,3], 1/0", "[1,2,3], 0/0"]);
many("Update", [
  `${rows}, "g", "x", "v", 0`, `${rows}, "n", "b", "extra", [1]`, `[{"a":1}, 5, null, [1]], "a", 1, "b", 2`, `${nested}, "u.name", "Bo", "seen", true`,
  `${nested}, "id", 2, "id", "two"`, `[{"1":"a","b":2,"0":"z"}], "b", 2, "c", 3`, `[], "a", 1, "b", 2`, `${rows}, "", 1, "x", 1`, `[{"a":1}], "a", 1, "a.b", 2`,
  `[{"a":"1"}], "a", 1, "z", null`,
]);
many("Toggle", [`["a","b"], "a"`, `["a","b"], "c"`, "[1,2], 2", `[1,2], "2"`, `["1"], 1`, "[], 1", "[[1]], [1]", `[{"a":1}], {"a":1}`, "[null], null", "[1,2,1], 1", `[true], "true"`]);
many("Includes", [
  "[1,2,3], 2", `[1,2,3], "2"`, "[1,2,3], 4", `"hello", "ell"`, `"hello", "z"`, `"hello", ""`, `"a1", 1`, `"hello", null`, `"abc", [1]`, "[[1,2]], [1,2]", "[null], null", `"", ""`, `"true", true`, `"[object Object]", {"a":1}`, `"1,2", [1,2]`, "[], 1",
]);
many("Find", [`${rows}, "n", "c"`, `${rows}, "v", 5`, `${rows}, "v", "3"`, `${rows}, "n", "zz"`, `${nested}, "u.name", "Bo"`, `[1,2,3], "", 2`, `[], "a", 1`, `[null, {"a":1}], "a", 1`, `[0,false,""], "", 0`, `[0,false,""], "", ""`, `[[1],[2]], "", [2]`, `[{"a":null}], "a", 1`],
);
many("IndexOf", ["[1,2,3], 3", `[1,2,3], "3"`, "[1,2,3], 9", "[], 1", `["a","b"], "b"`, "[[1],[2]], [2]", `[{"a":1}], {"a":1}`, "[null], null", "[1,2,1], 1"]);
many("Take", ["[1,2,3], 2", "[1,2,3], -2", "[1,2,3], 0", "[1,2,3], 10", "[1,2,3], -10", "[1,2,3], 1.9", "[1,2,3], -1.9", "[], 3", "[1,2,3], 1/0", "[1,2,3], 0/0", "[1,2,3], 2.5"]);
many("Slice", [
  "[1,2,3,4], 1", "[1,2,3,4], 1, 3", "[1,2,3,4], -2", "[1,2,3,4], -3, -1", "[1,2,3,4], 3, 1", "[1,2,3,4], 0, 100", "[1,2,3,4], 1.9, 3.9", `"héllo", 1, 3`, `"abc", -2`, `"abc", 5`, `"😀a", 0, 1`, `"😀a", 0, 2`, `"😀a", 2`, `"abc", 1, null`, `"abcdef", -4, -1`, "[], 0", `"", 0`, `"abc", 1, 0/0`,
]);
many("Unique", ["[1,2,2,3,1]", `[1,"1",2]`, `["a","A","a"]`, "[[1],[1],[2]]", `[{"a":1,"b":2},{"b":2,"a":1}]`, "[null,null,1]", "[]", "[true,\"true\"]", `[1,1.0,"1.0"]`, `[{"a":1},{"a":"1"}]`, `[[1,2],[1,"2"]]`, "[0, -0, \"0\"]"]);
many("Reverse", ["[1,2,3]", "[]", `["a",[1,2],{"k":1}]`, "[1]", "$x", `"abc"`]);
many("Range", ["0, 3", "3, 0", "0, 10, 3", "10, 0, -3", "0, 1, 0.25", "0, 1, 0.1", "0, 0.5, 0.1", "1.5, 5", "0, 3, 0", "5, 5", "0, 100000", "0, 10001", "0, 10000", "0.1, 0.9, 0.2", "-3, 3, 2", "0, 3, 1/0", "0, 1/0", "0, 3, -1", "0, 0.3, 0.1", "2, 2.5, 0.1"]);
many("Pick", ["[1,2,3]", "[]", `["a","b"]`, "[[1],{\"a\":2}]", "[null]"], { rng: [0.0, 0.34, 0.5, 0.999] });
many("Shuffle", ["[1,2,3,4,5]", "[]", "[1]", `["a","b","c"]`, "[1,2,3]"], { rng: [0.0, 0.34, 0.5, 0.999] });
many("Shuffle", ["[1,2,3,4,5,6]"], { rng: [0.9, 0.1, 0.7, 0.3, 0.5] });
many("Flatten", ["[[1,2],[3]]", "[1,[2],[[3]]]", "[]", "[[],[]]", `[[1],"a",null,{"k":1}]`, "[[[1]]]", `["ab"]`]);
many("Chunk", ["[1,2,3,4,5], 2", "[1,2,3,4], 2", "[], 3", "[1,2], 5", "[1,2,3], 0", "[1,2,3], -1", "[1,2,3], 1.9", "[1,2,3], 0.5", "[1,2,3], 1/0"]);

// negative zero (a JSON number boundary case in the Rust port)
many("Format", ["-0", `-0, "currency"`, `-0, "percent"`, `-0, "compact"`, "0 * -1"]);
many("Plural", [`-0, "x"`]);
many("Duration", ["-0"]);
many("Pad", ["-0, 3"]);
many("Join", ["[-0, 0]"]);
many("Sqrt", ["-0"]);

// numbers
many("Pow", ["2, 10", "2, 0.5", "2, -1", "0, 0", "0, -1", "-8, 1/3", "-2, 3", "10, 308", "10, 309", "9, 0.5", "1.5, 2", "7, 3", "2, 0.5", "1/0, 1", "0/0, 1", `"2", 3`, "1, 1000", "-1, 0.5", "4, 1.5", "2.5, 3"]);
many("Sqrt", ["16", "2", "0", "-1", "-0", "1e300", "0.25", `"9"`, "1/0", "0/0", "1e-300"]);
many("Random", ["0, 1", "5, 10", "10, 5", "0, 10, true", "3, 3", "0.5, 0.9, true", "0, 1/0", "1, 6, true", "-5, 5, true", "-5, 5", "0, 0.4, true", "2.2, 2.8, true", "0, 1, false"], { rng: [0.0, 0.25, 0.5, 0.75, 0.999999] });
many("Clamp", ["5, 0, 10", "-5, 0, 10", "50, 0, 10", "5, 10, 0", "5, 5, 5", "0.5, 0, 1", "1/0, 0, 10", `"5", 0, 10`, "1e308, -1e308, 1e308"]);
many("Percent", ["3, 4", "1, 3", "0, 0", "5, 0", "-3, 4", "1e308, 1e-10", "50, 200", "0.1, 0.3", "1/0, 1", `"3", 4`]);
many("Lerp", ["0, 10, 0.5", "10, 20, 0", "10, 20, 1", "0, 10, 1.5", "0, 10, -1", "5, 5, 0.3", "1e308, -1e308, 2", "0.1, 0.2, 0.3", "0, 100, 0.07"]);
many("Allocate", ["100, [1,1,1]", "100, [1,2,3]", "100, [1,1,1], 0", "100, [1,1,1], 3", "0.1, [1,1,1]", "-100, [1,1,1]", "100, []", "100, [0,0]", "100, [0,1]", "100, [-1,2]", "10, [1,1], 8", "10, [1,1], -2", "10, [1,1], 1.5", "100, [1,1,1], 0/0", "7, [3,3,1]", "1, [1,1,1,1,1,1,1]", "0, [1,2]", "100, [0.5,0.25,0.25]", "123456.78, [10,20,30,40]", "5, [1/0]", "1e15, [1,2,4]", "100, [1,1,1], 9"]);
many("Payment", ["300000, 6 / 12, 360", "1000, 0, 10", "1000, 1, 12", "1000, 5, 0", "1000, 5, -3", "0, 5, 12", "1000, -1, 12", "1000, 100, 12", "250000, 0.4, 240", "1000, 1, 0.5", "1000, 1/0, 12", "1, 1, 1"]);
many("Convert", [
  "1, \"km\", \"mi\"", "1, \"mi\", \"km\"", "100, \"c\", \"f\"", "32, \"f\", \"c\"", "0, \"c\", \"k\"", "0, \"k\", \"c\"", "212, \"F\", \"K\"", "1, \"m\", \"cm\"", "12, \"in\", \"ft\"", "1, \"kg\", \"lb\"",
  "1, \"lb\", \"oz\"", "1, \"st\", \"kg\"", "1, \"gal\", \"l\"", "1, \"cup\", \"ml\"", "1, \"tsp\", \"tbsp\"", "1, \"floz\", \"ml\"", "60, \"mph\", \"km/h\"", "10, \"m/s\", \"kn\"", "1, \"ha\", \"acre\"", "1, \"km2\", \"m2\"",
  "1, \"ft2\", \"m2\"", "1, \"m\", \"kg\"", "1, \"m\", \"zz\"", "1, \"zz\", \"m\"", "1, \" KM \", \"M\"", "1, \"c\", \"m\"", "5, \"m\", \"m\"", "1, \"pt\", \"qt\"", "1, \"yd\", \"m\"", "1, \"mg\", \"g\"", "1, \"mm\", \"in\"", "1e308, \"km\", \"mm\"",
  "-40, \"c\", \"f\"", "1, \"\", \"m\"", "1, \"c\", \"c\"", "1, \"constructor\", \"constructor\"", "0.1, \"km/h\", \"m/s\"",
]);

// text
const FMT = [
  "1234.5", "1234.5678", "0", "-0.001", "-1234.5", "0.005", "1.005", "2.5, \"number\", 0", "3.5, \"number\", 0", "0.125, \"number\", 2", "1234.5678, \"number\", 3", "1234.5, \"number\", 0", "1e21", "123456789012345678", "1e-7", "0.1 + 0.2",
  "12345.678, \"currency\"", "12345.678, \"currency\", 0", "12345.678, \"currency\", 3", "0, \"currency\"", "-5, \"currency\"", "-0.001, \"currency\"", "5, \"currency\", null, \"EUR\"", "5, \"currency\", null, \"gbp\"", "5, \"currency\", null, \"JPY\"", "5.5, \"currency\", null, \"CHF\"",
  "5, \"currency\", null, \"xyz\"", "5, \"currency\", null, \"US\"", "5, \"currency\", null, \"\"", "5, \"currency\", null, \"CAD\"", "1234567.891, \"currency\", 2, \"INR\"", "5, \"currency\", null, \"BRL\"", "5, \"currency\", null, \"KRW\"", "5, \"currency\", null, \"CNY\"", "5, \"currency\", null, \"MXN\"", "5, \"currency\", null, \"SEK\"", "5, \"currency\", null, \"AED\"", "5, \"currency\", null, \"TRY\"",
  "45, \"percent\"", "45.678, \"percent\"", "45.678, \"percent\", 0", "45.678, \"percent\", 3", "0.5, \"percent\"", "-3.14159, \"percent\", 2", "1234567, \"percent\"",
  "999, \"compact\"", "999.95, \"compact\"", "1000, \"compact\"", "1234, \"compact\"", "12345, \"compact\"", "999999, \"compact\"", "1234567, \"compact\"", "1234567890, \"compact\"", "1.2e12, \"compact\"", "1e15, \"compact\"", "1e16, \"compact\"", "1e18, \"compact\"", "-1234567, \"compact\"", "0.5, \"compact\"", "0.05, \"compact\"", "1500, \"compact\", 0", "1550, \"compact\", 2", "1234567, \"compact\", 3", "1234567, \"compact\", null, \"USD\"", "999999, \"compact\", null, \"EUR\"", "-1500, \"compact\", null, \"GBP\"", "12, \"compact\", null, \"USD\"", "0, \"compact\"", "99999, \"compact\"", "9999, \"compact\"", "1049, \"compact\"", "1050, \"compact\"", "999950, \"compact\"",
  "5, \"number\", 11", "5.123456789012, \"number\", 10", "5, \"number\", -3", "5.7, \"number\", 1.9", "1/0", "0/0", "\"12\"", "1, \"bogus\"", "12, \"number\", null, \"EUR\"", "1e-10, \"number\", 10", "0.000001234, \"number\"", "7, \"percent\", null, \"EUR\"",
];
many("Format", FMT);
many("Join", [`[1,2,3]`, `[1,2,3], " - "`, `["a",null,"b"]`, `[]`, `[1,[2,3],{"k":1}]`, `${rows}, "; ", "n"`, `${rows}, ", ", "v"`, `${nested}, "|", "u.name"`, `[true,false,0]`, `["a","b"], ""`, `[1.5, 1e21, 1e-7]`, `[null,null]`, `[{"b":2,"a":1}]`, `["x"], null`, `${rows}, ", ", "missing"`, `[[]], ","`, `["é","日本"], "·"`]);
many("Plural", [`1, "guest"`, `3, "guest"`, `0, "guest"`, `-1, "guest"`, `1.5, "guest"`, `2, "person", "people"`, `1, "person", "people"`, `1234567, "view"`, `1.005, "x"`, `0.001, "x"`, `1.001, "x"`, `1/0, "x"`, `2, "guest", ""`, `2.5, "cup"`, `-2, "cup"`, `1e21, "x"`]);
many("Pad", [`7, 2`, `"7", 3, "x"`, `123, 2`, `7, 5, "ab"`, `7, 4, ""`, `7, 2000`, `7, -1`, `7, 2.9`, `"é", 3`, `"😀", 4, "-"`, `1.5, 6`, `-5, 4`, `1e21, 3`, `"abc", 6, "😀"`, `7, 0/0`, `0, 2`, `true, 6`]);
many("Upper", [`"hello"`, `"straße"`, `"ǆ"`, `"éàü"`, `"i"`, `"ŉ"`, `""`, `"ß"`, `"ﬁ"`, `"αβγ"`, `"日本"`, `5`, `$x`, `"İ"`]);
many("Lower", [`"HELLO"`, `"İ"`, `"ΑΣ"`, `"ΑΣ Β"`, `"É"`, `"ǅ"`, `""`, `"ẞ"`, `"Σ"`, `"ΑΣΑ"`, `"DŽ"`]);
many("Trim", [`"  a  "`, `"\\n\\t a \\r\\n"`, `"a"`, `""`, `"   "`, `" a "`, `" a　"`, `"﻿a﻿"`, `"​a​"`, `"\u0085a\u0085"`, `"a b"`, `"᠎a"`]);
many("Capitalize", [`"new york"`, `"new-york city"`, `"o'neil (jr) a/b"`, `"élan vital"`, `"ǆungla"`, `"ß test"`, `"123 abc"`, `"  lead"`, `"a\\tb\\nc"`, `"\\"quoted\\" word"`, `"hello_world"`, `"x.y"`, `"ΑΣ"`, `""`, `"日本 語"`, `"-a"`, `"a--b"`, `"ŉ x"`, `"UPPER lower"`, `" nb"`, `"a b"`, `"ꭰ"`, `"ǰ a"`, `"a ǰ"`, `"é a"`]);
many("Split", [`"a, b,,c"`, `"a;b;c", ";"`, `"abc", ""`, `"", ","`, `",,,"`, `" a , b "`, `"a--b--c", "--"`, `"a b", " "`, `"a,b", null`, `"é😀", ""`, `"a|b", "|"`, `"abc", "z"`, `"  ,  "`, `"a\\nb", "\\n"`]);
many("Replace", [`"a-b-c", "-", "+"`, `"abc", "", "x"`, `"aaa", "a", "aa"`, `"abc", "z", "y"`, `"abc", "b", ""`, `"a.b", ".", "!"`, `"é😀é", "é", "e"`, `"abab", "ab", "$&"`, `"", "a", "b"`, `"a$b", "$", "$$"`]);
many("Duration", ["45", "125", "245", "4800", "3600", "3661", "0", "59.5", "59.4", "0.5", "-45", "-3661", "-0.2", "86400", "100000", "245, \"clock\"", "4800, \"clock\"", "3661, \"clock\"", "5, \"clock\"", "-125, \"clock\"", "0, \"clock\"", "3599.5, \"clock\"", "60", "3600.4", "1/0", "0/0", "119.5", "7200", "7260"]);
many("Default", ["5, 0", "null, 0", `"", 0`, `"abc", 0`, "0, 9", "false, 9", `[], 9`, "$x, 0", "$x, $y", "0/0, 7", "1/0, 7", `"0", 7`, `{}, 1`, "null, null", `null, "fb"`]);

// colors
many("MixColor", [
  `"#ffffff", "#0285ff", 0.5`, `"#000", "#fff", 0.5`, `"fff", "000", 0.25`, `"#ffffff", "#0285ff", 0`, `"#ffffff", "#0285ff", 1`, `"#ffffff", "#0285ff", 2`, `"#ffffff", "#0285ff", -1`, `" #ABC ", "#123456", 0.3`, `"#12", "#fff", 0.5`, `"red", "#fff", 0.5`, `"#ggg", "#fff", 0.5`, `"#fffffff", "#000", 0.5`, `"#0a0b0c", "#f0f1f2", 0.333`, `"#000000", "#ffffff", 0.5`, `"#000000", "#010101", 0.5`, `"#102030", "#102030", 0.7`, `"", "#fff", 0.5`, `"#ffffff", "#0285ff", 1/0`,
]);

// dates (fixed zone America/New_York; fixed clock)
const D = [
  `"2026-10-09"`, `"2026-02-30"`, `"2026-13-01"`, `"2026-00-10"`, `"2026-10-00"`, `"2024-02-29"`, `"2025-02-29"`, `"0001-01-01"`, `"0050-06-15"`, `"9999-12-31"`, `" 2026-10-09 "`,
  `"2026-10-09T21:30:00Z"`, `"2026-10-09T21:30:00"`, `"2026-10-09T21:30:00.123Z"`, `"2026-10-09T21:30:00-04:00"`, `"2026-10-10T01:30:00+00:00"`, `"2026-10-09T23:30:00+05:30"`, `"2026-10-09T00:00:00"`, `"2026-10-09T00:00:00Z"`, `"2026-10-09T03:59:59Z"`, `"2026-10-09T04:00:00Z"`,
  `"2026-10-09 21:30"`, `"2026-10-09 21:30:15"`, `"2026-10-09T21:30"`, `"2026-10"`, `"2026"`, `"2026-10-09T24:00:00Z"`, `"2026-10-09T25:00:00Z"`, `"2026-10-09T21:30:00.5"`, `"2026-03-08T02:30:00"`, `"2026-11-01T01:30:00"`, `"2026-03-08T12:00:00"`, `"2026-12-31T23:59:59"`, `"2026-12-31T23:59:59Z"`,
  `"+012026-10-09T00:00:00Z"`, `"-000001-01-01T00:00:00Z"`, `"Oct 9, 2026"`, `"2026/10/09"`, `"10/09/2026"`, `"banana"`, `""`, `"2026-10-09T21:30:00 EDT"`, `"20261009"`,
  `${ts(2026, 10, 9, 21, 30)}`, `${OCT9_2130_LOCAL}`, `0`, `-1`, `-86400000`, `${ts(2026, 12, 12, 3, 30)}`, `1.5`, `8.64e15`, `8.64e15 + 1`, `-8.64e15`, `1/0`, `1e20`, `${ts(2026, 1, 1, 4, 59)}`, `${ts(2026, 1, 1, 5, 0)}`,
];
const dateOnly = D.filter((_, i) => i < 24);
D.forEach((d) => C("FormatDate", `${d}, "iso"`));
D.forEach((d) => C("FormatDate", d));
["date", "short", "long", "weekday", "month", "time", "datetime", "iso"].forEach((s) => {
  [`"2026-10-09"`, `"2026-01-01"`, `"2026-12-31"`, `"2026-10-09T21:30:00Z"`, `"2026-10-09T21:30:00"`, `"2026-10-09T00:05:00Z"`, `"2026-10-09T12:00:00-04:00"`, `"2026-10-09T04:00:00Z"`, `"2026-03-08T12:00:00Z"`, `"2026-11-01T12:30:00Z"`, `${ts(2026, 7, 4, 16, 5)}`, `0`, `"0001-02-03"`, `"2020-02-29T11:59:00Z"`, `"2026-10-09T00:00:00-04:00"`, `"2026-10-09T12:00:00Z"`, `"2026-10-09T16:00:00Z"`, `${ts(1969, 12, 31, 23, 59)}`].forEach((d) => C("FormatDate", `${d}, "${s}"`));
});
C("FormatDate", `"2026-10-09", "bogus"`);
C("FormatDate", `$x`);
C("FormatDate", `null, "date"`);
C("FormatDate", `[1]`);
C("FormatDate", `true`);
dateOnly.forEach((d, i) => {
  C("AddDays", `${d}, 1`);
  if (i % 2 === 0) C("AddDays", `${d}, -30`);
});
many("AddDays", [`"2026-10-09", 0`, `"2026-02-28", 1`, `"2024-02-28", 1`, `"2026-12-31", 1`, `"2026-01-01", -1`, `"2026-10-09", 1.9`, `"2026-10-09", -1.9`, `"2026-10-09", 1e7`, `"2026-10-09", 1e9`, `"2026-10-09", 1e15`, `"2026-10-09", 1/0`, `"9999-12-31", 1`, `"0001-01-01", -1`, `"0001-01-01", -800000`, `"2026-10-09T23:30:00-04:00", 0`, `"2026-10-09T23:30:00Z", 0`, `${ts(2026, 12, 12, 3, 30)}, 0`, `"2026-10-09", 365`, `"2026-10-09", 0/0`, `"0050-01-01", 1`]);
many("AddMonths", [`"2026-01-31", 1`, `"2026-01-31", 13`, `"2024-01-31", 1`, `"2026-03-31", -1`, `"2026-10-09", 12`, `"2026-10-09", -12`, `"2026-10-09", 0`, `"2026-10-09", 1.9`, `"2026-10-09", -1.9`, `"2026-12-15", 1`, `"2026-01-15", -1`, `"2026-10-09", 1200`, `"2026-10-09", 1e9`, `"2026-10-09", 1e15`, `"9999-12-31", 1`, `"2026-05-31", 1`, `"2026-08-31", 6`, `"2026-02-28", 12`, `"2024-02-29", 12`, `"2024-02-29", 48`, `"2026-10-09T23:30:00-04:00", 1`, `"0050-01-31", 1`, `"2026-10-09", 1/0`, `"2026-10-09", -30000`, `"0001-01-31", -1`]);
many("DaysBetween", [`"2026-10-09", "2026-10-19"`, `"2026-10-19", "2026-10-09"`, `"2026-10-09", "2026-10-09"`, `"2024-02-28", "2024-03-01"`, `"2026-10-09T23:30:00-04:00", "2026-10-10"`, `"2026-10-09T23:30:00Z", "2026-10-10"`, `${ts(2026, 12, 12, 3, 30)}, "2026-12-12"`, `"0001-01-01", "9999-12-31"`, `"2026-10-09", "bad"`, `"bad", "2026-10-09"`, `"2026-10-09", 0`, `0, 86400000`, `"2026-02-30", "2026-03-01"`, `"2026-03-08", "2026-03-09"`, `"2026-11-01", "2026-11-02"`, `"2026-10-09T01:00:00", "2026-10-09T23:00:00"`, `"1969-12-31", "1970-01-01"`]);
many("MonthsBetween", [`"2026-01-15", "2026-03-14"`, `"2026-01-15", "2026-03-15"`, `"2026-03-15", "2026-01-15"`, `"2026-03-14", "2026-01-15"`, `"2026-01-31", "2026-02-28"`, `"2026-01-31", "2026-03-30"`, `"2000-02-29", "2026-02-28"`, `"2000-02-29", "2026-03-01"`, `"2026-10-09", "2026-10-09"`, `"1990-05-20", "2026-12-11"`, `"2026-12-11", "1990-05-20"`, `"2026-10-09", "2026-10-31"`, `"2026-10-31", "2026-10-09"`, `"2026-01-31", "2026-01-15"`, `"2025-12-31", "2026-01-01"`, `"2026-01-01", "2025-12-31"`, `"2026-10-09", "bad"`, `"0001-01-01", "9999-12-31"`, `"2026-10-09T23:30:00-04:00", "2026-11-09"`, `"2026-05-31", "2026-06-30"`, `"2026-06-30", "2026-05-31"`]);
["week", "month", "year"].forEach((u) => {
  [`"2026-10-09"`, `"2026-10-05"`, `"2026-10-04"`, `"2026-01-01"`, `"2026-12-31"`, `"2024-02-29"`, `"2026-10-09T23:30:00-04:00"`, `"2026-10-09T23:30:00Z"`, `"0001-01-01"`, `"1970-01-01"`, `"bad"`, `${ts(2026, 12, 12, 3, 30)}`, `"9999-12-31"`, `"2026-03-01"`, `"2026-11-01"`].forEach((d) => C("StartOf", `${d}, "${u}"`));
});
C("StartOf", `"2026-10-09", "day"`);
C("StartOf", `$x, "week"`);
// Now / Today with fixed clocks
C("Now", ``);
C("Now", ``, { clockMs: ts(2026, 12, 12, 3, 30, 0, 5) });
C("Now", ``, { clockMs: 0 });
C("Now", ``, { clockMs: ts(1969, 12, 31, 23, 59, 59, 999) });
C("Now", ``, { clockMs: ts(12345, 6, 7) });
C("Now", ``, { clockMs: -8.64e15 });
C("Today", ``);
C("Today", ``, { clockMs: ts(2026, 12, 12, 3, 30) });
C("Today", ``, { clockMs: ts(2026, 12, 12, 4, 59, 59, 999) });
C("Today", ``, { clockMs: ts(2026, 12, 12, 5, 0) });
C("Today", ``, { clockMs: ts(2026, 3, 8, 6, 59) });
C("Today", ``, { clockMs: ts(2026, 3, 8, 7, 0) });
C("Today", ``, { clockMs: ts(2026, 11, 1, 5, 59) });
C("Today", ``, { clockMs: ts(2026, 11, 1, 4, 59) });
C("Today", ``, { clockMs: 0 });
C("Today", ``, { clockMs: ts(2027, 1, 1, 4, 59) });
P("Now", `@Now() + "x"`);
P("Today", `@AddDays(@Today(), 7)`);
P("Today", `@FormatDate(@Today(), "long")`);
P("Today", `@DaysBetween("2026-12-01", @Today())`);
P("Today", `@MonthsBetween("1990-05-20", @Today())`);
P("Now", `@FormatDate(@Now(), "datetime")`);
P("Now", `@FormatDate(@Now(), "time")`);

// data
const sales = `[{"r":"N","p":"A","amt":10,"d":"2026-01-05"},{"r":"S","p":"A","amt":20,"d":"2026-01-06"},{"r":"N","p":"B","amt":5,"d":"2026-02-02"},{"r":"N","p":"A","amt":"7","d":"2026-02-03"},{"r":"S","p":"B","d":"2026-03-30"},{"r":null,"p":"A","amt":1,"d":"2026-03-31"}]`;
for (const how of ["", `, "sum"`, `, "avg"`, `, "count"`, `, "min"`, `, "max"`]) {
  C("GroupBy", `${sales}, "r", "amt"${how}`);
  C("GroupBy", `${sales}, "p", "amt"${how}`);
}
many("GroupBy", [`${sales}, "r"`, `${sales}, "r", "", "count"`, `${sales}, "r", "nope"`, `${sales}, "r", "nope", "avg"`, `[], "r"`, `[1,2,3], "x"`, `[{"k":1},{"k":"1"},{"k":1.5},{"k":true},{"k":[1,2]},{"k":{}}], "k"`, `[{"k":1,"v":"abc"},{"k":1,"v":" 4 "},{"k":1,"v":"0x10"}], "k", "v"`, `${nested}, "u.name", "id"`, `[{"k":"a","v":1e308},{"k":"a","v":1e308}], "k", "v"`, `[{"k":"b","v":3},{"k":"a","v":1}], "k", "v", "max"`, `[{"k":0},{"k":-0},{"k":""},{"k":null}], "k"`, `[{"k":"1","v":1},{"k":1,"v":2}], "k", "v"`, `[{"k":"x","v":"1e2"},{"k":"x","v":""},{"k":"x","v":"Infinity"}], "k", "v", "sum"`, `${sales}, "r", "amt", "bogus"`]);
for (const how of ["", `, "sum"`, `, "avg"`, `, "count"`, `, "min"`, `, "max"`]) C("Pivot", `${sales}, "r", "p", "amt"${how}`);
many("Pivot", [`${sales}, "p", "r"`, `${sales}, "r", "p"`, `[], "a", "b"`, `[{"a":"x","k":"key","v":1}], "a", "k", "v"`, `[{"a":1,"k":2021,"v":1},{"a":1,"k":2022,"v":2},{"a":"z","k":"y","v":3}], "a", "k", "v"`, `[{"a":"x","k":"10","v":1},{"a":"x","k":"2","v":2},{"a":"x","k":"b","v":3}], "a", "k", "v"`, `[{"a":"x","k":"1.5","v":1},{"a":"x","k":"-1","v":2},{"a":"x","k":"01","v":3}], "a", "k", "v"`, `[{"a":"x","k":1,"v":1},{"a":"x","k":"1","v":2}], "a", "k", "v"`]);
many("Top", [`${rows}, "v", 2`, `${rows}, "v", 2, "asc"`, `${rows}, "v", 10`, `${rows}, "v", 0`, `${rows}, "v", -1`, `${rows}, "v", 1.9`, `${rows}, "nope", 3`, `${rows}, "n", 2`, `${nested}, "id", 2`, `${nested}, "u.name", 2`, `[], "v", 3`, `[1,5,3], "", 2`, `[1,5,3], "", 2, "asc"`, `[{"v":2},{"v":2},{"v":1}], "v", 2`, `[{"v":2,"i":1},{"v":2,"i":2},{"v":3,"i":3}], "v", 3, "asc"`, `[{"v":"abc"},{"v":"10"},{"v":1}], "v", 3`, `${rows}, "v", 2, "bogus"`, `[{"v":null},{"v":1},{"v":null}], "v", 3, "asc"`]);
const between = `[{"x":1,"d":"2026-01-10","s":"b"},{"x":5,"d":"2026-02-15T12:00:00Z","s":"d"},{"x":"7","d":${ts(2026, 3, 1, 12)},"s":"a"},{"x":10,"d":"2026-04-01","s":"c"},{"d":"2026-05-01"},{"x":null},{"x":"abc","s":"B"}]`;
many("Between", [`${between}, "x", 2, 8`, `${between}, "x", 5`, `${between}, "x", null, 5`, `${between}, "x"`, `${between}, "x", 1, 10`, `${between}, "d", "2026-02-01", "2026-03-31"`, `${between}, "d", "2026-02-15", "2026-02-15"`, `${between}, "d", ${ts(2026, 2, 1, 12)}, "2026-03-31"`, `${between}, "s", "b", "c"`, `${between}, "s", "a"`, `${between}, "s", null, "b"`, `${between}, "x", "abc", "abd"`, `${between}, "d", "2026-02-15", null`, `${between}, "d", 5, 10`, `[1,2,3,4], "", 2, 3`, `["b","a","c"], "", "a", "b"`, `[], "x", 1, 2`, `${between}, "x", 8, 2`, `${between}, "d", "2026-02-15T23:59:59-04:00", "2026-02-15T23:59:59-04:00"`, `[{"x":"2026-01-01"}], "x", "2026-01-01T10:00:00Z", "2026-01-01T11:00:00Z"`, `[{"x":"2026-01-01"}], "x", "20", "30"`, `[{"x":"2026-01-01"}], "x", "2026-13-99", "2027"`, `[{"x":"😀"},{"x":"\u{ffff}"}], "x", "\u{e000}"`, `[{"x":"10"},{"x":"9"},{"x":"a"}], "x", "10"`]);
for (const unit of ["day", "week", "month"]) {
  for (const how of ["", `, "sum"`, `, "avg"`, `, "count"`, `, "min"`, `, "max"`]) C("Bucket", `${sales}, "d", "${unit}", "amt"${how}`);
  C("Bucket", `${sales}, "d", "${unit}"`);
}
many("Bucket", [`[], "d", "day"`, `[{"d":"bad"},{"d":null},{"d":true},{"x":1}], "d", "day"`, `[{"d":${ts(2026, 12, 12, 3, 30)},"v":1},{"d":"2026-12-11T10:00:00Z","v":2}], "d", "day", "v"`, `[{"d":"2025-12-30","v":1},{"d":"2026-01-02","v":2}], "d", "week", "v"`, `[{"d":"2025-11-30","v":1},{"d":"2026-02-01","v":2}], "d", "month", "v", "sum"`, `[{"d":"2025-11-30","v":1},{"d":"2026-02-01","v":2}], "d", "month", "v", "max"`, `[{"d":"2025-01-01"},{"d":"2036-01-01"}], "d", "day"`, `[{"d":"2025-01-01"},{"d":"2026-01-01"}], "d", "day"`, `[{"d":"2000-01-01"},{"d":"2026-01-01"}], "d", "month"`, `[{"d":"2026-02-30"},{"d":"2026-02-01"}], "d", "day"`, `[{"p":{"d":"2026-01-01"}}], "p.d", "month"`, `${sales}, "d", "year"`, `[{"d":"9999-12-31"}], "d", "month"`, `[{"d":"2026-01-01","v":"x"}], "d", "day", "v", "avg"`]);
many("Cumulative", [`[1,2,3], ""`, `[{"v":1},{"v":2},{"v":"3"}], "v"`, `[{"v":1},{"v":null},{"v":"x"},{"v":4}], "v"`, `[], "v"`, `[1,"2",null,"abc"], ""`, `[{"a":{"b":1}},{"a":{"b":2}}], "a.b"`, `[{"v":1,"w":9}], "v"`, `[5, {"v":1}, "str", null, [1]], "v"`, `[1e308,1e308], ""`, `[0.1,0.2,0.3], ""`, `["abc","de"], "v"`, `[[7,8]], "v"`, `[{"v":1}], "z"`, `[1,2], "x"`]);
many("MovingAvg", [`[1,2,3,4,5], "", 3`, `[{"v":1},{"v":2},{"v":3}], "v", 2`, `[1,2,3], "", 1`, `[1,2,3], "", 10`, `[1,2,3], "", 0`, `[1,2,3], "", -1`, `[1,2,3], "", 2.9`, `[1,2,3], "", 0.5`, `[{"v":1},{"v":null},{"v":"x"},{"v":4}], "v", 2`, `[], "", 3`, `[0.1,0.2,0.3,0.4], "", 3`, `[{"a":{"b":1}},{"a":{"b":2}}], "a.b", 2`, `[1,2,3], "", 1/0`, `[10,20], "", 1.5`, `[1,2,3,4], "", 2`]);
many("Change", ["120, 100", "80, 100", "100, 100", "5, 0", "0, 100", "-50, 100", "50, -100", "1, 3", "1e308, 1e-308", "120, \"100\"", "0, 0", "100, -0", "$x, 1", "1, $x", "1/0, 1"]);
many("Histogram", [`[1,2,3,4,5], 2`, `[1,2,3,4,5], 5`, `[1,2,3,4,5], 4, 0, 8`, `[1,1,1], 3`, `[], 3`, `[], 2, 0, 10`, `[0,10,5,5,5], 2, 0, 10`, `[-5,5], 4`, `[0.1,0.2,0.3,0.45], 3`, `[1,2,3], 0`, `[1,2,3], 501`, `[1,2,3], 500`, `[1,2,3], 2.9`, `[1,2,3], 1`, `[1,100], 4, 20, 80`, `[1,2,3], 2, 5, 5`, `[1,2,3], 2, 5, 1`, `[1e-5,2e-5,3e-5], 3`, `[1000,2000,3000,4000], 3`, `[12345,67890], 2`, `[1,2,3,"x"], 2`, `[1/0,1], 2`, `[1,2,3], 3, 0`, `[1,2,3], 3, null, 2`, `[0,1], 10`, `[0,1e-20], 3`, `[0, 1e300], 3`, `[1.005,1.015,1.025], 3`, `[1,2,3], 1/0`]);
many("Stats", [`[1,2,3,4]`, `[5]`, `[]`, `[3,1,2]`, `[2,4,4,4,5,5,7,9]`, `[1e308,1e308]`, `[0.1,0.2,0.3]`, `[-1,-2,-3]`, `[1,"x",2]`, `["1","2"]`, `[1,2,3,4,5]`, `[1e-300,1e-300]`, `[7,7,7]`, `$x`, `[1,1/0]`, `[0/0]`, `[1,2,3,4,100]`]);

// invalid / wrong-type argument cases across functions (runtime validation and null handling)
for (const f of Object.keys(pinnedSpec.functions)) {
  C(f, ``);
  C(f, `null`);
  C(f, `"zz"`);
  C(f, `[1,2,3]`);
  C(f, `{"a":1}`);
  C(f, `true, true, true`);
  C(f, `1, 2, 3, 4, 5, 6, 7`);
}

// compose through the runtime: functions inside expressions, chains, conditionals
P("Chain", `@Join(@Take(@Reverse(@Unique([3,1,3,2])), 2), "-")`);
P("Chain", `@Upper(@Join(@Split("a, b ,c"), "|"))`);
P("Chain", `@Format(@Percent(3, 4), "percent", 0)`);
P("Chain", `@Plural(@Count([1,2,3]), "item")`);
P("Chain", `@Sum(@Cumulative([1,2,3], ""))`);
P("Chain", `@Round(@Lerp(0, 10, 0.55))`);
P("Chain", `@Default(@Find([{"a":1}], "a", 2), "none")`);
P("Chain", `1 + @Pow(2, 3)`);
P("Chain", `@Pow(2, 3) + "x"`);
P("Chain", `@Pow(2, 3) > 7 ? @Upper("yes") : @Lower("NO")`);
P("Chain", `{"k": @Sqrt(9), "j": [@Clamp(5, 0, 1), @Stats([1,2,3])]}`);
P("Chain", `@GroupBy(@Between(${rows}, "v", 2, 4), "g", "v")`);
P("Chain", `@Each([1,2,3], x, @Pow(x, 2))`);
P("Chain", `@Each(@Range(1, 4), i, @Pad(i, 2))`);
P("Chain", `@Sum(@Each(@Range(0, 5), i, @Pow(i, 2)))`);
P("Chain", `@Filter(@Range(0, 10), "", ">", 5)`);
P("Chain", `@MixColor("#000000", "#ffffff", @Percent(1, 4) / 100)`);
P("Chain", `@Allocate(100, @Each(@Range(1, 4), i, i))`);


// ---- seeded fuzz ---------------------------------------------------------------------------
// mulberry32: the same sequence on every run, so the fixture is reproducible.
function rngFrom(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
const fz = rngFrom(20261211);
const uni = (lo, hi) => lo + fz() * (hi - lo);
const pickOf = (xs) => xs[Math.floor(fz() * xs.length)];
const int = (lo, hi) => Math.floor(uni(lo, hi + 1));
const lit = (x) => (x < 0 ? `-${String(-x)}` : String(x));
const round = (x, d) => Number(x.toFixed(d));
const CODES = ["USD", "EUR", "GBP", "JPY", "CHF", "CAD", "AUD", "INR", "CNY", "BRL", "MXN", "KRW", "SEK", "NOK", "TRY", "PLN", "ZAR", "SGD", "HKD", "NZD", "AED", "xyz"];
for (let i = 0; i < 500; i++) {
  const v = (fz() < 0.2 ? -1 : 1) * 10 ** uni(-6, 15) * uni(1, 10);
  const value = fz() < 0.5 ? round(v, int(0, 4)) : v;
  const kind = pickOf(["number", "currency", "percent", "compact"]);
  const dec = pickOf([null, null, 0, 1, 2, 3, 4, 6, 10]);
  const cur = kind === "currency" || (kind === "compact" && fz() < 0.4) ? `"${pickOf(CODES)}"` : "null";
  C("Format", `${lit(value)}, "${kind}", ${dec === null ? "null" : dec}, ${cur}`);
}
for (let i = 0; i < 200; i++) C("Pow", `${lit(round(uni(0.05, 30), int(0, 3)))}, ${lit(round(uni(-6, 8), int(0, 2)))}`);
for (let i = 0; i < 200; i++) C("Payment", `${int(500, 900000)}, ${lit(round(uni(0.01, 30), 3))}, ${int(1, 480)}`);
for (let i = 0; i < 80; i++) C("Lerp", `${lit(round(uni(-1000, 1000), 3))}, ${lit(round(uni(-1000, 1000), 3))}, ${lit(round(uni(-0.5, 1.5), 4))}`);
for (let i = 0; i < 80; i++) C("Percent", `${lit(round(uni(-1000, 1000), 3))}, ${lit(round(uni(-1000, 1000), 3))}`);
for (let i = 0; i < 150; i++) {
  const w = Array.from({ length: int(1, 7) }, () => int(0, 9));
  C("Allocate", `${lit(round(uni(-5000, 100000), int(0, 4)))}, [${w.join(", ")}], ${pickOf(["", ", 0", ", 1", ", 2", ", 3", ", 4"]).replace(/^, /, "") || "null"}`);
}
const UNITS = ["mm", "cm", "m", "km", "in", "ft", "yd", "mi", "mg", "g", "kg", "oz", "lb", "st", "ml", "l", "tsp", "tbsp", "floz", "cup", "pt", "qt", "gal", "m/s", "km/h", "mph", "kn", "m2", "km2", "ft2", "ha", "acre", "c", "f", "k"];
for (let i = 0; i < 300; i++) C("Convert", `${lit(round(uni(-500, 5000), int(0, 4)))}, "${pickOf(UNITS)}", "${pickOf(UNITS)}"`);
for (let i = 0; i < 100; i++) C("Duration", `${lit(round(uni(-5000, 200000), int(0, 2)))}, "${pickOf(["short", "clock"])}"`);
for (let i = 0; i < 60; i++) C("Plural", `${lit(round(uni(-5, 20000), int(0, 3)))}, "item"`);
for (let i = 0; i < 100; i++) {
  const hex = () => "#" + Array.from({ length: 6 }, () => "0123456789abcdef"[int(0, 15)]).join("");
  C("MixColor", `"${hex()}", "${hex()}", ${lit(round(uni(-0.2, 1.2), 4))}`);
}
for (let i = 0; i < 80; i++) {
  const vals = Array.from({ length: int(0, 25) }, () => round(uni(-50, 500), int(0, 3)));
  C("Histogram", `[${vals.map(lit).join(", ")}], ${int(1, 12)}`);
  C("Stats", `[${vals.map(lit).join(", ")}]`);
  C("Cumulative", `[${vals.map(lit).join(", ")}], ""`);
  C("MovingAvg", `[${vals.map(lit).join(", ")}], "", ${int(1, 6)}`);
}
for (let i = 0; i < 80; i++) C("Range", `${lit(round(uni(-5, 5), int(0, 2)))}, ${lit(round(uni(-5, 20), int(0, 2)))}, ${lit(round(uni(0.05, 3), int(1, 3)))}`);
// dates: random calendar days over 1900..2100, random instants over 2005..2040 (DST edges included)
const rd = () => {
  const y = int(1900, 2100), m = int(1, 12), d = int(1, 28);
  return `"${String(y).padStart(4, "0")}-${String(m).padStart(2, "0")}-${String(d).padStart(2, "0")}"`;
};
const rts = () => Date.UTC(int(2005, 2040), int(0, 11), int(1, 28), int(0, 23), int(0, 59), int(0, 59)) + (fz() < 0.2 ? 3600000 * pickOf([-5, -4]) : 0);
for (let i = 0; i < 120; i++) {
  C("AddDays", `${rd()}, ${int(-4000, 4000)}`);
  C("AddMonths", `${rd()}, ${int(-400, 400)}`);
  C("DaysBetween", `${rd()}, ${rd()}`);
  C("MonthsBetween", `${rd()}, ${rd()}`);
  C("StartOf", `${rd()}, "${pickOf(["week", "month", "year"])}"`);
  C("FormatDate", `${rts()}, "${pickOf(["date", "short", "long", "weekday", "month", "time", "datetime", "iso"])}"`);
  C("FormatDate", `"${new Date(rts()).toISOString().slice(0, 19)}", "${pickOf(["date", "time", "datetime", "iso"])}"`);
}
for (let i = 0; i < 40; i++) {
  const rowsN = Array.from({ length: int(0, 20) }, () => ({ d: rd().slice(1, -1), k: pickOf(["a", "b", "c", "d"]), v: round(uni(-100, 1000), 2) }));
  const text = JSON.stringify(rowsN);
  C("Bucket", `${text}, "d", "${pickOf(["day", "week", "month"])}", "v", "${pickOf(["sum", "avg", "count", "min", "max"])}"`);
  C("GroupBy", `${text}, "k", "v", "${pickOf(["sum", "avg", "count", "min", "max"])}"`);
  C("Pivot", `${text}, "k", "d", "v"`);
  C("Top", `${text}, "v", ${int(0, 6)}, "${pickOf(["asc", "desc"])}"`);
  C("Between", `${text}, "d", ${rd()}, ${rd()}`);
}

// ---- overflow to Infinity: kept in results (JSON prints null; @Format and text show it) -------
const huge = `[{"k":"a","d":"2026-01-05","v":1e308},{"k":"a","d":"2026-01-05","v":1e308},{"k":"b","d":"2026-01-06","v":-1e308},{"k":"b","d":"2026-01-06","v":-1e308}]`;
P("Stats", `@Format(@Stats([1e308,1e308]).mean)`);
P("Stats", `@Join([@Stats([1e308,1e308]).mean, @Stats([-1e308,-1e308]).median, @Stats([1e308,-1e308,1e308]).stdev], "|")`);
P("GroupBy", `@Join(@Each(@GroupBy(${huge}, "k", "v"), "r", r.value), "|")`);
P("GroupBy", `@Format(@First(@GroupBy(${huge}, "k", "v", "avg")).value)`);
P("Pivot", `@Join(@Each(@Pivot(${huge}, "k", "d", "v"), "r", @Join([r.k, r["2026-01-05"], r["2026-01-06"]], ",")), "|")`);
P("Bucket", `@Join(@Each(@Bucket(${huge}, "d", "day", "v"), "r", r.value), "|")`);
P("Cumulative", `@Join(@Cumulative([1e308, 1e308, -1e308], ""), "|")`);
P("MovingAvg", `@Join(@MovingAvg([1e308, 1e308, 1], "", 2), "|")`);
P("Stats", `@Stats([1e308,1e308]).mean > 1`);

// Non-finite numbers as arguments (only reachable through such results): every function, each
// argument position, with Infinity, -Infinity and NaN, and lists and rows holding them.
{
  const INF = `@Stats([1e308,1e308]).mean`;
  const NINF = `@Stats([-1e308,-1e308]).mean`;
  const NAN = `(${INF} - ${INF})`;
  const SPECIAL = [INF, NINF, NAN];
  const R = `[{"k":"a","d":"2026-01-05","v":3},{"k":"b","d":"2026-02-06","v":4}]`;
  const SAMPLE = {
    Append: [`[1,2]`, `3`], Prepend: [`[1,2]`, `3`], Concat: [`[1]`, `[2]`], Remove: [`[1,2]`, `""`, `2`], RemoveAt: [`[1,2,3]`, `1`],
    Update: [R, `"k"`, `"a"`, `"v"`, `9`], Toggle: [`[1,2]`, `2`], Includes: [`[1,2]`, `2`], Find: [R, `"v"`, `3`], IndexOf: [`[1,2]`, `2`],
    Take: [`[1,2,3]`, `2`], Slice: [`[1,2,3]`, `1`, `2`], Unique: [`[1,1,2]`], Reverse: [`[1,2]`], Range: [`0`, `3`, `1`], Pick: [`[1,2]`], Shuffle: [`[1,2,3]`],
    Flatten: [`[[1],[2]]`], Chunk: [`[1,2,3]`, `2`], Pow: [`2`, `3`], Sqrt: [`9`], Random: [`0`, `10`, `true`], Clamp: [`5`, `0`, `10`], Percent: [`1`, `4`],
    Lerp: [`0`, `10`, `0.5`], Allocate: [`100`, `[1,1]`, `2`], Payment: [`1000`, `5`, `12`], Convert: [`1`, `"km"`, `"mi"`], Format: [`1234.5`, `"number"`, `1`, `"USD"`],
    Join: [`[1,2]`, `"-"`], Plural: [`2`, `"cat"`], Pad: [`7`, `3`, `"0"`], Upper: [`"a"`], Lower: [`"A"`], Trim: [`" a "`], Capitalize: [`"a b"`], Split: [`"a,b"`, `","`],
    Replace: [`"a-b"`, `"-"`, `"+"`], Duration: [`125`], Default: [`5`, `0`], MixColor: [`"#000000"`, `"#ffffff"`, `0.5`], Now: [], Today: [],
    FormatDate: [`1790000000000`, `"datetime"`], AddDays: [`1790000000000`, `1`], AddMonths: [`1790000000000`, `1`], DaysBetween: [`1790000000000`, `1800000000000`],
    MonthsBetween: [`1790000000000`, `1800000000000`], StartOf: [`1790000000000`, `"month"`], GroupBy: [R, `"k"`, `"v"`], Pivot: [R, `"k"`, `"d"`, `"v"`], Top: [R, `"v"`, `1`],
    Between: [R, `"v"`, `1`, `5`], Bucket: [R, `"d"`, `"month"`, `"v"`], Cumulative: [R, `"v"`], MovingAvg: [R, `"v"`, `2`], Change: [`120`, `100`], Histogram: [`[1,2,3]`, `2`],
    Stats: [`[1,2,3]`],
  };
  const special = (sample) => {
    if (sample.startsWith(`[{`)) return SPECIAL.map((x) => sample.replace(`"v":3`, `"v":${x}`).replace(`"d":"2026-01-05"`, `"d":${x === NAN ? `"2026-01-05"` : x}`));
    if (sample.startsWith(`[`)) return SPECIAL.map((x) => `[1, ${x}, 2]`);
    return SPECIAL;
  };
  // equality and ordering with NaN and Infinity (SameValueZero in sets, === elsewhere)
  const L = `[1, ${NAN}, ${INF}, ${NINF}, ${NAN}, "Infinity", "NaN", 2]`;
  for (const x of [NAN, INF, `"NaN"`, `"Infinity"`]) {
    P("Includes", `@Join([@Includes(${L}, ${x})], "")`);
    P("IndexOf", `@Join([@IndexOf(${L}, ${x})], "")`);
    P("Toggle", `@Join(@Toggle(${L}, ${x}), "|")`);
    P("Append", `@Join(@Append(${L}, ${x}), "|")`);
    P("Remove", `@Join(@Remove(${L}, "", ${x}), "|")`);
    P("Find", `@Join([@Find([{"v":${NAN}},{"v":${INF}},{"v":"NaN"}], "v", ${x})], "|")`);
    P("Update", `@Join(@Each(@Update([{"v":${NAN}},{"v":${INF}},{"v":"NaN"}], "v", ${x}, "hit", true), "r", r.hit), "|")`);
    P("Default", `@Join([@Default(${x}, "fb")], "")`);
    for (const kind of [`"number"`, `"currency"`, `"percent"`, `"compact"`]) P("Format", `@Format(5, ${kind}, ${x === NAN || x === INF ? x : 1})`);
  }
  P("Unique", `@Join(@Unique(${L}), "|")`);
  P("Reverse", `@Join(@Reverse(${L}), "|")`);
  P("Flatten", `@Join(@Flatten([${L}]), "|")`);
  P("Chunk", `@Join(@Chunk(${L}, 3), "|")`);
  P("Join", `@Join(${L}, "|")`);
  P("Plural", `@Plural(${INF}, "cat", "kittens")`);
  P("GroupBy", `@Join(@Each(@GroupBy([{"k":${NAN},"v":1},{"k":${NAN},"v":2},{"k":${INF},"v":3},{"k":"NaN","v":4}], "k", "v"), "r", @Join([r.key, r.value], ":")), "|")`);
  P("Pivot", `@Join(@Each(@Pivot([{"k":${NAN},"c":${INF},"v":1},{"k":"a","c":${NINF},"v":2}], "k", "c", "v"), "r", @Join([r.k, r.Infinity, r["-Infinity"]], ":")), "|")`);
  P("Top", `@Join(@Each(@Top([{"v":${NAN}},{"v":${INF}},{"v":1},{"v":${NINF}},{"v":"x"}], "v", 5), "r", r.v), "|")`);
  P("Top", `@Join(@Each(@Top([{"v":${NAN}},{"v":${INF}},{"v":1},{"v":${NINF}},{"v":"x"}], "v", 5, "asc"), "r", r.v), "|")`);
  P("Between", `@Count(@Between([{"v":${NAN}},{"v":${INF}},{"v":1},{"v":${NINF}}], "v", ${NINF}, ${INF}))`);
  P("Between", `@Count(@Between([{"v":${NAN}},{"v":${INF}},{"v":1},{"v":${NINF}}], "v", ${NAN}))`);
  P("Cumulative", `@Join(@Cumulative([1, ${INF}, ${NINF}, 2], ""), "|")`);
  P("MovingAvg", `@Join(@MovingAvg([1, ${INF}, 2, 3], "", 2), "|")`);
  P("Histogram", `@Join(@Each(@Histogram([1, ${INF}, 2, ${NAN}, 3], 2), "r", r.value), "|")`);
  P("Stats", `@Join([@Stats([1, ${INF}, 2, ${NAN}]).count, @Stats([1, ${INF}]).mean], "|")`);
  P("Sqrt", `@Join([@Sqrt(${INF})], "")`);
  P("Bucket", `@Join(@Each(@Bucket([{"d":${INF}},{"d":"2026-01-01","v":${INF}}], "d", "day", "v"), "r", r.value), "|")`);
  for (const [fn, args] of Object.entries(SAMPLE)) {
    if (!pinnedSpec.functions[fn]) throw new Error(`no function ${fn}`);
    P(fn, `@${fn}(${args.join(", ")})`);
    args.forEach((a, i) => {
      for (const x of special(a)) {
        const call = `@${fn}(${args.map((b, j) => (j === i ? x : b)).join(", ")})`;
        P(fn, call);
        // the same through text, where Infinity, -Infinity and NaN print as words
        P(fn, `@Join([${call}], "")`);
      }
    });
  }
}

// ---- date text: V8's legacy date parser (`new Date(text)` on anything but "YYYY-MM-DD") ------
// Hand-written forms, then seeded random token strings. Each case shows the local day and time.
const dateProbe = (t) => P("FormatDate", `{"d": @FormatDate(${t}, "iso"), "t": @FormatDate(${t}, "time")}`);
[
  `"1"`, `"12"`, `"13"`, `"32"`, `"1,2,3"`, `"1 2 3"`, `"1-2-3"`, `"1/2/3"`, `"12/31/99"`, `"12/31/49"`, `"12/31/50"`, `"2/30/2026"`, `"2/31/2026"`, `"2026/2/30"`, `"31/12/2026"`, `"0/1/2026"`,
  `"Oct"`, `"Oct 9"`, `"9 Oct"`, `"October 9 2026"`, `"9 October 2026"`, `"2026 Oct 9"`, `"Oct 2026 9"`, `"Octember 9, 2026"`, `"Oc 9, 2026"`, `"oct-9-2026"`, `"9-Oct-2026"`, `"Oct 9 2026 12:00 AM"`, `"Oct 9 2026 12:00 PM"`, `"Oct 9 2026 13:00 PM"`, `"Oct 9 2026 0:00 am"`,
  `"Fri Oct 09 2026 21:30:00 GMT-0400 (Eastern Daylight Time)"`, `"Fri, 09 Oct 2026 21:30:00 GMT"`, `"Fri, 09 Oct 2026 21:30:00 +0000"`, `"Oct 9 2026 21:30 UTC+5"`, `"Oct 9 2026 21:30 UTC+05:30"`, `"Oct 9 2026 21:30 GMT-8"`, `"Oct 9 2026 21:30 GMT-123"`, `"Oct 9 2026 21:30 GMT-12345"`,
  `"Oct 9 2026 21:30 EST"`, `"Oct 9 2026 21:30 PDT"`, `"Oct 9 2026 21:30 CST"`, `"Oct 9 2026 21:30 MDT"`, `"Oct 9 2026 21:30 Z"`, `"Oct 9 2026 21:30z"`, `"Oct 9 2026 21:30:15.5"`, `"Oct 9 2026 21:30:15.123456"`, `"Oct 9 2026 21:30."`, `"Oct 9 2026 21::"`, `"Oct 9 2026 21:"`, `"Oct 9 2026 24:00"`, `"Oct 9 2026 24:01"`,
  `"Oct 9 2026 9.30"`, `"Oct 9 2026 21:30 +0200"`, `"Oct 9 2026 +0200"`, `"Oct 9 2026 UTC"`, `"UTC Oct 9 2026"`, `"Oct 9 2026 (comment) 10:00"`, `"Oct 9 (a (nested) one) 2026"`, `"Oct 9 2026 (unclosed"`, `"Oct 9 2026)"`, `"Oct 9 2026 foo"`, `"foo Oct 9 2026"`, `"foo9 Oct 2026"`,
  `"Friday"`, `"Friday 1"`, `"Tue Oct 9 2026"`, `"2026-10-09 21:30"`, `"2026-10-09 9:30 pm"`, `"2026-10-09T21:30:00.123456Z"`, `"2026-10-09T21:30:00+0530"`, `"2026-10-09T21:30:00+05"`, `"2026-10-09T21:30:00 Z"`, `"2026-10-09Z"`, `"2026-10-9"`, `"2026-1-1"`, `"2026-10-09T"`, `"2026-10-09t21:30"`,
  `"+2026-10-09"`, `"-002026-10-09"`, `"-000000-01-01T00:00:00Z"`, `"+275760-09-13T00:00:00Z"`, `"+275760-09-13T00:00:00.001Z"`, `"-271821-04-20T00:00:00Z"`, `"-271821-04-19T00:00:00Z"`, `"275760-09-13"`, `"0000-01-01"`, `"99-01-01"`, `"1999 12 31"`, `"12 31 1999"`, `"31 12 1999"`,
  `"1234567890"`, `"00000001/2/2026"`, `"1/2/0002026"`, `"Oct 9 1234567891234"`, `"2026.10.09"`, `"10.09.2026"`, `"9:30"`, `"9:30 2026-10-09"`, `"am"`, `"Oct 9 2026 am"`, `"Oct 9 2026 10 am"`, `"Oct 9 2026 10:00am"`, `"Oct 9, 2026, 10:00:00 AM"`, `"Oct\u00a09\u00a02026"`,
  `"Oct\t9\n2026"`, `"  Oct 9 2026  "`, `"Oct 9 2026 日本"`, `"日本 Oct 9 2026"`, `"é Oct 9 2026"`, `"Oct_9_2026"`, `"Oct[9]2026"`, `"Oct 9 2026 T 10:00"`, `"1 Oct 9"`, `"Oct 9 10 11"`, `"Dec 25 0"`, `"Dec 25 50"`, `"Dec 25 100"`, `"Jan 1 -5"`, `"Jan 1 +5"`,
].forEach(dateProbe);
{
  const dz = rngFrom(20261213);
  const pickD = (xs) => xs[Math.floor(dz() * xs.length)];
  const intD = (lo, hi) => lo + Math.floor(dz() * (hi - lo + 1));
  const num = () => {
    const r = dz();
    if (r < 0.45) return String(intD(1, 31));
    if (r < 0.7) return String(intD(1900, 2100));
    if (r < 0.8) return String(intD(0, 99)).padStart(pickD([1, 2]), "0");
    if (r < 0.9) return String(intD(0, 59)).padStart(2, "0");
    return String(intD(0, 99999999));
  };
  const WORD = ["Jan", "january", "FEB", "Mar", "Apr", "May", "June", "Jul", "aug", "Sept", "Oct", "November", "Dec", "Mon", "Tuesday", "Fri", "AM", "pm", "UTC", "GMT", "UT", "Z", "EST", "EDT", "CST", "PDT", "MST", "T", "foo", "x", "é", "(note)"];
  const SEP = [" ", " ", " ", ", ", ",", "/", "-", ":", ".", "  ", "+", " -", "(", ")"];
  for (let i = 0; i < 700; i++) {
    const parts = [];
    for (let k = intD(1, 7); k > 0; k--) parts.push(dz() < 0.7 ? num() : pickD(WORD));
    let t = parts[0];
    for (let k = 1; k < parts.length; k++) t += pickD(SEP) + parts[k];
    dateProbe(JSON.stringify(t));
  }
  // plausible shapes with random fields (some out of range)
  for (let i = 0; i < 400; i++) {
    const M = intD(0, 13), D = intD(0, 32), Y = pickD([intD(0, 99), intD(1890, 2110), intD(100, 999)]);
    const h = intD(0, 25), mi = intD(0, 60), sec = intD(0, 60);
    const mon = pickD(WORD.slice(0, 13));
    const time = pickD(["", ` ${h}:${String(mi).padStart(2, "0")}`, ` ${h}:${String(mi).padStart(2, "0")}:${String(sec).padStart(2, "0")}`, ` ${intD(1, 12)}:${String(mi).padStart(2, "0")} ${pickD(["AM", "PM", "am", "pm"])}`]);
    const zone = pickD(["", "", " GMT", " UTC", ` GMT${pickD(["+", "-"])}${String(intD(0, 14)).padStart(2, "0")}${pickD(["00", "30", ":00", ""])}`, " EDT", " PST", "Z"]);
    const t = pickD([`${M}/${D}/${Y}`, `${Y}/${M}/${D}`, `${mon} ${D}, ${Y}`, `${D} ${mon} ${Y}`, `${pickD(["Mon", "Fri", "Sunday"])}, ${D} ${mon} ${Y}`, `${Y}-${M}-${D}`, `${mon}-${D}-${Y}`]) + time + zone;
    dateProbe(JSON.stringify(t));
  }
}

// ---- run ---------------------------------------------------------------------------------
function run(c) {
  clock.ms = c.clockMs ?? DEFAULT_CLOCK;
  rng = c.rng ?? [0.5];
  rngPos = 0;
  const errors = [];
  const parsed = createParser(schema, "Probe").parse(c.program);
  const ctx = { getState: () => undefined, resolveRef: () => undefined, functions: fnTable };
  const evaluated = evaluateElementProps(parsed.root, { ctx, library: lib, store: null, errors });
  const v = evaluated.props.value;
  // A lone UTF-16 surrogate in a result (Slice/Split/Pad cutting an emoji) has no UTF-8 form: the
  // case is kept, marked, and its value dropped (the Rust runner skips it and counts it).
  const wellFormed = (x) =>
    typeof x === "string" ? x.isWellFormed() : x && typeof x === "object" ? Object.entries(x).every(([k, y]) => k.isWellFormed() && wellFormed(y)) : true;
  if (!wellFormed(v)) {
    return { value: null, undefinedValue: false, errors: errors.map((e) => e.message), parseErrors: [], skip: "lone-surrogate" };
  }
  return {
    value: v === undefined ? null : JSON.parse(JSON.stringify(v)),
    undefinedValue: v === undefined,
    errors: errors.map((e) => e.message),
    parseErrors: parsed.meta.errors.map((e) => e.code),
  };
}

const family = {};
for (const [name] of Object.entries(pinnedSpec.functions)) family[name] = name;
const out = [];
const seen = new Set();
for (const c of cases) {
  const key = JSON.stringify([c.program, c.clockMs, c.rng]);
  if (seen.has(key)) continue;
  seen.add(key);
  const r = run(c);
  out.push({ id: `${c.fn}-${out.length}`, fn: c.fn, program: c.program, ...(c.clockMs !== undefined ? { clockMs: c.clockMs } : {}), ...(c.rng ? { rng: c.rng } : {}), ...r });
}
const covered = new Set(out.map((c) => c.fn));
const missing = Object.keys(pinnedSpec.functions).filter((f) => !covered.has(f));
if (missing.length) {
  console.error("functions without cases:", missing.join(", "));
  process.exit(1);
}

// currency prefix table: text before the number for 1 unit in en-US
const prefixes = {};
for (const code of Intl.supportedValuesOf("currency")) {
  const s = (1).toLocaleString("en-US", { style: "currency", currency: code, minimumFractionDigits: 2, maximumFractionDigits: 2 });
  const i = s.indexOf("1");
  prefixes[code] = s.slice(0, i);
  if (s.slice(i) !== "1.00") throw new Error(`unexpected currency layout for ${code}: ${s}`);
}

fs.mkdirSync(outDir, { recursive: true });
const commit = require("child_process").execSync("git rev-parse HEAD", { cwd: root }).toString().trim();
const header = {
  generator: "scripts/gen-function-goldens.cjs",
  upstream: { repo: "https://github.com/thesysdev/openui", commit, node: process.version, icu: process.versions.icu },
  environment: { timeZone: TZ, defaultClockMs: DEFAULT_CLOCK, defaultRng: [0.5] },
};
// One case per line keeps the file small and its diffs readable.
fs.writeFileSync(
  path.join(outDir, "goldens.json"),
  `{\n"header": ${JSON.stringify(header)},\n"cases": [\n${out.map((c) => JSON.stringify(c)).join(",\n")}\n]\n}\n`,
);
fs.writeFileSync(path.join(outDir, "library.json"), JSON.stringify(probeSpec, null, 2) + "\n");
fs.writeFileSync(path.join(outDir, "currency-prefixes.json"), JSON.stringify(prefixes, null, 1) + "\n");
if (rustTable) {
  const rows = Object.entries(prefixes).sort(([a], [b]) => (a < b ? -1 : 1));
  const esc = (t) => [...t].map((c) => (c.charCodeAt(0) > 126 || c.charCodeAt(0) < 32 ? `\\u{${c.codePointAt(0).toString(16)}}` : c)).join("");
  fs.writeFileSync(
    rustTable,
    `//! en-US currency prefixes per ISO 4217 code (the text before the number, with the CLDR\n//! currency spacing). GENERATED by scripts/gen-function-goldens.cjs (Node ${process.version}, ICU ${process.versions.icu}); do not edit.\n\n/// Sorted by code.\npub(super) const PREFIXES: &[(&str, &str)] = &[\n${rows.map(([c, p]) => `    ("${c}", "${esc(p)}"),`).join("\n")}\n];\n`,
  );
}
console.log(`${out.length} cases, ${Object.keys(pinnedSpec.functions).length} functions, ${Object.keys(prefixes).length} currencies`);
