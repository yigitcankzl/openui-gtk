// Generates golden input -> output fixtures for the 14 OpenUI Lang built-in functions (language
// spec section 3.4: @Count, @First, @Last, @Sum, @Avg, @Min, @Max, @Filter, @Sort, @Round, @Abs,
// @Floor, @Ceil, @Each) by running programs through the pinned upstream parser and evaluator
// (`@openuidev/lang-core` at the commit in UPSTREAM.md). Same checkout and build as
// scripts/gen-function-goldens.cjs (its header lists the commands), then:
//
//   LC_ALL=en_US.UTF-8 node scripts/gen-builtin-goldens.cjs /tmp/fn-upstream tests/fixtures/local/builtins
//
// Writes `goldens.json` into the output directory. The probe library is the one of
// tests/fixtures/local/functions/library.json (a `Probe(value: any)` root plus the 59 Intelligent
// UI functions), so library functions can wrap a built-in: `@Format(@Min([0, -0]))` shows a
// negative zero, which JSON cannot. Nothing here is random: the fuzz cases use a fixed seed.
//
// Normalization (applied to the upstream value before it is written, documented in the
// fixture header): a component in a value (an `@Each` template that builds `Probe(...)`) is
// written as `{"type": <name>, "props": {...}}`, the shape the Rust runtime gives a component
// as JSON. Everything else is `JSON.parse(JSON.stringify(value))`.
const path = require("path");
const fs = require("fs");
const { createRequire } = require("module");

const [root, outDir] = process.argv.slice(2);
if (!root || !outDir) {
  console.error("usage: node gen-builtin-goldens.cjs <openui checkout> <output dir>");
  process.exit(2);
}
process.env.TZ = "America/New_York";
// `localeCompare` (used by @Sort) follows the default locale; pin it.
const collatorLocale = new Intl.Collator().resolvedOptions().locale;
if (collatorLocale !== "en-US") {
  console.error(`default collation locale is ${collatorLocale}; run with LC_ALL=en_US.UTF-8`);
  process.exit(1);
}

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
const lib = createLibrary({ root: "Probe", components: [Probe], functions: Object.values(library.functions) });
const schema = lib.toJSONSchema();
const fnTable = Object.fromEntries(
  Object.entries(schema.functions).map(([name, s]) => [name, { ...s, fn: lib.functions[name].fn }]),
);
const probeSpec = JSON.parse(fs.readFileSync(path.join(__dirname, "../tests/fixtures/local/functions/library.json"), "utf8"));
if (JSON.stringify(lib.toSpec()) !== JSON.stringify(probeSpec)) {
  console.error("probe library differs from tests/fixtures/local/functions/library.json: wrong upstream commit?");
  process.exit(1);
}
const BUILTINS = ["Count", "First", "Last", "Sum", "Avg", "Min", "Max", "Filter", "Sort", "Round", "Abs", "Floor", "Ceil", "Each"];

// ---- cases -------------------------------------------------------------------------------
const cases = [];
function C(fn, args) {
  cases.push({ fn, program: `root = Probe(@${fn}(${args}))` });
}
function P(fn, program) {
  cases.push({ fn, program: `root = Probe(${program})` });
}
const many = (fn, list) => list.forEach((a) => C(fn, a));

const rows = `[{"n":"a","v":3,"g":"x","t":["p","q"]},{"n":"b","v":"5","g":"y","t":[]},{"n":"c","v":2.5,"g":"x"},{"n":"d","v":null,"g":"y"},{"n":"e","g":"x","t":["q"]},{"n":"f","v":true,"g":"X"},{"n":"g","v":"abc","g":""}]`;
const nested = `[{"id":1,"u":{"name":"Ann","tags":["a","b"]}},{"id":"2","u":{"name":"bo"}},{"id":3},{"id":0,"u":null},{"id":-1,"u":{"name":"Åsa","tags":["c"]}}]`;
const odd = [`null`, `"abc"`, `5`, `true`, `{"a":1}`, `$x`, ``];

