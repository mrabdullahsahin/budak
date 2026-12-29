import { useCallback, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { api, type CheckState, type Link, type PullDetail as Detail, type StateFilter } from "./api";
import { CheckIcon } from "./Checks";
import { ago, useText } from "./i18n";
import { NewPull } from "./NewPull";
import { PullDetail } from "./PullDetail";
import { PageFooter, StateTabs, usePages } from "./ui";

interface Props {
  path: string;
  version: number;
  link: Link;
  /** The local repository is in use. */
  busy: boolean;
  /** A merge or the like keeps the current branch from being pushed or left. */
  unfinished: boolean;
  onPush: (branch: string) => Promise<void>;
  /** Switches to the branch of a request and resolves to its name. */
  onTake: (pull: Detail, stash: boolean) => Promise<string>;
  checks: Record<string, CheckState>;
  /** Something changed on the server, for example a request was merged. */
  onChange: () => void;
}

export function Pulls({ path, version, link, busy, unfinished, checks, onPush, onTake, onChange }: Props) {
  const { t, language } = useText();
  const [state, setState] = useState<StateFilter>("open");
  const pages = usePages(useCallback((page: number) => api.pulls(link, state, page), [link, state]));
  const [open, setOpen] = useState<number | null>(null);
  const [creating, setCreating] = useState(false);
  const sign = link.kind === "gitlab" ? "!" : "#";
  const add = useRef<HTMLButtonElement>(null);
  const reading = useRef(open);
  reading.current = open;
  const detail = open !== null && (
    <PullDetail
      key={open}
      link={link}
      number={open}
      busy={busy || unfinished}
      onTake={onTake}
      onBack={() => setOpen(null)}
      onChange={() => {
        void pages.reload();
        onChange();
      }}
    />
  );
  return (
    <>
    {detail}
    {/* Stays in place, so that a request that is being written or sent is not lost. */}
    <div className="pane" hidden={open !== null}>
      <div className="bar">
        <StateTabs value={state} onChange={setState} />
        <button ref={add} className="primary" disabled={creating} onClick={() => setCreating(true)}>
          {t("newPull")}
        </button>
      </div>
      {creating && (
        <NewPull
          path={path}
          link={link}
          version={version}
          busy={busy}
          unfinished={unfinished}
          onPush={onPush}
          onCancel={() => {
            flushSync(() => setCreating(false));
            add.current?.focus();
          }}
          onCreated={(created) => {
            setCreating(false);
            // Whoever went on reading another request stays there.
            if (reading.current === null) setOpen(created.number);
            void pages.reload();
            onChange();
          }}
        />
      )}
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
    </>
  );
}
