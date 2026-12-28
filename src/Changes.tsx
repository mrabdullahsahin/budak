import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  api, type AppError, type Area, asError, type Change, type ChangeDiff, type Changes as ChangeLists, type Discarded, type Progress,
  type Stash, type Summary,
} from "./api";
import { ConflictView } from "./ConflictView";
import { type Key, useText } from "./i18n";
import { DiscardedList, DiscardedView, StashForm, StashList, StashView } from "./Stash";
import { ErrorNote, FileHistoryButton, Icon, Note } from "./ui";

const MAX_FILES = 1000;
const MAX_LINES = 5000;

type Side = "staged" | "unstaged";
interface Picked {
  side: Side;
  path: string;
}

/** Unfinished messages survive switching between repositories. */
const drafts = new Map<string, string>();

/** Puts the message of a commit that was taken back into the commit box, unless one is being written. */
export function offerDraft(path: string, message: string) {
  if (!drafts.get(path)?.trim()) drafts.set(path, message);
}

const areaOf = (side: Side, change: Change): Area =>
  side === "staged" ? "staged" : change.kind === "untracked" ? "untracked" : "unstaged";

interface Props {
  path: string;
  version: number;
  summary: Summary;
  /** While something is unfinished, it is ended with its own buttons and not with a commit. */
  progress: Progress | null;
  /** Rises when a message was offered from outside. */
  draftRound: number;
  /** Called after a commit or a change of the index, so the counts elsewhere follow. */
  onChanged: () => Promise<void>;
}

