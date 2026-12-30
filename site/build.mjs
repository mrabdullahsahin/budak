// Builds the website into site/dist: `npm run site`. That also builds the demo, which is the app itself.
// SITE_URL changes the address, for example when the site moves to its own domain.
import { cpSync, existsSync, mkdirSync, readdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { crc32 } from "node:zlib";

const root = import.meta.dirname;
const out = join(root, "dist");
mkdirSync(out, { recursive: true });
const site = (process.env.SITE_URL ?? "https://mrabdullahsahin.github.io/budak").replace(/\/$/, "");
const basePath = new URL(site).pathname.replace(/\/$/, "");
const repo = "https://github.com/mrabdullahsahin/budak";
const { version } = JSON.parse(readFileSync(join(root, "../package.json"), "utf8"));
/** The latest published version as `{ tag, files: [{ name, size }] }`, or null before the first one. */
const release = process.env.RELEASE ? JSON.parse(process.env.RELEASE) : null;
/** When the text of a page last changed. A page can name its own day. */
const updated = "2026-12-29";

const text = {
  en: {
    skip: "Skip to content", menu: "Main", features: "Features", compare: "Compare", gitlab: "Self-hosted GitLab",
    changelog: "Changelog", brand: "Brand", press: "Press", privacyPage: "Privacy",
    demo: "Try it in this page", demoTitle: "Budak with sample data",
    download: "Download", source: "Source code", other: "Türkçe",
    downloadBudak: "Download Budak", downloadFor: { windows: "Download for Windows", macos: "Download for macOS" },
    getFile: { exe: "Download for Windows", dmg: "Download for macOS", AppImage: "Download AppImage", deb: "Download .deb", rpm: "Download .rpm" },
    soon: "Not published yet", notice: "Version {v} is being prepared, and the files will appear here once it is published. Until then you can <a href=\"{repo}#build-from-source\">build Budak from source</a>.",
    latest: "The latest version is {v}.", started: "Your download has started. If it did not, press the button again.", privacy: "This site sets no cookies and collects no data.",
    license: "Free to use under PolyForm Shield", roadmap: "Roadmap", security: "Report a security problem", footer: "More",
    names: "Git, GitHub, GitLab and other product names belong to their owners. Budak is independent of them.",
  },
  tr: {
    skip: "İçeriğe geç", menu: "Ana menü", features: "Özellikler", compare: "Karşılaştırma", gitlab: "Kendi GitLab sunucun",
    changelog: "Sürüm notları", brand: "Marka", press: "Basın", privacyPage: "Gizlilik",
    demo: "Bu sayfada dene", demoTitle: "Örnek verilerle Budak",
    download: "İndir", source: "Kaynak kodu", other: "English",
    downloadBudak: "Budak'ı indir", downloadFor: { windows: "Windows için indir", macos: "macOS için indir" },
    getFile: { exe: "Windows için indir", dmg: "macOS için indir", AppImage: "AppImage indir", deb: ".deb indir", rpm: ".rpm indir" },
    soon: "Henüz yayınlanmadı", notice: "{v} sürümü hazırlanıyor; yayınlanınca dosyalar burada görünecek. O zamana kadar <a href=\"{repo}#build-from-source\">kaynak koddan derleyebilirsin</a>.",
    latest: "En son sürüm {v}.", started: "İndirme başladı. Başlamadıysa düğmeye tekrar bas.", privacy: "Bu site çerez kullanmaz, veri toplamaz.",
    license: "PolyForm Shield lisansıyla ücretsiz", roadmap: "Yol haritası", security: "Güvenlik açığı bildir", footer: "Diğer",
    names: "Git, GitHub, GitLab ve diğer ürün adları sahiplerine aittir. Budak onlardan bağımsızdır.",
  },
};

/** The same page in both languages. */
const pages = [
  { id: "home", en: "", tr: "tr/" },
  { id: "download", en: "download/", tr: "tr/indir/" },
  { id: "compare", updated: "2026-12-30", en: "compare/", tr: "tr/karsilastirma/" },
  // One page for each product in comparison.json; `rival` is its column there.
  { id: "gitkraken", rival: 1, updated: "2026-12-30", en: "compare/gitkraken/", tr: "tr/karsilastirma/gitkraken/" },
  { id: "smartgit", rival: 2, updated: "2026-12-30", en: "compare/smartgit/", tr: "tr/karsilastirma/smartgit/" },
  { id: "fork", rival: 3, updated: "2026-12-30", en: "compare/fork/", tr: "tr/karsilastirma/fork/" },
  { id: "githubdesktop", rival: 4, updated: "2026-12-30", en: "compare/github-desktop/", tr: "tr/karsilastirma/github-desktop/" },
  { id: "sourcegit", rival: 5, updated: "2026-12-30", en: "compare/sourcegit/", tr: "tr/karsilastirma/sourcegit/" },
  { id: "gitlab", en: "self-hosted-gitlab/", tr: "tr/kendi-gitlab-sunucun/" },
  { id: "changelog", en: "changelog/", tr: "tr/surum-notlari/" },
  { id: "brand", en: "brand/", tr: "tr/marka/" },
  { id: "press", en: "press/", tr: "tr/basin/" },
  { id: "privacy", en: "privacy/", tr: "tr/gizlilik/" },
];
const pathOf = (id, lang) => pages.find((p) => p.id === id)[lang];
const escape = (s) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");

function write(path, content) {
  const file = join(out, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, content);
}

/** Pixel size of each screenshot. They are taken at double density. */
const shots = { history: [2480, 1520], repos: [560, 752], graph: [1400, 744], issues: [1920, 652], changes: [1920, 800], branches: [1920, 800], review: [1920, 800], projects: [1920, 620], conflict: [1920, 1200], edit: [1920, 512], account: [1076, 582] };

function shot(lang, name, alt) {
  const hero = name === "history";
  const [width, height] = shots[name];
  const src = (theme, size = "") => `${basePath}/assets/${lang}-${theme}-${name}${size}.webp`;
  const set = (theme) => (hero ? `${src(theme, "-1240")} 1240w, ${src(theme)} 2480w` : src(theme));
  const sizes = hero ? ' sizes="(min-width: 1400px) 1240px, (min-width: 641px) 90vw, 150vw"' : "";
  const picture = `<picture>
<source media="(prefers-color-scheme: dark)" srcset="${set("dark")}"${sizes}>
<img src="${src("light", hero ? "-1240" : "")}"${hero ? ` srcset="${set("light")}"${sizes}` : ""} width="${width / 2}" height="${height / 2}" alt="${escape(alt)}" ${hero ? 'fetchpriority="high"' : 'loading="lazy" decoding="async"'}>
</picture>`;
  if (!hero) return `<div class="shot ${name}">${picture}</div>`;
  const t = text[lang];
  return `<div class="shot window" data-demo="${basePath}/demo/?lang=${lang}" data-title="${t.demoTitle}">${picture}
<button type="button" class="button try" hidden>${t.demo}</button></div>`;
}

const { products, rows } = JSON.parse(readFileSync(join(root, "comparison.json"), "utf8"));
const rivals = pages.filter((p) => p.rival);
const rivalLinks = (lang, but) => rivals.filter((p) => p !== but).map((p) => `<a href="${basePath}/${p[lang]}">${products[p.rival]}</a>`).join(", ");

/** The whole table, its most important rows (`which` is "short"), or Budak beside one product (`which` is its page). */
function comparison(lang, which) {
  const kept = which === "short" ? rows.filter((r) => r.short) : rows;
  const page = rivals.find((p) => p.id === which);
  if (which && which !== "short" && !page) throw new Error(`Unknown comparison ${which}`);
  const shown = (_, i) => !page || i === 0 || i === page.rival;
  const title = (name, i) => {
    const own = !page && rivals.find((p) => p.rival === i);
    return own ? `<a href="${basePath}/${own[lang]}">${name}</a>` : name;
  };
  const head = products.map((p, i) => `<th scope="col">${title(p, i)}</th>`).filter(shown).join("");
  const body = kept
    .map((row) => {
      const cells = row.values.filter(shown).map((v) => {
        const [mark, label] = Array.isArray(v) ? [v[0], v[1][lang] ?? v[1]] : [v, null];
        const words = { yes: { en: "Yes", tr: "Var" }, no: { en: "No", tr: "Yok" }, "": { en: "Not listed", tr: "Belirtilmemiş" } };
        return `<td${mark ? ` class="${mark}"` : ' class="unknown"'}>${label ?? words[mark][lang]}</td>`;
      });
      return `<tr><th scope="row">${row.name[lang]}</th>${cells.join("")}</tr>`;
    })
    .join("\n");
  const caption = page ? `Budak ${lang === "tr" ? "ve" : "and"} ${products[page.rival]}` : lang === "tr" ? "Budak ile diğer Git istemcileri" : "Budak and other Git clients";
  return `<div class="table" tabindex="0" role="region" aria-label="${caption}"><table>
<caption class="sr-only">${caption}</caption>
<thead><tr><td></td>${head}</tr></thead>
<tbody>
${body}
</tbody></table></div>`;
}

const files = { windows: ["exe"], macos: ["dmg"], linux: ["AppImage", "deb", "rpm"] };
const systems = { windows: "Windows", macos: "macOS", linux: "Linux" };

/** Download buttons of one system. The names must match .github/workflows/release.yml. */
function downloads(lang, system) {
  const t = text[lang];
  if (!release) return `<p class="note">${t.soon}</p>`;
  const buttons = files[system].map((ext) => {
    const name = `Budak-${systems[system]}.${ext}`;
    const file = release.files.find((f) => f.name === name);
    if (!file) throw new Error(`${name} is missing from release ${release.tag}`);
    const size = (file.size / 1e6).toLocaleString(lang, { maximumFractionDigits: file.size < 1e7 ? 1 : 0 });
    // This address always leads to the newest published version.
    return `<a class="button${system === "linux" ? " outline" : ""}" href="${repo}/releases/latest/download/${name}">${t.getFile[ext]} <small>${size} MB</small></a>`;
  });
  return `<p class="actions">${buttons.join("\n")}</p>
<p class="started" role="status" data-text="${t.started}"></p>`;
}

/** Leads to the download page. site.js names the visitor's system on it and starts the right file there. */
function downloadButton(lang) {
  const t = text[lang];
  const labels = release ? ` data-windows="${t.downloadFor.windows}" data-macos="${t.downloadFor.macos}"` : "";
  return `<a class="button" href="${basePath}/${pathOf("download", lang)}"${labels}>${t.downloadBudak}</a>`;
}

function structuredData(page, lang, meta, html, url) {
  const app = {
    "@type": "SoftwareApplication",
    "@id": `${site}/#app`,
    name: "Budak",
    description: meta.description,
    applicationCategory: "DeveloperApplication",
    operatingSystem: "Windows 10, macOS 11, Linux",
    softwareVersion: version,
    url: `${site}/`,
    image: `${site}/assets/brand/budak-icon.png`,
    screenshot: `${site}/assets/${lang}-light-history.webp`,
    downloadUrl: `${site}/${pathOf("download", lang)}`,
    license: "https://polyformproject.org/licenses/shield/1.0.0",
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
    author: { "@type": "Person", name: "Abdullah Sahin", url: "https://github.com/mrabdullahsahin" },
  };
  const graph = page.id === "home" ? [app] : [
    { "@type": page.id === "gitlab" || page.id === "compare" || page.rival ? "TechArticle" : "WebPage", headline: meta.title, description: meta.description, image: meta.image, dateModified: page.updated ?? updated, inLanguage: lang, url,
      author: app.author, about: page.rival ? [{ "@id": app["@id"] }, { "@type": "SoftwareApplication", name: products[page.rival] }] : { "@id": app["@id"] } },
    { "@type": "BreadcrumbList", itemListElement: [
      { "@type": "ListItem", position: 1, name: "Budak", item: `${site}/${pathOf("home", lang)}` },
      ...(page.rival ? [{ "@type": "ListItem", position: 2, name: text[lang].compare, item: `${site}/${pathOf("compare", lang)}` }] : []),
      { "@type": "ListItem", position: page.rival ? 3 : 2, name: page.rival ? products[page.rival] : meta.title, item: url },
    ] },
  ];
  const questions = [...html.matchAll(/<summary>(.*?)<\/summary>\s*<p>(.*?)<\/p>/gs)];
  if (questions.length) {
    graph.push({ "@type": "FAQPage", mainEntity: questions.map(([, q, a]) => ({
      "@type": "Question", name: q, acceptedAnswer: { "@type": "Answer", text: a.replace(/<[^>]+>/g, "") } })) });
  }
  return JSON.stringify({ "@context": "https://schema.org", "@graph": graph }).replace(/</g, "\\u003c");
}

function render(page, lang) {
  const t = text[lang];
  const other = lang === "en" ? "tr" : "en";
  const raw = readFileSync(join(root, "pages", lang, `${page.id}.html`), "utf8");
  const [, json, source] = raw.match(/^<!--(.*?)-->\n(.*)$/s);
  const meta = JSON.parse(json);
  const url = `${site}/${page[lang]}`;
  // Pages with a `card` have a preview image of their own, made by og.mjs.
  const image = meta.card ? `og-${page.id}-${lang}.png` : `og-${lang}.png`;
  if (!existsSync(join(root, "assets", image))) throw new Error(`${image} is missing: run node site/og.mjs`);
  meta.image = `${site}/assets/${image}`;
  const link = (id) => `${basePath}/${pathOf(id, lang)}`;
  const html = source
    .replace(/\{\{shot (\w+) "(.*?)"\}\}/g, (_, name, alt) => shot(lang, name, alt))
    .replace(/\{\{comparison(?: (\w+))?\}\}/g, (_, which) => comparison(lang, which))
    .replaceAll("{{others}}", rivalLinks(lang, page))
    .replace(/\{\{downloads (\w+)\}\}/g, (_, system) => downloads(lang, system))
    .replaceAll("{{download button}}", downloadButton(lang))
    .replaceAll("{{release}}", (release ? t.latest : t.notice).replace("{v}", release?.tag.replace(/^v/, "") ?? version).replace("{repo}", repo))
    .replace(/\{\{link (\w+)\}\}/g, (_, id) => link(id))
    .replaceAll("{{repo}}", repo)
    .replaceAll("{{base}}", basePath);
  if (html.includes("{{")) throw new Error(`Unknown placeholder in ${lang}/${page.id}`);
  const current = (id) => (page.id === id ? ' aria-current="page"' : "");
  write(
    `${page[lang]}index.html`,
    `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>${escape(meta.title)}</title>
<meta name="description" content="${escape(meta.description)}">
<meta name="robots" content="max-image-preview:large">
<link rel="canonical" href="${url}">
<link rel="alternate" hreflang="en" href="${site}/${page.en}">
<link rel="alternate" hreflang="tr" href="${site}/${page.tr}">
<link rel="alternate" hreflang="x-default" href="${site}/${page.en}">
<link rel="icon" href="${basePath}/assets/icon.svg" type="image/svg+xml">
<link rel="apple-touch-icon" href="${basePath}/assets/touch-icon.png">
<link rel="preload" href="${basePath}/assets/familjen.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${basePath}/style.css">
<meta name="color-scheme" content="light dark">
<meta name="theme-color" media="(prefers-color-scheme: light)" content="#f7fbf7">
<meta name="theme-color" media="(prefers-color-scheme: dark)" content="#101815">
<meta property="og:type" content="${page.id === "home" ? "website" : "article"}">
<meta property="og:site_name" content="Budak">
<meta property="og:title" content="${escape(meta.title)}">
<meta property="og:description" content="${escape(meta.description)}">
<meta property="og:url" content="${url}">
<meta property="og:image" content="${meta.image}">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:image:alt" content="${escape(meta.card ? `Budak. ${meta.card.join(". ")}.` : meta.title)}">
<meta property="og:locale" content="${lang === "tr" ? "tr_TR" : "en_US"}">
<meta property="og:locale:alternate" content="${lang === "tr" ? "en_US" : "tr_TR"}">
<meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">${structuredData(page, lang, meta, html, url)}</script>
</head>
<body>
<a class="skip" href="#content">${t.skip}</a>
<header class="top">
<a class="home-link" href="${link("home")}"><img src="${basePath}/assets/icon.svg" width="28" height="28" alt="">Budak</a>
<nav aria-label="${t.menu}">
<a href="${link("download")}"${current("download")}>${t.download}</a>
<a href="${link("compare")}"${current("compare")}>${t.compare}</a>
<a href="${link("gitlab")}"${current("gitlab")}>${t.gitlab}</a>
<a href="${link("changelog")}"${current("changelog")}>${t.changelog}</a>
<a href="${repo}">GitHub</a>
<a href="${basePath}/${page[other]}" lang="${other}" hreflang="${other}">${t.other}</a>
</nav>
</header>
<main id="content" class="${page.rival ? "versus" : page.id}">
${html}
</main>
<footer>
<nav aria-label="${t.footer}">
<a href="${link("download")}"${current("download")}>${t.download}</a>
<a href="${repo}">${t.source}</a>
<a href="${repo}/blob/main/ROADMAP.md">${t.roadmap}</a>
<a href="${repo}/blob/main/LICENSE.md">${t.license}</a>
<a href="${repo}/security">${t.security}</a>
<a href="${link("privacy")}"${current("privacy")}>${t.privacyPage}</a>
<a href="${link("brand")}"${current("brand")}>${t.brand}</a>
<a href="${link("press")}"${current("press")}>${t.press}</a>
</nav>
<p>${t.privacy} ${t.names}</p>
</footer>
<script src="${basePath}/site.js" defer></script>
</body>
</html>
`,
  );
  return { url, meta };
}

/** An uncompressed zip file; the images inside are compressed already. */
function zip(files) {
  const parts = [];
  const directory = [];
  let offset = 0;
  for (const [name, data] of files) {
    const title = Buffer.from(name);
    const fields = Buffer.alloc(26);
    fields.writeUInt16LE(20, 0);
    fields.writeUInt16LE(0x21, 8); // 1 January 1980, so builds are identical
    fields.writeUInt32LE(crc32(data), 10);
    fields.writeUInt32LE(data.length, 14);
    fields.writeUInt32LE(data.length, 18);
    fields.writeUInt16LE(title.length, 22);
    const tail = Buffer.alloc(14);
    tail.writeUInt32LE(offset, 10);
    directory.push(Buffer.from("PK\x01\x02\x14\x00", "latin1"), fields, tail, title);
    parts.push(Buffer.from("PK\x03\x04", "latin1"), fields, title, data);
    offset += 4 + fields.length + title.length + data.length;
  }
  const index = Buffer.concat(directory);
  const end = Buffer.alloc(22);
  end.write("PK\x05\x06", 0, "latin1");
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(index.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...parts, index, end]);
}