// @Count, @First, @Last
many("Count", [`[1,2,3]`, `[]`, `[null]`, `[[1],[2,3]]`, `${rows}`, ...odd, `[1,2], [3]`]);
for (const f of ["First", "Last"]) many(f, [`[1,2,3]`, `[]`, `[null,1]`, `[1,null]`, `[[1,2],[3]]`, `[{"k":1},{"k":2}]`, `[0]`, `[false]`, `[""]`, ...odd]);

// @Sum, @Avg, @Min, @Max (toNumber: numbers, numeric text, booleans; everything else 0)
const AGG = [
  `[1,2,3]`, `[]`, `[0.1,0.2]`, `[0.1,0.2,0.3]`, `[1,"2",null,true,"x",[3],{"a":1}]`, `["1e3"," 4 ","0x10","","-","0b11","0o7","1_000","Infinity","-Infinity","+5",".5","5."]`,
  `[-0]`, `[-0,-0]`, `[0,-0]`, `[-0,0]`, `[1,-1]`, `[1e308,1e308]`, `[-1e308,-1e308]`, `[1e308,-1e308]`, `[5]`, `["7"]`, `[false]`, `[null,null]`, `[-3,-1,-2]`,
  `[1e-320,1e-320]`, `[9007199254740993, 1]`, `[1/0, 1]`, `["\\t12\\n"]`, `["1,5"]`, `[[1,2]]`, `[[]]`, `[["3"]]`, ...odd, `[1,2], [3]`,
];
for (const f of ["Sum", "Avg", "Min", "Max"]) many(f, AGG);
// negative zero shows through @Format (en-US prints "-0")
for (const f of ["Sum", "Avg", "Min", "Max"]) {
  for (const a of [`[-0]`, `[-0,-0]`, `[0,-0]`, `[-0,0]`, `[]`, `[-0,"0"]`, `["-0"]`, `[-0, null]`]) P(f, `@Format(@${f}(${a}))`);
}
// plucked columns, as the prompt teaches (`@Avg(data.rows.score)`)
P("Sum", `@Sum(${rows}.v)`);
P("Avg", `@Avg(${rows}.v)`);
P("Max", `@Max(${rows}.v)`);
P("Min", `@Min(${nested}.id)`);
P("Avg", `@Round(@Avg([1,2,2]), 2)`);

// @Round, @Abs, @Floor, @Ceil
many("Round", [
  `2.5`, `-2.5`, `3.5`, `-3.5`, `0.5`, `-0.5`, `0.49999999999999994`, `1.005, 2`, `1.255, 2`, `2.675, 2`, `1.45, 1`, `-1.45, 1`, `1.55, 1`, `123.456, -1`, `123.456, -2`, `150, -2`, `-150, -2`,
  `5, 0.5`, `1234.5678, 1.5`, `"3.7"`, `" 3.7 "`, `"x"`, `null`, `true`, `false`, `{"a":1}`, `[]`, `[1.24, [2.55, "3.5"], null, "x", true]`, `[1.234, 5.678], 1`, `[[[-2.5]]]`,
  `2.5, "1"`, `2.5, null`, `2.5, [1]`, `2.5, true`, `2.5, "x"`, `1e21, 2`, `0.1 + 0.2, 10`, `0.1 + 0.2, 15`, `0.1 + 0.2, 16`, `1e308, 2`, `5, 400`, `5, -400`, `5, 308`, `5, 309`, `-0.4`, `-0`, `-1e-7, 3`,
  `9007199254740991.5`, `4503599627370495.5`, `-4503599627370495.5`, `1.5e-300, 300`, `123.456, 20`, `0.000001234, 8`, `$x`, ``, `1.25, 1, 5`,
]);
for (const f of ["Abs", "Floor", "Ceil"]) {
  many(f, [`-3.5`, `3.5`, `-3`, `"-2.5"`, `" 7.2 "`, `"x"`, `null`, `true`, `{"a":1}`, `[]`, `[-1.5, "2.5", [null, true, [-0.5]]]`, `-0`, `-0.5`, `0.5`, `1e300`, `-1e-300`, `1e21 + 0.5`, `$x`, ``]);
}
for (const p of [`@Round(-0.4)`, `@Round(-0.5)`, `@Round(-0.6)`, `@Round(-0.04, 1)`, `@Round(-0)`, `@Round(-1e-9, 2)`, `@Floor(-0)`, `@Floor(0)`, `@Ceil(-0.5)`, `@Ceil(-0)`, `@Abs(-0)`, `@Abs(0)`, `@Round("-0")`, `@Ceil("-0.3")`]) {
  P(p.slice(1, p.indexOf("(")), `@Format(${p})`);
}

