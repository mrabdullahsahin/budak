import { useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Link, type Pull, type RequestContent, type RequestStart } from "./api";
import { useText } from "./i18n";
import { ErrorNote } from "./ui";

interface Props {
  path: string;
  link: Link;
  /** Changes whenever the repository was read again. */
  version: number;
  /** The local repository is in use. */
  busy: boolean;
  /** Something has to be finished before the current branch can be pushed. */
  unfinished: boolean;
  onPush: (branch: string) => Promise<void>;
  onCancel: () => void;
  onCreated: (pull: Pull) => void;
}

export function NewPull({ path, link, version, busy, unfinished, onPush, onCancel, onCreated }: Props) {
  const { t } = useText();
  const [start, setStart] = useState<RequestStart | null>(null);
  /** Null until the user chooses. */
  const [chosen, setChosen] = useState<{ source: string | null; target: string | null }>({ source: null, target: null });
  const [found, setFound] = useState<(RequestContent & { source: string; target: string }) | null>(null);
  // Null as long as the text comes from the commit.
  const [title, setTitle] = useState<string | null>(null);
  const [body, setBody] = useState<string | null>(null);
  const [draft, setDraft] = useState(false);
  /** What is on its way. Pushing reads the repository again, and the text must not change with it. */
  const [sent, setSent] = useState<{ title: string; body: string } | null>(null);
  const saving = sent !== null;
  const [error, setError] = useState<AppError | null>(null);
  /** Reading failed; goes away once it works. */
  const [unread, setUnread] = useState<AppError | null>(null);
  const [round, setRound] = useState(0);
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  useEffect(() => {
    let current = true;
    api.requestStart(path, link).then(
      (start) => current && (setStart(start), setUnread(null)),
      (e: unknown) => current && setUnread(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [path, link, version, round]);

  // A clone of a single branch does not know the others.
  const usual = start?.target && start.branches.includes(start.target) ? start.target : "";
  const target = chosen.target ?? usual;
  // On the main branch there is nothing to suggest.
  const source = chosen.source ?? (start?.source && start.source !== target ? start.source : "");
  // Stays while the same choice is read again, so the form never goes blank under the user.
  const content = found?.source === source && found.target === target ? found : null;
  useEffect(() => {
    if (!start || !source || !target || source === target) return;
    let current = true;
    api.requestContent(path, link, source, target).then(
      (content) => current && (setFound({ ...content, source, target }), setUnread(null)),
      (e: unknown) => current && setUnread(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [path, link, start, source, target]);

  const again = () => (setUnread(null), setRound((n) => n + 1));
  if (!start) {
    return (
      <div className="form">
        {unread ? <ErrorNote error={unread} onRetry={again} /> : <p className="quiet">{t("loading")}</p>}
        <div className="actions">
          <button type="button" onClick={onCancel}>
            {t("cancel")}
          </button>
        </div>
      </div>
    );
  }

  const isCurrent = start.branch !== null && source === start.source;
  const mustPush = isCurrent && (!start.published || start.unpushed > 0);
  const sources = [...new Set([...(start.source ? [start.source] : []), ...start.branches])];
  const shownTitle = sent?.title ?? title ?? content?.title ?? "";
  const shownBody = sent?.body ?? body ?? content?.body ?? "";
  const ready = shownTitle.trim() !== "" && content !== null && content.commits > 0 && (!mustPush || (!busy && !unfinished));

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!ready || saving) return;
    const text = { source, target, title: shownTitle.trim(), body: shownBody, draft };
    setSent({ title: shownTitle, body: shownBody });
    setError(null);
    try {
      if (mustPush) await onPush(start.branch!);
      const created = await api.createPull(link, text);
      if (alive.current) onCreated(created);
    } catch (e) {
      setError(asError(e));
      setSent(null);
    }
  };

  const pick = (label: string, value: string, options: string[], onPick: (name: string) => void) => (
    <label>
      {label}
      <select required disabled={saving} value={value} onChange={(e) => (setError(null), setUnread(null), onPick(e.target.value))}>
        {!options.includes(value) && <option value="">{t("chooseBranch")}</option>}
        {options.map((name) => (
          <option key={name}>{name}</option>
        ))}
      </select>
    </label>
  );
  const hint =
    source && source === target ? t("sameBranch")
    : !content ? null
    : content.commits === 0 ? t("nothingToRequest")
    : content.commits === 1 ? t("oneCommit")
    : t("manyCommits", { n: content.commits });

  return (
    <form className="form new-pull" onSubmit={(e) => void submit(e)}>
      <div className="from-to">
        {pick(t("fromBranch"), source, sources, (name) => setChosen({ ...chosen, source: name }))}
        {pick(t("toBranch"), target, start.branches, (name) => setChosen({ ...chosen, target: name }))}
      </div>
      <p className="quiet" role="status">
        {hint}
      </p>
      {unread && <ErrorNote error={unread} onRetry={again} />}
      <label>
        {t("title")}
        <input autoFocus required disabled={saving} value={shownTitle} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <label>
        {t("description")}
        <textarea rows={6} disabled={saving} value={shownBody} onChange={(e) => setBody(e.target.value)} />
      </label>
      <label className="check">
        <input type="checkbox" disabled={saving} checked={draft} onChange={(e) => setDraft(e.target.checked)} />
        {t("asDraft")}
      </label>
      {mustPush && (
        <p className="quiet">
          {!start.published ? t("notPublished", { name: source }) : start.unpushed === 1 ? t("oneUnpushed") : t("manyUnpushed", { n: start.unpushed })}
          {unfinished && ` ${t("err_unfinished")}`}
        </p>
      )}
      {error && <ErrorNote error={error} />}
      <div className="actions">
        <button type="button" disabled={saving} onClick={onCancel}>
          {t("cancel")}
        </button>
        <button className="primary" disabled={saving || !ready}>
          {t(mustPush ? "pushAndCreate" : "createPull")}
        </button>
      </div>
    </form>
  );
}