export function Changes({ path, version, summary, progress, draftRound, onChanged }: Props) {
  const { t } = useText();
  const [lists, setLists] = useState<ChangeLists | null>(null);
  const [picked, setPicked] = useState<Picked | null>(null);
  const [stashes, setStashes] = useState<Stash[]>([]);
  const [pickedStash, setPickedStash] = useState<string | null>(null);
  const [dropped, setDropped] = useState<Stash | null>(null);
  const [discarded, setDiscarded] = useState<Discarded[]>([]);
  /** What was just thrown away. */
  const [thrown, setThrown] = useState<Discarded | null>(null);
  const [stashing, setStashing] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  // Rises with each reload, also when the lists look the same but a file's content changed.
  const [round, setRound] = useState(0);
  const latest = useRef(0);
  const shown = useRef<ChangeLists | null>(null);

  const load = useCallback(async () => {
    const id = ++latest.current;
    try {
      const [next, stashed, thrownAway] = await Promise.all([
        api.changes(path), api.stashes(path), api.discarded(path),
      ]);
      if (id !== latest.current) return;
      const before = shown.current;
      shown.current = next;
      setPicked((p) => follow(p, before, next));
      setLists(next);
      setStashes(stashed);
      setDiscarded(thrownAway);
      setRound((r) => r + 1);
    } catch (e) {
      if (id === latest.current) setError(asError(e));
    }
  }, [path]);
  useEffect(() => void load(), [load, version]);

  const act = async (work: () => Promise<unknown>) => {
    setBusy(true);
    setError(null);
    setDropped(null);
    setThrown(null);
    try {
      await work();
    } catch (e) {
      setError(asError(e));
    }
    await load();
    setBusy(false);
  };

  const move = (side: Side, changes: Change[]) => {
    // A rename is two paths to Git; leaving one behind would split it.
    const files = changes.flatMap((c) => (c.oldPath ? [c.oldPath, c.path] : [c.path]));
    return act(() => (side === "staged" ? api.unstage(path, files) : api.stage(path, files)));
  };

  /** Also refreshes the counts outside, even if only a part went through. */
  const actOnFiles = (work: () => Promise<unknown>) => act(() => work().finally(onChanged));
  const discard = (work: () => Promise<Discarded>) => {
    let done: Discarded | null = null;
    return actOnFiles(async () => (done = await work())).then(() => setThrown(done));
  };
  const putBack = (sha: string) => actOnFiles(() => api.putBack(path, sha).then(() => setPickedStash(null)));

  if (!lists) return error ? <ErrorNote error={error} onRetry={() => void load()} /> : null;
  const stash = stashes.find((s) => s.sha === pickedStash);
  const entry = discarded.find((d) => d.sha === pickedStash);
  const changed = [...lists.unstaged, ...lists.staged];
  const canStash =
    !progress && changed.length > 0 && summary.lastCommitAt !== null && changed.every((c) => c.kind !== "conflicted");
  const current = picked && lists[picked.side].find((c) => c.path === picked.path);

  return (
    <div className="changes">
      <div className="change-lists">
        {(["unstaged", "staged"] as const).map((side) => (
          <FileList
            key={side}
            side={side}
            changes={lists[side]}
            picked={!stash && !entry && picked?.side === side ? picked.path : null}
            busy={busy}
            onPick={(file) => {
              setPickedStash(null);
              setPicked({ side, path: file });
            }}
            onMove={(changes) => void move(side, changes)}
            onDiscard={side === "unstaged" ? (c) => void discard(() => api.discard(path, [c.path])) : undefined}
          >
            {side === "unstaged" && canStash && !stashing && (
              <button className="link" disabled={busy} onClick={() => setStashing(true)}>
                {t("stashVerb")}
              </button>
            )}
          </FileList>
        ))}
        {stashes.length > 0 && <StashList stashes={stashes} picked={stash?.sha ?? null} onPick={setPickedStash} />}
        {discarded.length > 0 && (
          <DiscardedList entries={discarded} picked={entry?.sha ?? null} onPick={setPickedStash} />
        )}
        {stashing && canStash && (
          <StashForm
            busy={busy}
            onCancel={() => setStashing(false)}
            onSave={(note) => {
              setStashing(false);
              void actOnFiles(() => api.saveStash(path, note));
            }}
          />
        )}
        {!progress && <CommitBox
          key={draftRound}
          path={path}
          lists={lists}
          summary={summary}
          busy={busy}
          onCommit={(message, amend) =>
            act(async () => {
              await api.commit(path, message, amend);
              drafts.delete(path);
              await onChanged();
            })
          }
        />}
      </div>
      <div className="change-view">
        {error && <ErrorNote error={error} />}
        {dropped && (
          <Note text={t("stashDropped", { note: dropped.note })}>
            <button disabled={busy} onClick={() => void act(() => api.restoreStash(path, dropped))}>
              {t("undo")}
            </button>
          </Note>
        )}
        {thrown && (
          <Note text={t("wasDiscarded", { note: thrown.note })}>
            <button disabled={busy} onClick={() => void putBack(thrown.sha)}>
              {t("undo")}
            </button>
          </Note>
        )}
        {entry ? (
          <DiscardedView
            key={entry.sha}
            path={path}
            entry={entry}
            busy={busy}
            onPutBack={() => void putBack(entry.sha)}
            onForget={() => void act(() => api.forgetDiscarded(path, entry.sha).then(() => setPickedStash(null)))}
          />
        ) : stash ? (
          <StashView
            key={stash.sha}
            path={path}
            stash={stash}
            busy={busy}
            onApply={(remove) =>
              void actOnFiles(() => api.applyStash(path, stash.sha, remove).then(() => setPickedStash(null)))
            }
            onDrop={() => void act(() => api.dropStash(path, stash.sha)).then(() => setDropped(stash))}
          />
        ) : current?.kind === "conflicted" ? (
          <ConflictView
            key={current.path}
            path={path}
            file={current.path}
            progress={progress}
            round={round}
            busy={busy}
            onSolve={(id, solution) => void actOnFiles(() => api.solveConflict(path, current.path, id, solution))}
          />
        ) : current && picked ? (
          <ChangeView
            key={picked.side + picked.path}
            path={path}
            side={picked.side}
            change={current}
            round={round}
            busy={busy}
            onMoveLines={(id, lines) =>
              void act(() => api.stageLines(path, areaOf(picked.side, current), current.path, id, lines))
            }
            onDiscardLines={(id, lines) => void discard(() => api.discardLines(path, current.path, id, lines))}
          />
        ) : (
          <div className="blank">
            <p>{t(lists.staged.length + lists.unstaged.length ? "pickFile" : "noChanges")}</p>
          </div>
        )}
      </div>
    </div>
  );
}

