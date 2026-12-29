import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  api, type AppError, asError, type FileDiff, type Link, type MergeMethod, type Note as ServerNote, type Place,
  type PullDetail as Detail, type Verdict,
} from "./api";
import { Checks } from "./Checks";
import { ago, type Key, useText } from "./i18n";
import { Markdown } from "./Markdown";
import { Meta } from "./Meta";
import { type PatchLine, parsePatch } from "./patch";
import { ErrorNote, Icon, Note, useLogin, WebLink } from "./ui";

interface Props {
  link: Link;
  number: number;
  onBack: () => void;
  /** Missing where there is no local repository. */
  onTake?: (pull: Detail, stash: boolean) => Promise<string>;
  /** The local repository is in use. */
  busy?: boolean;
  /** After a merge or a change of state, so lists and local branches can follow. */
  onChange?: () => void;
}

/** The server works out in the background whether merging is possible. */
const CHECK_AGAIN = [2000, 4000, 8000, 15_000];

export function PullDetail({ link, number, onBack, onTake, busy: localBusy, onChange }: Props) {
  const { t, language } = useText();
  const me = useLogin(link);
  const [pull, setPull] = useState<Detail | null>(null);
  const [notes, setNotes] = useState<ServerNote[]>([]);
  const [files, setFiles] = useState<FileDiff[] | null>(null);
  const [tab, setTab] = useState<"talk" | "files">("talk");
  const [sawFiles, setSawFiles] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  const [message, setMessage] = useState<string | null>(null);
  /** The version whose files are shown. */
  const head = useRef("");
  const alive = useRef(true);
  useEffect(() => {
    alive.current = true;
    return () => {
      alive.current = false;
    };
  }, []);

  const load = useCallback(async () => {
    try {
      // What is approved or merged has to be what is shown. If new commits arrive while this
      // loads, the parts would not belong together, so it starts again.
      for (let attempt = 0; attempt < 5; attempt++) {
        const before = await api.pull(link, number);
        const [said, changed] = await Promise.all([api.notes(link, number), api.pullFiles(link, number)]);
        const detail = await api.pull(link, number);
        if (!alive.current) return;
        if (detail.headSha !== before.headSha) continue;
        head.current = detail.headSha;
        setPull(detail);
        setNotes(said);
        setFiles(changed);
        return;
      }
      throw { kind: "headMoved", message: "" };
    } catch (e) {
      if (alive.current) setError(asError(e));
    }
  }, [link, number]);
  useEffect(() => void load(), [load]);

  const tries = useRef(0);
  const checking = pull?.state === "open" && pull.merge === "checking";
  useEffect(() => {
    const wait = CHECK_AGAIN[tries.current];
    if (!checking || wait === undefined) return;
    const timer = setTimeout(() => {
      tries.current++;
      api.pull(link, number).then(
        (p) => {
          if (!alive.current) return;
          if (p.headSha === head.current) setPull(p);
          else void load();
        },
        () => undefined,
      );
    }, wait);
    return () => clearTimeout(timer);
  }, [checking, pull, link, number, load]);

  /** Resolves to whether it worked. Shows the server's state afterwards either way. */
  const act = async (work: () => Promise<string | null | void>): Promise<boolean> => {
    if (busy) return false;
    setBusy(true);
    setError(null);
    setMessage(null);
    let done = true;
    try {
      setMessage((await work()) ?? null);
    } catch (e) {
      done = false;
      setError(asError(e));
    }
    tries.current = 0;
    await load();
    setBusy(false);
    return done;
  };

  const ciProject = pull?.ci.project ?? link.project;
  const ciLink = useMemo(() => ({ ...link, project: ciProject }), [link, ciProject]);

  const back = <button onClick={onBack}>{t("back")}</button>;
  if (!pull || !files) {
    return (
      <div className="pane">
        <div className="bar">{back}</div>
        {error ? <ErrorNote error={error} onRetry={() => (setError(null), void load())} /> : <p className="quiet">{t("loading")}</p>}
      </div>
    );
  }

  const sign = link.kind === "gitlab" ? "!" : "#";
  const take = (stash: boolean) => void act(async () => t("pullTaken", { name: await onTake!(pull, stash) }));
  const say = (body: string, place: Place | null) => act(() => api.addNote(link, number, body, place));
  const lineNotes = notes.filter((n) => n.path !== null);
  const setOpen = (open: boolean) =>
    act(async () => {
      await api.setPullOpen(link, number, open);
      onChange?.();
    });

  return (
    <div className="pull">
      <header className="pull-head">
        <div className="bar">
          {back}
          <span className="grow" />
          {onTake && pull.state === "open" && (
            <button disabled={busy || localBusy} title={t("takePullHelp")} onClick={() => take(false)}>
              <Icon name="branch" />
              {t("takePull")}
            </button>
          )}
          <WebLink url={pull.url}>{t("openInBrowser")}</WebLink>
        </div>
        <h2>
          {pull.title}{" "}
          <span className="number">
            {sign}
            {pull.number}
          </span>
        </h2>
        <p className="quiet">
          <span className={`state state-${pull.state}`}>{t(pull.draft && pull.state === "open" ? "draft" : pull.state)}</span>
          {pull.author}, {ago(pull.createdAt, language)}
          <span className="branches">
            {pull.source} → {pull.target}
          </span>
        </p>
        <div className="tabs" role="tablist">
          <button role="tab" aria-selected={tab === "talk"} onClick={() => setTab("talk")}>
            {t("conversation")}
          </button>
          <button role="tab" aria-selected={tab === "files"} onClick={() => (setTab("files"), setSawFiles(true))}>
            {t("files", { n: files.length })}
          </button>
        </div>
      </header>
      {error && (
        <ErrorNote error={error}>
          {error.kind === "overwrite" && (
            <button disabled={busy || localBusy} onClick={() => take(true)}>
              {t("stashAndSwitch")}
            </button>
          )}
        </ErrorNote>
      )}
      {message && (
        <Note text={message}>
          <button onClick={() => setMessage(null)}>{t("ok")}</button>
        </Note>
      )}
      {/* Both stay in place once opened, so nothing half written is lost by looking at the other. */}
      {sawFiles && (
        <div className="detail-body" hidden={tab !== "files"}>
          <Files files={files} notes={lineNotes} refs={pull.refs} base={pull.url} busy={busy} onComment={say} />
        </div>
      )}
      <div className="pane issue" hidden={tab !== "talk"}>
          <Meta
            link={link}
            number={number}
            pull
            value={pull}
            onChange={(changed) => {
              setPull((now) => now && { ...now, ...changed });
              onChange?.();
            }}
          />
          {pull.body ? <Markdown text={pull.body} base={pull.url} /> : <p className="quiet text">{t("noDescription")}</p>}
          {notes.map((n) => (
            <NoteView key={n.id} note={n} base={pull.url} />
          ))}
          <section className="review">
            <Checks link={ciLink} sha={pull.ci.sha} result={pull.ci.result} />
            {pull.reviewers.length > 0 && (
              <ul className="reviewers">
                {pull.reviewers.map((r) => (
                  <li key={r.login}>
                    <strong>{r.login}</strong> <span className={`review-${r.state}`}>{t(`review_${r.state}` as Key)}</span>
                  </li>
                ))}
              </ul>
            )}
            {pull.state === "open" && (
              <MergeBox
                pull={pull}
                busy={busy}
                onMerge={(method, deleteSource) =>
                  void act(async () => {
                    const merged = await api.mergePull(link, number, method, pull.headSha, deleteSource);
                    onChange?.();
                    return merged.sourceDeleted ? null : t("sourceKept", { name: pull.source });
                  })
                }
              />
            )}
          </section>
          <ReviewForm link={link} pull={pull} me={me} busy={busy} onSay={(body) => say(body, null)} onSetOpen={setOpen}
            onReview={(verdict, body) =>
              act(async () => {
                await api.reviewPull(link, number, verdict, body, pull.headSha);
                onChange?.();
              })
            }
          />
      </div>
    </div>
  );
}

