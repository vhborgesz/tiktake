// Fails when a t("…") key used in src/ has no pt-BR translation in src/lib/i18n.pt.ts.
import { readFileSync, readdirSync, statSync } from "node:fs";
import { join } from "node:path";

const walk = (d) => readdirSync(d).flatMap((f) => (statSync(join(d, f)).isDirectory() ? walk(join(d, f)) : [join(d, f)]));
const files = walk("src").filter((f) => /\.(tsx?|mts)$/.test(f) && !f.endsWith("i18n.pt.ts"));
const keys = new Set();
const lit = String.raw`"((?:[^"\\]|\\.)*)"`;
for (const f of files) {
  const src = readFileSync(f, "utf8");
  for (const m of src.matchAll(new RegExp(String.raw`\bt\(\s*` + lit, "g"))) keys.add(JSON.parse(`"${m[1]}"`));
  // t({ a: "x", b: "y" }[k]) — object-literal lookups
  for (const m of src.matchAll(/\bt\(\{([^}]*)\}\[/g)) for (const v of m[1].matchAll(new RegExp(":\\s*" + lit, "g"))) keys.add(JSON.parse(`"${v[1]}"`));
}
// keys passed indirectly (stage names, keyed labels)
const i18n = readFileSync("src/lib/i18n.ts", "utf8");
for (const block of ["SCORE_LABELS", "CATEGORY_LABELS"]) {
  const b = i18n.slice(i18n.indexOf(block), i18n.indexOf("};", i18n.indexOf(block)));
  for (const v of b.matchAll(new RegExp(":\\s*" + lit, "g"))) keys.add(JSON.parse(`"${v[1]}"`));
}
const store = readFileSync("src/lib/store.tsx", "utf8");
const st = store.slice(store.indexOf("STAGES"), store.indexOf("];", store.indexOf("STAGES")));
for (const v of st.matchAll(new RegExp(lit, "g"))) keys.add(JSON.parse(`"${v[1]}"`));
const app = readFileSync("src/App.tsx", "utf8");
const nav = app.slice(app.indexOf("const NAV"), app.indexOf("];", app.indexOf("const NAV")));
for (const v of nav.matchAll(new RegExp("label:\\s*" + lit, "g"))) keys.add(JSON.parse(`"${v[1]}"`));
const fmt = readFileSync("src/lib/format.ts", "utf8");
const pf = fmt.slice(fmt.indexOf("PLATFORMS"), fmt.indexOf("};", fmt.indexOf("PLATFORMS")));
for (const v of pf.matchAll(new RegExp(":\\s*" + lit, "g"))) keys.add(JSON.parse(`"${v[1]}"`));

const pt = readFileSync("src/lib/i18n.pt.ts", "utf8");
const have = new Set([...pt.matchAll(new RegExp("^\\s*" + lit + ":", "gm"))].map((m) => JSON.parse(`"${m[1]}"`)));
const missing = [...keys].filter((k) => !have.has(k));
const unused = [...have].filter((k) => !keys.has(k));
if (unused.length) console.warn(`i18n: ${unused.length} unused pt-BR entr${unused.length === 1 ? "y" : "ies"}:\n  ` + unused.join("\n  "));
if (missing.length) {
  console.error(`i18n: ${missing.length} key(s) without pt-BR translation:\n` + missing.map((k) => "  " + JSON.stringify(k)).join("\n"));
  process.exit(1);
}
console.log(`i18n: ${keys.size} keys, all translated`);
