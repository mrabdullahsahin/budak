import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { version } from "../package.json";
import { api, type AppError, asError, type Commit, type Config, type Entry, isSummary, type Link, type Progress, type Repo, type Steps, type Summary } from "./api";
import { Branches } from "./Branches";
import { Changes, offerDraft } from "./Changes";
import { useRecentChecks } from "./Checks";
import { FileView } from "./FileView";
import { History } from "./History";
import { ago, type Key, LanguageContext, pickLanguage, useText } from "./i18n";
import { Inbox, useWaiting } from "./Inbox";
import { Issues } from "./Issues";
import { Projects } from "./Projects";
import { Pulls } from "./Pulls";
import { Rebase } from "./Rebase";
import { Settings } from "./Settings";
import { AccountsContext, Counts, ErrorNote, Icon, Note, OpenFile } from "./ui";

const PARALLEL = 6;

export function App() {
  const [config, setConfig] = useState<Config | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    api.config().then(setConfig, (e: unknown) => setError(asError(e)));
  }, []);
  const language = pickLanguage(config?.language ?? null);
  useEffect(() => {
    document.documentElement.lang = language;
  }, [language]);

  return (
    <LanguageContext value={language}>
      {error && <ErrorNote error={error} />}
      {config && (
        <AccountsContext value={config.accounts}>
          <Workspace config={config} setConfig={setConfig} />
        </AccountsContext>
      )}
    </LanguageContext>
  );
}

type Sort = "recent" | "changed" | "name";
const SORTS: Record<Sort, Key> = { recent: "sortRecent", changed: "sortChanged", name: "sortName" };

function readSort(): Sort {
  const saved = localStorage.getItem("sort") ?? "";
  return saved in SORTS ? (saved as Sort) : "recent";
}

/** These stand where the path of the selected repository would be. */
const INBOX = "budak:inbox";
const PROJECTS = "budak:projects";

const DOWNLOAD = {
  en: "https://mrabdullahsahin.github.io/budak/download/",
  tr: "https://mrabdullahsahin.github.io/budak/tr/indir/",
};
const DAY = 86_400_000;

interface UpdateCheck {
  at: number;
  /** The version that asked; after an update the old answer no longer counts. */
  by: string;
  found: string | null;
}

/** The newer version, if one is out. Asks at most once a day, and stays silent if it cannot. */
function useUpdate(enabled: boolean): string | null {
  const [found, setFound] = useState<string | null>(null);
  useEffect(() => {
    setFound(null);
    if (!enabled) return;
    const check = async () => {
      const last = JSON.parse(localStorage.getItem("updateCheck") ?? "null") as UpdateCheck | null;
      if (last?.by === version && Date.now() - last.at < DAY) return setFound(last.found);
      const found = await api.newerVersion().catch(() => null);
      localStorage.setItem("updateCheck", JSON.stringify({ at: Date.now(), by: version, found } satisfies UpdateCheck));
      setFound(found);
    };
    void check();
    // Budak can stay open for weeks.
    const timer = setInterval(() => void check(), DAY / 24);
    return () => clearInterval(timer);
  }, [enabled]);
  return found;
}

