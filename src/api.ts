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
  /** Holds the notes about projects. */
  notesFolder: string | null;
  showProjects: boolean;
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

/** Changes that were thrown away but can be put back; shown like a commit. */
export interface Discarded {
  sha: string;
  date: number;
  note: string;
}

/** What became of an action that moves the branch. */
export type Outcome = "done" | "nothing" | "conflicts";
export type PullMode = "ask" | "merge" | "rebase";

/** Sent back as it is, so that nothing else is undone if the branch has moved since. */
export interface UndoStep {
  branch: string;
  action: "commit" | "amend" | "merge" | "cherryPick" | "revert" | "reset" | "rebase" | "other";
  from: string;
  to: string;
  subject: string;
}

export interface Steps {
  undo: UndoStep | null;
  redo: UndoStep | null;
}

/** Something that was started and is not finished. */
export interface Progress {
  operation: "merge" | "cherryPick" | "revert" | "rebase";
  /** A branch, or the subject of a commit. */
  what: string;
  step: [number, number] | null;
  conflicts: number;
}

export interface Conflict {
  /** The file with Git's markers. Null if it is not text or too large. */
  text: string | null;
  id: string;
  /** False if that side deleted the file. */
  ours: boolean;
  theirs: boolean;
}

export type Solution = { kind: "ours" } | { kind: "theirs" } | { kind: "text"; text: string };

export interface OwnCommit {
  sha: string;
  author: string;
  date: number;
  message: string;
}

export interface PlanStep {
  sha: string;
  what: "keep" | "combine" | "drop";
  message: string | null;
}

export interface FileVersion {
  commit: Commit;
  path: string;
  oldPath: string | null;
}

