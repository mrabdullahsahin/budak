import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type AppError, asError, type CheckState, type Commit, type FileChange, type Link, type SearchIn } from "./api";
import { CheckIcon, Checks } from "./Checks";
import { type GraphRow, layout } from "./graph";
import { ago, useText } from "./i18n";
import { ErrorNote, FileHistoryButton, Icon, Menu, Note } from "./ui";

const ROW = 28;
const LANE = 14;
const MAX_LANES = 14;
const PAGE = 400;
const COLORS = 8;

const x = (lane: number) => 12 + Math.min(lane, MAX_LANES) * LANE;
const lineColor = (n: number) => `var(--lane-${n % COLORS})`;

const SEARCH_DELAY = 300;

interface Query {
  text: string;
  within: SearchIn;
}

interface Props {
  path: string;
  version: number;
  link: Link | null;
  checks: Record<string, CheckState>;
  /** The current branch, which the actions on a commit change. */
  branch: string | null;
  /** Some commits are only on this computer. */
  canEdit: boolean;
  busy: boolean;
  onBranch: (start: Commit) => void;
  /** Runs something that moves the branch. */
  onRun: (work: () => Promise<unknown>) => void;
  onEdit: () => void;
}

export function History({ path, version, link, checks, branch, canEdit, busy, onBranch, onRun, onEdit }: Props) {
  const { t } = useText();
  const [query, setQuery] = useState<Query>({ text: "", within: "commit" });
  const [commits, setCommits] = useState<Commit[]>([]);
  /** The search `commits` belongs to; empty for the whole history. */
  const [found, setFound] = useState("");
  const [complete, setComplete] = useState(false);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<AppError | null>(null);
  const [selected, setSelected] = useState<Commit | null>(null);
  // Answers to anything but the latest question are ignored.
  const run = useRef(0);

  const text = query.text.trim();
  const { within } = query;
  const key = text && `${within} ${text}`;
  const shown = useRef({ key: "", count: 0 });
  shown.current = { key: found, count: commits.length };

  const load = useCallback(
    async (skip: number, limit: number) => {
      const id = ++run.current;
      setLoading(true);
      setError(null);
      try {
        const batch = await (text ? api.search(path, text, within, skip, limit) : api.log(path, skip, limit));
        if (id !== run.current) return;
        setCommits((old) => (skip ? [...old, ...batch] : batch));
        setFound(key);
        setComplete(batch.length < limit);
        // For example after the last commit was changed.
        if (!text && !skip && batch.length < limit) setSelected((s) => (batch.some((c) => c.sha === s?.sha) ? s : null));
      } catch (e) {
        if (id === run.current) setError(asError(e));
      }
      if (id === run.current) setLoading(false);
    },
    [path, text, within, key],
  );

  // A refresh reloads as much as is on screen, without emptying the list first.
  const lastVersion = useRef(version);
  useEffect(() => {
    const refreshed = lastVersion.current !== version;
    lastVersion.current = version;
    const count = Math.max(PAGE, shown.current.key === key ? shown.current.count : 0);
    // Only typing waits; opening, refreshing and clearing the search do not.
    const timer = setTimeout(() => void load(0, count), key && !refreshed ? SEARCH_DELAY : 0);
    return () => {
      clearTimeout(timer);
      run.current++;
    };
  }, [load, key, version]);

  const rows = useMemo(() => (found ? null : layout(commits)), [commits, found]);

  const field = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.key !== "f" || !(e.metaKey || e.ctrlKey)) return;
      e.preventDefault();
      field.current?.select();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, []);

  return (
    <div className="history">
      <div className="search" role="search">
        <input
          ref={field}
          type="search"
          value={query.text}
          placeholder={t(within === "file" ? "searchFiles" : "searchCommits")}
          aria-label={t(within === "file" ? "searchFiles" : "searchCommits")}
          onChange={(e) => setQuery({ within, text: e.target.value })}
        />
        {loading && key !== found && <span className="quiet">{t("searching")}</span>}
        <select
          aria-label={t("searchIn")}
          value={within}
          onChange={(e) => setQuery({ text: query.text, within: e.target.value as SearchIn })}
        >
          <option value="commit">{t("inCommits")}</option>
          <option value="file">{t("inFiles")}</option>
        </select>
        {canEdit && (
          <button className="link" onClick={onEdit}>
            {t("editCommits")}
          </button>
        )}
      </div>
      {commits.length > 0 && (
        <CommitList
          key={found}
          commits={commits}
          rows={rows}
          checks={checks}
          selected={selected?.sha ?? null}
          onSelect={setSelected}
          onEnd={() => {
            if (!complete && !loading && !error && found === key) void load(commits.length, PAGE);
          }}
        />
      )}
      {error ? (
        <ErrorNote error={error} onRetry={() => void load(0, PAGE)} />
      ) : (
        !commits.length && <p className="quiet pad">{t(loading ? "loading" : found ? "noFound" : "noCommits")}</p>
      )}
      {selected && (
        <CommitDetail
          key={selected.sha}
          path={path}
          commit={selected}
          link={link}
          branch={branch}
          busy={busy}
          onRun={onRun}
          onBranch={() => onBranch(selected)}
          onClose={() => setSelected(null)}
        />
      )}
    </div>
  );
}

