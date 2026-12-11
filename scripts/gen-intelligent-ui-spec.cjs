// Regenerates specs/intelligent-ui/library.json from an upstream thesysdev/openui checkout.
//
//   git clone https://github.com/thesysdev/openui /tmp/openui && cd /tmp/openui
//   git checkout <commit from UPSTREAM.md>
//   npx pnpm@10.33.0 install --frozen-lockfile --ignore-scripts --filter "@openuidev/intelligent-ui-library..."
//   for p in observability lang-core react-lang react-components libraries/intelligent-ui; do
//     (cd packages/$p && npx pnpm@10.33.0 run build); done
//   node scripts/gen-intelligent-ui-spec.cjs /tmp/openui/packages/libraries/intelligent-ui specs/intelligent-ui/library.json
//
// It writes `library.toSpec()` unchanged (all components, including the web-only YouTube and
// HtmlView), formatted like upstream's own fixtures (2-space JSON, trailing newline).
const [libDir, out] = process.argv.slice(2);
if (!libDir || !out) {
  console.error("usage: node gen-intelligent-ui-spec.cjs <intelligent-ui package dir> <output.json>");
  process.exit(2);
}
const { library } = require(require("path").resolve(libDir, "dist/index.cjs"));
const spec = library.toSpec();
require("fs").writeFileSync(out, JSON.stringify(spec, null, 2) + "\n");
console.log(Object.keys(spec.components).length, "components,", Object.keys(spec.functions ?? {}).length, "functions");
