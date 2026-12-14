// Writes the upstream side of the differential test: the canonical summary
// (tests/fixtures/upstream/1.0/README.md, "How the tree is summarized") of every corpus program,
// computed by the pinned upstream TypeScript parser, streaming parser and evaluator
// (`@openuidev/lang-core`, thesysdev/openui commit in UPSTREAM.md). The Rust side is
// crates/openui-gtk-tests/tests/differential.rs. Run it through scripts/diff-upstream.sh, which
// clones and builds upstream first:
//
//   node scripts/diff-upstream.cjs <openui checkout> tests/fixtures/local/differential/upstream-canonical.json \
//     [tests/fixtures/local/differential/upstream-prefixes.json]
//
// The summary code (summarize, summarizeAction, evaluateResult) is copied from upstream's own
// conformance runner, packages/lang-core/src/__tests__/conformance.test.ts, with two changes:
// the library and its functions are parameters (fixture library or Intelligent UI library), and
// the error objects keep only their structural fields (source, code, statementId, component,
// path), since message and hint are never compared.
//
// Corpus:
//   fixtures  every program case of tests/fixtures/upstream/1.0 (validation cases have no
//             program): input.oui, the joined chunks.json, or for editing cases input.oui merged
//             with patch.oui by upstream's mergeStatements (the merged text is recorded).
//   gallery   every example of crates/openui-gtk-demo/gallery/*.oui (split exactly like
//             gallery::parse_examples) with specs/intelligent-ui/library.json and the upstream
//             Intelligent UI function implementations.
// For every program: one batch parse, and the streaming parser fed with each split pattern
// (summary after every chunk with complete=false, then after push("", true)):
//   lines    a chunk per line (cut after every newline)
//   fixed7   7 UTF-8 bytes per chunk, a cut inside a multibyte character moved back to the
//            character start (both APIs take whole characters: Rust &str, and JS text would
//            otherwise hold a lone surrogate that Rust cannot represent)
//   random   seeded random chunks of 1..16 characters (mulberry32, seed from the case id)
//   strings  cuts after each opening quote, in the middle of each string literal, after each
//            backslash inside a string, and before and after every non-ASCII character
//            (only for programs that have strings or non-ASCII text)
//   fixture  the case's own chunks.json (streaming fixture cases only)
// Cuts are stored as UTF-8 byte offsets of chunk ends, so the Rust runner slices identical text.
//
// Fixed environment: time zone America/New_York, clock 2026-12-11T21:30:45.123Z,
// Math.random() always 0.5. Nothing here is random; re-running gives a byte-identical file.
const path = require("path");
const fs = require("fs");
const { createRequire } = require("module");

const [root, outFile, prefixFile] = process.argv.slice(2);
if (!root || !outFile) {
  console.error("usage: node diff-upstream.cjs <openui checkout> <output json> [<every-prefix output json>]");
  process.exit(2);
}
process.env.TZ = "America/New_York";
const CLOCK = Date.UTC(2026, 11, 11, 21, 30, 45, 123);
const RealDate = Date;
globalThis.Date = class extends RealDate {
  constructor(...a) {
    if (a.length === 0) super(CLOCK);
    else super(...a);
  }
  static now() {
    return CLOCK;
  }
};
Math.random = () => 0.5;
// The upstream evaluator warns on the console for some partial streaming states; the warnings
// are counted (header.upstreamWarnings) instead of printed.
const warnings = {};
console.warn = (...a) => {
  const k = a.map(String).join(" ");
  warnings[k] = (warnings[k] ?? 0) + 1;
};

const repo = path.resolve(__dirname, "..");
const reqFrom = (dir) => createRequire(path.join(path.resolve(root, dir), "x.js"));
const core = reqFrom("packages/lang-core")(path.resolve(root, "packages/lang-core/dist/index.cjs"));
const z = reqFrom("packages/lang-core")("zod/v4");
const iui = reqFrom("packages/libraries/intelligent-ui")(
  path.resolve(root, "packages/libraries/intelligent-ui/dist/index.cjs"),
).library;
const {
  createLibrary,
  createParser,
  createStore,
  createStreamingParser,
  defineComponent,
  evaluate,
  evaluateRoot,
  markReactive,
  mergeStatements,
} = core;