// @Filter: loose == / !=, numeric comparisons with toNumber, substring `contains`
const FILTER_OPS = [`"=="`, `"!="`, `">"`, `"<"`, `">="`, `"<="`, `"contains"`];
for (const op of FILTER_OPS) {
  for (const v of [`5`, `"5"`, `"x"`, `null`, `true`, `0`, `""`, `2.5`, `"X"`]) C("Filter", `${rows}, "v", ${op}, ${v}`);
}
for (const op of FILTER_OPS) {
  for (const v of [`"x"`, `"X"`, `""`, `null`]) C("Filter", `${rows}, "g", ${op}, ${v}`);
}
many("Filter", [
  `${rows}, "g", null, "x"`, `${rows}, "g", "===", "x"`, `${rows}, "g", "eq", "x"`, `${rows}, "g", "CONTAINS", "x"`, `${rows}, "g"`, `${rows}, null, "==", null`, `${rows}, "", "==", null`,
  `${rows}, "t", "contains", "q"`, `${rows}, "t", "==", "p,q"`, `${rows}, "t", "==", ""`, `${rows}, "t.0", "==", "q"`, `${rows}, "t.length", ">", 0`, `${rows}, "n.length", "==", 1`, `${rows}, "missing", "==", null`, `${rows}, "missing", "!=", null`,
  `${nested}, "u.name", "==", "Ann"`, `${nested}, "u.name", "contains", "a"`, `${nested}, "u.tags.1", "==", "b"`, `${nested}, "u.tags.01", "==", "b"`, `${nested}, "u.tags.+1", "==", "b"`, `${nested}, "u.tags.1.0", "==", "b"`, `${nested}, "id", ">", 0`, `${nested}, "id", "==", 2`, `${nested}, "u", "==", null`, `${nested}, "u", "contains", "object"`, `${nested}, "u.name.0", "==", "A"`, `${nested}, "u.name.length", "==", 3`,
  `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", "==", 3`, `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", "==", 0`, `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", "==", ""`, `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", "==", false`,
  `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", "!=", null`, `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", ">=", 1`, `[1,2,3,"3",null,"",0,false,true,[3],{"a":3}], "", "contains", "3"`, `[[1,2],[1],[]], "", "==", "1,2"`, `[[1,2],[1],[]], "", "==", [1]`,
  `[{"a":1},{"b":2}], "", "==", "[object Object]"`, `[{"a":1}], "", "==", {"a":1}`, `[" 1 ","1e0","0x1","1"], "", "==", 1`, `["abc","ABC","xabcx"], "", "contains", "abc"`, `["é","é"], "", "==", "é"`,
  `[1e21, 1e-7, 1.5], "", "contains", "e"`, `[1e21, 1e-7, 1.5], "", "contains", "+"`, `[-0, 0], "", "contains", "-"`, `[true,false], "", "contains", "ru"`, `[1,2,3], "", "contains", 2`, `[12, 23], "", "contains", 2`,
  `"abc", "", "==", "a"`, `null, "", "==", null`, `{"a":1}, "a", "==", 1`, `[], "a", "==", 1`, `[1,2,3]`, `[1,2,3], ""`, `[1,2,3], "", ">"`, `[1,2,3], "", "<", null`, `[null, 1], "", ">", -1`, `["", " "], "", "<", 1`,
  `[{"a":{"b":{"c":5}}},{"a":{"b":5}},{"a":5}], "a.b.c", "==", 5`, `[{"a.b":1},{"a":{"b":2}}], "a.b", ">", 0`, `[{"0":"z"},["z"]], "0", "==", "z"`, `["ab","c"], "length", "==", 2`, `[[1,2],[3]], "length", ">", 1`, `[{"length":2},"xy",[1,2]], "length", "==", 2`,
  `$x, "a", "==", 1`, ``,
]);

