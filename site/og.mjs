// Makes the preview images (1200 x 630) of the pages that have a `card`: `node site/og.mjs`. Needs Google Chrome.
import { execFileSync } from "node:child_process";
import { mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const chrome = process.env.CHROME ?? "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
const root = import.meta.dirname;
const data = (name, type) => `data:${type};base64,${readFileSync(join(root, "assets", name)).toString("base64")}`;
const font = (name) => `@font-face { font-family: Familjen; src: url("${data(name, "font/woff2")}"); font-weight: 400 700; ${name.includes("ext") ? "unicode-range: U+100-130, U+134-148, U+14A-151, U+154-17E;" : ""} }`;
const temp = mkdtempSync(join(tmpdir(), "budak-og-"));

/** Three facts on a branch that leaves the trunk, as in the logo. */
const card = (lang, title, facts) => `<!doctype html><html lang="${lang}"><meta charset="utf-8"><style>
${font("familjen.woff2")}
${font("familjen-ext.woff2")}
body { margin: 0; width: 1200px; height: 630px; overflow: hidden; position: relative; background: #0f1713; color: #e9f0e9; font-family: Familjen; }
svg { position: absolute; inset: 0; }
.brand { position: absolute; left: 114px; top: 54px; display: flex; align-items: center; gap: 17px; font-size: 33px; font-weight: 700; }
h1 { position: absolute; left: 113px; top: 126px; width: 1000px; margin: 0; font-size: 76px; line-height: 1.02; letter-spacing: -0.03em; font-weight: 600; text-wrap: balance; }
p { position: absolute; left: 218px; margin: 0; font-size: 33px; line-height: 40px; white-space: nowrap; }
</style>
<svg viewBox="0 0 1200 630" fill="none"><path d="M64 0V630" stroke="#4a5f50" stroke-width="5"/><path d="M64 310C64 370 170 350 170 410V630" stroke="#93c96f" stroke-width="8"/>
<circle cx="64" cy="164" r="12" fill="#93c96f"/><circle cx="64" cy="310" r="12" fill="#0f1713" stroke="#4a5f50" stroke-width="6"/>
${facts.map((_, i) => `<circle cx="170" cy="${420 + i * 66}" r="11" fill="#0f1713" stroke="#93c96f" stroke-width="6"/>`).join("")}</svg>
<div class="brand"><img src="${data("icon.svg", "image/svg+xml")}" width="44" height="44">Budak</div>
<h1>${title}</h1>
${facts.map((fact, i) => `<p style="top:${400 + i * 66}px">${fact}</p>`).join("\n")}`;

for (const lang of ["en", "tr"]) {
  for (const name of readdirSync(join(root, "pages", lang))) {
    const page = readFileSync(join(root, "pages", lang, name), "utf8");
    const { card: facts } = JSON.parse(page.match(/^<!--(.*?)-->/s)[1]);
    if (!facts) continue;
    const file = join(temp, "card.html");
    writeFileSync(file, card(lang, page.match(/<h1>(.*?)<\/h1>/s)[1], facts));
    const image = join(root, "assets", `og-${name.replace(".html", "")}-${lang}.png`);
    execFileSync(chrome, ["--headless", "--hide-scrollbars", "--force-device-scale-factor=1", "--window-size=1200,630", `--user-data-dir=${join(temp, "profile")}`, `--screenshot=${image}`, pathToFileURL(file).href], { stdio: "ignore", timeout: 30_000 });
    console.log(image);
  }
}
rmSync(temp, { recursive: true, force: true, maxRetries: 5 });