// ---- libraries ---------------------------------------------------------------------------

/** The fixture library, built exactly like upstream's conformance runner builds it. */
function fixtureLibrary() {
  return specLibrary("fixture", "tests/fixtures/upstream/1.0/library.json", {
    Upper: ({ text }) => String(text ?? "").toUpperCase(),
  });
}

/** A library built from a LibrarySpec JSON the way upstream's conformance runner builds its
 * fixture library (props in schema order, `$binding` props reactive). OpenUI's default library
 * (react-ui 0.20.3) has no functions, so its spec is enough. */
function specLibrary(name, specPath, FUNCTIONS) {
  const spec = JSON.parse(fs.readFileSync(path.join(repo, specPath), "utf8"));
  const schema = spec.schema;
  const library = {
    ...createLibrary({
      components: Object.entries(spec.components).map(([name, { signature, description }]) => {
        const bindable = new Set([...signature.matchAll(/(\w+)\??: \$binding</g)].map((m) => m[1]));
        const props = Object.keys(spec.schema.$defs[name].properties ?? {}).map((key) => {
          const s = z.any();
          if (bindable.has(key)) markReactive(s);
          return [key, s];
        });
        return defineComponent({ name, description, props: z.object(Object.fromEntries(props)), component: null });
      }),
      root: spec.root,
    }),
    toJSONSchema: () => schema,
  };
  const functions = Object.fromEntries(
    Object.entries(spec.schema.functions ?? {}).map(([name, f]) => [name, { ...f, fn: FUNCTIONS[name] }]),
  );
  return { name, rootName: spec.root, schema, library, functions };
}

/** The Intelligent UI library at the pin, with its own function implementations. */
function intelligentUiLibrary() {
  const pinned = JSON.parse(fs.readFileSync(path.join(repo, "specs/intelligent-ui/library.json"), "utf8"));
  if (JSON.stringify(iui.toSpec()) !== JSON.stringify(pinned)) {
    console.error("built Intelligent UI library differs from specs/intelligent-ui/library.json: wrong upstream commit?");
    process.exit(1);
  }
  const schema = iui.toJSONSchema();
  const functions = Object.fromEntries(
    Object.entries(schema.functions ?? {}).map(([name, f]) => [name, { ...f, fn: iui.functions[name].fn }]),
  );
  return { name: "intelligent-ui", rootName: pinned.root, schema, library: iui, functions };
}

// ---- summary (copied from conformance.test.ts) ---------------------------------------------

const json = (v) => (v === undefined ? v : JSON.parse(JSON.stringify(v)));

function summarizer(lib) {
  const actionParams = Object.fromEntries(
    Object.entries(lib.schema.actions ?? {}).map(([name, a]) => [name, Object.keys(a.params.properties ?? {})]),
  );
  function summarizeAction(s, ev) {
    switch (s.type) {
      case "continue_conversation":
        return { action: "ToAssistant", args: s.context == null ? [s.message] : [s.message, s.context] };
      case "open_url":
        return { action: "OpenUrl", args: [s.url] };
      case "set":
        return { action: "Set", args: [s.target, ev(s.valueAST) ?? null] };
      case "reset":
        return { action: "Reset", args: s.targets };
      case "run":
        return { action: "Run", args: [s.statementId] };
      default: {
        const params = s.params ?? {};
        const keys = actionParams[s.name] ?? Object.keys(params);
        return { action: s.name, args: keys.map((k) => summarize(params[k], ev)) };
      }
    }
  }
  function summarize(v, ev) {
    if (v == null || typeof v !== "object") return v ?? null;
    if (Array.isArray(v)) return v.map((x) => summarize(x, ev));
    const o = v;
    if (o.type === "element") {
      const props = Object.entries(o.props)
        .map(([k, pv]) => [k, summarize(pv, ev)])
        .filter(([, s]) => s !== null);
      return { type: o.typeName, props: Object.fromEntries(props) };
    }
    if (Array.isArray(o.steps)) return { actions: o.steps.map((s) => summarizeAction(s, ev)) };
    if (o.__reactive === "assign") return { $binding: o.target };
    return Object.fromEntries(Object.entries(o).map(([k, pv]) => [k, summarize(pv, ev)]));
  }
  // The canonical result at stream end (evaluateResult in conformance.test.ts).
  return function evaluateResult(result) {
    const store = createStore();
    store.initialize(result.stateDeclarations ?? {}, {});
    const ctx = {
      getState: (name) => store.get(name) ?? null,
      resolveRef: (name) => {
        const q = result.queryStatements.find((s) => s.statementId === name);
        if (q) return q.defaultsAST ? evaluate(q.defaultsAST, ctx) : null;
        const m = result.mutationStatements.some((s) => s.statementId === name);
        return m ? { status: "idle", data: null, error: null } : null;
      },
      functions: lib.functions,
      actions: lib.schema.actions,
    };
    const runtimeErrors = [];
    const tree = evaluateRoot(result, { ctx, library: lib.library, store, errors: runtimeErrors });
    const errorObjects = [
      ...result.meta.errors.map((e) => ({ source: "parser", ...e, path: e.path || undefined })),
      ...runtimeErrors,
    ];
    // Structural fields only (language.md 8.3); message and hint are never compared.
    const errors = errorObjects.map(({ source, code, statementId, component, path: p }) => ({
      source,
      code,
      statementId,
      component,
      path: p,
    }));
    return json({
      root: summarize(tree, (ast) => evaluate(ast, ctx)),
      errors,
      unresolved: result.meta.unresolved,
      orphans: result.meta.orphaned,
      incomplete: result.meta.incomplete,
      state: result.stateDeclarations ?? {},
    });
  };
}

