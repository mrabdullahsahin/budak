# Website

`make site` builds the pages into `site/dist` and opens them at http://localhost:4000/budak/. The *Website* workflow publishes them to GitHub Pages when `site/` changes on `main`.

- `pages/en`, `pages/tr`: the text of each page. Change both languages together.
- `pages/*/download.html`: the files come from the latest published GitHub release, which the workflow passes in `RELEASE`. Without it the page says that the version is being prepared. The file names are set in `.github/workflows/release.yml`.
- `comparison.json`: the comparison table. Check the sources named on the page before changing it, and update the dates in `build.mjs` and on every comparison page.
- `pages/*/gitkraken.html` and the like: Budak beside one product. The table comes from `comparison.json`; the text repeats some of its facts, so change both.
- `og.mjs`: makes the preview image of every page with a `card` in its first line. Run `node site/og.mjs` after changing a card or its heading. It needs Google Chrome; `CHROME` sets another path.
- `demo/`: the app's own interface with sample data in place of the Rust side. The home page offers it on wide screens. When a command is added to `src/api.ts`, answer it in `demo/main.ts`.
- `assets/brand`: logo files, also packed into the press kit.
- `build.mjs`: header, footer, metadata, sitemaps, robots.txt and llms.txt. Set `SITE_URL` to build for another address.

The pronunciation was generated with [Supertonic 3](https://huggingface.co/Supertone/supertonic-3). The typeface is [Familjen Grotesk](https://github.com/Familjen-Sthlm/Familjen-Grotesk) under the [Open Font License](assets/familjen-OFL.txt).
