import { createContext, useCallback, useContext, useEffect, useRef, useState } from "react";
import { type Account, api, type AppError, asError, type Label, type Link, type Page, type Summary } from "./api";
import { type Key, useText } from "./i18n";

interface NoteProps {
  error: AppError;
  onRetry?: () => void;
  children?: React.ReactNode;
}

export function ErrorNote({ error, onRetry, children }: NoteProps) {
  const { t } = useText();
  return (
    <div className="error" role="alert">
      <p>{t(`err_${error.kind}` as Key)}</p>
      {error.message && <code>{error.message}</code>}
      {onRetry && <button type="button" onClick={onRetry}>{t("retry")}</button>}
      {children}
    </div>
  );
}

/** Something that happened or needs a decision, with its buttons. */
export function Note({ text, children }: { text: string; children: React.ReactNode }) {
  return (
    <div className="note" role="status">
      <p>{text}</p>
      {children}
    </div>
  );
}

/** Opens the history of a file; null where there is no local repository. */
export const OpenFile = createContext<((file: string) => void) | null>(null);

export function FileHistoryButton({ file }: { file: string }) {
  const { t } = useText();
  const open = useContext(OpenFile);
  if (!open) return null;
  return (
    <button className="plain-icon" aria-label={`${t("fileHistory")}: ${file}`} title={t("fileHistory")} onClick={() => open(file)}>
      <Icon name="clock" />
    </button>
  );
}

/** A button that shows more buttons below it. */
export function Menu({ label, children }: { label: string; children: React.ReactNode }) {
  const [open, setOpen] = useState(false);
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const outside = (e: Event) => !box.current?.contains(e.target as Node) && setOpen(false);
    window.addEventListener("pointerdown", outside);
    window.addEventListener("focusin", outside);
    return () => {
      window.removeEventListener("pointerdown", outside);
      window.removeEventListener("focusin", outside);
    };
  }, [open]);
  return (
    <div
      className="menu"
      ref={box}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || !open) return;
        e.stopPropagation();
        setOpen(false);
        box.current?.querySelector("button")?.focus();
      }}
    >
      <button className="plain-icon" aria-expanded={open} aria-label={label} title={label} onClick={() => setOpen(!open)}>
        <Icon name="more" />
      </button>
      {open && (
        <div className="menu-items" onClick={() => setOpen(false)}>
          {children}
        </div>
      )}
    </div>
  );
}

/** What is not committed, pushed or pulled yet. */
export function Counts({ s }: { s: Summary }) {
  const { t } = useText();
  return (
    <span className="counts">
      {s.behind > 0 && <span>↓{s.behind}</span>}
      {s.ahead > 0 && <span>↑{s.ahead}</span>}
      {s.changed > 0 && (
        <span className={s.conflicted ? "conflict" : "dirty"} title={t("changedFiles", { n: s.changed })}>
          <i />
          {s.changed}
        </span>
      )}
    </span>
  );
}

export const AccountsContext = createContext<Account[]>([]);

/** The user's own name on the server of `link`. */
export function useLogin(link: Link): string {
  return useContext(AccountsContext).find((a) => a.id === link.accountId)?.login ?? "";
}

export function Labels({ labels }: { labels: Label[] }) {
  return labels.map((l) => (
    <span key={l.name} className="label">
      <i style={{ background: l.color }} />
      {l.name}
    </span>
  ));
}

export function WebLink({ url, children }: { url: string; children: React.ReactNode }) {
  return (
    <button type="button" className="link" onClick={() => void api.openUrl(url)}>
      {children}
    </button>
  );
}

