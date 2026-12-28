import { invoke } from "@tauri-apps/api/core";

export type ForgeKind = "github" | "gitlab";
export type StateFilter = "open" | "closed";

export interface Account {
  id: string;
  kind: ForgeKind;
  baseUrl: string;
  login: string;
}

export interface Config {
  folders: string[];
  accounts: Account[];
  language: string | null;
  checkUpdates: boolean;
}

export interface Repo {
  name: string;
  path: string;
}

export interface Link {
  accountId: string;
  kind: ForgeKind;
  project: string;
}

export interface Summary {
  branch: string | null;
  upstream: string | null;
  ahead: number;
  behind: number;
  changed: number;
  conflicted: number;
  lastCommitAt: number | null;
  hasRemote: boolean;
  /** Null if the address does not name a project on a server. */
  remote: { host: string; path: string } | null;
  webUrl: string | null;
  link: Link | null;
}

export interface Ref {
  kind: "head" | "branch" | "remote" | "tag";
  name: string;
  head: boolean;
}

export interface Commit {
  sha: string;
  parents: string[];
  author: string;
  email: string;
  date: number;
  subject: string;
  refs: Ref[];
}

export interface Branch {
  /** Without `refs/heads/`; remote ones start with the remote's name. */
  name: string;
  remote: boolean;
  current: boolean;
  /** Open in another worktree. */
  elsewhere: boolean;
  upstream: string | null;
  /** The upstream was deleted on the server. */
  gone: boolean;
  ahead: number;
  behind: number;
  date: number;
}

/** What it takes to bring a deleted branch back. */
export interface DeletedBranch {
  name: string;
  sha: string;
  upstream: string | null;
}

export interface Stash {
  sha: string;
  /** Commit that holds the files Git did not know yet. */
  untracked: string | null;
  date: number;
  branch: string | null;
  note: string;
  message: string;
}

/** `commit` looks at message, author and id; `file` at the paths of changed files. */
export type SearchIn = "commit" | "file";

export interface FileChange {
  path: string;
  oldPath: string | null;
  added: number | null;
  removed: number | null;
}

export type Area = "staged" | "unstaged" | "untracked";

export interface Change {
  path: string;
  oldPath: string | null;
  kind: "added" | "modified" | "deleted" | "renamed" | "untracked" | "conflicted";
}

export interface Changes {
  staged: Change[];
  unstaged: Change[];
  /** Text Git prepared for an unfinished merge. */
  preparedMessage: string | null;
}

export interface ChangeDiff {
  text: string;
  truncated: boolean;
  /** Names this version of the diff; line numbers are only valid together with it. */
  id: string;
}

export interface Page<T> {
  items: T[];
  next: number | null;
}

export interface Issue {
  number: number;
  title: string;
  body: string;
  open: boolean;
  author: string;
  labels: { name: string; color: string }[];
  comments: number;
  createdAt: string;
  updatedAt: string;
  url: string;
}

export interface Comment {
  id: number;
  author: string;
  body: string;
  createdAt: string;
}

export interface Pull {
  number: number;
  title: string;
  state: "open" | "merged" | "closed";
  draft: boolean;
  author: string;
  source: string;
  target: string;
  updatedAt: string;
  url: string;
}

export interface AppError {
  kind: string;
  message: string;
}

export function asError(e: unknown): AppError {
  if (typeof e === "object" && e !== null && "kind" in e && "message" in e) return e as AppError;
  return { kind: "other", message: String(e) };
}

const on = ({ accountId, project }: Link) => ({ accountId, project });