export interface Blame {
  /** Lines name a commit by its position here. `sha` is null for what is not committed yet. */
  commits: { sha: string | null; author: string; date: number; subject: string }[];
  lines: { commit: number; text: string }[];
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
  /** The last commit is on a server, so it must not be changed. */
  lastShared: boolean;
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

export interface Label {
  name: string;
  color: string;
}

export interface Person {
  id: number;
  login: string;
}

export interface Milestone {
  id: number;
  title: string;
}

/** What can be chosen in a project. */
export interface Choices {
  labels: Label[];
  people: Person[];
  milestones: Milestone[];
}

/** What to add and remove, because others may have changed the list since it was read. */
export interface Difference<T> {
  add: T[];
  remove: T[];
}

/** Only what is present gets changed; milestone 0 removes it. */
export interface Edit {
  labels?: Difference<string>;
  assignees?: Difference<Person>;
  milestone?: number;
}

export interface Edited {
  labels: Label[];
  assignees: Person[];
  milestone: Milestone | null;
}

export interface InboxItem {
  project: string;
  number: number;
  title: string;
  pull: boolean;
  draft: boolean;
  /** The user's review was asked for. */
  review: boolean;
  author: string;
  labels: Label[];
  comments: number;
  updatedAt: string;
  url: string;
}

export interface Issue {
  number: number;
  title: string;
  body: string;
  open: boolean;
  author: string;
  labels: Label[];
  assignees: Person[];
  milestone: Milestone | null;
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
  headSha: string;
  updatedAt: string;
  url: string;
}

/** What a new request can be made of, as far as this computer knows. */
export interface RequestStart {
  /** The current branch, and its name on the server. Null if it is not pushed to this project. */
  branch: string | null;
  source: string | null;
  published: boolean;
  /** Commits of the current branch that the server does not have. */
  unpushed: number;
  /** Branches on the server, latest work first. */
  branches: string[];
  /** Where requests usually go. */
  target: string | null;
}

/** With just one commit, its message describes the request. */
export interface RequestContent {
  commits: number;
  title: string;
  body: string;
}

export interface NewPull {
  source: string;
  target: string;
  title: string;
  body: string;
  draft: boolean;
}

export type ReviewState = "requested" | "commented" | "approved" | "changes";
export type MergeMethod = "merge" | "squash" | "rebase";
export type Verdict = "approve" | "changes" | "withdraw";
export type CheckState = "success" | "failure" | "pending" | "skipped";

/** Names the version of the changes that was looked at. */
export interface DiffRefs {
  base: string;
  start: string;
  head: string;
}

export interface PullDetail extends Pull, Edited {
  body: string;
  createdAt: string;
  reviewers: { login: string; state: ReviewState }[];
  merge: "ready" | "conflicts" | "behind" | "draft" | "blocked" | "checking";
  /** Empty without permission to merge. */
  methods: MergeMethod[];
  canDeleteSource: boolean;
  /** The source branch is in another project. */
  fromFork: boolean;
  refs: DiffRefs;
  /** Where its CI results are; on GitLab, a fork runs its own. */
  ci: { project: string; sha: string; result: Check | null };
}

export interface Note {
  id: string;
  author: string;
  body: string;
  createdAt: string;
  review: ReviewState | null;
  path: string | null;
  /** Null if the line is no longer part of the changes. */
  line: number | null;
  oldSide: boolean;
}

export interface FileDiff {
  path: string;
  oldPath: string | null;
  added: number;
  removed: number;
  /** Null if there is no text to show. */
  patch: string | null;
  /** There are changes, but too many for the server to send them. */
  tooLarge: boolean;
}

/** Where a comment on a line goes. */
export interface Place {
  refs: DiffRefs;
  path: string;
  oldPath: string | null;
  oldLine: number | null;
  newLine: number | null;
}

export interface Check {
  name: string;
  state: CheckState;
  url: string | null;
}

export type Status = "active" | "waiting" | "maintenance" | "done";
export type ProjectField = "status" | "next" | "repo";

/** A Markdown file in the notes folder. What Git and the servers know is not in it. */
export interface Project {
  /** The file, relative to the notes folder. */
  id: string;
  name: string;
  /** Sent back when something is saved, which fails if the file has changed since. */
  version: string;
  /** Null if it is empty or not known. */
  status: Status | null;
  next: string;
  /** The name of a repository, after its parent folders if several have that name. */
  repo: string;
  url: string;
  extraHours: number;
  /** Fields that are written in a way Budak leaves alone. */
  locked: ProjectField[];
}

export interface Board {
  projects: Project[];
  /** Files that could not be read. */
  problems: { name: string; error: AppError }[];
}

export interface NoteText {
  text: string;
  version: string;
}

export interface Idea {
  /** Names the idea, together with the version of the file. */
  line: number;
  date: string | null;
  text: string;
}

export interface Ideas {
  groups: { title: string; ideas: Idea[] }[];
  /** Longer notes, one file each. */
  notes: { id: string; name: string }[];
  version: string;
}

export interface RemovedIdea {
  line: number;
  text: string;
}

/** Estimated from the user's own commits, so the real time is longer. */
export interface Effort {
  totalMinutes: number;
  /** The last 30 days. */
  recentMinutes: number;
  days: number;
  /** Many commits were made at once. */
  bundled: boolean;
}

export interface AppError {
  kind: string;
  message: string;
}

/** What is known about a repository, or why it could not be read. */
export type Entry = Summary | AppError;
export const isSummary = (e: Entry | undefined): e is Summary => e !== undefined && !("kind" in e);

export function asError(e: unknown): AppError {
  if (typeof e === "object" && e !== null && "kind" in e && "message" in e) return e as AppError;
  return { kind: "other", message: String(e) };
}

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
  discard: (path: string, files: string[]) => invoke<Discarded>("discard", { path, files }),
  discardLines: (path: string, file: string, id: string, lines: number[]) =>
    invoke<Discarded>("discard_lines", { path, file, id, lines }),
  discarded: (path: string) => invoke<Discarded[]>("list_discarded", { path }),
  putBack: (path: string, sha: string) => invoke<void>("put_back", { path, sha }),
  forgetDiscarded: (path: string, sha: string) => invoke<void>("forget_discarded", { path, sha }),
  undoSteps: (path: string) => invoke<Steps>("undo_steps", { path }),
  /** Resolves to the message of a commit that was taken back. */
  undo: (path: string, step: UndoStep) => invoke<string | null>("undo", { path, step }),
  redo: (path: string, step: UndoStep) => invoke<void>("redo", { path, step }),
  progress: (path: string) => invoke<Progress | null>("progress", { path }),
  // `branch` is the current one, as the user saw it. If it is another one by now, nothing happens.
  mergeBranch: (path: string, branch: string, name: string, remote: boolean) =>
    invoke<Outcome>("merge_branch", { path, branch, name, remote }),
  /** Puts the commits of the current branch on top of another one. */
  rebaseOnto: (path: string, branch: string, name: string, remote: boolean) =>
    invoke<Outcome>("rebase_onto", { path, branch, name, remote }),
  cherryPick: (path: string, branch: string, sha: string) => invoke<Outcome>("cherry_pick", { path, branch, sha }),
  revert: (path: string, branch: string, sha: string) => invoke<Outcome>("revert", { path, branch, sha }),
  /** Moves the current branch. `keep` leaves the changes in between staged. */
  reset: (path: string, branch: string, sha: string, keep: boolean) => invoke<void>("reset", { path, branch, sha, keep }),
  abort: (path: string) => invoke<void>("abort", { path }),
  resume: (path: string) => invoke<Outcome>("resume", { path }),
  readConflict: (path: string, file: string) => invoke<Conflict>("read_conflict", { path, file }),
  solveConflict: (path: string, file: string, id: string, solution: Solution) =>
    invoke<void>("solve_conflict", { path, file, id, solution }),
  /** The latest commits that are only on this computer, newest first. */
  ownCommits: (path: string) => invoke<OwnCommit[]>("own_commits", { path }),
  /** `plan` runs from the oldest changed commit to the newest and leaves none out. */
  rewrite: (path: string, plan: PlanStep[]) => invoke<Outcome>("rewrite", { path, plan }),
  fileVersions: (path: string, file: string, skip: number, limit: number) =>
    invoke<FileVersion[]>("file_versions", { path, file, skip, limit }),
  blame: (path: string, file: string) => invoke<Blame>("blame", { path, file }),
  pullBranch: (path: string, mode: PullMode) => invoke<Outcome>("pull", { path, mode }),
  push: (path: string) => invoke<void>("push", { path }),
  /** Pushes only if `branch` is still the current one. */
  pushBranch: (path: string, branch: string) => invoke<void>("push_branch", { path, branch }),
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