// ---- corpus ------------------------------------------------------------------------------

function fixturePrograms() {
  const dir = path.join(repo, "tests/fixtures/upstream/1.0");
  const subdirs = (p) =>
    fs
      .readdirSync(p, { withFileTypes: true })
      .filter((d) => d.isDirectory())
      .map((d) => d.name)
      .sort();
  const out = [];
  for (const area of subdirs(dir)) {
    for (const name of subdirs(path.join(dir, area))) {
      const c = path.join(dir, area, name);
      const has = (f) => fs.existsSync(path.join(c, f));
      const read = (f) => fs.readFileSync(path.join(c, f), "utf8");
      const id = `fixtures/${area}/${name}`;
      if (has("validation.json")) continue;
      if (has("chunks.json")) {
        const chunks = JSON.parse(read("chunks.json"));
        out.push({ id, kind: "streaming", program: chunks.join(""), fixtureChunks: chunks });
      } else if (has("patch.oui")) {
        out.push({ id, kind: "editing", program: mergeStatements(read("input.oui"), read("patch.oui")), merged: true });
      } else {
        out.push({ id, kind: "program", program: read("input.oui") });
      }
    }
  }
  return out;
}

/** Same as gallery::parse_examples in crates/openui-gtk-demo/src/gallery.rs. */
function galleryPrograms() {
  const dir = path.join(repo, "crates/openui-gtk-demo/gallery");
  const out = [];
  for (const file of fs.readdirSync(dir).filter((f) => f.endsWith(".oui")).sort()) {
    const text = fs.readFileSync(path.join(dir, file), "utf8");
    // Rust str::lines(): split on \n, drop one trailing \r, no empty last line.
    const lines = text.split("\n");
    if (lines[lines.length - 1] === "") lines.pop();
    const examples = [];
    for (const raw of lines) {
      const line = raw.endsWith("\r") ? raw.slice(0, -1) : raw;
      if (line.startsWith("--- ")) {
        const head = line.slice(4);
        const i = head.indexOf(":");
        examples.push({ kind: (i < 0 ? head : head.slice(0, i)).trim(), source: "" });
      } else if (examples.length) {
        examples[examples.length - 1].source += line + "\n";
      }
    }
    examples.forEach((ex, i) =>
      out.push({ id: `gallery/${file.replace(/\.oui$/, "")}/${i}-${ex.kind}`, kind: "gallery", program: ex.source }),
    );
  }
  return out;
}

// ---- split patterns ----------------------------------------------------------------------