/** Keeps the picked file, or moves to its neighbour once it has left the list. */
function follow(picked: Picked | null, before: ChangeLists | null, next: ChangeLists): Picked | null {
  const first = (side: Side): Picked | null => (next[side][0] ? { side, path: next[side][0].path } : null);
  if (!picked) return first("unstaged") ?? first("staged");
  const list = next[picked.side];
  if (list.some((c) => c.path === picked.path)) return picked;
  const at = before?.[picked.side].findIndex((c) => c.path === picked.path) ?? 0;
  const neighbour = list[Math.min(Math.max(at, 0), list.length - 1)];
  return neighbour ? { side: picked.side, path: neighbour.path } : (first("unstaged") ?? first("staged"));
}

interface ListProps {
  side: Side;
  changes: Change[];
  picked: string | null;
  busy: boolean;
  onPick: (path: string) => void;
  onMove: (changes: Change[]) => void;
  onDiscard?: (change: Change) => void;
  children?: React.ReactNode;
}

const LETTERS: Record<Change["kind"], string> = {
  added: "A", untracked: "A", modified: "M", deleted: "D", renamed: "R", conflicted: "!",
};

function FileList({ side, changes, picked, busy, onPick, onMove, onDiscard, children }: ListProps) {
  const { t } = useText();
  const verb = t(side === "staged" ? "unstage" : "stage");
  // Adding a conflicted file declares it solved, so that is only ever done one by one.
  const all = changes.filter((c) => c.kind !== "conflicted");
  return (
    <section className="change-list" aria-label={t(side)}>
      <header>
        <h2>
          {t(side)} <span className="quiet">{changes.length}</span>
        </h2>
        {children}
        {all.length > 0 && (
          <button className="link" disabled={busy} onClick={() => onMove(all)}>
            {t(side === "staged" ? "unstageAll" : "stageAll")}
          </button>
        )}
      </header>
      <ul>
        {changes.slice(0, MAX_FILES).map((c) => {
          const slash = c.path.lastIndexOf("/") + 1;
          return (
            <li key={c.path} className={c.path === picked ? "picked" : undefined}>
              <button
                className="file"
                aria-current={c.path === picked}
                title={c.oldPath ? `${c.oldPath} → ${c.path}` : c.path}
                onClick={() => onPick(c.path)}
              >
                <span className={`kind kind-${c.kind}`} aria-label={t(`kind_${c.kind}` as Key)}>
                  {LETTERS[c.kind]}
                </span>
                <span className="file-name">{c.path.slice(slash)}</span>
                <span className="file-dir">{c.path.slice(0, slash)}</span>
              </button>
              {onDiscard && c.kind !== "conflicted" && (
                <button
                  className="plain-icon"
                  disabled={busy}
                  aria-label={`${t("discardFile")}: ${c.path}`}
                  title={t("discardFile")}
                  onClick={() => onDiscard(c)}
                >
                  <Icon name="discard" />
                </button>
              )}
              <button
                className="plain-icon"
                disabled={busy}
                aria-label={`${c.kind === "conflicted" ? t("markSolved") : verb}: ${c.path}`}
                title={c.kind === "conflicted" ? t("markSolved") : verb}
                onClick={() => onMove([c])}
              >
                <Icon name={side === "staged" ? "minus" : "plus"} />
              </button>
            </li>
          );
        })}
      </ul>
      {changes.length > MAX_FILES && <p className="quiet pad">{t("moreFiles", { n: changes.length - MAX_FILES })}</p>}
      {!changes.length && <p className="quiet pad">{t(side === "staged" ? "nothingStaged" : "nothingUnstaged")}</p>}
    </section>
  );
}

interface CommitProps {
  path: string;
  lists: ChangeLists;
  summary: Summary;
  busy: boolean;
  onCommit: (message: string, amend: boolean) => Promise<void>;
}

