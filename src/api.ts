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

export interface FileChange {
  path: string;
  oldPath: string | null;
  added: number | null;
  removed: number | null;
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

  openUrl: (url: string) => invoke<void>("open_url", { url }),

  scan: () => invoke<Repo[]>("scan_repos"),
  summary: (path: string) => invoke<Summary>("repo_summary", { path }),
  log: (path: string, skip: number, limit: number) => invoke<Commit[]>("repo_log", { path, skip, limit }),
  files: (path: string, sha: string) => invoke<FileChange[]>("commit_files", { path, sha }),
  diff: (path: string, sha: string, file: FileChange) =>
    invoke<{ text: string; truncated: boolean }>("commit_diff", {
      path,
      sha,
      file: file.path,
      oldFile: file.oldPath,
    }),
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
