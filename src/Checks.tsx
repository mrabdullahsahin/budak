import { useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Check, type CheckState, type Link } from "./api";
import { type Key, useText } from "./i18n";
import { Icon, WebLink } from "./ui";

const ICONS = { success: "check", failure: "close", pending: "dot", skipped: "minus" } as const;

export function CheckIcon({ state }: { state: CheckState }) {
  const { t } = useText();
  const name = t(`check_${state}` as Key);
  return (
    <span className={`check-icon check-${state}`} role="img" aria-label={name} title={name}>
      <Icon name={ICONS[state]} />
    </span>
  );
}

/** Results that are not final, and servers that were not reached, are asked again. */
const AGAIN = 30_000;
const ORDER: CheckState[] = ["failure", "pending", "success", "skipped"];

export const overall = (checks: Check[]) => ORDER.find((s) => checks.some((c) => c.state === s)) ?? null;

/** What CI says about one commit. `optional` hides it if the server has nothing to say or refuses. */
interface Props {
  link: Link;
  sha: string;
  optional?: boolean;
  /** The result as a whole, for when the single ones cannot be read. */
  result?: Check | null;
}

export function Checks({ link, sha, optional, result = null }: Props) {
  const { t } = useText();
  const [checks, setChecks] = useState<Check[] | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    let current = true;
    let timer = 0;
    const load = async () => {
      try {
        const found = await api.checks(link, sha);
        if (!current) return;
        setChecks(found);
        setError(null);
        if (overall(found) === "pending") timer = window.setTimeout(() => void load(), AGAIN);
      } catch (e) {
        if (!current) return;
        const error = asError(e);
        setError(error);
        if (error.kind === "network") timer = window.setTimeout(() => void load(), AGAIN);
      }
    };
    // What another commit got says nothing about this one.
    setChecks(null);
    setError(null);
    void load();
    return () => {
      current = false;
      clearTimeout(timer);
    };
  }, [link, sha]);

  if (optional && !checks?.length) return null;
  if (result && (error ? error.kind !== "network" : checks?.length === 0)) return <List checks={[result]} open />;
  if (error && !checks) return <p className="quiet">{t(error.kind === "network" ? "err_network" : "checksHidden")}</p>;
  if (!checks) return <p className="quiet">{t("loading")}</p>;
  if (!checks.length) return <p className="quiet">{t("noChecks")}</p>;
  // What failed is what people look for, so it is open from the start.
  return <List checks={checks} open={overall(checks) === "failure" && !optional} />;
}

function List({ checks, open }: { checks: Check[]; open: boolean }) {
  const { t } = useText();
  const state = overall(checks)!;
  const sorted = [...checks].sort((a, b) => ORDER.indexOf(a.state) - ORDER.indexOf(b.state));
  const good = checks.filter((c) => c.state === "success").length;
  return (
    <details className="checks" open={open}>
      <summary>
        <CheckIcon state={state} /> {t("checksPassed", { n: good, all: checks.length })}
      </summary>
      <ul>
        {sorted.map((c, i) => (
          <li key={i}>
            <CheckIcon state={c.state} />
            {c.url ? <WebLink url={c.url}>{c.name}</WebLink> : c.name}
          </li>
        ))}
      </ul>
    </details>
  );
}

const FRESH = 60_000;

/** Overall state of the latest commits. Missing permissions only mean there are no marks. */
export function useRecentChecks(link: Link | null, version: number): Record<string, CheckState> {
  const [states, setStates] = useState<Record<string, CheckState>>({});
  const loaded = useRef({ link: null as Link | null, at: 0 });
  const pending = Object.values(states).includes("pending");
  useEffect(() => {
    if (!link) return setStates({});
    const load = () => {
      if (loaded.current.link === link && Date.now() - loaded.current.at < FRESH) return;
      loaded.current = { link, at: Date.now() };
      api.recentChecks(link).then(
        (found) => loaded.current.link === link && setStates(found),
        () => undefined,
      );
    };
    load();
    const timer = pending ? setInterval(load, FRESH) : 0;
    return () => clearInterval(timer);
  }, [link, version, pending]);
  return states;
}