function CommitBox({ path, lists, summary, busy, onCommit }: CommitProps) {
  const { t } = useText();
  const [message, setMessage] = useState(() => drafts.get(path) ?? lists.preparedMessage ?? "");
  const [amend, setAmend] = useState(false);
  const filled = useRef("");
  const count = lists.staged.length;
  const conflicted = lists.unstaged.some((c) => c.kind === "conflicted");
  const pushed = summary.upstream !== null && summary.ahead === 0;
  const canAmend = summary.lastCommitAt !== null && !pushed && lists.preparedMessage === null;
  const amending = amend && canAmend;
  const ready = !busy && !conflicted && message.trim() !== "" && (count > 0 || amending || lists.preparedMessage !== null);

  const write = (text: string) => {
    setMessage(text);
    drafts.set(path, text);
  };

  const toggleAmend = async (on: boolean) => {
    setAmend(on);
    if (on && !message.trim()) {
      filled.current = await api.lastMessage(path).catch(() => "");
      write(filled.current);
    } else if (!on && message === filled.current) {
      write("");
    }
  };

  const submit = async (e?: React.FormEvent) => {
    e?.preventDefault();
    if (!ready) return;
    await onCommit(message, amending);
    // The draft is gone only if the commit was made.
    if (!drafts.has(path)) {
      setMessage("");
      setAmend(false);
    }
  };

  return (
    <form className="commit-box" onSubmit={(e) => void submit(e)}>
      <textarea
        rows={4}
        aria-label={t("commitMessage")}
        placeholder={t("commitMessage")}
        value={message}
        onChange={(e) => write(e.target.value)}
        onKeyDown={(e) => {
          if (e.key === "Enter" && (e.metaKey || e.ctrlKey)) void submit();
        }}
      />
      <label className="check" title={pushed ? t("amendPushed") : undefined}>
        <input
          type="checkbox"
          checked={amending}
          disabled={!canAmend || busy}
          onChange={(e) => void toggleAmend(e.target.checked)}
        />
        {t("amend")}
      </label>
      {conflicted && <p className="conflict">{t("solveFirst")}</p>}
      <button className="primary" disabled={!ready}>
        {amending ? t("amendCommit") : count === 0 ? t("commit") : count === 1 ? t("commitOne") : t("commitMany", { n: count })}
      </button>
    </form>
  );
}

interface ViewProps {
  path: string;
  side: Side;
  change: Change;
  round: number;
  busy: boolean;
  onMoveLines: (id: string, lines: number[]) => void;
  onDiscardLines: (id: string, lines: number[]) => void;
}

interface Hunk {
  /** Line number of the @@ line in the whole diff. */
  start: number;
  header: string;
  lines: string[];
}

const isChange = (line: string) => line.startsWith("+") || line.startsWith("-");