interface ListProps {
  commits: Commit[];
  /** Null for search results: a graph with most commits missing would mislead. */
  rows: GraphRow[] | null;
  checks: Record<string, CheckState>;
  selected: string | null;
  onSelect: (commit: Commit) => void;
  onEnd: () => void;
}

function CommitList({ commits, rows, checks, selected, onSelect, onEnd }: ListProps) {
  const { t } = useText();
  const box = useRef<HTMLDivElement>(null);
  const [view, setView] = useState({ top: 0, height: 600 });

  useEffect(() => {
    const el = box.current!;
    const update = () => setView({ top: el.scrollTop, height: el.clientHeight });
    const observer = new ResizeObserver(update);
    observer.observe(el);
    el.addEventListener("scroll", update, { passive: true });
    return () => {
      observer.disconnect();
      el.removeEventListener("scroll", update);
    };
  }, []);

  const first = Math.max(0, Math.floor(view.top / ROW) - 8);
  const last = Math.min(commits.length, Math.ceil((view.top + view.height) / ROW) + 8);
  useEffect(() => {
    if (last === commits.length) onEnd();
    // Only when the end comes into view, not on every render.
  }, [last, commits.length]);

  // The widest row on screen sets the graph column, so subjects line up.
  const lanes = Math.min(MAX_LANES + 1, Math.max(2, ...(rows ?? []).slice(first, last).map((r) => r.width)));
  const graphWidth = x(lanes - 1) + 12;

  const move = (e: React.KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[e.key];
    if (!step) return;
    e.preventDefault();
    const at = commits.findIndex((c) => c.sha === selected);
    const to = Math.max(0, Math.min(commits.length - 1, at + step));
    onSelect(commits[to]!);
    const el = box.current!;
    if (to * ROW < el.scrollTop) el.scrollTop = to * ROW;
    if ((to + 1) * ROW > el.scrollTop + el.clientHeight) el.scrollTop = (to + 1) * ROW - el.clientHeight;
  };

  return (
    <div
      className="commits"
      ref={box}
      tabIndex={0}
      role="listbox"
      aria-label={t("history")}
      aria-activedescendant={selected ? `c-${selected}` : undefined}
      onKeyDown={move}
    >
      <div style={{ height: commits.length * ROW, position: "relative" }}>
        {commits.slice(first, last).map((c, i) => (
          <CommitRow
            key={c.sha}
            commit={c}
            check={checks[c.sha]}
            row={rows?.[first + i] ?? null}
            top={(first + i) * ROW}
            graphWidth={graphWidth}
            selected={c.sha === selected}
            onSelect={onSelect}
          />
        ))}
      </div>
    </div>
  );
}

interface RowProps {
  commit: Commit;
  check: CheckState | undefined;
  row: GraphRow | null;
  top: number;
  graphWidth: number;
  selected: boolean;
  onSelect: (commit: Commit) => void;
}