function NoteView({ note: n, base }: { note: ServerNote; base: string }) {
  const { t, language } = useText();
  return (
    <div className="comment">
      <p>
        <strong>{n.author}</strong>{" "}
        {n.review && <span className={`review-${n.review}`}>{t(`review_${n.review}` as Key)}</span>}{" "}
        <span className="quiet">{ago(n.createdAt, language)}</span>
        {n.path && (
          <code>
            {n.path}
            {n.line !== null && `:${n.line}`}
          </code>
        )}
      </p>
      {n.body && <Markdown text={n.body} base={base} />}
    </div>
  );
}

const METHOD: Record<MergeMethod, Key> = { merge: "mergeCommit", squash: "mergeSquash", rebase: "mergeRebase" };

interface MergeProps {
  pull: Detail;
  busy: boolean;
  onMerge: (method: MergeMethod, deleteSource: boolean) => void;
}

function MergeBox({ pull, busy, onMerge }: MergeProps) {
  const { t } = useText();
  const [method, setMethod] = useState<MergeMethod | null>(null);
  const [deleteSource, setDeleteSource] = useState(false);
  const [asking, setAsking] = useState(false);
  const chosen = method && pull.methods.includes(method) ? method : pull.methods[0];
  const ready = pull.merge === "ready" && chosen !== undefined;
  // What was agreed to no longer holds once the request changes.
  useEffect(() => setAsking(false), [pull.headSha, ready]);
  return (
    <div className="merge-box">
      <p className={ready ? "merge-ready" : "quiet"}>{t(chosen ? (`merge_${pull.merge}` as Key) : "mergeForbidden")}</p>
      {ready && (
        <>
          <label>
            <span>{t("mergeHow")}</span>
            <select value={chosen} onChange={(e) => setMethod(e.target.value as MergeMethod)}>
              {pull.methods.map((m) => (
                <option key={m} value={m}>
                  {t(METHOD[m])}
                </option>
              ))}
            </select>
          </label>
          {pull.canDeleteSource && (
            <label className="check">
              <input type="checkbox" checked={deleteSource} onChange={(e) => setDeleteSource(e.target.checked)} />
              {t("deleteSource", { name: pull.source })}
            </label>
          )}
          {asking ? (
            <Note text={t("mergeAsk", { source: pull.source, target: pull.target })}>
              <button onClick={() => setAsking(false)}>{t("cancel")}</button>
              <button className="primary" disabled={busy} onClick={() => onMerge(chosen, deleteSource && pull.canDeleteSource)}>
                {t("mergeNow")}
              </button>
            </Note>
          ) : (
            <button className="primary" disabled={busy} onClick={() => setAsking(true)}>
              {t("mergeButton")}
            </button>
          )}
        </>
      )}
    </div>
  );
}

