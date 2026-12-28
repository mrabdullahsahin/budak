// Builds the website into site/dist. No packages needed: `node site/build.mjs`.
// SITE_URL changes the address, for example when the site moves to its own domain.
import { cpSync, mkdirSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";

const root = import.meta.dirname;
const out = join(root, "dist");
const site = (process.env.SITE_URL ?? "https://mrabdullahsahin.github.io/budak").replace(/\/$/, "");
const basePath = new URL(site).pathname.replace(/\/$/, "");
const repo = "https://github.com/mrabdullahsahin/budak";
const { version } = JSON.parse(readFileSync(join(root, "../package.json"), "utf8"));
const updated = "2026-12-28";

const text = {
  en: {
    skip: "Skip to content", menu: "Main", features: "Features", compare: "Compare", gitlab: "Self-hosted GitLab",
    download: "Download", source: "Source code", other: "Türkçe", privacy: "This site sets no cookies and collects no data.",
    license: "Free to use under PolyForm Shield", roadmap: "Roadmap", security: "Report a security problem", footer: "More",
    names: "Git, GitHub, GitLab and other product names belong to their owners. Budak is independent of them.",
  },
  tr: {
    skip: "İçeriğe geç", menu: "Ana menü", features: "Özellikler", compare: "Karşılaştırma", gitlab: "Kendi GitLab sunucun",
    download: "İndir", source: "Kaynak kodu", other: "English", privacy: "Bu site çerez kullanmaz, veri toplamaz.",
    license: "PolyForm Shield lisansıyla ücretsiz", roadmap: "Yol haritası", security: "Güvenlik açığı bildir", footer: "Diğer",
    names: "Git, GitHub, GitLab ve diğer ürün adları sahiplerine aittir. Budak onlardan bağımsızdır.",
  },
};

/** The same page in both languages. */
const pages = [
  { id: "home", en: "", tr: "tr/" },
  { id: "compare", en: "compare/", tr: "tr/karsilastirma/" },
  { id: "gitlab", en: "self-hosted-gitlab/", tr: "tr/kendi-gitlab-sunucun/" },
];
const pathOf = (id, lang) => pages.find((p) => p.id === id)[lang];
const escape = (s) => s.replace(/&/g, "&amp;").replace(/"/g, "&quot;").replace(/</g, "&lt;");

function write(path, content) {
  const file = join(out, path);
  mkdirSync(dirname(file), { recursive: true });
  writeFileSync(file, content);
}

function shot(lang, name, alt, eager) {
  const src = (theme, size = "") => `${basePath}/assets/${lang}-${theme}-${name}${size}.webp`;
  const set = (theme) => `${src(theme, "-1080")} 1080w, ${src(theme)} 2156w`;
  const sizes = "(min-width: 1240px) 1080px, (min-width: 641px) 90vw, 135vw";
  return `<picture class="shot">
<source media="(prefers-color-scheme: dark)" srcset="${set("dark")}" sizes="${sizes}">
<img src="${src("light", "-1080")}" srcset="${set("light")}" sizes="${sizes}" width="2156" height="1398" alt="${escape(alt)}" ${eager ? 'fetchpriority="high"' : 'loading="lazy" decoding="async"'}>
</picture>`;
}

function comparison(lang, short) {
  const { products, rows } = JSON.parse(readFileSync(join(root, "comparison.json"), "utf8"));
  const kept = short ? rows.filter((r) => r.short) : rows;
  const head = products.map((p) => `<th scope="col">${p}</th>`).join("");
  const body = kept
    .map((row) => {
      const cells = row.values.map((v) => {
        const [mark, label] = Array.isArray(v) ? [v[0], v[1][lang] ?? v[1]] : [v, null];
        const words = { yes: { en: "Yes", tr: "Var" }, no: { en: "No", tr: "Yok" }, "": { en: "Not listed", tr: "Belirtilmemiş" } };
        return `<td${mark ? ` class="${mark}"` : ' class="unknown"'}>${label ?? words[mark][lang]}</td>`;
      });
      return `<tr><th scope="row">${row.name[lang]}</th>${cells.join("")}</tr>`;
    })
    .join("\n");
  const caption = lang === "tr" ? "Budak ile diğer Git istemcileri" : "Budak and other Git clients";
  return `<div class="table" tabindex="0" role="region" aria-label="${caption}"><table>
<caption class="sr-only">${caption}</caption>
<thead><tr><td></td>${head}</tr></thead>
<tbody>
${body}
</tbody></table></div>`;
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
    downloadUrl: `${repo}/releases`,
    license: "https://polyformproject.org/licenses/shield/1.0.0",
    offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
    author: { "@type": "Person", name: "Abdullah Sahin", url: "https://github.com/mrabdullahsahin" },
  };
  const graph = page.id === "home" ? [app] : [
    { "@type": "TechArticle", headline: meta.title, description: meta.description, dateModified: updated, inLanguage: lang, url,
      author: app.author, about: { "@id": app["@id"] } },
    { "@type": "BreadcrumbList", itemListElement: [
      { "@type": "ListItem", position: 1, name: "Budak", item: `${site}/${pathOf("home", lang)}` },
      { "@type": "ListItem", position: 2, name: meta.title, item: url },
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
  const link = (id) => `${basePath}/${pathOf(id, lang)}`;
  const html = source
    .replace(/\{\{shot (\w+) "(.*?)"( eager)?\}\}/g, (_, name, alt, eager) => shot(lang, name, alt, eager))
    .replace(/\{\{comparison( short)?\}\}/g, (_, short) => comparison(lang, short))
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
<link rel="canonical" href="${url}">
<link rel="alternate" hreflang="en" href="${site}/${page.en}">
<link rel="alternate" hreflang="tr" href="${site}/${page.tr}">
<link rel="alternate" hreflang="x-default" href="${site}/${page.en}">
<link rel="icon" href="${basePath}/assets/icon.svg" type="image/svg+xml">
<link rel="preload" href="${basePath}/assets/familjen.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${basePath}/style.css">
<meta name="color-scheme" content="light dark">
<meta property="og:type" content="website">
<meta property="og:site_name" content="Budak">
<meta property="og:title" content="${escape(meta.title)}">
<meta property="og:description" content="${escape(meta.description)}">
<meta property="og:url" content="${url}">
<meta property="og:image" content="${site}/assets/og-${lang}.png">
<meta property="og:image:width" content="1200">
<meta property="og:image:height" content="630">
<meta property="og:locale" content="${lang === "tr" ? "tr_TR" : "en_US"}">
<meta name="twitter:card" content="summary_large_image">
<script type="application/ld+json">${structuredData(page, lang, meta, html, url)}</script>
</head>
<body>
<a class="skip" href="#content">${t.skip}</a>
<header class="top">
<a class="brand" href="${link("home")}"><img src="${basePath}/assets/icon.svg" width="28" height="28" alt="">Budak</a>
<nav aria-label="${t.menu}">
<a href="${link("compare")}"${current("compare")}>${t.compare}</a>
<a href="${link("gitlab")}"${current("gitlab")}>${t.gitlab}</a>
<a href="${repo}">GitHub</a>
<a href="${basePath}/${page[other]}" lang="${other}" hreflang="${other}">${t.other}</a>
</nav>
</header>
<main id="content" class="${page.id}">
${html}
</main>
<footer>
<nav aria-label="${t.footer}">
<a href="${repo}/releases">${t.download}</a>
<a href="${repo}">${t.source}</a>
<a href="${repo}/blob/main/ROADMAP.md">${t.roadmap}</a>
<a href="${repo}/blob/main/LICENSE.md">${t.license}</a>
<a href="${repo}/security">${t.security}</a>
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

rmSync(out, { recursive: true, force: true });
cpSync(join(root, "assets"), join(out, "assets"), { recursive: true });
write("style.css", readFileSync(join(root, "style.css"), "utf8").replaceAll("{{base}}", basePath));
cpSync(join(root, "site.js"), join(out, "site.js"));

const built = {};
for (const page of pages) for (const lang of ["en", "tr"]) built[`${lang}/${page.id}`] = render(page, lang);

const entries = pages.flatMap((page) =>
  ["en", "tr"].map(
    (lang) => `<url><loc>${site}/${page[lang]}</loc><lastmod>${updated}</lastmod>
<xhtml:link rel="alternate" hreflang="en" href="${site}/${page.en}"/><xhtml:link rel="alternate" hreflang="tr" href="${site}/${page.tr}"/></url>`,
  ),
);
write("sitemap.xml", `<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${entries.join("\n")}
</urlset>
`);
write("robots.txt", `User-agent: *\nAllow: /\n\nSitemap: ${site}/sitemap.xml\n`);
write("llms.txt", readFileSync(join(root, "llms.txt"), "utf8").replaceAll("{{site}}", site).replaceAll("{{repo}}", repo).replaceAll("{{version}}", version));
write("404.html", `<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><title>Page not found | Budak</title><meta name="robots" content="noindex"><link rel="icon" href="${basePath}/assets/icon.svg"><link rel="stylesheet" href="${basePath}/style.css"></head>
<body><main class="missing"><h1>This branch goes nowhere</h1><p>The page does not exist or has moved. <span lang="tr">Aradığın sayfa yok ya da taşındı.</span></p><p><a class="button" href="${basePath}/">Budak home page</a> <a href="${basePath}/tr/" lang="tr">Türkçe ana sayfa</a></p></main></body></html>
`);
const size = statSync(join(out, "index.html")).size;
console.log(`${Object.keys(built).length} pages for ${site} (home page ${Math.round(size / 1024)} KB)`);
