import { useEffect, useMemo, useState, useSyncExternalStore } from "react";
import {
  api, type AppError, asError, type Commit, type Effort, type Entry, type InboxItem, isSummary, type Link, type Project, type Repo, type Status,
  type Summary,
} from "./api";
import { CheckIcon, useRecentChecks } from "./Checks";
import { ago, type Key, type Language, useText } from "./i18n";
import { IssueByNumber } from "./Issues";
import { Markdown } from "./Markdown";
import { matching, repoValue } from "./match";
import { isDirty, type NoteFile, noteFile } from "./note";
import { PullDetail } from "./PullDetail";
import { ErrorNote, Note, WebLink } from "./ui";

export const STATUS: Record<Status, Key> = { active: "active", waiting: "waiting", maintenance: "maintenance", done: "finished" };

interface Props {
  folder: string;
  project: Project;
  repos: Repo[] | null;
  entries: Record<string, Entry>;
  version: number;
  onProject: (project: Project) => void;
  onBack: () => void;
  onOpenRepo: (path: string) => void;
  onConnect: (host: string) => void;
}

/** One project: what the user wrote on the left, what the repository says on the right. */
export function ProjectPage(props: Props) {
  const { folder, project, repos, entries, version, onProject, onBack, onOpenRepo, onConnect } = props;
  const { t } = useText();
  const file = noteFile(folder, project.id);
  const state = useSyncExternalStore(file.subscribe, file.read);
  file.onProject = onProject;
  useEffect(() => void file.check(), [file, version]);
  useEffect(() => () => void file.save(), [file]);

  const [item, setItem] = useState<{ link: Link; item: InboxItem } | null>(null);
  const found = matching(project.repo, repos ?? []);
  const repo = found.length === 1 ? found[0]! : null;
  const locked = (field: "status" | "next" | "repo") => state.text === null || state.conflict || project.locked.includes(field);

  if (item) {
    const own = { link: item.link, number: item.item.number, onBack: () => setItem(null) };
    return item.item.pull ? <PullDetail {...own} onChange={() => undefined} /> : <IssueByNumber {...own} />;
  }
  return (
    <div className="pane project">
      <div className="bar">
        <button onClick={() => void file.save().then(onBack)}>{t("back")}</button>
        <span className="quiet" role="status">
          {isDirty(state) ? (state.conflict || state.error ? t("notSaved") : t("saving")) : state.wrote && t("saved")}
        </span>
      </div>
      <header className="project-head">
        <h1>{project.name}</h1>
        <select
          aria-label={t("status")}
          disabled={locked("status")}
          value={project.status ?? ""}
          onChange={(e) => void file.setField("status", e.target.value)}
        >
          {project.status === null && <option value="">{t("noStatus")}</option>}
          {(Object.keys(STATUS) as Status[]).map((s) => (
            <option key={s} value={s}>
              {t(STATUS[s])}
            </option>
          ))}
        </select>
        {repo && <button onClick={() => onOpenRepo(repo.path)}>{t("openRepo")}</button>}
        {/^https?:\/\//i.test(project.url) && <WebLink url={project.url}>{project.url.replace(/^https?:\/\//i, "")}</WebLink>}
      </header>
      {state.error && <ErrorNote error={state.error} onRetry={() => void file.retry()} />}
      <div className="project-parts">
        <section aria-label={t("yourNotes")}>
          <label className="next-step">
            <strong>{t("nextStep")}</strong>
            <input
              value={state.next ?? project.next}
              disabled={locked("next")}
              placeholder={t(project.locked.includes("next") ? "err_notEditable" : "nextStepHelp")}
              onChange={(e) => file.typeNext(e.target.value, project.next)}
              onBlur={() => void file.save()}
              onKeyDown={(e) => e.key === "Enter" && void file.save()}
            />
          </label>
          <NoteEditor file={file} />
        </section>
        <section aria-label={t("fromRepository")}>
          <h2>{t("repository")}</h2>
          {!repos ? (
            <p className="quiet">{t("loading")}</p>
          ) : repo ? (
            <Facts
              key={repo.path}
              repo={repo}
              entry={entries[repo.path]}
              extraHours={project.extraHours}
              version={version}
              onConnect={onConnect}
              onItem={(link, item) => setItem({ link, item })}
            />
          ) : (
            <>
              <p className="quiet">
                {t(found.length ? "repoMany" : project.repo ? "repoMissing" : "repoNone", { name: project.repo })}
              </p>
              {repos.length > 0 && (
                <select
                  className="framed"
                  aria-label={t("chooseRepo")}
                  disabled={locked("repo")}
                  value=""
                  onChange={(e) => void file.setField("repo", e.target.value)}
                >
                  <option value="">{t("chooseRepo")}</option>
                  {(found.length ? found : repos).map((r) => (
                    <option key={r.path} value={repoValue(r, repos)}>
                      {repoValue(r, repos)}
                    </option>
                  ))}
                </select>
              )}
            </>
          )}
        </section>
      </div>
    </div>
  );
}

/** The text of a file, to read or to write. */
function NoteEditor({ file }: { file: NoteFile }) {
  const { t } = useText();
  const state = useSyncExternalStore(file.subscribe, file.read);
  const [writing, setWriting] = useState<boolean | null>(null);
  if (state.text === null) return state.error ? null : <p className="quiet">{t("loading")}</p>;
  // An empty note is there to be written.
  const open = writing ?? (!state.text.trim() || state.conflict);
  return (
    <div className="note-editor">
      <div className="bar">
        <h2>{t("note")}</h2>
        <div className="segmented" role="group" aria-label={t("note")}>
          <button aria-pressed={!open} onClick={() => setWriting(false)}>
            {t("readNote")}
          </button>
          <button aria-pressed={open} onClick={() => setWriting(true)}>
            {t("writeNote")}
          </button>
        </div>
      </div>
      {state.conflict && (
        <Note text={t("noteConflict")}>
          <button onClick={() => void file.solve(false)}>{t("takeFile")}</button>
          <button className="primary" onClick={() => void file.solve(true)}>
            {t("keepMine")}
          </button>
        </Note>
      )}
      {open ? (
        <textarea
          autoFocus={writing === true}
          aria-label={t("note")}
          value={state.text}
          onChange={(e) => {
            // Stays open when the last letter of an empty note makes it a text.
            setWriting(true);
            file.type(e.target.value);
          }}
          onBlur={() => void file.save()}
        />
      ) : state.text.trim() ? (
        <Markdown text={state.text} base="" />
      ) : (
        <p className="quiet">{t("emptyNote")}</p>
      )}
    </div>
  );
}

function duration(minutes: number, language: Language, t: ReturnType<typeof useText>["t"]) {
  if (minutes < 60) return t("minutes", { n: Math.round(minutes) });
  const hours = minutes / 60;
  return t("hours", { n: hours.toLocaleString(language, { maximumFractionDigits: hours < 10 ? 1 : 0 }) });
}

interface FactsProps {
  repo: Repo;
  entry: Entry | undefined;
  extraHours: number;
  version: number;
  onConnect: (host: string) => void;
  onItem: (link: Link, item: InboxItem) => void;
}

function Facts({ repo, entry, extraHours, version, onConnect, onItem }: FactsProps) {
  const { t } = useText();
  if (!entry) return <p className="quiet">{t("loading")}</p>;
  if (!isSummary(entry)) return <ErrorNote error={entry} />;
  return (
    <>
      <LocalFacts repo={repo} summary={entry} extraHours={extraHours} version={version} />
      {entry.link ? (
        <OpenItems link={entry.link} onItem={onItem} />
      ) : (
        <>
          <p className="quiet">{entry.remote ? t("noAccount", { host: entry.remote.host }) : t("noRemote")}</p>
          {entry.remote && <button onClick={() => onConnect(entry.remote!.host)}>{t("connect")}</button>}
        </>
      )}
    </>
  );
}

/** Each refresh brings new objects; keep the old one, so that the server is not asked again. */
function useSame<T>(value: T): T {
  const key = JSON.stringify(value);
  return useMemo(() => JSON.parse(key) as T, [key]);
}

function LocalFacts({ repo, summary, extraHours, version }: { repo: Repo; summary: Summary; extraHours: number; version: number }) {
  const { t, language } = useText();
  const [effort, setEffort] = useState<Effort | null>(null);
  const [last, setLast] = useState<Commit | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const checks = useRecentChecks(useSame(summary.link), version);
  useEffect(() => {
    let current = true;
    setError(null);
    api.effort(repo.path).then(
      (found) => current && setEffort(found),
      (e: unknown) => current && setError(asError(e)),
    );
    // The list has the commits of all branches; the current one is marked.
    api.log(repo.path, 0, 200).then(
      (commits) => current && setLast(commits.find((c) => c.refs.some((r) => r.head || r.kind === "head")) ?? null),
      () => current && setLast(null),
    );
    return () => {
      current = false;
    };
  }, [repo.path, summary.branch, summary.lastCommitAt]);
  const check = last && checks[last.sha];
  const total = effort ? effort.totalMinutes + extraHours * 60 : 0;
  const atLeast = (minutes: number) => t("atLeast", { time: duration(minutes, language, t) });
  const facts: [Key, React.ReactNode][] = [
    ["branch", summary.branch ?? t("detached")],
    [
      "lastCommit",
      summary.lastCommitAt === null ? (
        t("noCommits")
      ) : (
        <>
          {ago(summary.lastCommitAt, language)} {check && <CheckIcon state={check} />}
          {last && <span className="fact-detail">{last.subject}</span>}
        </>
      ),
    ],
    ["filesNotCommitted", summary.changed],
    ["notPushed", summary.ahead],
  ];
  if (effort) {
    facts.push(["last30Days", effort.recentMinutes ? atLeast(effort.recentMinutes) : t("nothing")]);
    facts.push(["totalTime", total ? atLeast(total) : t("nothing")]);
    facts.push(["daysWorked", effort.days]);
  }
  return (
    <>
      <dl className="facts">
        {facts.map(([name, value]) => (
          <div key={name}>
            <dt>{t(name)}</dt>
            <dd>{value}</dd>
          </div>
        ))}
      </dl>
      {effort?.bundled && !extraHours && <p className="quiet">{t("bundled")}</p>}
      {error && <ErrorNote error={error} />}
    </>
  );
}

/** The most the servers send at once. */
const PAGE = 100;

function OpenItems({ link: latest, onItem }: { link: Link; onItem: (link: Link, item: InboxItem) => void }) {
  const { t, language } = useText();
  const link = useSame(latest);
  const [items, setItems] = useState<InboxItem[] | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [round, setRound] = useState(0);
  useEffect(() => {
    let current = true;
    setError(null);
    api.openItems(link).then(
      (found) => current && setItems(found),
      (e: unknown) => current && setError(asError(e)),
    );
    return () => {
      current = false;
    };
    // Not on every return to the window, which would use up the request limit.
  }, [link, round]);
  const sorted = [...(items ?? [])].sort((a, b) => Date.parse(b.updatedAt) - Date.parse(a.updatedAt));
  return (
    <>
      <h2>
        {t("openItems")} {items && <span className="quiet">{items.length >= PAGE ? `${PAGE}+` : items.length}</span>}
      </h2>
      {error && <ErrorNote error={error} onRetry={() => setRound(round + 1)} />}
      {!items && !error && <p className="quiet">{t("loading")}</p>}
      {items?.length === 0 && <p className="quiet">{t("nothingOpen")}</p>}
      <ul className="rows">
        {sorted.map((i) => (
          <li key={`${i.pull} ${i.number}`}>
            <button onClick={() => onItem(link, i)}>
              <span className="grow">
                {i.title}
                <span className="item-project">
                  {t(i.pull ? "request" : "issue")} {i.pull && link.kind === "gitlab" ? "!" : "#"}
                  {i.number}, {ago(i.updatedAt, language)}
                </span>
              </span>
            </button>
          </li>
        ))}
      </ul>
    </>
  );
}
