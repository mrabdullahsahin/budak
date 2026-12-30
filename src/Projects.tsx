import { useCallback, useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Board, type Config, type Entry, isSummary, type Project, type Repo, type Status } from "./api";
import { ago, useText } from "./i18n";
import { fileName, matching, repoValue } from "./match";
import { ProjectPage, STATUS } from "./Project";
import { Counts, ErrorNote, Menu } from "./ui";

const COLUMNS = Object.keys(STATUS) as Status[];
/** More than this at once is a sign that nothing gets finished. */
const MANY = 3;
/** Pixels before a press becomes a drag. */
const DISTANCE = 5;

interface Props {
  config: Config;
  repos: Repo[] | null;
  entries: Record<string, Entry>;
  version: number;
  onConfig: (config: Config) => void;
  onOpenRepo: (path: string) => void;
  onConnect: (host: string) => void;
}

/** What all projects are about and what comes next, from the files in the notes folder. */
export function Projects(props: Props) {
  const { t } = useText();
  const [error, setError] = useState<AppError | null>(null);
  const choose = () =>
    api.pickNotesFolder().then(
      (changed) => changed && props.onConfig(changed),
      (e: unknown) => setError(asError(e)),
    );
  if (props.config.notesFolder !== null) return <BoardView key={props.config.notesFolder} {...props} />;
  return (
    <>
      {error && <ErrorNote error={error} />}
      <div className="blank">
        <p>{t("whereNotes")}</p>
        <button className="primary" onClick={() => void choose()}>
          {t("chooseFolder")}
        </button>
      </div>
    </>
  );
}

function BoardView({ config, repos, entries, version, onOpenRepo, onConnect }: Props) {
  const { t } = useText();
  const [board, setBoard] = useState<Board | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [failed, setFailed] = useState<AppError | null>(null);
  const [adding, setAdding] = useState(false);
  const [open, setOpen] = useState<string | null>(null);

  const run = useRef(0);
  /** Projects that are being written. What was read before that is out of date. */
  const writing = useRef(new Set<string>());
  const load = useCallback(async () => {
    const id = ++run.current;
    try {
      const found = await api.board();
      if (id !== run.current || writing.current.size) return;
      setBoard(found);
      setFailed(null);
    } catch (e) {
      if (id === run.current) setFailed(asError(e));
    }
  }, []);
  useEffect(() => void load(), [load, version]);

  const put = (project: Project) =>
    setBoard((old) => old && { ...old, projects: old.projects.map((p) => (p.id === project.id ? project : p)) });

  /** Shows the new place at once, and goes back if it cannot be saved. */
  const move = async (project: Project, status: Status) => {
    if (project.status === status || writing.current.has(project.id)) return;
    setError(null);
    writing.current.add(project.id);
    put({ ...project, status });
    try {
      put(await api.setProjectField(project, "status", status));
    } catch (e) {
      put(project);
      setError(asError(e));
    }
    writing.current.delete(project.id);
    await load();
  };

  const time = (project: Project) => {
    const found = project.repo ? matching(project.repo, repos ?? []) : [];
    const entry = found.length === 1 ? entries[found[0]!.path] : undefined;
    return isSummary(entry) ? (entry.lastCommitAt ?? 0) : 0;
  };

  // If the file disappears, the page stays, because what was typed may only be there.
  const last = useRef<Project | null>(null);
  last.current = board?.projects.find((p) => p.id === open) ?? last.current;
  const shown = open !== null && last.current?.id === open ? last.current : null;
  if (shown) {
    return (
      <ProjectPage
        key={shown.id}
        folder={config.notesFolder!}
        project={shown}
        repos={repos}
        entries={entries}
        version={version}
        onProject={(p) => {
          run.current++; // what is being read right now is older
          put(p);
        }}
        // Saving a note changes the version, which the board needs to know.
        onBack={() => void load().then(() => setOpen(null))}
        onOpenRepo={onOpenRepo}
        onConnect={onConnect}
      />
    );
  }

  return (
    <div className="pane">
      <div className="bar">
        <h1>{t("projects")}</h1>
        {!adding && <button onClick={() => setAdding(true)}>{t("addProject")}</button>}
      </div>
      {error && <ErrorNote error={error} />}
      {failed && <ErrorNote error={failed} onRetry={() => void load()} />}
      {board?.problems.map((p) => <ErrorNote key={p.name} error={p.error} />)}
      {adding && <NewProject repos={repos ?? []} onClose={() => setAdding(false)} onAdded={() => (setAdding(false), void load())} />}
      {!board && !failed && <p className="quiet">{t("loading")}</p>}
      {board && !board.projects.length && !adding && <Pick repos={repos} onAdded={load} />}
      {board && board.projects.length > 0 && (
        <Columns
          // Files arrive sorted by name, and sorting keeps that order for equal times.
          projects={[...board.projects].sort((a, b) => time(b) - time(a))}
          repos={repos ?? []}
          entries={entries}
          onMove={(p, s) => void move(p, s)}
          onOpen={setOpen}
          onOpenRepo={onOpenRepo}
        />
      )}
    </div>
  );
}

