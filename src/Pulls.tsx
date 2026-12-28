import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useState } from "react";
import { api, type Link, type StateFilter } from "./api";
import { ago, useText } from "./i18n";
import { PageFooter, StateTabs, usePages } from "./ui";

export function Pulls({ link }: { link: Link }) {
  const { t, language } = useText();
  const [state, setState] = useState<StateFilter>("open");
  const pages = usePages(useCallback((page: number) => api.pulls(link, state, page), [link, state]));
  const sign = link.kind === "gitlab" ? "!" : "#";
  return (
    <div className="pane">
      <div className="bar">
        <StateTabs value={state} onChange={setState} />
      </div>
      <ul className="rows">
        {pages.items.map((p) => (
          <li key={p.number}>
            <button onClick={() => void openUrl(p.url)} title={t("openInBrowser")}>
              <span className="number">
                {sign}
                {p.number}
              </span>
              <span className="grow">
                {p.title}
                <span className="branches">
                  {p.source} → {p.target}
                </span>
              </span>
              {(p.draft || p.state !== "open") && (
                <span className={`state state-${p.state}`}>{t(p.state === "open" ? "draft" : p.state)}</span>
              )}
              <span className="quiet">{p.author}</span>
              <span className="quiet when">{ago(p.updatedAt, language)}</span>
            </button>
          </li>
        ))}
      </ul>
      <PageFooter pages={pages as never} empty={t("noPulls")} />
    </div>
  );
}
