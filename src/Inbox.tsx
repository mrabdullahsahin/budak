import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { type Account, api, type AppError, asError, type InboxItem, type Link } from "./api";
import { ago, type Key, useText } from "./i18n";
import { IssueByNumber } from "./Issues";
import { PullDetail } from "./PullDetail";
import { ErrorNote, Labels } from "./ui";

const PARALLEL = 6;
const FRESH = 5 * 60_000;
const MAX_ROWS = 300;

export type View = "forMe" | "created" | "all";
export type Entry = InboxItem & { link: Link };

interface Result {
  entries: Entry[];
  /** One per account or project that could not be read; the others are still shown. */
  errors: AppError[];
}

const linkTo = (account: Account, project: string): Link => ({ accountId: account.id, kind: account.kind, project });

/** Newest first, whatever server it is on. */
const sorted = (entries: Entry[]) => entries.sort((a, b) => Date.parse(b.updatedAt) - Date.parse(a.updatedAt));

export async function readInbox(view: View, accounts: Account[], links: Link[]): Promise<Result> {
  const result: Result = { entries: [], errors: [] };
  const jobs =
    view === "all"
      ? links.map((link) => async () => (await api.openItems(link)).map((i) => ({ ...i, link })))
      : accounts.map((a) => async () => (await api.inbox(a.id, view)).map((i) => ({ ...i, link: linkTo(a, i.project) })));
  const names = view === "all" ? links.map((l) => l.project) : accounts.map((a) => a.id);
  let next = 0;
  const worker = async () => {
    for (let at = next++; at < jobs.length; at = next++) {
      try {
        result.entries.push(...(await jobs[at]!()));
      } catch (e) {
        const error = asError(e);
        result.errors.push({ ...error, message: `${names[at]!}: ${error.message}` });
      }
    }
  };
  await Promise.all(Array.from({ length: PARALLEL }, worker));
  sorted(result.entries);
  return result;
}

/** What waits for the user, kept up to date for the number in the sidebar. */
export function useWaiting(accounts: Account[], version: number) {
  const [waiting, setWaiting] = useState<Result | null>(null);
  const last = useRef({ accounts: null as Account[] | null, at: 0 });
  const run = useRef(0);
  const load = useCallback(
    async (always: boolean) => {
      if (!always && last.current.accounts === accounts && Date.now() - last.current.at < FRESH) return;
      last.current = { accounts, at: Date.now() };
      const id = ++run.current;
      const found = await readInbox("forMe", accounts, []);
      if (id === run.current) setWaiting(found);
    },
    [accounts],
  );
  useEffect(() => void load(false), [load, version]);
  return { waiting, reload: () => load(true) };
}

interface Props {
  accounts: Account[];
  /** The projects of all repositories on this computer. */
  links: Link[];
  waiting: Result | null;
  onReload: () => Promise<void>;
}

const VIEWS: Record<View, Key> = { forMe: "forMe", created: "byMe", all: "everything" };

export function Inbox({ accounts, links, waiting, onReload }: Props) {
  const { t, language } = useText();
  const [view, setView] = useState<View>("forMe");
  const [other, setOther] = useState<Result | null>(null);
  const [loading, setLoading] = useState(false);
  const [filter, setFilter] = useState("");
  const [open, setOpen] = useState<Entry | null>(null);
  const run = useRef(0);

  // The list of links is rebuilt on each refresh; only its content matters.
  const linkKey = JSON.stringify(links);
  const load = useCallback(async () => {
    const id = ++run.current;
    setLoading(true);
    if (view === "forMe") await onReload();
    else {
      const found = await readInbox(view, accounts, JSON.parse(linkKey) as Link[]);
      if (id === run.current) setOther(found);
    }
    if (id === run.current) setLoading(false);
  }, [view, accounts, linkKey, onReload]);

  const latest = useRef(load);
  latest.current = load;
  useEffect(() => {
    setOther(null);
    // The sidebar has loaded this one already.
    if (view !== "forMe") void latest.current();
  }, [view, linkKey]);

  const result = view === "forMe" ? waiting : other;
  const found = useMemo(() => {
    const words = filter.toLocaleLowerCase().split(/\s+/).filter(Boolean);
    return (result?.entries ?? []).filter((e) => {
      const text = `${e.title} ${e.project} ${e.author} ${e.number} ${e.labels.map((l) => l.name).join(" ")}`.toLocaleLowerCase();
      return words.every((w) => text.includes(w));
    });
  }, [result, filter]);

  if (open) {
    const props = {
      link: open.link,
      number: open.number,
      onBack: () => {
        setOpen(null);
        void load();
      },
    };
    return open.pull ? <PullDetail {...props} onChange={() => void onReload()} /> : <IssueByNumber {...props} />;
  }

  return (
    <div className="pane">
      <h1 className="inbox-title">{t("inbox")}</h1>
      <div className="bar">
        <div className="segmented" role="group">
          {(Object.keys(VIEWS) as View[]).map((v) => (
            <button key={v} aria-pressed={v === view} onClick={() => setView(v)}>
              {t(VIEWS[v])}
            </button>
          ))}
        </div>
        <input
          type="search"
          className="inbox-filter"
          value={filter}
          placeholder={t("filterInbox")}
          aria-label={t("filterInbox")}
          onChange={(e) => setFilter(e.target.value)}
        />
      </div>
      {result?.errors.map((e, i) => <ErrorNote key={i} error={e} onRetry={() => void load()} />)}
      <ul className="rows">
        {found.slice(0, MAX_ROWS).map((e) => (
          <li key={`${e.link.accountId} ${e.project} ${e.pull} ${e.number}`}>
            <button onClick={() => setOpen(e)}>
              <span className={`item-kind${e.pull ? " item-pull" : ""}`}>{t(e.pull ? "request" : "issue")}</span>
              <span className="grow">
                {e.title}
                <Labels labels={e.labels} />
                <span className="item-project">
                  {e.project}
                  {e.pull && e.link.kind === "gitlab" ? "!" : "#"}
                  {e.number}, {e.author}
                </span>
              </span>
              {e.review && <span className="state state-open">{t("review_requested")}</span>}
              {e.draft && <span className="state">{t("draft")}</span>}
              <span className="quiet when">{ago(e.updatedAt, language)}</span>
            </button>
          </li>
        ))}
      </ul>
      {found.length > MAX_ROWS && <p className="quiet">{t("moreItems", { n: found.length - MAX_ROWS })}</p>}
      {!found.length && !(result?.errors.length && !filter) && (
        <p className="quiet">{t(!result || loading ? "loading" : filter ? "nothingFound" : view === "forMe" ? "nothingWaits" : "nothingOpen")}</p>
      )}
    </div>
  );
}