interface ColumnsProps {
  projects: Project[];
  repos: Repo[];
  entries: Record<string, Entry>;
  onMove: (project: Project, status: Status) => void;
  onOpen: (id: string) => void;
  onOpenRepo: (path: string) => void;
}

interface Drag {
  project: Project;
  from: { x: number; y: number };
  by: { x: number; y: number } | null;
  over: Status | null;
}

function Columns({ projects, repos, entries, onMove, onOpen, onOpenRepo }: ColumnsProps) {
  const { t } = useText();
  const [showDone, setShowDone] = useState(false);
  const [drag, setDrag] = useState<Drag | null>(null);
  const box = useRef<HTMLDivElement>(null);

  /** Another column means another element, which takes the focus away. */
  const moved = useRef<string | null>(null);
  useEffect(() => {
    if (moved.current === null || !box.current) return;
    const cards = [...box.current.querySelectorAll<HTMLElement>(".card")];
    const card = cards.find((c) => c.dataset.id === moved.current);
    (card?.querySelector<HTMLElement>(".menu button") ?? box.current.querySelector<HTMLElement>(".column-toggle"))?.focus();
    moved.current = null;
  }, [projects]);

  const follow = (e: PointerEvent) => {
    if (!drag) return;
    const by = { x: e.clientX - drag.from.x, y: e.clientY - drag.from.y };
    if (!drag.by && Math.hypot(by.x, by.y) < DISTANCE) return;
    const columns = [...(box.current?.querySelectorAll<HTMLElement>("[data-status]") ?? [])];
    const over = columns.find((c) => {
      const r = c.getBoundingClientRect();
      return e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    });
    setDrag({ ...drag, by, over: (over?.dataset.status as Status | undefined) ?? null });
  };
  /** The browser reports a click after a drag, which must not open the project. */
  const wasDrag = useRef(false);
  const drop = () => {
    wasDrag.current = !!drag?.by;
    if (drag?.by && drag.over) onMove(drag.project, drag.over);
    setDrag(null);
  };
  const latest = useRef({ follow, drop });
  latest.current = { follow, drop };
  const dragging = drag !== null;
  // On the window, so that leaving the card does not end it halfway.
  useEffect(() => {
    if (!dragging) return;
    const onMovePointer = (e: PointerEvent) => latest.current.follow(e);
    const onUp = () => latest.current.drop();
    const onCancel = () => setDrag(null);
    const onKey = (e: KeyboardEvent) => e.key === "Escape" && setDrag(null);
    window.addEventListener("pointermove", onMovePointer);
    window.addEventListener("pointerup", onUp);
    window.addEventListener("pointercancel", onCancel);
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("pointermove", onMovePointer);
      window.removeEventListener("pointerup", onUp);
      window.removeEventListener("pointercancel", onCancel);
      window.removeEventListener("keydown", onKey);
    };
  }, [dragging]);

  const card = (project: Project) => (
    <Card
      key={project.id}
      project={project}
      repos={repos}
      entries={entries}
      by={drag?.project.id === project.id ? drag.by : null}
      onOpen={() => !wasDrag.current && onOpen(project.id)}
      onPress={(e) => {
        wasDrag.current = false;
        setDrag({ project, from: { x: e.clientX, y: e.clientY }, by: null, over: null });
      }}
      onStatus={(status) => {
        moved.current = project.id;
        onMove(project, status);
      }}
      onOpenRepo={onOpenRepo}
    />
  );
  const lost = projects.filter((p) => p.status === null);

  return (
    <div className="board" ref={box}>
      {lost.length > 0 && (
        <section className="column" aria-label={t("noStatus")}>
          <h2>
            {t("noStatus")} <span className="quiet">{lost.length}</span>
          </h2>
          <ul>{lost.map(card)}</ul>
        </section>
      )}
      {COLUMNS.map((status) => {
        const own = projects.filter((p) => p.status === status);
        const folded = status === "done" && !showDone;
        return (
          <section
            key={status}
            className={`column${folded ? " folded" : ""}${drag?.over === status ? " over" : ""}`}
            data-status={status}
            aria-label={t(STATUS[status])}
          >
            <h2>
              {status === "done" ? (
                <button className="column-toggle" aria-expanded={showDone} onClick={() => setShowDone(!showDone)}>
                  {t("finished")} <span className="quiet">{own.length}</span>
                </button>
              ) : (
                <>
                  {t(STATUS[status])} <span className="quiet">{own.length}</span>
                </>
              )}
            </h2>
            {status === "active" && own.length > MANY && <p className="quiet">{t("manyActive", { n: own.length })}</p>}
            {!folded && <ul>{own.map(card)}</ul>}
          </section>
        );
      })}
    </div>
  );
}