for (const page of readdirSync(out, { withFileTypes: true, recursive: false }).filter((e) => e.name !== "demo")) {
  rmSync(join(out, page.name), { recursive: true });
}
cpSync(join(root, "assets"), join(out, "assets"), { recursive: true });
write("style.css", readFileSync(join(root, "style.css"), "utf8").replaceAll("{{base}}", basePath));
cpSync(join(root, "site.js"), join(out, "site.js"));

const built = {};
for (const page of pages) for (const lang of ["en", "tr"]) built[`${lang}/${page.id}`] = render(page, lang);

for (const lang of ["en", "tr"]) {
  if (!readFileSync(join(root, "pages", lang, "changelog.html"), "utf8").includes(`<h2>${version}</h2>`)) {
    throw new Error(`Version ${version} is missing from site/pages/${lang}/changelog.html`);
  }
}

const read = (path) => readFileSync(join(root, "assets", path));
write("assets/budak-press-kit.zip", zip([
  ...readdirSync(join(root, "assets/brand")).map((f) => [`budak/logo/${f}`, read(`brand/${f}`)]),
  ...["en", "tr"].flatMap((l) => ["light", "dark"].flatMap((t) => ["history", "projects", "issues"].map((n) =>
    [`budak/screenshots/${l}-${t}-${n}.webp`, read(`${l}-${t}-${n}.webp`)]))),
]));

