import { useCallback, useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Branch, type Commit, type DeletedBranch } from "./api";
import { ago, useText } from "./i18n";
import { ErrorNote, Icon, Note } from "./ui";

const MAX_ROWS = 300;

interface Props {
  path: string;
  /** The commit a new branch starts at, if it is not the current one. */
  start: Commit | null;
  onChanged: () => Promise<void>;
  /** Runs something that moves the current branch, after this has closed. */
  onRun: (work: () => Promise<unknown>) => void;
  onClose: () => void;
}

/** Git allows no spaces, so typing them is taken as a dash. */
export const branchName = (text: string) => text.trim().replace(/\s+/g, "-");

/** Remote branches that no local branch stands for, and local ones; both filtered by `query`. */
export function sortBranches(all: Branch[], query: string) {
  const words = query.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const matching = all.filter((b) => words.every((w) => b.name.toLocaleLowerCase().includes(w)));
  const followed = new Set(all.flatMap((b) => (b.upstream && !b.remote ? [b.upstream] : [])));
  return {
    local: matching.filter((b) => !b.remote),
    remote: matching.filter((b) => b.remote && !followed.has(b.name)),
  };
}

export function Branches({ path, start, onChanged, onRun, onClose }: Props) {
  const { t } = useText();
  const dialog = useRef<HTMLDialogElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const [branches, setBranches] = useState<Branch[] | null>(null);
  const [query, setQuery] = useState("");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<AppError | null>(null);
  /** Repeats what failed, after putting uncommitted work aside. */
  const [withStash, setWithStash] = useState<(() => void) | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [unmerged, setUnmerged] = useState<string | null>(null);
  const [deleted, setDeleted] = useState<DeletedBranch | null>(null);

  const load = useCallback(() => api.branches(path).then(setBranches, (e: unknown) => setError(asError(e))), [path]);
  useEffect(() => {
    dialog.current?.showModal();
    input.current?.focus();
    void load();
  }, [load]);

  const act = async (work: () => Promise<unknown>, then?: () => void) => {
    if (busy) return;
    setBusy(true);
    setError(null);
    setWithStash(null);
    setUnmerged(null);
    setDeleted(null);
    try {
      await work();
      await Promise.all([load(), onChanged()]);
      then?.();
    } catch (e) {
      setError(asError(e));
    }
    setBusy(false);
  };

  /** Goes to another branch and closes. If uncommitted work is in the way, offers to stash it. */
  const go = (work: (stash: boolean) => Promise<void>) => {
    const close = () => dialog.current?.close();
    void act(async () => {
      try {
        await work(false);
      } catch (e) {
        if (asError(e).kind === "overwrite") setWithStash(() => () => void act(() => work(true), close));
        throw e;
      }
    }, close);
  };
  const switchTo = (b: Branch) => {
    if (b.current) dialog.current?.close();
    else go((stash) => api.switchBranch(path, b.name, b.remote, stash));
  };
  const remove = (name: string, force: boolean) =>
    act(async () => {
      try {
        setDeleted(await api.deleteBranch(path, name, force));
      } catch (e) {
        if (asError(e).kind !== "notMerged") throw e;
        setUnmerged(name);
      }
    });

  const current = branches?.find((b) => b.current)?.name ?? null;
  const run = (work: () => Promise<unknown>) => {
    dialog.current?.close();
    onRun(work);
  };

  const { local, remote } = sortBranches(branches ?? [], start ? "" : query);
  const name = branchName(query);
  const taken = (branches ?? []).some((b) => !b.remote && b.name === name);
  const create = () => go((stash) => api.createBranch(path, name, start?.sha ?? null, stash));
  const first = query.trim() && !start ? (local[0] ?? remote[0]) : undefined;

  const rows = (list: Branch[]) =>
    list.slice(0, MAX_ROWS).map((b) => (
      <BranchRow
        key={String(b.remote) + b.name}
        branch={b}
        first={b === first}
        busy={busy}
        renaming={renaming === b.name && !b.remote}
        onSwitch={() => switchTo(b)}
        onRename={(to) => {
          setRenaming(null);
          if (to && to !== b.name) void act(() => api.renameBranch(path, b.name, to));
        }}
        onStartRename={() => setRenaming(b.name)}
        onDelete={() => void remove(b.name, false)}
        current={current}
        onMerge={() => run(() => api.mergeBranch(path, current!, b.name, b.remote))}
        onRebase={() => run(() => api.rebaseOnto(path, current!, b.name, b.remote))}
      />
    ));

  return (
    <dialog
      ref={dialog}
      className="branches-dialog"
      aria-label={t("branches")}
      onClose={onClose}
      onCancel={(e) => {
        if (!renaming) return;
        e.preventDefault();
        setRenaming(null);
      }}
    >
      <header>
        <h1>{t(start ? "newBranch" : "branches")}</h1>
        <button className="plain-icon" onClick={() => dialog.current?.close()} aria-label={t("close")} title={t("close")}>
          <Icon name="close" />
        </button>
      </header>
      {start && (
        <p className="quiet branch-start">
          {t("startsAt")} <code>{start.sha.slice(0, 7)}</code> {start.subject}
        </p>
      )}
      <form
        className="branch-find"
        onSubmit={(e) => {
          e.preventDefault();
          if (busy) return;
          if (first) switchTo(first);
          else if (name && !taken) create();
        }}
      >
        <input
          ref={input}
          value={query}
          onChange={(e) => setQuery(e.target.value)}
          placeholder={t(start ? "branchName" : "findBranch")}
          aria-label={t(start ? "branchName" : "findBranch")}
          autoCapitalize="off"
          autoCorrect="off"
          spellCheck={false}
        />
        <button type="button" className="primary" disabled={busy || !name || taken} onClick={create}>
          {t("createBranch")}
        </button>
      </form>
      {error && (
        <ErrorNote error={error}>
          {withStash && (
            <button disabled={busy} onClick={withStash}>
              {t("stashAndSwitch")}
            </button>
          )}
        </ErrorNote>
      )}
      {unmerged && (
        <Note text={t("notMerged", { name: unmerged })}>
          <button disabled={busy} onClick={() => void remove(unmerged, true)}>
            {t("deleteAnyway")}
          </button>
        </Note>
      )}
      {deleted && (
        <Note text={t("branchDeleted", { name: deleted.name })}>
          <button disabled={busy} onClick={() => void act(() => api.restoreBranch(path, deleted))}>
            {t("undo")}
          </button>
        </Note>
      )}
      {!start && branches && (
        <div className="branch-list">
          {local.length > 0 && <h2>{t("localBranches")}</h2>}
          <ul>{rows(local)}</ul>
          {remote.length > 0 && <h2>{t("remoteBranches")}</h2>}
          <ul>{rows(remote)}</ul>
          {!local.length && !remote.length && name && <p className="quiet pad">{t("noBranch", { name })}</p>}
          {Math.max(local.length, remote.length) > MAX_ROWS && <p className="quiet pad">{t("typeToFind")}</p>}
        </div>
      )}
    </dialog>
  );
}