interface CardProps {
  project: Project;
  repos: Repo[];
  entries: Record<string, Entry>;
  /** How far it was dragged. */
  by: { x: number; y: number } | null;
  onOpen: () => void;
  onPress: (e: React.PointerEvent) => void;
  onStatus: (status: Status) => void;
  onOpenRepo: (path: string) => void;
}

function Card({ project, repos, entries, by, onOpen, onPress, onStatus, onOpenRepo }: CardProps) {
  const { t, language } = useText();
  const found = matching(project.repo, repos);
  const repo = found.length === 1 ? found[0]! : null;
  const entry = repo ? entries[repo.path] : undefined;
  return (
    <li
      className={`card${by ? " dragged" : ""}`}
      data-id={project.id}
      style={by ? { transform: `translate(${by.x}px, ${by.y}px)` } : undefined}
      onPointerDown={(e) => {
        if (e.button === 0 && !(e.target as Element).closest(".menu")) onPress(e);
      }}
    >
      <div className="card-head">
        <button className="card-name" onClick={onOpen}>
          {project.name}
        </button>
        <Menu label={`${t("changeStatus")}: ${project.name}`}>
          {COLUMNS.filter((s) => s !== project.status).map((s) => (
            <button key={s} onClick={() => onStatus(s)}>
              {t("moveTo", { status: t(STATUS[s]) })}
            </button>
          ))}
          {repo && <button onClick={() => onOpenRepo(repo.path)}>{t("openRepo")}</button>}
        </Menu>
      </div>
      {project.next ? (
        <p>{project.next}</p>
      ) : (
        project.status === "active" && !project.locked.includes("next") && <p className="quiet">{t("noNextStep")}</p>
      )}
      {isSummary(entry) && (
        <div className="card-foot">
          {entry.lastCommitAt && <span className="when">{ago(entry.lastCommitAt, language)}</span>}
          <Counts s={entry} />
        </div>
      )}
    </li>
  );
}

function NewProject({ repos, onClose, onAdded }: { repos: Repo[]; onClose: () => void; onAdded: () => void }) {
  const { t } = useText();
  const [name, setName] = useState("");
  const [path, setPath] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError(null);
    const repo = repos.find((r) => r.path === path);
    try {
      await api.createProject(name.trim(), repo ? repoValue(repo, repos) : null, "active");
      onAdded();
    } catch (e) {
      setError(asError(e));
      setSaving(false);
    }
  };
  return (
    <form className="form new-project" onSubmit={(e) => void submit(e)}>
      <label>
        {t("projectName")}
        <input autoFocus required value={name} onChange={(e) => setName(e.target.value)} />
      </label>
      <label>
        {t("repositoryOptional")}
        <select
          value={path}
          onChange={(e) => {
            setPath(e.target.value);
            const repo = repos.find((r) => r.path === e.target.value);
            if (repo && !name.trim()) setName(fileName(repo.name));
          }}
        >
          <option value="">{t("noRepository")}</option>
          {repos.map((r) => (
            <option key={r.path} value={r.path}>
              {repoValue(r, repos)}
            </option>
          ))}
        </select>
      </label>
      {error && <ErrorNote error={error} />}
      <div className="actions">
        <button type="button" onClick={onClose}>
          {t("cancel")}
        </button>
        <button className="primary" disabled={saving || !name.trim()}>
          {t("addProject")}
        </button>
      </div>
    </form>
  );
}

/** Fills an empty folder. Nothing is chosen beforehand. */
function Pick({ repos, onAdded }: { repos: Repo[] | null; onAdded: () => Promise<void> }) {
  const { t } = useText();
  const [chosen, setChosen] = useState<string[]>([]);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  if (!repos) return <p className="quiet">{t("loading")}</p>;
  if (!repos.length) return <p className="quiet">{t("noProjects")}</p>;
  const add = async () => {
    setSaving(true);
    setError(null);
    try {
      for (const repo of repos.filter((r) => chosen.includes(r.path))) {
        const value = repoValue(repo, repos);
        await api.createProject(fileName(value), value, "waiting");
      }
    } catch (e) {
      setError(asError(e));
    }
    setSaving(false);
    await onAdded();
  };
  return (
    <div className="pick">
      <p>{t("pickProjects")}</p>
      {error && <ErrorNote error={error} />}
      <ul>
        {repos.map((r) => (
          <li key={r.path}>
            <label className="check" title={r.path}>
              <input
                type="checkbox"
                checked={chosen.includes(r.path)}
                onChange={(e) => setChosen((old) => (e.target.checked ? [...old, r.path] : old.filter((p) => p !== r.path)))}
              />
              {repoValue(r, repos)}
            </label>
          </li>
        ))}
      </ul>
      <button className="primary" disabled={saving || !chosen.length} onClick={() => void add()}>
        {t("addChosen", { n: chosen.length })}
      </button>
    </div>
  );
}
