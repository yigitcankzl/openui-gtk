// Lists every KaTeX command that renders on its own (alone or with one to three arguments),
// with the form that rendered, from the KaTeX build upstream's Math component uses. The Math
// unit tests count how many of them the native TeX layout typesets.
// Usage: node scripts/gen-katex-commands.cjs <katex package dir> <output .json>
"use strict";
const fs = require("fs");
const [dir, out] = process.argv.slice(2);
const katex = require(dir);
const pkg = JSON.parse(fs.readFileSync(`${dir}/package.json`, "utf8"));
const src = fs.readFileSync(`${dir}/dist/katex.js`, "utf8");
const names = new Set();
for (const m of src.matchAll(/"(\\\\[A-Za-z]+)"/g)) names.add(m[1].replace(/\\\\/g, "\\"));
const commands = [];
const log = console.log;
console.log = () => {}; // a few commands print while rendering
for (const n of [...names].sort()) {
  for (const form of [n, `${n}{x}`, `${n}{x}{y}`, `${n}{x}{y}{z}`, `${n} x`, `${n}{c}{x}`]) {
    try {
      katex.renderToString(form, { throwOnError: true, strict: "ignore" });
      commands.push([n, form]);
      break;
    } catch {}
  }
}
console.log = log;
fs.writeFileSync(out, JSON.stringify({ katex: pkg.version, commands }, null, 1) + "\n");
console.log(`${commands.length} commands from KaTeX ${pkg.version}`);