function Workspace({ config, setConfig }: { config: Config; setConfig: (c: Config) => void }) {
  const { t, language } = useText();
  const [repos, setRepos] = useState<Repo[] | null>(null);
  const [entries, setEntries] = useState<Record<string, Entry>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const [filter, setFilter] = useState("");
  const [sort, setSort] = useState<Sort>(readSort);
  const [settings, setSettings] = useState<{ host: string | null } | null>(null);
  const [version, setVersion] = useState(0);
  const [error, setError] = useState<AppError | null>(null);
  const run = useRef(0);

  const readOne = useCallback(async (path: string) => {
    const entry: Entry = await api.summary(path).catch(asError);
    setEntries((old) => ({ ...old, [path]: entry }));
  }, []);

  const refresh = useCallback(async () => {
    const id = ++run.current;
    try {
      const found = await api.scan();
      if (id !== run.current) return;
      setRepos(found);
      setVersion((v) => v + 1);
      const queue = [...found];
      const worker = async () => {
        for (let r = queue.shift(); r && id === run.current; r = queue.shift()) await readOne(r.path);
      };
      await Promise.all(Array.from({ length: PARALLEL }, worker));
    } catch (e) {
      setError(asError(e));
    }
  }, [readOne]);

  // Accounts decide which repositories have issues, so they matter here too.
  useEffect(() => void refresh(), [refresh, config.folders, config.accounts]);

  // Work done in a terminal or editor shows up when the window is used again.
  useEffect(() => {
    const onFocus = () => void refresh();
    window.addEventListener("focus", onFocus);
    return () => window.removeEventListener("focus", onFocus);
  }, [refresh]);

  const addFolder = async () => {
    try {
      const changed = await api.pickFolder();
      if (changed) setConfig(changed);
    } catch (e) {
      setError(asError(e));
    }
  };

  const update = useUpdate(config.checkUpdates);

  const { waiting, reload } = useWaiting(config.accounts, version);
  /** One per project, even if it is cloned twice. */
  const links = useMemo(() => {
    const found = new Map<string, Link>();
    for (const r of repos ?? []) {
      const entry = entries[r.path];
      if (isSummary(entry) && entry.link) found.set(`${entry.link.accountId} ${entry.link.project}`, entry.link);
    }
    return [...found.values()];
  }, [repos, entries]);

  const visible = useMemo(() => {
    const words = filter.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    const found = (repos ?? []).filter((r) => {
      const text = `${r.name} ${r.path}`.toLocaleLowerCase();
      return words.every((w) => text.includes(w));
    });
    // Repositories arrive sorted by name, and sorting keeps that order for equal values.
    const value = (r: Repo) => {
      const entry = entries[r.path];
      if (!isSummary(entry)) return 0;
      const time = entry.lastCommitAt ?? 0;
      return sort === "changed" && entry.changed > 0 ? time + 1e12 : time;
    };
    return sort === "name" ? found : found.sort((a, b) => value(b) - value(a));
  }, [repos, entries, filter, sort]);
  const repo = repos?.find((r) => r.path === selected);

  return (
    <div className="app">
      <nav className="sidebar" aria-label={t("repositories")}>
        <div className="titlebar" data-tauri-drag-region />
        {config.showProjects && (
          <button className="inbox-button" aria-current={selected === PROJECTS} onClick={() => setSelected(PROJECTS)}>
            <Icon name="board" />
            <span>{t("projects")}</span>
          </button>
        )}
        {config.accounts.length > 0 && (
          <button className="inbox-button" aria-current={selected === INBOX} onClick={() => setSelected(INBOX)}>
            <Icon name="inbox" />
            <span>{t("inbox")}</span>
            {waiting && waiting.entries.length > 0 && <strong>{waiting.entries.length}</strong>}
          </button>
        )}
        <input
          type="search"
          placeholder={t("filter")}
          aria-label={t("filter")}
          value={filter}
          onChange={(e) => setFilter(e.target.value)}
        />
        <div className="list-head">
          <span>
            {t("repositories")} {visible.length > 0 && visible.length}
          </span>
          <select
            aria-label={t("sort")}
            value={sort}
            onChange={(e) => {
              const next = e.target.value as Sort;
              setSort(next);
              localStorage.setItem("sort", next);
            }}
          >
            {(Object.keys(SORTS) as Sort[]).map((s) => (
              <option key={s} value={s}>
                {t(SORTS[s])}
              </option>
            ))}
          </select>
        </div>
        <ul>
          {visible.map((r) => (
            <RepoRow
              key={r.path}
              repo={r}
              entry={entries[r.path]}
              selected={r.path === selected}
              onSelect={() => setSelected(r.path)}
            />
          ))}
        </ul>
        {config.folders.length > 0 && repos && !visible.length && (
          <p className="quiet pad">{t(repos.length ? "noMatch" : "noRepos")}</p>
        )}
        {update && (
          <button className="update" onClick={() => void api.openUrl(DOWNLOAD[language])}>
            {t("newVersion", { v: update })}
            <Icon name="external" />
          </button>
        )}
        <footer>
          <button className="quiet-button" onClick={() => setSettings({ host: null })}>
            <Icon name="settings" />
            {t("settings")}
          </button>
          <button className="plain-icon" onClick={() => (void refresh(), void reload())} aria-label={t("refresh")} title={t("refresh")}>
            <Icon name="refresh" />
          </button>
        </footer>
      </nav>
      <main>
        {error && <ErrorNote error={error} onRetry={() => (setError(null), void refresh())} />}
        {selected === PROJECTS && config.showProjects ? (
          <Projects
            config={config}
            repos={repos}
            entries={entries}
            version={version}
            onConfig={setConfig}
            onOpenRepo={setSelected}
            onConnect={(host) => setSettings({ host })}
          />
        ) : selected === INBOX && config.accounts.length > 0 ? (
          <Inbox accounts={config.accounts} links={links} waiting={waiting} onReload={reload} />
        ) : repo ? (
          <RepoView
            key={repo.path}
            repo={repo}
            entry={entries[repo.path]}
            version={version}
            onChanged={async () => {
              await readOne(repo.path);
              setVersion((v) => v + 1);
            }}
            onConnect={(host) => setSettings({ host })}
            onServerChanged={() => void reload()}
          />
        ) : (
          <div className="blank" data-tauri-drag-region>
            <p>{t(config.folders.length ? "pickRepo" : "noFolders")}</p>
            {!config.folders.length && (
              <button className="primary" onClick={() => void addFolder()}>
                {t("addFolder")}
              </button>
            )}
          </div>
        )}
      </main>
      {settings && (
        <Settings
          config={config}
          host={settings.host}
          onChange={setConfig}
          onAddFolder={() => void addFolder()}
          onClose={() => setSettings(null)}
        />
      )}
    </div>
  );
}