const CommitRow = memo(function CommitRow({ commit, check, row, top, graphWidth, selected, onSelect }: RowProps) {
  const { language } = useText();
  return (
    <div
      id={`c-${commit.sha}`}
      className="commit"
      role="option"
      aria-selected={selected}
      style={{ transform: `translateY(${top}px)`, height: ROW }}
      onClick={() => onSelect(commit)}
    >
      {row ? <Graph row={row} width={graphWidth} isMerge={commit.parents.length > 1} /> : <span className="no-graph" />}
      <span className="subject">
        {commit.refs.map((r) => (
          <span key={r.kind + r.name} className={`ref ref-${r.kind}${r.head ? " ref-current" : ""}`}>
            {r.name}
          </span>
        ))}
        {commit.subject}
      </span>
      <span className="author">{commit.author}</span>
      <span className="when">{ago(commit.date, language)}</span>
      <span className="commit-id">
        {check && <CheckIcon state={check} />}
        <code>{commit.sha.slice(0, 7)}</code>
      </span>
    </div>
  );
});

function Graph({ row, width, isMerge }: { row: GraphRow; width: number; isMerge: boolean }) {
  const mid = ROW / 2;
  const at = x(row.lane);
  return (
    <svg width={width} height={ROW} aria-hidden="true">
      <g fill="none" strokeWidth="2">
        {row.top.map((l) => (
          <path
            key={`t${l.lane}`}
            stroke={lineColor(l.color)}
            d={l.joins ? curve(x(l.lane), 0, at, mid) : `M${x(l.lane)} 0V${mid}`}
          />
        ))}
        {row.bottom.map((l, i) => (
          <path
            key={`b${i}`}
            stroke={lineColor(l.color)}
            d={l.starts ? curve(at, mid, x(l.lane), ROW) : `M${x(l.lane)} ${mid}V${ROW}`}
          />
        ))}
      </g>
      <circle
        cx={at}
        cy={mid}
        r={isMerge ? 3.5 : 4.5}
        fill={isMerge ? "var(--bg)" : lineColor(row.color)}
        stroke={lineColor(row.color)}
        strokeWidth="2"
      />
    </svg>
  );
}

function curve(x1: number, y1: number, x2: number, y2: number) {
  if (x1 === x2) return `M${x1} ${y1}V${y2}`;
  const m = (y1 + y2) / 2;
  return `M${x1} ${y1}C${x1} ${m} ${x2} ${m} ${x2} ${y2}`;
}

type CommitFile = FileChange & { sha: string };

interface DetailProps {
  path: string;
  commit: Commit;
  link: Link | null;
  branch: string | null;
  busy: boolean;
  onRun: (work: () => Promise<unknown>) => void;
  onBranch: () => void;
  onClose: () => void;
}

function CommitDetail({ path, commit, link, branch, busy, onRun, onBranch, onClose }: DetailProps) {
  const { t, language } = useText();
  const [moving, setMoving] = useState(false);
  const isHead = commit.refs.some((r) => r.head);
  const moveHere = (keep: boolean) => {
    setMoving(false);
    onRun(() => api.reset(path, branch!, commit.sha, keep));
  };
  return (
    <section className="detail">
      <header>
        <h2>{commit.subject}</h2>
        <button onClick={onBranch}>
          <Icon name="branch" />
          {t("branchHere")}
        </button>
        {branch && (
          <Menu label={t("more")}>
            {!isHead && (
              <button disabled={busy} onClick={() => onRun(() => api.cherryPick(path, branch, commit.sha))}>
                {t("cherryPickHere", { branch })}
              </button>
            )}
            <button disabled={busy} onClick={() => onRun(() => api.revert(path, branch, commit.sha))}>
              {t("revertCommit")}
            </button>
            {!isHead && (
              <button disabled={busy} onClick={() => setMoving(true)}>
                {t("moveHere", { branch })}
              </button>
            )}
          </Menu>
        )}
        <button className="plain-icon" onClick={onClose} aria-label={t("close")} title={t("close")}>
          <Icon name="close" />
        </button>
        <p>
          {commit.author} &lt;{commit.email}&gt;, {new Date(commit.date * 1000).toLocaleString(language)}
          {commit.parents.length > 1 && `, ${t("merge")}`} <code>{commit.sha}</code>
        </p>
        {link && <Checks link={link} sha={commit.sha} optional />}
      </header>
      {moving && branch && (
        <Note text={t("moveAsk", { branch })}>
          <button onClick={() => setMoving(false)}>{t("cancel")}</button>
          <button disabled={busy} onClick={() => moveHere(false)}>
            {t("moveDrop")}
          </button>
          <button className="primary" disabled={busy} onClick={() => moveHere(true)}>
            {t("moveKeep")}
          </button>
        </Note>
      )}
      <FileDiffs path={path} shas={[commit.sha]} />
    </section>
  );
}

