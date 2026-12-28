import { openUrl } from "@tauri-apps/plugin-opener";
import { useCallback, useEffect, useRef, useState } from "react";
import { type AppError, asError, type Page } from "./api";
import { type Key, useText } from "./i18n";

export function ErrorNote({ error, onRetry }: { error: AppError; onRetry?: () => void }) {
  const { t } = useText();
  return (
    <div className="error" role="alert">
      <p>{t(`err_${error.kind}` as Key)}</p>
      {error.message && <code>{error.message}</code>}
      {onRetry && <button type="button" onClick={onRetry}>{t("retry")}</button>}
    </div>
  );
}

export function WebLink({ url, children }: { url: string; children: React.ReactNode }) {
  return (
    <button type="button" className="link" onClick={() => void openUrl(url)}>
      {children}
    </button>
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