// @Sort: numbers, numeric text, collation, stability, descending, mixed (inconsistent) keys
const SORT_LISTS = [
  `[3,1,2]`, `[10,9,1,"2","10",-1,0.5]`, `["b","a","B","A","á","Á","_","1","10","2","z","Z","ä","ae","æ"]`, `["apple","Apple","APPLE","äpple","apples"]`, `[null,"b",null,"a",""]`, `[true,false,"true",1,0]`, `[[2],[1,0],[],[1]]`,
  `[{"a":1},"[object Object]","Z","a"]`, `[3,"x",1,"y",2]`, `["10","9","x","1","",null," "]`, `[1e21,"1e3",2,"Infinity","-Infinity",-5]`, `[0,-0,"0","-0"]`, `["résumé","resume","Resume","résume","re-sume","re sume"]`,
  `["co-op","coop","co op","Coop","co_op"]`, `["ß","ss","SS","st","s"]`, `["😀","a","中","日","Ω","ω","1","!"]`, `["x10","x9","x1"," x","\\tx"]`, `[]`, `[1]`,
];
for (const l of SORT_LISTS) {
  C("Sort", `${l}, ""`);
  C("Sort", `${l}, "", "desc"`);
}
many("Sort", [
  `${rows}, "v"`, `${rows}, "v", "desc"`, `${rows}, "n", "desc"`, `${rows}, "g"`, `${rows}, "g", "desc"`, `${rows}, "t"`, `${rows}, "t.0"`, `${rows}, "t.length"`, `${rows}, "n.length"`, `${rows}, "missing"`, `${rows}, "missing", "desc"`,
  `${nested}, "u.name"`, `${nested}, "id"`, `${nested}, "id", "desc"`, `${nested}, "u.tags.0", "desc"`,
  `[{"k":1,"i":0},{"k":0,"i":1},{"k":1,"i":2},{"k":0,"i":3},{"k":1,"i":4}], "k"`, `[{"k":1,"i":0},{"k":0,"i":1},{"k":1,"i":2},{"k":0,"i":3},{"k":1,"i":4}], "k", "desc"`,
  `[{"k":"b","i":0},{"k":"a","i":1},{"k":"b","i":2},{"k":"B","i":3},{"k":"a","i":4}], "k"`, `[{"k":"b","i":0},{"k":"a","i":1},{"k":"b","i":2},{"k":"B","i":3},{"k":"a","i":4}], "k", "desc"`,
  `[3,1,2], "", "DESC"`, `[3,1,2], "", "asc"`, `[3,1,2], "", null`, `[3,1,2], "", "x"`, `[3,1,2], null`, `[3,1,2]`, `[3,1,2], "", "desc", 5`, `[{"0":2},{"0":1}], 0`, `[{"true":2},{"true":1}], true`,
  `"cba", ""`, `null, ""`, `{"b":1,"a":2}, ""`, `5, ""`, `$x, "a"`, ``,
]);
for (const f of [`"k"`, `"k", "desc"`]) {
  C("Sort", `[{"k":2,"i":0},{"k":"x","i":1},{"k":1,"i":2},{"k":"10","i":3},{"k":null,"i":4},{"k":"y","i":5},{"k":1,"i":6}], ${f}`);
}