function RepoRow(props: { repo: Repo; entry: Entry | undefined; selected: boolean; onSelect: () => void }) {
  const { t, language } = useText();
  const { repo, entry } = props;
  return (
    <li>
      <button className="repo" aria-current={props.selected} onClick={props.onSelect} title={repo.path}>
        <span className="name">{repo.name}</span>
        {isSummary(entry) && entry.lastCommitAt && <span className="when">{ago(entry.lastCommitAt, language)}</span>}
        <span className="branch">{isSummary(entry) ? (entry.branch ?? t("detached")) : (entry?.message ?? "")}</span>
        {isSummary(entry) && <Counts s={entry} />}
      </button>
    </li>
  );
}

type Tab = "changes" | "history" | "issues" | "pulls";

interface RepoViewProps {
  repo: Repo;
  entry: Entry | undefined;
  version: number;
  onChanged: () => Promise<void>;
  onConnect: (host: string) => void;
  /** Something changed on the server that the inbox counts. */
  onServerChanged: () => void;
}

function RepoView({ repo, entry, version, onChanged, onConnect, onServerChanged }: RepoViewProps) {
  const { t } = useText();
  const summary = isSummary(entry) ? entry : null;
  // Unfinished work is the likeliest reason to open a repository that has some.
  const [tab, setTab] = useState<Tab>(summary?.changed ? "changes" : "history");
  const [working, setWorking] = useState(false);
  const [branches, setBranches] = useState<{ start: Commit | null } | null>(null);
  const [error, setError] = useState<AppError | null>(null);

  // Each refresh returns a new object; keep the old one so open lists do not reload.
  const linkKey = JSON.stringify(summary?.link ?? null);
  const link = useMemo(() => JSON.parse(linkKey) as Summary["link"], [linkKey]);

  const checks = useRecentChecks(link, version);

  const [steps, setSteps] = useState<Steps>({ undo: null, redo: null });
  const [progress, setProgress] = useState<Progress | null>(null);
  useEffect(() => {
    let current = true;
    void Promise.all([api.undoSteps(repo.path), api.progress(repo.path)]).then(
      ([steps, progress]) => {
        if (!current) return;
        setSteps(steps);
        setProgress(progress);
      },
      (e: unknown) => current && setError(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [repo.path, version]);

  const [upToDate, setUpToDate] = useState(false);
  const [draftRound, setDraftRound] = useState(0);
  /** What stands in place of the tabs' content. */
  const [over, setOver] = useState<"rebase" | { file: string } | null>(null);

  const sync = async (work: () => Promise<unknown>) => {
    setWorking(true);
    setError(null);
    setUpToDate(false);
    try {
      const outcome = await work();
      if (outcome === "nothing") setUpToDate(true);
      if (outcome === "conflicts") {
        setOver(null);
        setTab("changes");
      }
    } catch (e) {
      setError(asError(e));
    }
    // Also after a failure: a refused push has usually learned that the server is ahead.
    await onChanged();
    setWorking(false);
  };

  /** For what shows its result and its errors itself. */
  const locally = async <T,>(work: () => Promise<T>): Promise<T> => {
    setWorking(true);
    try {
      return await work();
    } finally {
      await onChanged();
      setWorking(false);
    }
  };

  const undo = async () => {
    const message = await api.undo(repo.path, steps.undo!);
    if (message === null) return;
    offerDraft(repo.path, message);
    setDraftRound((n) => n + 1);
  };
  const stepName = (kind: "undo" | "redo") => {
    const step = steps[kind];
    return step ? t(`${kind}Step`, { action: t(`act_${step.action}`), subject: step.subject }) : t(kind);
  };

  const tabs: [Tab, string][] = [
    ["changes", summary?.changed ? `${t("changes")} ${summary.changed}` : t("changes")],
    ["history", t("history")],
    ["issues", t("issues")],
    ["pulls", t(link?.kind === "gitlab" ? "mergeRequests" : "pulls")],
  ];

  return (
    <>
      <header className="repo-head" data-tauri-drag-region>
        <h1 data-tauri-drag-region>{repo.name}</h1>
        {summary && (
          <p data-tauri-drag-region>
            <button
              className="branch"
              onClick={() => setBranches({ start: null })}
              aria-label={`${t("branches")}: ${summary.branch ?? t("detached")}`}
              title={t("branchesHelp")}
            >
              <Icon name="branch" />
              <span>{summary.branch ?? t("detached")}</span>
            </button>
            {summary.conflicted > 0 && <span className="conflict">{t("conflicts", { n: summary.conflicted })}</span>}
          </p>
        )}
        {(["undo", "redo"] as const).map((kind) => (
          <button
            key={kind}
            className="plain-icon"
            disabled={working || !steps[kind] || progress !== null}
            onClick={() => void sync(kind === "undo" ? undo : () => api.redo(repo.path, steps.redo!))}
            aria-label={stepName(kind)}
            title={stepName(kind)}
          >
            <Icon name={kind} />
          </button>
        ))}
        {summary?.webUrl && (
          <button
            className="plain-icon"
            onClick={() => void api.openUrl(summary.webUrl!)}
            aria-label={t("openInBrowser")}
            title={summary.webUrl}
          >
            <Icon name="external" />
          </button>
        )}
        {summary?.hasRemote && (
          <>
            <button
              className="plain-icon"
              disabled={working}
              onClick={() => void sync(() => api.fetch(repo.path))}
              aria-label={t("fetch")}
              title={t("fetch")}
            >
              <Icon name="refresh" />
            </button>
            {summary.upstream && (
              <button disabled={working || progress !== null} onClick={() => void sync(() => api.pullBranch(repo.path, "ask"))}>
                <Icon name="pull" />
                {t("pull")}
                {summary.behind > 0 && <strong>{summary.behind}</strong>}
              </button>
            )}
            {summary.branch && summary.lastCommitAt !== null && (
              <button
                disabled={working || progress !== null || (summary.upstream !== null && summary.ahead === 0)}
                onClick={() => void sync(() => api.push(repo.path))}
              >
                <Icon name="push" />
                {t(summary.upstream ? "push" : "publish")}
                {summary.ahead > 0 && <strong>{summary.ahead}</strong>}
              </button>
            )}
          </>
        )}
      </header>
      <div className="tabs" role="tablist">
        {tabs.map(([id, name]) => (
          <button key={id} role="tab" aria-selected={tab === id} onClick={() => (setTab(id), setOver(null))}>
            {name}
          </button>
        ))}
      </div>
      {error && (
        <ErrorNote error={error}>
          {error.kind === "diverged" && (
            <>
              <button disabled={working} onClick={() => void sync(() => api.pullBranch(repo.path, "merge"))}>
                {t("mergePull")}
              </button>{" "}
              <button disabled={working} onClick={() => void sync(() => api.pullBranch(repo.path, "rebase"))}>
                {t("rebasePull")}
              </button>
            </>
          )}
        </ErrorNote>
      )}
      {upToDate && (
        <Note text={t("upToDate")}>
          <button onClick={() => setUpToDate(false)}>{t("ok")}</button>
        </Note>
      )}
      {progress && (
        <Note text={describe(progress, t)}>
          <button disabled={working} title={t("giveUpHelp")} onClick={() => void sync(() => api.abort(repo.path))}>
            {t("giveUp")}
          </button>
          <button className="primary" disabled={working || progress.conflicts > 0} onClick={() => void sync(() => api.resume(repo.path))}>
            {t("goOn")}
          </button>
        </Note>
      )}
      {over === "rebase" && (
        <Rebase
          path={repo.path}
          version={version}
          busy={working}
          onApply={(plan) => void sync(() => api.rewrite(repo.path, plan).then((o) => (setOver(null), o)))}
          onClose={() => setOver(null)}
        />
      )}
      {over && over !== "rebase" && (
        <FileView key={over.file} path={repo.path} file={over.file} onBack={() => setOver(null)} />
      )}
      <OpenFile value={(file) => setOver({ file })}>
      <div className="tab-body" hidden={over !== null}>
      {tab === "changes" ? (
        summary && <Changes path={repo.path} version={version} summary={summary} progress={progress} draftRound={draftRound} onChanged={onChanged} />
      ) : tab === "history" ? (
        <History
          path={repo.path}
          version={version}
          link={link}
          checks={checks}
          branch={summary?.branch ?? null}
          canEdit={!progress && !!summary?.branch && summary.lastCommitAt !== null && (!summary.upstream || summary.ahead > 0)}
          busy={working || progress !== null}
          onBranch={(start) => setBranches({ start })}
          onRun={(work) => void sync(work)}
          onEdit={() => setOver("rebase")}
        />
      ) : link ? (
        tab === "issues" ? (
          <Issues key={linkKey} link={link} />
        ) : (
          // A merge on the server is new work for the local branches.
          <Pulls
            // Another branch can belong to another project, where the numbers mean something else.
            key={linkKey}
            path={repo.path}
            version={version}
            link={link}
            busy={working}
            unfinished={progress !== null}
            checks={checks}
            onPush={(branch) => locally(() => api.pushBranch(repo.path, branch))}
            onTake={(pull, stash) => locally(() => api.takePull(repo.path, link, pull, stash))}
            onChange={() => (onServerChanged(), void sync(() => api.fetch(repo.path)))}
          />
        )
      ) : (
        summary && (
          <div className="blank">
            <p>{summary.remote ? t("noAccount", { host: summary.remote.host }) : t("noRemote")}</p>
            {summary.remote && (
              <button className="primary" onClick={() => onConnect(summary.remote!.host)}>
                {t("connect")}
              </button>
            )}
          </div>
        )
      )}
      </div>
      </OpenFile>
      {branches && (
        <Branches path={repo.path} start={branches.start} onChanged={onChanged} onRun={(work) => void sync(work)} onClose={() => setBranches(null)} />
      )}
    </>
  );
}

function describe({ operation, what, step, conflicts }: Progress, t: ReturnType<typeof useText>["t"]) {
  const now = t(`now_${operation}`, { name: what, step: step?.[0] ?? 1, all: step?.[1] ?? 1 });
  const left = conflicts === 0 ? t("allSolved") : conflicts === 1 ? t("oneLeftToSolve") : t("leftToSolve", { n: conflicts });
  return `${now}. ${left}`;
}