function ChangeView({ path, side, change, round, busy, onMoveLines, onDiscardLines }: ViewProps) {
  const { t } = useText();
  const [diff, setDiff] = useState<ChangeDiff | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [chosen, setChosen] = useState<ReadonlySet<number>>(new Set());
  const drag = useRef<{ from: number; on: boolean; base: ReadonlySet<number> } | null>(null);
  const id = useRef("");
  const area = areaOf(side, change);

  useEffect(() => {
    let current = true;
    api
      .changeDiff(path, area, change)
      .then((next) => {
        if (!current) return;
        setError(null);
        if (id.current === next.id) return;
        id.current = next.id;
        setChosen(new Set()); // line numbers belong to one version of the diff
        setDiff(next);
      })
      .catch((e: unknown) => current && setError(asError(e)));
    return () => {
      current = false;
    };
    // `change` is a new object after every reload; `round` already covers that.
  }, [path, area, change.path, change.oldPath, round]);

  const { hunks, cut } = useMemo(() => {
    const all = (diff?.text ?? "").replace(/\n$/, "").split("\n");
    const lines = all.slice(0, MAX_LINES);
    const hunks: Hunk[] = [];
    lines.forEach((line, n) => {
      if (line.startsWith("@@")) hunks.push({ start: n, header: line, lines: [] });
      else hunks.at(-1)?.lines.push(line);
    });
    return { hunks, cut: all.length > MAX_LINES };
  }, [diff]);

  // New, deleted and renamed files move as a whole.
  const partial = change.kind === "modified";
  const verb = side === "staged" ? "unstage" : "stage";

  const extend = (to: number) => {
    const d = drag.current;
    if (!d) return;
    const next = new Set(d.base);
    const [a, b] = d.from < to ? [d.from, to] : [to, d.from];
    for (const h of hunks) {
      h.lines.forEach((line, i) => {
        const n = h.start + 1 + i;
        if (n < a || n > b || !isChange(line)) return;
        if (d.on) next.add(n);
        else next.delete(n);
      });
    }
    setChosen(next);
  };
  const begin = (n: number) => {
    drag.current = { from: n, on: !chosen.has(n), base: chosen };
    extend(n);
  };
  useEffect(() => {
    const end = () => (drag.current = null);
    window.addEventListener("mouseup", end);
    return () => window.removeEventListener("mouseup", end);
  }, []);

  const send = (lines: Iterable<number>) => diff && onMoveLines(diff.id, [...lines]);
  const discard = (lines: Iterable<number>) => diff && onDiscardLines(diff.id, [...lines]);
  const linesOf = (h: Hunk) => h.lines.flatMap((l, i) => (isChange(l) ? [h.start + 1 + i] : []));

  return (
    <>
      <header className="change-head">
        <h2>{change.oldPath ? `${change.oldPath} → ${change.path}` : change.path}</h2>
        {chosen.size > 0 ? (
          <>
            <button className="link" onClick={() => setChosen(new Set())}>
              {t("clear")}
            </button>
            {side === "unstaged" && (
              <button disabled={busy} onClick={() => discard(chosen)}>
                {t(chosen.size === 1 ? "discardLine" : "discardLines", { n: chosen.size })}
              </button>
            )}
            <button className="primary" disabled={busy} onClick={() => send(chosen)}>
              {t(chosen.size === 1 ? `${verb}Line` : `${verb}Lines`, { n: chosen.size })}
            </button>
          </>
        ) : (
          partial && hunks.length > 0 && <span className="quiet">{t("pickLines")}</span>
        )}
        {change.kind !== "untracked" && change.kind !== "added" && <FileHistoryButton file={change.oldPath ?? change.path} />}
      </header>
      {error && <ErrorNote error={error} />}
      {diff && !hunks.length && <p className="quiet pad">{t("noTextDiff")}</p>}
      <div className="diff" tabIndex={0}>
        {hunks.map((h) => (
          <div key={h.start} className="hunk-block">
            <div className="hunk">
              <code>{h.header}</code>
              {partial && (
                <span className="hunk-buttons">
                  {side === "unstaged" && (
                    <button disabled={busy} onClick={() => discard(linesOf(h))}>
                      {t("discard")}
                    </button>
                  )}
                  <button disabled={busy} onClick={() => send(linesOf(h))}>
                    {t(`${verb}Hunk`)}
                  </button>
                </span>
              )}
            </div>
            <pre>
              {h.lines.map((line, i) => {
                const n = h.start + 1 + i;
                const kind = line[0] === "+" ? "add" : line[0] === "-" ? "del" : "";
                const on = chosen.has(n);
                return (
                  <span key={n} className={`line ${kind}${on ? " chosen" : ""}`}>
                    {partial && kind ? (
                      <button
                        className="sign"
                        aria-pressed={on}
                        aria-label={line}
                        onMouseDown={(e) => {
                          if (e.button === 0) begin(n);
                        }}
                        onMouseEnter={() => extend(n)}
                        onClick={(e) => {
                          if (e.detail !== 0) return; // the mouse is handled above
                          begin(n);
                          drag.current = null;
                        }}
                      >
                        {line[0]}
                      </button>
                    ) : (
                      <span className="sign">{line[0]}</span>
                    )}
                    {line.slice(1)}
                    {"\n"}
                  </span>
                );
              })}
            </pre>
          </div>
        ))}
        {(diff?.truncated || cut) && <p className="quiet pad">{t("truncated")}</p>}
      </div>
    </>
  );
}
