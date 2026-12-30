import { useCallback, useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Comment, type Issue, type Link, type StateFilter } from "./api";
import { ago, useText } from "./i18n";
import { Markdown } from "./Markdown";
import { Meta } from "./Meta";
import { ErrorNote, Labels, PageFooter, StateTabs, usePages, WebLink } from "./ui";

export function Issues({ link }: { link: Link }) {
  const { t, language } = useText();
  const [state, setState] = useState<StateFilter>("open");
  const [creating, setCreating] = useState(false);
  const [issue, setIssue] = useState<Issue | null>(null);
  const pages = usePages(useCallback((page: number) => api.issues(link, state, page), [link, state]));

  if (issue) {
    return (
      <IssueDetail
        link={link}
        issue={issue}
        onBack={() => setIssue(null)}
        onChange={(changed) => {
          setIssue(changed);
          // Keep the list in step without asking the server again.
          pages.setItems((list) =>
            list
              .map((i) => (i.number === changed.number ? changed : i))
              .filter((i) => i.open === (state === "open")),
          );
        }}
      />
    );
  }

  return (
    <div className="pane">
      <div className="bar">
        <StateTabs value={state} onChange={setState} />
        <button className="primary" onClick={() => setCreating(true)}>
          {t("newIssue")}
        </button>
      </div>
      {creating && (
        <NewIssue
          link={link}
          onCancel={() => setCreating(false)}
          onCreated={(created) => {
            setCreating(false);
            if (state === "open") pages.setItems((list) => [created, ...list]);
            setIssue(created);
          }}
        />
      )}
      <ul className="rows">
        {pages.items.map((i) => (
          <li key={i.number}>
            <button onClick={() => setIssue(i)}>
              <span className="number">#{i.number}</span>
              <span className="grow">
                {i.title}
                <Labels labels={i.labels} />
              </span>
              <span className="quiet">{i.author}</span>
              <span className="quiet when">{ago(i.updatedAt, language)}</span>
            </button>
          </li>
        ))}
      </ul>
      <PageFooter pages={pages as never} empty={t(state === "open" ? "noIssuesOpen" : "noIssuesClosed")} />
    </div>
  );
}

/** An issue that is known only by its number. */
export function IssueByNumber({ link, number, onBack }: { link: Link; number: number; onBack: () => void }) {
  const { t } = useText();
  const [issue, setIssue] = useState<Issue | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    let current = true;
    api.issue(link, number).then(
      (found) => current && setIssue(found),
      (e: unknown) => current && setError(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [link, number]);
  if (issue) return <IssueDetail link={link} issue={issue} onBack={onBack} onChange={setIssue} />;
  return (
    <div className="pane">
      <div className="bar">
        <button onClick={onBack}>{t("back")}</button>
      </div>
      {error ? <ErrorNote error={error} /> : <p className="quiet">{t("loading")}</p>}
    </div>
  );
}

function NewIssue(props: { link: Link; onCancel: () => void; onCreated: (issue: Issue) => void }) {
  const { t } = useText();
  const [title, setTitle] = useState("");
  const [body, setBody] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError(null);
    try {
      props.onCreated(await api.createIssue(props.link, title.trim(), body));
    } catch (e) {
      setError(asError(e));
      setSaving(false);
    }
  };

  return (
    <form className="form" onSubmit={(e) => void submit(e)}>
      <label>
        {t("title")}
        <input autoFocus required value={title} onChange={(e) => setTitle(e.target.value)} />
      </label>
      <label>
        {t("description")}
        <textarea rows={6} value={body} onChange={(e) => setBody(e.target.value)} />
      </label>
      {error && <ErrorNote error={error} />}
      <div className="actions">
        <button type="button" onClick={props.onCancel}>
          {t("cancel")}
        </button>
        <button className="primary" disabled={saving || !title.trim()}>
          {t("create")}
        </button>
      </div>
    </form>
  );
}

interface DetailProps {
  link: Link;
  issue: Issue;
  onBack: () => void;
  onChange: (issue: Issue) => void;
}

function IssueDetail({ link, issue, onBack, onChange }: DetailProps) {
  const { t, language } = useText();
  const [draft, setDraft] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  // Two changes can be on their way at once; the later answer must not undo the earlier one.
  const latest = useRef(issue);
  latest.current = issue;
  const comments = usePages<Comment>(
    useCallback((page: number) => api.comments(link, issue.number, page), [link, issue.number]),
  );

  const act = async (work: () => Promise<void>) => {
    setSaving(true);
    setError(null);
    try {
      await work();
    } catch (e) {
      setError(asError(e));
    }
    setSaving(false);
  };

  const toggle = () =>
    act(async () => {
      const changed = await api.setIssueOpen(link, issue.number, !issue.open);
      // GitLab leaves label colours out of this answer.
      const { labels, assignees, milestone } = latest.current;
      onChange({ ...changed, labels, assignees, milestone });
    });

  const send = (e: React.FormEvent) => {
    e.preventDefault();
    void act(async () => {
      const added = await api.addComment(link, issue.number, draft);
      comments.setItems((list) => [...list, added]);
      setDraft("");
    });
  };

  return (
    <article className="pane issue">
      <div className="bar">
        <button onClick={onBack}>{t("back")}</button>
        <WebLink url={issue.url}>{t("openInBrowser")}</WebLink>
      </div>
      <h2>
        {issue.title} <span className="number">#{issue.number}</span>
      </h2>
      <p className="quiet">
        <span className={`state state-${issue.open ? "open" : "closed"}`}>{t(issue.open ? "open" : "closed")}</span>
        {issue.author}, {ago(issue.createdAt, language)}
      </p>
      <Meta link={link} number={issue.number} pull={false} value={issue} onChange={(meta) => onChange({ ...latest.current, ...meta })} />
      {issue.body ? (
        <Markdown text={issue.body} base={issue.url} />
      ) : (
        <p className="quiet text">{t("noDescription")}</p>
      )}
      {comments.items.map((c) => (
        <div key={c.id} className="comment">
          <p>
            <strong>{c.author}</strong> <span className="quiet">{ago(c.createdAt, language)}</span>
          </p>
          <Markdown text={c.body} base={issue.url} />
        </div>
      ))}
      <PageFooter pages={comments as never} empty="" />
      <form className="form" onSubmit={send}>
        <label>
          {t("writeComment")}
          <textarea rows={4} value={draft} onChange={(e) => setDraft(e.target.value)} />
        </label>
        {error && <ErrorNote error={error} />}
        <div className="actions">
          <button type="button" disabled={saving} onClick={() => void toggle()}>
            {t(issue.open ? "closeIssue" : "reopenIssue")}
          </button>
          <button className="primary" disabled={saving || !draft.trim()}>
            {t("comment")}
          </button>
        </div>
      </form>
    </article>
  );
}
