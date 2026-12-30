import { useState } from "react";
import type { Discarded, Stash } from "./api";
import { FileDiffs } from "./History";
import { ago, useText } from "./i18n";

interface ListProps {
  stashes: Stash[];
  picked: string | null;
  onPick: (sha: string) => void;
}

export function StashList({ stashes, picked, onPick }: ListProps) {
  const { t, language } = useText();
  return (
    <section className="change-list stash-list" aria-label={t("stash")}>
      <header>
        <h2>
          {t("stash")} <span className="quiet">{stashes.length}</span>
        </h2>
      </header>
      <ul>
        {stashes.map((s) => (
          <li key={s.sha} className={s.sha === picked ? "picked" : undefined}>
            <button className="file" aria-current={s.sha === picked} title={s.message} onClick={() => onPick(s.sha)}>
              <span className="file-name">{s.note}</span>
              <span className="file-dir">{s.branch}</span>
              <span className="when quiet">{ago(s.date, language)}</span>
            </button>
          </li>
        ))}
      </ul>
    </section>
  );
}

export function StashForm({ busy, onSave, onCancel }: { busy: boolean; onSave: (note: string) => void; onCancel: () => void }) {
  const { t } = useText();
  const [note, setNote] = useState("");
  return (
    <form
      className="stash-form"
      onSubmit={(e) => {
        e.preventDefault();
        if (!busy) onSave(note);
      }}
    >
      <p className="quiet">{t("stashHelp")}</p>
      <input
        autoFocus
        value={note}
        placeholder={t("stashNote")}
        aria-label={t("stashNote")}
        onChange={(e) => setNote(e.target.value)}
        onKeyDown={(e) => e.key === "Escape" && onCancel()}
      />
      <div className="actions">
        <button type="button" onClick={onCancel}>
          {t("cancel")}
        </button>
        <button className="primary" disabled={busy}>
          {t("stashAll")}
        </button>
      </div>
    </form>
  );
}

interface ViewProps {
  path: string;
  stash: Stash;
  busy: boolean;
  onApply: (remove: boolean) => void;
  onDrop: () => void;
}

export function StashView({ path, stash, busy, onApply, onDrop }: ViewProps) {
  const { t } = useText();
  return (
    <>
      <header className="change-head">
        <h2>{stash.note}</h2>
        <button className="link" disabled={busy} onClick={onDrop}>
          {t("delete")}
        </button>
        <button disabled={busy} onClick={() => onApply(false)}>
          {t("stashCopy")}
        </button>
        <button className="primary" disabled={busy} onClick={() => onApply(true)}>
          {t("stashBack")}
        </button>
      </header>
      <FileDiffs path={path} shas={stash.untracked ? [stash.sha, stash.untracked] : [stash.sha]} />
    </>
  );
}

interface DiscardedProps {
  entries: Discarded[];
  picked: string | null;
  onPick: (sha: string) => void;
}

export function DiscardedList({ entries, picked, onPick }: DiscardedProps) {
  const { t, language } = useText();
  return (
    <details className="change-list discarded-list">
      <summary>
        {t("discarded")} <span className="quiet">{entries.length}</span>
      </summary>
      <ul>
        {entries.map((d) => (
          <li key={d.sha} className={d.sha === picked ? "picked" : undefined}>
            <button className="file" aria-current={d.sha === picked} title={d.note} onClick={() => onPick(d.sha)}>
              <span className="file-name">{d.note}</span>
              <span className="when quiet">{ago(d.date, language)}</span>
            </button>
          </li>
        ))}
      </ul>
    </details>
  );
}

interface DiscardedViewProps {
  path: string;
  entry: Discarded;
  busy: boolean;
  onPutBack: () => void;
  onForget: () => void;
}

export function DiscardedView({ path, entry, busy, onPutBack, onForget }: DiscardedViewProps) {
  const { t } = useText();
  return (
    <>
      <header className="change-head">
        <h2>{entry.note}</h2>
        <button className="link" disabled={busy} onClick={onForget}>
          {t("delete")}
        </button>
        <button className="primary" disabled={busy} onClick={onPutBack}>
          {t("putBack")}
        </button>
      </header>
      <FileDiffs path={path} shas={[entry.sha]} />
    </>
  );
}