const entries = pages.flatMap((page) =>
  ["en", "tr"].map(
    (lang) => `<url><loc>${site}/${page[lang]}</loc><lastmod>${page.updated ?? updated}</lastmod>
<xhtml:link rel="alternate" hreflang="en" href="${site}/${page.en}"/><xhtml:link rel="alternate" hreflang="tr" href="${site}/${page.tr}"/><xhtml:link rel="alternate" hreflang="x-default" href="${site}/${page.en}"/></url>`,
  ),
);
write("sitemap.xml", `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${entries.join("\n")}
</urlset>
`);
write("sitemap.txt", pages.flatMap((page) => [page.en, page.tr]).map((path) => `${site}/${path}\n`).join(""));
write("robots.txt", `User-agent: *\nAllow: /\n\nSitemap: ${site}/sitemap.xml\n`);
write("llms.txt", readFileSync(join(root, "llms.txt"), "utf8").replaceAll("{{site}}", site).replaceAll("{{repo}}", repo).replaceAll("{{version}}", version));
write("404.html", `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Page not found | Budak</title><meta name="robots" content="noindex"><link rel="icon" href="${basePath}/assets/icon.svg"><link rel="stylesheet" href="${basePath}/style.css"></head>
<body><main class="missing"><h1>This branch goes nowhere</h1><p>The page does not exist or has moved. <span lang="tr">Aradığın sayfa yok ya da taşındı.</span></p><p><a class="button" href="${basePath}/">Budak home page</a> <a href="${basePath}/tr/" lang="tr">Türkçe ana sayfa</a></p></main></body></html>
`);
const size = statSync(join(out, "index.html")).size;
console.log(`${Object.keys(built).length} pages for ${site} (home page ${Math.round(size / 1024)} KB)`);