// @Each: values, components, nesting, shadowing, member access, invalid forms
many("Each", [
  `[1,2,3], "x", x * 2`, `[1,2,3], x, x * 2`, `[], "x", x`, `null, "x", x`, `"abc", "x", x`, `{"a":1}, "x", x`, `5, "x", x`, `[1,2], "", 5`, `[1,2], 5, 5`, `[1,2], null, 5`, `[1,2], "x"`, `[1,2]`, ``,
  `[1,2], "x", 7`, `[1,2], "x", "lit"`, `[1,2], "x", [x, x + 1]`, `[1,2], "x", {"v": x, "s": x + "!"}`, `${rows}, "r", r.n`, `${rows}, "r", r.v`, `${rows}, "r", r.t`, `${rows}, "r", r.t.0`, `${rows}, "r", r.missing`,
  `${rows}, "r", r.v > 2 ? "hi" : "lo"`, `${rows}, "r", r["n"]`, `${nested}, "p", p.u.name`, `${nested}, "p", p.u.tags`, `[[1,2],[3]], "row", row[0]`, `[[1,2],[3]], "row", row.length`, `["ab","c"], "s", s.length`,
  `[1,2,3], "x", @Count([x])`, `[[1,2],[3]], "row", @Sum(row)`, `[1,2], "x", Probe(x)`, `[1,2], "x", Probe({"v": x})`, `[1,2], "x", @Each([10,20], "y", x + y)`, `[1,2], "x", @Each([10,20], "x", x)`,
  `[1,2], "x", @Each([10,20], "y", @Each([100], "z", x + y + z))`, `[[1,2],[3]], "row", @Each(row, "c", c * 10)`, `[1,2], "x", @Each(x, "y", y)`, `[1,2], "x", y`, `[1,2], "y", x`, `[null, 0, false, ""], "x", x`, `[1,2], "x", -x`, `[1,2], "x", !x`,
  `[1,2], "x", x == 1`, `[{"a":1}], "o", o`, `[{"a":1}], "o", o.a.b`, `[1], "x", @Each([], "y", y)`,
]);
P("Each", `@Sum(@Each([1,2,3], "x", x * x))`);
P("Each", `@Count(@Each(@Range(0, 5), "i", i))`);
P("Each", `@Each(@Filter(${rows}, "g", "==", "x"), "r", r.n)`);
P("Each", `@Each(@Sort(${rows}, "n", "desc"), "r", Probe(r.n))`);
P("Each", `@Max(@Each(${rows}, "r", @Count(r.t)))`);
P("Each", `@Each([3,1,2], "x", @Round(x / 3, 2))`);

// composed calls, as the prompt teaches
P("Count", `@Count(@Filter(${rows}, "g", "==", "x"))`);
P("Round", `@Round(@Avg(${rows}.v), 1)`);
P("Sort", `@First(@Sort(${rows}, "v", "desc"))`);
P("Sort", `@Last(@Sort(${nested}, "u.name"))`);
P("Filter", `@Sum(@Filter([1,2,3,4,5], "", ">", 2))`);
P("Filter", `@Filter(@Sort([5,3,9,1], ""), "", "<=", 5)`);
P("Abs", `@Abs(@Each([-1, 2, -3], "x", x))`);
P("Ceil", `@Ceil(${rows}.v)`);
P("Floor", `@Floor(@Avg([1,2]))`);
P("Min", `@Min(@Each(${nested}, "p", p.id))`);

