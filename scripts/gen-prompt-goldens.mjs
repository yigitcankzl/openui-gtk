// Generates system prompt goldens by running upstream `generateSystemPrompt({ library, promptOptions })`
// from the published `@openuidev/lang-core` npm package (version pinned in UPSTREAM.md) over a
// LibrarySpec JSON file, for a fixed list of prompt option sets.
//
//   npm install --prefix /tmp/promptgen @openuidev/lang-core@1.3.0
//   node scripts/gen-prompt-goldens.mjs /tmp/promptgen/node_modules/@openuidev/lang-core \
//     specs/intelligent-ui/library.json tests/fixtures/local/prompts/intelligent-ui
//
// An optional fourth argument is a promptOptions JSON file the library ships with (the default
// library's `openuiPromptOptions`, specs/openui-default/prompt-options.json); it is written as
// one more set, `11-library-prompt-options`.
//
// The first argument is the lang-core package directory or a node_modules directory that
// contains `@openuidev/lang-core`. The script refuses to run unless the package version is 1.3.0.
//
// Writes `<name>.options.json` (the exact `promptOptions` object passed to JS, re-read from that
// file before the call) and `<name>.prompt.txt` (the returned string, written unchanged) per set.
// Runtime telemetry is opt-in upstream; it is also force-disabled here. Nothing here is random.
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

process.env.OPENUI_TELEMETRY_DISABLED = "1";
process.env.DO_NOT_TRACK = "1";
delete process.env.OPENUI_RUNTIME_TELEMETRY_ENABLED;

const EXPECTED_VERSION = "1.3.0";
const [pkgArg, libraryPath, outDir, libraryOptionsPath] = process.argv.slice(2);
if (!pkgArg || !libraryPath || !outDir) {
  console.error("usage: node gen-prompt-goldens.mjs <lang-core dir | node_modules dir> <library.json> <output dir>");
  process.exit(2);
}

let pkgDir = path.resolve(pkgArg);
if (!fs.existsSync(path.join(pkgDir, "package.json"))) pkgDir = path.join(pkgDir, "@openuidev", "lang-core");
const pkg = JSON.parse(fs.readFileSync(path.join(pkgDir, "package.json"), "utf8"));
if (pkg.name !== "@openuidev/lang-core" || pkg.version !== EXPECTED_VERSION) {
  console.error(`expected @openuidev/lang-core ${EXPECTED_VERSION}, found ${pkg.name} ${pkg.version}`);
  process.exit(1);
}
const { generateSystemPrompt } = await import(pathToFileURL(path.join(pkgDir, "dist", "index.mjs")).href);

const library = JSON.parse(fs.readFileSync(libraryPath, "utf8"));

// ─── Tool descriptors ───────────────────────────────────────────────────────

const listOrders = {
  name: "list_orders",
  description: "List recent orders, newest first",
  inputSchema: {
    type: "object",
    properties: {
      status: { type: "string", enum: ["open", "shipped", "cancelled"] },
      limit: { type: "integer" },
      customerId: { type: "string" },
    },
    required: ["customerId"],
  },
  outputSchema: {
    type: "object",
    properties: {
      total: { type: "number" },
      hasMore: { type: "boolean" },
      rows: {
        type: "array",
        items: {
          type: "object",
          properties: { id: { type: "string" }, amount: { type: "number" }, tags: { type: "array", items: { type: "string" } } },
          required: ["id", "amount"],
        },
      },
      summary: { type: "object", properties: { label: { type: "string" }, count: { type: "integer" } } },
      meta: { type: "object" },
      note: { type: ["string", "null"] },
    },
  },
  annotations: { readOnlyHint: true },
};

const createOrder = {
  name: "create_order",
  description: "Create an order for a customer",
  inputSchema: {
    type: "object",
    properties: {
      customerId: { type: "string" },
      items: { type: "array", items: { type: "object", properties: { sku: { type: "string" }, qty: { type: "integer" } }, required: ["sku", "qty"] } },
      notes: { type: "array" },
    },
    required: ["customerId", "items"],
  },
  outputSchema: { type: "object", properties: { id: { type: "string" }, ok: { type: "boolean" } }, required: ["id"] },
};

const getWeather = {
  name: "get_weather",
  description: "Current weather for a city",
  inputSchema: { type: "object", properties: { city: { type: "string" }, units: { type: "string", enum: ["metric", "imperial"] } }, required: ["city"] },
  outputSchema: { type: "array", items: { type: "object", properties: { hour: { type: "integer" }, tempC: { type: "number" } } } },
};

const TOOLS = [listOrders, "refresh_cache", createOrder, getWeather];

// ─── Option sets ────────────────────────────────────────────────────────────

const OPTION_SETS = {
  "01-default": {},
  "02-tools": { tools: TOOLS },
  "03-bindings": { toolCalls: false, bindings: true },
  "04-builtin-functions": { builtinFunctions: true },
  "05-edit-mode": { editMode: true },
  "06-inline-mode": { inlineMode: true },
  "07-everything": {
    tools: TOOLS,
    toolCalls: true,
    bindings: true,
    builtinFunctions: true,
    editMode: true,
    inlineMode: true,
    preamble: "You are the Orders assistant. Answer with openui-lang only.",
    examples: ['root = Col([title])\ntitle = TextContent("Hello")', "root = Col([])"],
    toolExamples: ['data = Query("list_orders", {customerId: "c1"}, {rows: []})\nroot = Col([table])'],
    additionalRules: ["Prefer tables for lists of orders.", "Never show internal ids."],
  },
  "08-tool-calls-without-bindings": { tools: ["refresh_cache"], bindings: false },
  "09-bindings-and-builtins-off": { tools: [getWeather], builtinFunctions: false },
  // Odd but valid JSON input: integer-like keys (JS orders them first), non-string enum members,
  // falsy descriptions, a name-only object tool, `items: false`, a `__proto__` property.
  "10-edge-cases": JSON.parse(`{
    "tools": [
      {"name": "odd_tool", "description": "", "inputSchema": {"type": "object", "properties": {"b": {"type": "string"}, "10": {"type": "number"}, "2": {"type": "boolean"}, "a": {"type": "string", "enum": ["x", 1, 2.5, true, null]}, "__proto__": {"type": "string"}}, "required": "b"}, "outputSchema": {"type": "object", "properties": {"z": {"type": "array", "items": false}, "1": {"type": "integer"}, "__proto__": {"type": "string"}, "q\\"uote": {"type": "string"}}}},
      {"name": "name_only"},
      "bare_tool"
    ],
    "examples": [],
    "additionalRules": []
  }`),
};

if (libraryOptionsPath) {
  OPTION_SETS["11-library-prompt-options"] = JSON.parse(fs.readFileSync(libraryOptionsPath, "utf8"));
}

fs.mkdirSync(outDir, { recursive: true });
for (const [name, options] of Object.entries(OPTION_SETS)) {
  const optionsFile = path.join(outDir, `${name}.options.json`);
  fs.writeFileSync(optionsFile, JSON.stringify(options, null, 2) + "\n");
  const promptOptions = JSON.parse(fs.readFileSync(optionsFile, "utf8"));
  const prompt = generateSystemPrompt({ library, promptOptions });
  fs.writeFileSync(path.join(outDir, `${name}.prompt.txt`), prompt);
  console.log(`${name}: ${Buffer.byteLength(prompt)} bytes`);
}