function mulberry32(seed) {
  let a = seed >>> 0;
  return () => {
    a = (a + 0x6d2b79f5) >>> 0;
    let t = a;
    t = Math.imul(t ^ (t >>> 15), t | 1);
    t ^= t + Math.imul(t ^ (t >>> 7), t | 61);
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
function hash(s) {
  let h = 2166136261;
  for (const ch of s) h = Math.imul(h ^ ch.codePointAt(0), 16777619) >>> 0;
  return h;
}

/** Cut sets in code point indices (each a chunk end, the last is the text length). */
function patterns(p) {
  const cps = Array.from(p.program);
  const n = cps.length;
  const utf8 = cps.map((c) => Buffer.byteLength(c));
  const norm = (cuts) => [...new Set(cuts.filter((c) => c > 0 && c < n))].sort((a, b) => a - b).concat([n]);
  const out = {};
  out.lines = norm(cps.flatMap((c, i) => (c === "\n" ? [i + 1] : [])));
  {
    const cuts = [];
    let since = 0; // bytes in the current chunk
    for (let i = 0; i < n; i++) {
      // A character that would cross the 7-byte boundary starts the next chunk.
      if (since > 0 && since + utf8[i] > 7) {
        cuts.push(i);
        since = 0;
      }
      since += utf8[i];
      if (since >= 7) {
        cuts.push(i + 1);
        since = 0;
      }
    }
    out.fixed7 = norm(cuts);
  }
  {
    const rnd = mulberry32(hash(p.id));
    const cuts = [];
    for (let i = 0; i < n; ) {
      i += 1 + Math.floor(rnd() * 16);
      cuts.push(i);
    }
    out.random = norm(cuts);
  }
  {
    const cuts = [];
    let inStr = false;
    let start = 0;
    let esc = false;
    for (let i = 0; i < n; i++) {
      const c = cps[i];
      if (c.codePointAt(0) > 127) cuts.push(i, i + 1);
      if (inStr) {
        if (esc) esc = false;
        else if (c === "\\") {
          esc = true;
          cuts.push(i + 1);
        } else if (c === inStr) {
          cuts.push(Math.floor((start + i) / 2));
          inStr = false;
        }
      } else if (c === '"' || c === "'") {
        inStr = c;
        start = i + 1;
        cuts.push(i + 1);
      }
    }
    if (cuts.length) out.strings = norm(cuts);
  }
  if (p.fixtureChunks) {
    let at = 0;
    out.fixture = norm(p.fixtureChunks.map((c) => (at += Array.from(c).length)));
  }
  return { out, cps };
}

// ---- run ---------------------------------------------------------------------------------

const table = [];
const tableIndex = new Map();
function intern(summary) {
  const key = JSON.stringify(summary);
  let i = tableIndex.get(key);
  if (i === undefined) {
    i = table.length;
    table.push(summary);
    tableIndex.set(key, i);
  }
  return i;
}

const libs = { fixture: fixtureLibrary(), "intelligent-ui": intelligentUiLibrary() };
const corpus = [
  ...fixturePrograms().map((p) => ({ ...p, group: "fixtures", library: "fixture" })),
  ...galleryPrograms().map((p) => ({ ...p, group: "gallery", library: "intelligent-ui" })),
];
const cases = [];
let states = 0;
for (const p of corpus) {
  const lib = libs[p.library];
  const evaluateResult = summarizer(lib);
  const batch = intern(evaluateResult(createParser(lib.schema, lib.rootName).parse(p.program)));
  const { out, cps } = patterns(p);
  const splits = [];
  for (const [name, cuts] of Object.entries(out)) {
    const parser = createStreamingParser(lib.schema, lib.rootName);
    const steps = [];
    let prev = 0;
    for (const cut of cuts) {
      steps.push(intern(evaluateResult(parser.push(cps.slice(prev, cut).join(""), false))));
      prev = cut;
    }
    const end = intern(evaluateResult(parser.push("", true)));
    const bytes = cuts.map((c) => Buffer.byteLength(cps.slice(0, c).join("")));
    splits.push({ name, cuts: bytes, steps, end });
    states += steps.length + 1;
  }
  cases.push({
    id: p.id,
    group: p.group,
    library: p.library,
    kind: p.kind,
    program: p.program,
    ...(p.merged ? { merged: true } : {}),
    batch,
    splits,
  });
}

const commit = require("child_process").execSync("git rev-parse HEAD", { cwd: root }).toString().trim();
const header = {
  generator: "scripts/diff-upstream.cjs",
  command: "scripts/diff-upstream.sh (node scripts/diff-upstream.cjs <checkout> tests/fixtures/local/differential/upstream-canonical.json)",
  upstream: {
    repo: "https://github.com/thesysdev/openui",
    commit,
    package: "@openuidev/lang-core " + JSON.parse(fs.readFileSync(path.join(root, "packages/lang-core/package.json"), "utf8")).version,
    node: process.version,
    icu: process.versions.icu,
  },
  environment: { timeZone: process.env.TZ, clockMs: CLOCK, random: 0.5 },
  libraries: { fixture: "tests/fixtures/upstream/1.0/library.json", "intelligent-ui": "specs/intelligent-ui/library.json" },
  sampling: "every chunk of every split pattern is recorded (no sampling); identical summaries are stored once in `summaries` and referenced by index",
  upstreamWarnings: warnings,
  counts: { programs: cases.length, splits: cases.reduce((a, c) => a + c.splits.length, 0), streamStates: states, distinctSummaries: table.length },
};
fs.mkdirSync(path.dirname(outFile), { recursive: true });
fs.writeFileSync(
  outFile,
  `{\n"header": ${JSON.stringify(header)},\n"cases": [\n${cases.map((c) => JSON.stringify(c)).join(",\n")}\n],\n"summaries": [\n${table.map((s) => JSON.stringify(s)).join(",\n")}\n]\n}\n`,
);
console.log(
  `${cases.length} programs, ${header.counts.splits} splits, ${states} stream states, ${table.length} distinct summaries, ${fs.statSync(outFile).size} bytes`,
);

// ---- every prefix (third argument) ----------------------------------------------------------
//
// tests/fixtures/local/differential/upstream-prefixes.json: every program of the fixtures, the
// gallery, the local streaming fixtures (the stream fuzz corpus) and every recording
// (recordings/*.json, recordings/live/*.json), checked at every prefix:
//   stream  one streaming parser fed one code point at a time (complete=false), a state after
//           every code point, then push("", true)
//   prefix  a fresh batch parse of every prefix (a reply cut off at that character)
// The summaries are too many to store (about 110k states), so each state stores two hashes of a
// normalized canonical form: `t` for root, errors, unresolved, orphans and incomplete, `s` for
// state (kept apart so the one known state-only difference stays classifiable). Normalization:
// object keys sorted; numbers written as JS Number#toString (-0 as 0); errors reduced to
// source, code, statementId, component, path (absent and "" path as null) and sorted;
// unresolved and orphans sorted and deduplicated. Hash: the first 12 hex digits of SHA-256 of
// the UTF-8 text. Runs of equal hashes are stored once as "hash*count". The Rust side is
// crates/openui-gtk-tests/tests/differential_prefixes.rs.
if (prefixFile) {
  const crypto = require("crypto");
  const canon = (v) => {
    if (v === null || v === undefined) return "null";
    if (typeof v === "boolean") return v ? "true" : "false";
    if (typeof v === "number") return Number.isFinite(v) ? (Object.is(v, -0) ? "0" : String(v)) : "null";
    if (typeof v === "string") return JSON.stringify(v);
    if (Array.isArray(v)) return "[" + v.map(canon).join(",") + "]";
    const keys = Object.keys(v).filter((k) => v[k] !== undefined).sort();
    return "{" + keys.map((k) => JSON.stringify(k) + ":" + canon(v[k])).join(",") + "}";
  };
  const h = (text) => crypto.createHash("sha256").update(text, "utf8").digest("hex").slice(0, 12);
  const sortedSet = (a) => [...new Set((a ?? []).map(String))].sort();
  const pair = (sum) => {
    const errors = (sum.errors ?? [])
      .map((e) => {
        const o = {};
        for (const k of ["source", "code", "statementId", "component", "path"]) o[k] = e[k] ?? null;
        if (o.path === "") o.path = null;
        return canon(o);
      })
      .sort();
    const tree = canon({
      root: sum.root ?? null,
      incomplete: sum.incomplete ?? null,
      unresolved: sortedSet(sum.unresolved),
      orphans: sortedSet(sum.orphans),
    });
    return [h(tree.slice(0, -1) + ',"errors":[' + errors.join(",") + "]}"), h(canon(sum.state ?? {}))];
  };
  const rle = (hashes) => {
    const out = [];
    for (let i = 0; i < hashes.length; ) {
      let j = i;
      while (j < hashes.length && hashes[j] === hashes[i]) j++;
      out.push(j - i === 1 ? hashes[i] : `${hashes[i]}*${j - i}`);
      i = j;
    }
    return out;
  };
  libs["openui-default"] = specLibrary("openui-default", "specs/openui-default/library.json", {});
  const local = fs
    .readdirSync(path.join(repo, "tests/fixtures/local/streaming"))
    .filter((f) => f.endsWith(".oui"))
    .sort()
    .map((f) => ({
      id: `local/${f}`,
      group: "local",
      library: "intelligent-ui",
      program: fs.readFileSync(path.join(repo, "tests/fixtures/local/streaming", f), "utf8"),
    }));
  const recs = [];
  for (const sub of ["recordings", "recordings/live"]) {
    for (const f of fs.readdirSync(path.join(repo, sub)).filter((f) => f.endsWith(".json")).sort()) {
      const r = JSON.parse(fs.readFileSync(path.join(repo, sub, f), "utf8"));
      recs.push({ id: `${sub}/${f}`, group: sub === "recordings" ? "recordings" : "live", library: r.library, program: r.chunks.map((c) => c.text).join("") });
    }
  }
  const pcorpus = [...corpus.map((p) => ({ id: p.id, group: p.group, library: p.library, program: p.program })), ...local, ...recs];
  const pcases = [];
  const totals = { programs: 0, codePoints: 0, streamStates: 0, endStates: 0, prefixStates: 0 };
  for (const p of pcorpus) {
    const lib = libs[p.library];
    if (!lib) throw new Error(`${p.id}: unknown library ${p.library}`);
    const evaluateResult = summarizer(lib);
    const cps = Array.from(p.program);
    const parser = createStreamingParser(lib.schema, lib.rootName);
    if (process.env.PREFIX_DUMP) {
      // PREFIX_DUMP=<case id>: print the unhashed stream states of one case, write nothing.
      if (p.id !== process.env.PREFIX_DUMP) continue;
      cps.forEach((c, i) => {
        const sum = evaluateResult(parser.push(c, false));
        console.log(`${i + 1} state ${canon(sum.state ?? {})} unresolved ${JSON.stringify(sum.unresolved ?? [])}`);
      });
      process.exit(0);
    }
    const stream = cps.map((c) => pair(evaluateResult(parser.push(c, false))));
    const end = pair(evaluateResult(parser.push("", true)));
    const prefix = [];
    for (let i = 1; i <= cps.length; i++) {
      prefix.push(pair(evaluateResult(createParser(lib.schema, lib.rootName).parse(cps.slice(0, i).join("")))));
    }
    pcases.push({
      id: p.id,
      group: p.group,
      library: p.library,
      program: p.program,
      codePoints: cps.length,
      streamT: rle(stream.map((x) => x[0])),
      streamS: rle(stream.map((x) => x[1])),
      end,
      prefixT: rle(prefix.map((x) => x[0])),
      prefixS: rle(prefix.map((x) => x[1])),
    });
    totals.programs++;
    totals.codePoints += cps.length;
    totals.streamStates += stream.length;
    totals.endStates++;
    totals.prefixStates += prefix.length;
  }
  totals.states = totals.streamStates + totals.endStates + totals.prefixStates;
  const pheader = {
    generator: "scripts/diff-upstream.cjs (third argument)",
    upstream: header.upstream,
    environment: header.environment,
    libraries: { ...header.libraries, "openui-default": "specs/openui-default/library.json (built like the fixture library)" },
    hash: "sha256 of the normalized canonical summary, first 12 hex digits; t = tree, errors, unresolved, orphans, incomplete; s = state",
    upstreamWarnings: warnings,
    counts: totals,
  };
  fs.writeFileSync(
    prefixFile,
    `{\n"header": ${JSON.stringify(pheader)},\n"cases": [\n${pcases.map((c) => JSON.stringify(c)).join(",\n")}\n]\n}\n`,
  );
  console.log(`every prefix: ${totals.programs} programs, ${totals.codePoints} code points, ${totals.states} states, ${fs.statSync(prefixFile).size} bytes`);
}