const ICONS = {
  settings: "M4 7h9m5 0h2M4 17h2m5 0h9M13 7a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0M6 17a2.5 2.5 0 1 0 5 0a2.5 2.5 0 1 0-5 0",
  refresh: "M20 11a8 8 0 1 0-2.3 6.3M20 5v6h-6",
  fetch: "M12 4v11m-5-5l5 5l5-5M5 20h14",
  external: "M10 6H6v12h12v-4M13 5h6v6M19 5l-8 8",
  branch: "M7 4v16M7 15c0-5 10-2 10-8M14.500 6.500a2.500 2.500 0 1 0 5 0a2.500 2.500 0 1 0-5 0",
  check: "M5 12.5l4.500 4.500L19 7.500",
  edit: "M5 19l1-4L16 5l3 3L9 18z",
  trash: "M5 7h14M10 7V4.500h4V7M7 7l1 12.500h8L17 7",
  dot: "M9 12a3 3 0 1 0 6 0a3 3 0 1 0-6 0",
  inbox: "M4 13l3-8h10l3 8v6H4zM4 13h5l1 2.500h4l1-2.500h5",
  board: "M4 5h4.500v14H4zM9.750 5h4.500v8h-4.500zM15.500 5H20v11h-4.500z",
  close: "M6 6l12 12M18 6L6 18",
  plus: "M12 5v14M5 12h14",
  minus: "M5 12h14",
  undo: "M9 7L4.500 11.500L9 16M5 11.500h9a5 5 0 0 1 0 10h-2",
  redo: "M15 7l4.500 4.500L15 16M19 11.500h-9a5 5 0 0 0 0 10h2",
  discard: "M8 8l8 8M16 8l-8 8M3.500 12a8.500 8.500 0 1 0 17 0a8.500 8.500 0 1 0-17 0",
  clock: "M12 7.500V12l3 2M3.500 12a8.500 8.500 0 1 0 17 0a8.500 8.500 0 1 0-17 0",
  merge: "M7 4v16M17 4c0 6-10 4-10 11M4.500 17.500L7 20l2.500-2.500",
  onto: "M12 20V5m-4.500 4.500L12 5l4.500 4.500M5 20h14",
  grip: "M9 6h.010M15 6h.010M9 12h.010M15 12h.010M9 18h.010M15 18h.010",
  more: "M6 12h.010M12 12h.010M18 12h.010",
  pull: "M12 4v14m-6-6l6 6l6-6",
  push: "M12 20V6m-6 6l6-6l6 6",
};

export function Icon({ name }: { name: keyof typeof ICONS }) {
  return (
    <svg className="icon" viewBox="0 0 24 24" width="16" height="16" aria-hidden="true">
      <path d={ICONS[name]} fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" />
    </svg>
  );
}

/** A paged list that ignores answers arriving after the query has changed. */
export function usePages<T>(load: (page: number) => Promise<Page<T>>) {
  const [items, setItems] = useState<T[]>([]);
  const [next, setNext] = useState<number | null>(null);
  const [loading, setLoading] = useState(true);
  const [error, setError] = useState<AppError | null>(null);
  const run = useRef(0);

  const get = useCallback(
    async (page: number, fresh: boolean) => {
      const id = fresh ? ++run.current : run.current;
      setLoading(true);
      setError(null);
      try {
        const result = await load(page);
        if (id !== run.current) return;
        setItems((old) => (fresh ? result.items : [...old, ...result.items]));
        setNext(result.next);
      } catch (e) {
        if (id === run.current) setError(asError(e));
      }
      if (id === run.current) setLoading(false);
    },
    [load],
  );

  useEffect(() => {
    setItems([]);
    setNext(null);
    void get(1, true);
    return () => {
      run.current++;
    };
  }, [get]);

  return { items, setItems, next, loading, error, reload: () => get(1, true), more: () => next && get(next, false) };
}

export function PageFooter({ pages, empty }: { pages: ReturnType<typeof usePages<never>>; empty: string }) {
  const { t } = useText();
  if (pages.error) {
    return <ErrorNote error={pages.error} onRetry={() => void (pages.items.length ? pages.more() : pages.reload())} />;
  }
  if (pages.loading) return <p className="quiet">{t("loading")}</p>;
  if (pages.next) return <button onClick={() => void pages.more()}>{t("loadMore")}</button>;
  return pages.items.length ? null : <p className="quiet">{empty}</p>;
}

export function StateTabs({ value, onChange }: { value: "open" | "closed"; onChange: (v: "open" | "closed") => void }) {
  const { t } = useText();
  return (
    <div className="segmented" role="group">
      {(["open", "closed"] as const).map((s) => (
        <button key={s} aria-pressed={value === s} onClick={() => onChange(s)}>
          {t(s)}
        </button>
      ))}
    </div>
  );
}