interface ReviewProps {
  link: Link;
  pull: Detail;
  me: string;
  busy: boolean;
  onSay: (body: string) => Promise<boolean>;
  onReview: (verdict: Verdict, body: string) => Promise<boolean>;
  onSetOpen: (open: boolean) => Promise<boolean>;
}

function ReviewForm({ link, pull, me, busy, onSay, onReview, onSetOpen }: ReviewProps) {
  const { t } = useText();
  const [draft, setDraft] = useState("");
  const text = draft.trim();
  const mine = pull.author === me;
  const approved = pull.reviewers.some((r) => r.login === me && r.state === "approved");
  const gitlab = link.kind === "gitlab";
  const send = async (work: Promise<boolean>) => {
    if (await work) setDraft("");
  };
  return (
    <form
      className="form"
      onSubmit={(e) => {
        e.preventDefault();
        if (text) void send(onSay(draft));
      }}
    >
      <label>
        {t("writeComment")}
        <textarea rows={4} value={draft} onChange={(e) => setDraft(e.target.value)} />
      </label>
      <div className="actions">
        {pull.state !== "merged" && (
          <button type="button" disabled={busy} onClick={() => void onSetOpen(pull.state !== "open")}>
            {t(pull.state === "open" ? "closePull" : "reopenPull")}
          </button>
        )}
        <span className="grow" />
        <button disabled={busy || !text}>{t("comment")}</button>
        {/* GitHub lets nobody judge their own request; GitLab leaves that to the project. */}
        {pull.state === "open" && (gitlab || !mine) && (
          <>
            {!gitlab && (
              <button type="button" disabled={busy || !text} title={text ? undefined : t("changesNeedText")}
                onClick={() => void send(onReview("changes", draft))}
              >
                {t("requestChanges")}
              </button>
            )}
            {gitlab && approved ? (
              <button type="button" disabled={busy} onClick={() => void onReview("withdraw", "")}>
                {t("withdraw")}
              </button>
            ) : (
              <button type="button" className="primary" disabled={busy} onClick={() => void send(onReview("approve", draft))}>
                {t("approve")}
              </button>
            )}
          </>
        )}
      </div>
    </form>
  );
}

const MAX_LINES = 5000;

interface FilesProps {
  files: FileDiff[];
  notes: ServerNote[];
  refs: Place["refs"];
  base: string;
  busy: boolean;
  onComment: (body: string, place: Place) => Promise<boolean>;
}

/** Names a line in a way that survives new commits only if the line itself did. */
const lineKey = (file: string, l: PatchLine) => `${file}\0${l.old}\0${l.new}\0${l.text}`;