const named = (text: string) => ({ "aria-label": text, title: text });

interface RowProps {
  branch: Branch;
  /** What Enter in the search field picks. */
  first: boolean;
  busy: boolean;
  renaming: boolean;
  onSwitch: () => void;
  onStartRename: () => void;
  /** Null if the user changed their mind. */
  onRename: (to: string | null) => void;
  onDelete: () => void;
  /** Null if HEAD is on no branch; then there is nothing to merge into. */
  current: string | null;
  onMerge: () => void;
  onRebase: () => void;
}

function BranchRow(props: RowProps) {
  const { branch: b, first, busy, renaming, current, onSwitch, onStartRename, onRename, onDelete, onMerge, onRebase } = props;
  const { t, language } = useText();
  if (renaming) {
    return (
      <li>
        <form
          className="branch-rename"
          onSubmit={(e) => {
            e.preventDefault();
            onRename(branchName(String(new FormData(e.currentTarget).get("name"))));
          }}
        >
          <input
            name="name"
            defaultValue={b.name}
            aria-label={t("branchName")}
            autoFocus
            autoCapitalize="off"
            autoCorrect="off"
            spellCheck={false}
            onFocus={(e) => e.target.select()}
          />
          <button className="primary">{t("rename")}</button>
          <button type="button" onClick={() => onRename(null)}>
            {t("cancel")}
          </button>
        </form>
        {b.upstream && <p className="quiet rename-help">{t("renameHelp", { name: b.upstream })}</p>}
      </li>
    );
  }
  return (
    <li className={`${b.current ? "picked" : ""}${first ? " first" : ""}`}>
      <button
        className="branch-row"
        disabled={busy || b.elsewhere}
        aria-current={b.current}
        title={b.elsewhere ? t("err_elsewhere") : b.name}
        onClick={onSwitch}
      >
        <span className="branch-check">{b.current && <Icon name="check" />}</span>
        <span className="branch-name">{b.name}</span>
        {b.gone && <span className="quiet">{t("goneOnServer")}</span>}
        {b.behind > 0 && <span>↓{b.behind}</span>}
        {b.ahead > 0 && <span>↑{b.ahead}</span>}
        <span className="when quiet">{ago(b.date, language)}</span>
      </button>
      {current && !b.current && (
        <>
          <button className="plain-icon" disabled={busy} {...named(t("mergeInto", { name: b.name, branch: current }))} onClick={onMerge}>
            <Icon name="merge" />
          </button>
          <button className="plain-icon" disabled={busy} {...named(t("putOnto", { name: b.name, branch: current }))} onClick={onRebase}>
            <Icon name="onto" />
          </button>
        </>
      )}
      {!b.remote && (
        <>
          <button className="plain-icon" disabled={busy} aria-label={`${t("rename")}: ${b.name}`} title={t("rename")} onClick={onStartRename}>
            <Icon name="edit" />
          </button>
          <button
            className="plain-icon"
            disabled={busy || b.current || b.elsewhere}
            aria-label={`${t("delete")}: ${b.name}`}
            title={t("delete")}
            onClick={onDelete}
          >
            <Icon name="trash" />
          </button>
        </>
      )}
    </li>
  );
}