/** The files of one or more commits, with the diff of the chosen one. */
export function FileDiffs({ path, shas }: { path: string; shas: string[] }) {
  const { t } = useText();
  const key = shas.join(" ");
  const [files, setFiles] = useState<CommitFile[] | null>(null);
  const [file, setFile] = useState<CommitFile | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let current = true;
    setError(null);
    const each = key.split(" ").map(async (sha) => (await api.files(path, sha)).map((f) => ({ ...f, sha })));
    Promise.all(each)
      .then((lists) => {
        if (!current) return;
        const list = lists.flat();
        setFiles(list);
        setFile(list[0] ?? null);
      })
      .catch((e: unknown) => current && setError(asError(e)));
    return () => {
      current = false;
    };
  }, [path, key]);

  return (
    <>
      {error && <ErrorNote error={error} />}
      <div className="detail-body">
        <ul className="files">
          {files?.map((f) => (
            <li key={f.path} className="with-icon">
              <button aria-pressed={f === file} onClick={() => setFile(f)} title={f.path}>
                <span className="path">
                  <bdi>{f.oldPath ? `${f.oldPath} → ${f.path}` : f.path}</bdi>
                </span>
                {f.added === null ? (
                  <span className="quiet">{t("binary")}</span>
                ) : (
                  <>
                    <span className="plus">+{f.added}</span>
                    <span className="minus">−{f.removed}</span>
                  </>
                )}
              </button>
              <FileHistoryButton file={f.path} />
            </li>
          ))}
        </ul>
        {file ? (
          <DiffView key={file.sha + file.path} path={path} file={file} />
        ) : (
          files && <p className="quiet pad">{t("noTextDiff")}</p>
        )}
      </div>
    </>
  );
}

const MAX_LINES = 5000;

export function DiffView({ path, file }: { path: string; file: CommitFile }) {
  const { t } = useText();
  const [lines, setLines] = useState<string[] | null>(null);
  const [truncated, setTruncated] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let current = true;
    api
      .diff(path, file.sha, file)
      .then(({ text, truncated }) => {
        if (!current) return;
        const all = text.replace(/\n$/, "").split("\n");
        const start = all.findIndex((l) => l.startsWith("@@"));
        const hunks = start === -1 ? [] : all.slice(start);
        setLines(hunks.slice(0, MAX_LINES));
        setTruncated(truncated || hunks.length > MAX_LINES);
      })
      .catch((e: unknown) => current && setError(asError(e)));
    return () => {
      current = false;
    };
  }, [path, file.sha, file.path, file.oldPath]);

  if (error) return <ErrorNote error={error} />;
  if (!lines) return <div className="diff" />;
  if (!lines.length) return <p className="quiet pad">{t("noTextDiff")}</p>;
  const kinds: Record<string, string> = { "+": "add", "-": "del", "@": "hunk" };
  return (
    <div className="diff" tabIndex={0}>
      <pre>
        {lines.map((line, i) => (
          <span key={i} className={kinds[line[0] ?? ""]}>
            {line}
            {"\n"}
          </span>
        ))}
      </pre>
      {truncated && <p className="quiet pad">{t("truncated")}</p>}
    </div>
  );
}