export const api = {
  config: () => invoke<Config>("get_config"),
  /** Resolves to null if the dialog is closed without choosing. */
  pickFolder: () => invoke<Config | null>("pick_folder"),
  removeFolder: (path: string) => invoke<Config>("remove_folder", { path }),
  setLanguage: (language: string) => invoke<Config>("set_language", { language }),
  addAccount: (kind: ForgeKind, baseUrl: string, token: string) =>
    invoke<Config>("add_account", { kind, baseUrl, token }),
  removeAccount: (id: string) => invoke<Config>("remove_account", { id }),

  setCheckUpdates: (enabled: boolean) => invoke<Config>("set_check_updates", { enabled }),
  newerVersion: () => invoke<string | null>("newer_version"),
  openUrl: (url: string) => invoke<void>("open_url", { url }),

  scan: () => invoke<Repo[]>("scan_repos"),
  summary: (path: string) => invoke<Summary>("repo_summary", { path }),
  log: (path: string, skip: number, limit: number) => invoke<Commit[]>("repo_log", { path, skip, limit }),
  search: (path: string, text: string, within: SearchIn, skip: number, limit: number) =>
    invoke<Commit[]>("search_log", { path, text, within, skip, limit }),
  files: (path: string, sha: string) => invoke<FileChange[]>("commit_files", { path, sha }),
  diff: (path: string, sha: string, file: FileChange) =>
    invoke<{ text: string; truncated: boolean }>("commit_diff", {
      path,
      sha,
      file: file.path,
      oldFile: file.oldPath,
    }),
  changes: (path: string) => invoke<Changes>("repo_changes", { path }),
  changeDiff: (path: string, area: Area, change: Change) =>
    invoke<ChangeDiff>("change_diff", { path, area, file: change.path, oldFile: change.oldPath }),
  stage: (path: string, files: string[]) => invoke<void>("stage", { path, files }),
  unstage: (path: string, files: string[]) => invoke<void>("unstage", { path, files }),
  stageLines: (path: string, area: Area, file: string, id: string, lines: number[]) =>
    invoke<void>("stage_lines", { path, area, file, id, lines }),
  lastMessage: (path: string) => invoke<string>("last_message", { path }),
  commit: (path: string, message: string, amend: boolean) => invoke<void>("commit", { path, message, amend }),
  pull: (path: string, merge: boolean) => invoke<void>("pull", { path, merge }),
  push: (path: string) => invoke<void>("push", { path }),
  branches: (path: string) => invoke<Branch[]>("list_branches", { path }),
  /** Creates it and switches to it. `stash` puts uncommitted work aside first. */
  createBranch: (path: string, name: string, start: string | null, stash: boolean) =>
    invoke<void>("create_branch", { path, name, start, stash }),
  switchBranch: (path: string, name: string, remote: boolean, stash: boolean) =>
    invoke<void>("switch_branch", { path, name, remote, stash }),
  renameBranch: (path: string, name: string, newName: string) =>
    invoke<void>("rename_branch", { path, name, newName }),
  deleteBranch: (path: string, name: string, force: boolean) =>
    invoke<DeletedBranch>("delete_branch", { path, name, force }),
  restoreBranch: (path: string, deleted: DeletedBranch) => invoke<void>("restore_branch", { path, deleted }),
  stashes: (path: string) => invoke<Stash[]>("list_stashes", { path }),
  saveStash: (path: string, note: string) => invoke<void>("save_stash", { path, note }),
  applyStash: (path: string, sha: string, remove: boolean) => invoke<void>("apply_stash", { path, sha, remove }),
  dropStash: (path: string, sha: string) => invoke<Stash>("drop_stash", { path, sha }),
  restoreStash: (path: string, { sha, message }: Stash) => invoke<void>("restore_stash", { path, sha, message }),
  fetch: (path: string) => invoke<void>("fetch_repo", { path }),

  issues: (link: Link, state: StateFilter, page: number) =>
    invoke<Page<Issue>>("list_issues", { ...on(link), state, page }),
  createIssue: (link: Link, title: string, body: string) =>
    invoke<Issue>("create_issue", { ...on(link), title, body }),
  setIssueOpen: (link: Link, number: number, open: boolean) =>
    invoke<Issue>("set_issue_state", { ...on(link), number, open }),
  comments: (link: Link, number: number, page: number) =>
    invoke<Page<Comment>>("list_comments", { ...on(link), number, page }),
  addComment: (link: Link, number: number, body: string) =>
    invoke<Comment>("add_comment", { ...on(link), number, body }),
  pulls: (link: Link, state: StateFilter, page: number) =>
    invoke<Page<Pull>>("list_pulls", { ...on(link), state, page }),
};
