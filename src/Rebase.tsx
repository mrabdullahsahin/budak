import { useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type OwnCommit, type PlanStep } from "./api";
import { ago, type Key, useText } from "./i18n";
import { messageOf, move, problem, type Row, target, toPlan, toRows } from "./plan";
import { ErrorNote, Icon } from "./ui";

interface Props {
  path: string;
  version: number;
  busy: boolean;
  onApply: (plan: PlanStep[]) => void;
  onClose: () => void;
}

const WHAT: Record<Row["what"], Key> = { keep: "keepCommit", combine: "combineCommit", drop: "dropCommit" };

/** Changes order, messages and number of the commits that are only on this computer. */
export function Rebase({ path, version, busy, onApply, onClose }: Props) {
  const { t, language } = useText();
  const [commits, setCommits] = useState<OwnCommit[] | null>(null);
  const [rows, setRows] = useState<Row[]>([]);
  const [error, setError] = useState<AppError | null>(null);
  const [writing, setWriting] = useState<string | null>(null);
  const [dragged, setDragged] = useState<string | null>(null);
  const list = useRef<HTMLUListElement>(null);
  /** Moving a row in the page takes the focus away from it. */
  const moved = useRef<string | null>(null);
  const shown = useRef<string | null>(null);

  useEffect(() => {
    let current = true;
    api.ownCommits(path).then(
      (found) => {
        if (!current) return;
        // Keep what the user has arranged unless the commits themselves are others now.
        const key = found.map((c) => c.sha).join();
        if (key === shown.current) return;
        shown.current = key;
        setCommits(found);
        setRows(toRows(found));
      },
      (e: unknown) => current && setError(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [path, version]);

  const update = (sha: string, change: Partial<Row>) =>
    setRows((old) => old.map((r) => (r.commit.sha === sha ? { ...r, ...change } : r)));
  const step = (sha: string, by: number) => {
    moved.current = sha;
    setRows((old) => {
      const at = old.findIndex((r) => r.commit.sha === sha);
      return move(old, at, at + by);
    });
  };
  useEffect(() => {
    const at = rows.findIndex((r) => r.commit.sha === moved.current);
    list.current?.children[at]?.querySelector<HTMLElement>(".grip")?.focus();
    moved.current = null;
  }, [rows]);

  /** Moves the dragged row to the place under the pointer. */
  const drag = (e: PointerEvent) => {
    if (!dragged || !list.current) return;
    const items = [...list.current.children];
    const from = rows.findIndex((r) => r.commit.sha === dragged);
    const to = items.findIndex((item) => {
      const box = item.getBoundingClientRect();
      return e.clientY < box.bottom;
    });
    const at = to === -1 ? items.length - 1 : to;
    if (at === from) return;
    // A tall row would jump back and forth if it moved before the pointer has passed the middle.
    const box = items[at]!.getBoundingClientRect();
    const middle = box.top + box.height / 2;
    if (at > from ? e.clientY > middle : e.clientY < middle) setRows((old) => move(old, from, at));
  };

  const follow = useRef(drag);
  follow.current = drag;
  // On the window, so that leaving the list does not end it halfway.
  useEffect(() => {
    if (!dragged) return;
    const onMove = (e: PointerEvent) => follow.current(e);
    const onEnd = () => setDragged(null);
    window.addEventListener("pointermove", onMove);
    window.addEventListener("pointerup", onEnd);
    window.addEventListener("pointercancel", onEnd);
    return () => {
      window.removeEventListener("pointermove", onMove);
      window.removeEventListener("pointerup", onEnd);
      window.removeEventListener("pointercancel", onEnd);
    };
  }, [dragged]);

  const wrong = rows.length ? problem(rows) : null;
  const plan = commits && !wrong ? toPlan(commits, rows) : [];

  return (
    <div className="pane rebase">
      <div className="bar">
        <button onClick={onClose}>{t("cancel")}</button>
        <button className="primary" disabled={busy || !plan.length} onClick={() => onApply(plan)}>
          {t("applyPlan")}
        </button>
      </div>
      <h2>{t("editCommits")}</h2>
      <p className="quiet">{t("editCommitsHelp")}</p>
      {error && <ErrorNote error={error} />}
      {wrong && (
        <p className="conflict" role="alert">
          {t(`plan_${wrong}` as Key)}
        </p>
      )}
      {commits?.length === 0 && <p className="pad quiet">{t("noOwnCommits")}</p>}
      <ul ref={list} className="plan">
        {rows.map((row, i) => {
          const { sha, author, date } = row.commit;
          const message = row.what === "keep" ? messageOf(rows, i) : row.commit.message;
          const into = row.what === "combine" ? target(rows, i) : null;
          return (
            <li key={sha} className={`plan-${row.what}${dragged === sha ? " dragged" : ""}`}>
              <button
                className="plain-icon grip"
                aria-label={`${t("moveCommit")}: ${row.commit.message.split("\n")[0]}`}
                title={t("moveCommit")}
                onPointerDown={(e) => {
                  if (e.button !== 0) return;
                  // The list follows the pointer, so the button must not keep it.
                  e.preventDefault();
                  e.currentTarget.focus();
                  setDragged(sha);
                }}
                onKeyDown={(e) => {
                  const by = { ArrowUp: -1, ArrowDown: 1 }[e.key];
                  if (!by) return;
                  e.preventDefault();
                  step(sha, by);
                }}
              >
                <Icon name="grip" />
              </button>
              <select value={row.what} aria-label={t("whatToDo")} onChange={(e) => update(sha, { what: e.target.value as Row["what"] })}>
                {(Object.keys(WHAT) as Row["what"][]).map((w) => (
                  <option key={w} value={w}>
                    {t(WHAT[w])}
                  </option>
                ))}
              </select>
              {writing === sha && row.what === "keep" ? (
                <textarea
                  autoFocus
                  rows={Math.min(12, message.split("\n").length + 1)}
                  aria-label={t("commitMessage")}
                  value={message}
                  onChange={(e) => update(sha, { message: e.target.value })}
                  onBlur={() => setWriting(null)}
                />
              ) : (
                <span className="plan-message">
                  {message.split("\n")[0]}
                  {message.includes("\n") && <span className="quiet"> …</span>}
                  {into !== null && <span className="quiet"> → {messageOf(rows, into).split("\n")[0]}</span>}
                </span>
              )}
              <span className="quiet when">
                {author}, {ago(date, language)}
              </span>
              <button
                className="plain-icon"
                disabled={row.what !== "keep"}
                aria-label={`${t("editMessage")}: ${message.split("\n")[0]}`}
                title={t("editMessage")}
                onClick={() => setWriting(sha)}
              >
                <Icon name="edit" />
              </button>
            </li>
          );
        })}
      </ul>
    </div>
  );
}
