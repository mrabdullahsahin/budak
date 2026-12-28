import { memo, useCallback, useEffect, useMemo, useRef, useState } from "react";
import { api, type AppError, asError, type Commit, type FileChange } from "./api";
import { type GraphRow, layout } from "./graph";
import { ago, useText } from "./i18n";
import { ErrorNote, Icon } from "./ui";

const ROW = 28;
const LANE = 14;
const MAX_LANES = 14;
const PAGE = 400;
const COLORS = 8;

const x = (lane: number) => 12 + Math.min(lane, MAX_LANES) * LANE;
const lineColor = (n: number) => `var(--lane-${n % COLORS})`;

export function History({ path, version }: { path: string; version: number }) {
  const { t } = useText();
  const [commits, setCommits] = useState<Commit[]>([]);
  const [complete, setComplete] = useState(false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [selected, setSelected] = useState<string | null>(null);
  const busy = useRef(false);

  const loadMore = useCallback(async () => {
    if (busy.current) return;
    busy.current = true;
    setLoading(true);
    setError(null);
    try {
      const batch = await api.log(path, commits.length, PAGE);
      setCommits([...commits, ...batch]);
      setComplete(batch.length < PAGE);
    } catch (e) {
      setError(asError(e));
    }
    busy.current = false;
    setLoading(false);
  }, [path, commits]);

  // Reload what is on screen after a refresh, without emptying the list first.
  const shown = useRef(PAGE);
  shown.current = Math.max(PAGE, commits.length);
  useEffect(() => {
    let current = true;
    busy.current = true;
    setLoading(true);
    const count = shown.current;
    api
      .log(path, 0, count)
      .then((batch) => {
        if (!current) return;
        setCommits(batch);
        setComplete(batch.length < count);
        setError(null);
      })
      .catch((e: unknown) => current && setError(asError(e)))
      .finally(() => {
        if (!current) return;
        busy.current = false;
        setLoading(false);
      });
    return () => {
      current = false;
    };
  }, [path, version]);

  const rows = useMemo(() => layout(commits), [commits]);
  const commit = commits.find((c) => c.sha === selected);

  if (error && !commits.length) return <ErrorNote error={error} />;
  if (!commits.length) return <p className="quiet pad">{t(loading ? "loading" : "noCommits")}</p>;

  return (
    <div className="history">
      <CommitList
        commits={commits}
        rows={rows}
        selected={selected}
        onSelect={setSelected}
        onEnd={() => {
          if (!complete && !error) void loadMore();
        }}
      />
      {error && <ErrorNote error={error} onRetry={() => void loadMore()} />}
      {commit && (
        <CommitDetail key={commit.sha} path={path} commit={commit} onClose={() => setSelected(null)} />
      )}
    </div>
  );
}

interface ListProps {
  commits: Commit[];
  rows: GraphRow[];
  selected: string | null;
  onSelect: (sha: string) => void;
  onEnd: () => void;
}

function CommitList({ commits, rows, selected, onSelect, onEnd }: ListProps) {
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
  const lanes = Math.min(MAX_LANES + 1, Math.max(2, ...rows.slice(first, last).map((r) => r.width)));
  const graphWidth = x(lanes - 1) + 12;

  const move = (e: React.KeyboardEvent) => {
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[e.key];
    if (!step) return;
    e.preventDefault();
    const at = commits.findIndex((c) => c.sha === selected);
    const to = Math.max(0, Math.min(commits.length - 1, at + step));
    onSelect(commits[to]!.sha);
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
            row={rows[first + i]!}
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
  row: GraphRow;
  top: number;
  graphWidth: number;
  selected: boolean;
  onSelect: (sha: string) => void;
}

const CommitRow = memo(function CommitRow({ commit, row, top, graphWidth, selected, onSelect }: RowProps) {
  const { language } = useText();
  return (
    <div
      id={`c-${commit.sha}`}
      className="commit"
      role="option"
      aria-selected={selected}
      style={{ transform: `translateY(${top}px)`, height: ROW }}
      onClick={() => onSelect(commit.sha)}
    >
      <Graph row={row} width={graphWidth} isMerge={commit.parents.length > 1} />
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
      <code>{commit.sha.slice(0, 7)}</code>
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

function CommitDetail({ path, commit, onClose }: { path: string; commit: Commit; onClose: () => void }) {
  const { t, language } = useText();
  const [files, setFiles] = useState<FileChange[] | null>(null);
  const [file, setFile] = useState<FileChange | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let current = true;
    api
      .files(path, commit.sha)
      .then((list) => {
        if (!current) return;
        setFiles(list);
        setFile(list[0] ?? null);
      })
      .catch((e: unknown) => current && setError(asError(e)));
    return () => {
      current = false;
    };
  }, [path, commit.sha]);

  return (
    <section className="detail">
      <header>
        <h2>{commit.subject}</h2>
        <button className="plain-icon" onClick={onClose} aria-label={t("close")} title={t("close")}>
          <Icon name="close" />
        </button>
        <p>
          {commit.author} &lt;{commit.email}&gt;, {new Date(commit.date * 1000).toLocaleString(language)}
          {commit.parents.length > 1 && `, ${t("merge")}`} <code>{commit.sha}</code>
        </p>
      </header>
      {error && <ErrorNote error={error} />}
      <div className="detail-body">
        <ul className="files">
          {files?.map((f) => (
            <li key={f.path}>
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
            </li>
          ))}
        </ul>
        {file ? (
          <DiffView key={file.path} path={path} sha={commit.sha} file={file} />
        ) : (
          files && <p className="quiet pad">{t("noTextDiff")}</p>
        )}
      </div>
    </section>
  );
}

const MAX_LINES = 5000;

function DiffView({ path, sha, file }: { path: string; sha: string; file: FileChange }) {
  const { t } = useText();
  const [lines, setLines] = useState<string[] | null>(null);
  const [truncated, setTruncated] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    let current = true;
    api
      .diff(path, sha, file)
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
  }, [path, sha, file]);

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