function Files({ files, notes, ...rest }: FilesProps) {
  const { t } = useText();
  /** What was started, by line. */
  const [drafts, setDrafts] = useState<Record<string, string>>({});
  const [at, setAt] = useState<string | null>(null);
  const [picked, setPicked] = useState(files[0]?.path ?? "");
  const file = files.find((f) => f.path === picked) ?? files[0];
  if (!file) return <p className="quiet pad">{t("noTextDiff")}</p>;
  return (
    <>
      <ul className="files">
        {files.map((f) => {
          const said = notes.filter((n) => n.path === f.path).length;
          return (
            <li key={f.path}>
              <button aria-pressed={f === file} onClick={() => setPicked(f.path)} title={f.path}>
                <span className="path">
                  <bdi>{f.oldPath ? `${f.oldPath} → ${f.path}` : f.path}</bdi>
                </span>
                {said > 0 && <span className="said" title={t("comments", { n: said })}>{said}</span>}
                <span className="plus">+{f.added}</span>
                <span className="minus">−{f.removed}</span>
              </button>
            </li>
          );
        })}
      </ul>
      <FileView key={file.path} file={file} notes={notes.filter((n) => n.path === file.path)} {...rest}
        at={at} drafts={drafts} onOpen={setAt}
        onDraft={(key, text) =>
          setDrafts(({ [key]: _, ...others }) => (text === null ? others : { ...others, [key]: text }))
        }
      />
    </>
  );
}

interface FileProps extends Omit<FilesProps, "files"> {
  file: FileDiff;
  at: string | null;
  drafts: Record<string, string>;
  onOpen: (key: string | null) => void;
  /** Null removes it. */
  onDraft: (key: string, text: string | null) => void;
}

function FileView({ file, notes, refs, base, busy, onComment, at, drafts, onOpen, onDraft }: FileProps) {
  const { t } = useText();
  const all = useMemo(() => (file.patch ? parsePatch(file.patch) : []), [file.patch]);
  const lines = all.slice(0, MAX_LINES);
  if (!lines.length) return <p className="quiet pad">{t(file.tooLarge ? "diffTooLarge" : "noTextDiff")}</p>;
  const present = new Set(lines.map((l) => lineKey(file.path, l)));
  const orphans = Object.keys(drafts).filter((k) => k.startsWith(`${file.path}\0`) && !present.has(k));
  return (
    <div className="diff numbered">
      <p className="quiet hint">{t("lineHint")}</p>
      {orphans.map((k) => (
        <Note key={k} text={t("draftKept", { text: drafts[k]! })}>
          <button onClick={() => onDraft(k, null)}>{t("delete")}</button>
        </Note>
      ))}
      {lines.map((l, i) => {
        const here = notes.filter((n) => n.line !== null && (n.oldSide ? n.line === l.old && l.sign !== "+" : n.line === l.new));
        const kind = { "+": " add", "-": " del", "@": " hunk", " ": "", "\\": " quiet" }[l.sign];
        const number = l.new ?? l.old;
        const key = lineKey(file.path, l);
        const draft = drafts[key] ?? "";
        return (
          <div key={i}>
            <div className={`code-line${kind}`}>
              {number === null ? (
                <span className="gutter" />
              ) : (
                <button
                  className="gutter"
                  aria-label={t("commentLine", { n: number })}
                  title={t("commentLine", { n: number })}
                  onClick={() => onOpen(at === key ? null : key)}
                >
                  <span>{l.old}</span>
                  <span>{l.new}</span>
                </button>
              )}
              <pre>
                {l.sign !== "@" && l.sign !== "\\" && <span className="mark">{l.sign}</span>}
                {l.text}
              </pre>
            </div>
            {here.length > 0 && (
              <div className="line-notes">
                {here.map((n) => (
                  <NoteView key={n.id} note={{ ...n, path: null }} base={base} />
                ))}
              </div>
            )}
            {at === key && number !== null && (
              <form
                className="line-notes form"
                onKeyDown={(e) => e.key === "Escape" && onOpen(null)}
                onSubmit={(e) => {
                  e.preventDefault();
                  const place = { refs, path: file.path, oldPath: file.oldPath, oldLine: l.old, newLine: l.new };
                  void onComment(draft, place).then((done) => {
                    if (!done) return;
                    onDraft(key, null);
                    onOpen(null);
                  });
                }}
              >
                <textarea rows={3} autoFocus aria-label={t("commentLine", { n: number })} value={draft} onChange={(e) => onDraft(key, e.target.value)} />
                <div className="actions">
                  <button type="button" onClick={() => (onDraft(key, null), onOpen(null))}>
                    {t("cancel")}
                  </button>
                  <button className="primary" disabled={busy || !draft.trim()}>
                    {t("comment")}
                  </button>
                </div>
              </form>
            )}
          </div>
        );
      })}
      {all.length > MAX_LINES && <p className="quiet pad">{t("truncated")}</p>}
    </div>
  );
}