// ---- seeded fuzz: inconsistent comparators, long arrays, mixed values ---------------------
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
const fz = rngFrom(20261212);
const int = (lo, hi) => lo + Math.floor(fz() * (hi - lo + 1));
const pickOf = (xs) => xs[Math.floor(fz() * xs.length)];
const WORDS = ["a", "A", "b", "B", "á", "ab", "Ab", "aB", "x", "10", "9", "1e2", "", " ", "-1", "0", "0.5", "zeta", "Zeta", "éclair", "eclair", "_", "-", "ß", "ä", "ö", "z", "Z", "11", "2"];
const scalar = () => {
  const r = fz();
  if (r < 0.35) return String(int(-20, 20) / pickOf([1, 1, 2, 4]));
  if (r < 0.8) return JSON.stringify(pickOf(WORDS));
  if (r < 0.88) return "null";
  if (r < 0.94) return pickOf(["true", "false"]);
  return pickOf(["[1]", "[]", `{"a":1}`, "[1,2]"]);
};
// sizes cross V8's TimSort thresholds: binary insertion only (< 64), minrun runs, galloping
for (const n of [5, 12, 31, 32, 33, 63, 64, 65, 100, 128, 200, 257, 400, 700, 1000]) {
  for (let rep = 0; rep < 4; rep++) {
    const items = Array.from({ length: n }, () => scalar());
    C("Sort", `[${items.join(",")}], ""${rep % 2 ? `, "desc"` : ""}`);
  }
}
// numbers only, many ties (stability over long runs, galloping)
for (const n of [50, 150, 600]) {
  for (let rep = 0; rep < 3; rep++) {
    const items = Array.from({ length: n }, (_, i) => `{"k":${int(0, 6)},"i":${i}}`);
    C("Sort", `[${items.join(",")}], "k"${rep === 1 ? `, "desc"` : ""}`);
  }
  // partly sorted input (long natural runs)
  const base = Array.from({ length: n }, (_, i) => i + (fz() < 0.1 ? int(-30, 30) : 0));
  C("Sort", `[${base.join(",")}], ""`);
  C("Sort", `[${base.reverse().join(",")}], ""`);
}
// random lengths, and long inputs made of shuffled sorted chunks (long runs: galloping merges)
for (let i = 0; i < 100; i++) {
  const items = Array.from({ length: int(0, 300) }, () => scalar());
  C("Sort", `[${items.join(",")}], ""${fz() < 0.5 ? `, "desc"` : ""}`);
}
for (let i = 0; i < 6; i++) {
  const chunks = [];
  for (let k = 0; k < 12; k++) {
    const chunk = Array.from({ length: int(20, 200) }, () => (fz() < 0.8 ? int(-500, 500) : pickOf(WORDS)));
    chunks.push(chunk.sort((a, b) => (typeof a === "number" && typeof b === "number" ? a - b : String(a).localeCompare(String(b)))));
  }
  const items = chunks.flat().map((x) => JSON.stringify(x));
  C("Sort", `[${items.join(",")}], ""${i % 2 ? `, "desc"` : ""}`);
}
for (let i = 0; i < 120; i++) {
  const items = Array.from({ length: int(0, 14) }, () => scalar());
  C(pickOf(["Sum", "Avg", "Min", "Max"]), `[${items.join(",")}]`);
  C("Filter", `[${items.join(",")}], "", ${pickOf(FILTER_OPS)}, ${scalar()}`);
  C(pickOf(["Round", "Abs", "Floor", "Ceil"]), `${(int(-100000, 100000) / pickOf([1, 8, 100, 1000, 3])).toString()}${fz() < 0.5 ? `, ${int(-3, 6)}` : ""}`);
}

// ---- run ---------------------------------------------------------------------------------
function normalize(v) {
  if (Array.isArray(v)) return v.map(normalize);
  if (v && typeof v === "object") {
    if (v.type === "element" && typeof v.typeName === "string") return { type: v.typeName, props: normalize(v.props) };
    return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, normalize(x)]));
  }
  return v;
}
function run(c) {
  const errors = [];
  const parsed = createParser(schema, "Probe").parse(c.program);
  const ctx = { getState: () => undefined, resolveRef: () => undefined, functions: fnTable };
  const evaluated = evaluateElementProps(parsed.root, { ctx, library: lib, store: null, errors });
  const v = normalize(evaluated.props.value);
  return {
    value: v === undefined ? null : JSON.parse(JSON.stringify(v)),
    undefinedValue: v === undefined,
    errors: errors.map((e) => e.message),
    parseErrors: parsed.meta.errors.map((e) => e.code),
  };
}

const out = [];
const seen = new Set();
for (const c of cases) {
  if (seen.has(c.program)) continue;
  seen.add(c.program);
  out.push({ id: `${c.fn}-${out.length}`, fn: c.fn, program: c.program, ...run(c) });
}
const missing = BUILTINS.filter((f) => !out.some((c) => c.fn === f));
if (missing.length) {
  console.error("built-ins without cases:", missing.join(", "));
  process.exit(1);
}

fs.mkdirSync(outDir, { recursive: true });
const commit = require("child_process").execSync("git rev-parse HEAD", { cwd: root }).toString().trim();
const header = {
  generator: "scripts/gen-builtin-goldens.cjs",
  upstream: { repo: "https://github.com/thesysdev/openui", commit, node: process.version, icu: process.versions.icu },
  environment: { timeZone: process.env.TZ, collationLocale: collatorLocale },
  library: "tests/fixtures/local/functions/library.json",
  normalization: "a component in a value is written as {type: <name>, props}; otherwise JSON.parse(JSON.stringify(value))",
};
fs.writeFileSync(
  path.join(outDir, "goldens.json"),
  `{\n"header": ${JSON.stringify(header)},\n"cases": [\n${out.map((c) => JSON.stringify(c)).join(",\n")}\n]\n}\n`,
);
console.log(`${out.length} cases, ${BUILTINS.length} built-ins`);