  /** `forMe` is what is assigned to the user or waits for their review. */
  inbox: (accountId: string, view: "forMe" | "created") => invoke<InboxItem[]>("get_inbox", { accountId, view }),
  openItems: (link: Link) => invoke<InboxItem[]>("open_items", { link }),
  issues: (link: Link, state: StateFilter, page: number) => invoke<Page<Issue>>("list_issues", { link, state, page }),
  issue: (link: Link, number: number) => invoke<Issue>("get_issue", { link, number }),
  createIssue: (link: Link, title: string, body: string) => invoke<Issue>("create_issue", { link, title, body }),
  setIssueOpen: (link: Link, number: number, open: boolean) =>
    invoke<Issue>("set_issue_state", { link, number, open }),
  comments: (link: Link, number: number, page: number) =>
    invoke<Page<Comment>>("list_comments", { link, number, page }),
  addComment: (link: Link, number: number, body: string) => invoke<Comment>("add_comment", { link, number, body }),
  choices: (link: Link) => invoke<Choices>("get_choices", { link }),
  /** Resolves to how it looks afterwards, which can be less than what was asked for. */
  edit: (link: Link, number: number, pull: boolean, edit: Edit) =>
    invoke<Edited>("edit_item", { link, number, pull, edit }),
  pulls: (link: Link, state: StateFilter, page: number) => invoke<Page<Pull>>("list_pulls", { link, state, page }),
  requestStart: (path: string, link: Link) => invoke<RequestStart>("request_start", { path, link }),
  requestContent: (path: string, link: Link, source: string, target: string) =>
    invoke<RequestContent>("request_content", { path, link, source, target }),
  createPull: (link: Link, pull: NewPull) => invoke<Pull>("create_pull", { link, new: pull }),
  /** Switches to the branch of a request as it is shown, and resolves to its local name. */
  takePull: (path: string, link: Link, { number, source, fromFork, headSha }: PullDetail, stash: boolean) =>
    invoke<string>("take_pull", { path, link, wanted: { number, source, fromFork, head: headSha }, stash }),
  pull: (link: Link, number: number) => invoke<PullDetail>("get_pull", { link, number }),
  notes: (link: Link, number: number) => invoke<Note[]>("list_notes", { link, number }),
  addNote: (link: Link, number: number, body: string, place: Place | null) =>
    invoke<void>("add_note", { link, number, body, place }),
  pullFiles: (link: Link, number: number) => invoke<FileDiff[]>("pull_files", { link, number }),
  /** `head` is the commit that was looked at; the server refuses if there is a newer one. */
  reviewPull: (link: Link, number: number, verdict: Verdict, body: string, head: string) =>
    invoke<void>("review_pull", { link, number, verdict, body, head }),
  mergePull: (link: Link, number: number, method: MergeMethod, head: string, deleteSource: boolean) =>
    invoke<{ sourceDeleted: boolean }>("merge_pull", { link, number, method, head, deleteSource }),
  setPullOpen: (link: Link, number: number, open: boolean) =>
    invoke<void>("set_pull_state", { link, number, open }),
  checks: (link: Link, sha: string) => invoke<Check[]>("list_checks", { link, sha }),
  recentChecks: (link: Link) => invoke<Record<string, CheckState>>("recent_checks", { link }),

