import { useCallback, useState } from "react";
import { api, type CheckState, type Link, type StateFilter } from "./api";
import { CheckIcon } from "./Checks";
import { ago, useText } from "./i18n";
import { PullDetail } from "./PullDetail";
import { PageFooter, StateTabs, usePages } from "./ui";

interface Props {
  link: Link;
  checks: Record<string, CheckState>;
  /** Something changed on the server, for example a request was merged. */
  onChange: () => void;
}

export function Pulls({ link, checks, onChange }: Props) {
  const { t, language } = useText();
  const [state, setState] = useState<StateFilter>("open");
  const pages = usePages(useCallback((page: number) => api.pulls(link, state, page), [link, state]));
  const [open, setOpen] = useState<number | null>(null);
  const sign = link.kind === "gitlab" ? "!" : "#";
  if (open !== null) {
    return (
      <PullDetail
        link={link}
        number={open}
        onBack={() => setOpen(null)}
        onChange={() => {
          void pages.reload();
          onChange();
        }}
      />
    );
  }
  return (
    <div className="pane">
      <div className="bar">
        <StateTabs value={state} onChange={setState} />
      </div>
      <ul className="rows">
        {pages.items.map((p) => (
          <li key={p.number}>
            <button onClick={() => setOpen(p.number)}>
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
              {checks[p.headSha] && <CheckIcon state={checks[p.headSha]!} />}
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
