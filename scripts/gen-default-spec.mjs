// Regenerates specs/openui-default/ from the published @openuidev/react-ui package: OpenUI's
// default component library (`openuiLibrary`, 82 components), the prompt options the upstream
// chat uses with it, and its six example programs.
//
//   npm install --prefix /tmp/reactui @openuidev/react-ui@0.20.3 react@19.2.3 react-dom@19.2.3 zod@4.1.12
//   node scripts/gen-default-spec.mjs /tmp/reactui/node_modules specs/openui-default
//
// The first argument is a node_modules directory that contains `@openuidev/react-ui`. The script
// refuses to run unless the package version is 0.20.3 (pinned in UPSTREAM.md).
//
// Writes:
//   library.json          openuiLibrary.toSpec(), unchanged (2-space JSON, trailing newline)
//   prompt-options.json   openuiPromptOptions ({examples, additionalRules}), unchanged
//   examples.json         openuiExamples split into {title, program}
//   LICENSE               the package's MIT license
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

process.env.OPENUI_TELEMETRY_DISABLED = "1";
process.env.DO_NOT_TRACK = "1";

const EXPECTED_VERSION = "0.20.3";
const [modules, outDir] = process.argv.slice(2);
if (!modules || !outDir) {
  console.error("usage: node gen-default-spec.mjs <node_modules dir> <output dir>");
  process.exit(2);
}
const pkgDir = path.join(path.resolve(modules), "@openuidev", "react-ui");
const pkg = JSON.parse(fs.readFileSync(path.join(pkgDir, "package.json"), "utf8"));
if (pkg.version !== EXPECTED_VERSION) {
  console.error(`expected @openuidev/react-ui ${EXPECTED_VERSION}, found ${pkg.version}`);
  process.exit(1);
}
const genui = await import(pathToFileURL(path.join(pkgDir, "dist", "genui-lib", "index.mjs")).href);
fs.mkdirSync(outDir, { recursive: true });
const write = (name, value) => fs.writeFileSync(path.join(outDir, name), JSON.stringify(value, null, 2) + "\n");

const spec = genui.openuiLibrary.toSpec();
write("library.json", spec);
write("prompt-options.json", genui.openuiPromptOptions);
const examples = genui.openuiExamples.map((text) => {
  const [title, ...rest] = text.split("\n");
  return { title: title.replace(/:$/, ""), program: rest.join("\n").trim() };
});
write("examples.json", { source: `@openuidev/react-ui ${EXPECTED_VERSION} openuiExamples (MIT, see LICENSE)`, examples });
fs.copyFileSync(path.join(pkgDir, "LICENSE"), path.join(outDir, "LICENSE"));
console.log(`${Object.keys(spec.components).length} components, ${examples.length} examples`);