  /** Resolves to null if the dialog is closed without choosing. */
  pickNotesFolder: () => invoke<Config | null>("pick_notes_folder"),
  forgetNotesFolder: () => invoke<Config>("forget_notes_folder"),
  setShowProjects: (enabled: boolean) => invoke<Config>("set_show_projects", { enabled }),
  board: () => invoke<Board>("read_board"),
  createProject: (name: string, repo: string | null, status: Status) =>
    invoke<Project>("create_project", { name, repo, status }),
  setProjectField: ({ id, version }: Pick<Project, "id" | "version">, field: ProjectField, value: string) =>
    invoke<Project>("set_project_field", { id, version, field, value }),
  readNote: (id: string) => invoke<NoteText>("read_note", { id }),
  /** Resolves to the new version. */
  saveNote: (id: string, version: string, text: string) => invoke<string>("save_note", { id, version, text }),
  /** What is not saved yet, in case the app is closed. Null once it is. */
  holdNote: (id: string, draft: { version: string; text: string | null; next: string | null } | null) =>
    invoke<void>("hold_note", { id, draft }),
  ideas: () => invoke<Ideas>("read_ideas"),
  /** `today` as 2026-12-29. */
  addIdea: (text: string, today: string) => invoke<Ideas>("add_idea", { text, today }),
  removeIdea: (version: string, line: number) =>
    invoke<{ ideas: Ideas; removed: RemovedIdea }>("remove_idea", { version, line }),
  putBackIdea: (version: string, removed: RemovedIdea) => invoke<Ideas>("put_back_idea", { version, removed }),
  ideaToProject: (version: string, line: number, name: string) =>
    invoke<Project>("idea_to_project", { version, line, name }),
  effort: (path: string) => invoke<Effort>("repo_effort", { path }),
};
