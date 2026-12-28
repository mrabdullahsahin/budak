import type { Area, Change, Config, Issue, Link, Pull, Summary } from "../../src/api";
import repos from "./repos.json";

const now = Date.now() / 1000;
const hoursAgo = (h: number) => new Date((now - h * 3600) * 1000).toISOString();
const GITLAB = "https://gitlab.example.com";

const config: Config = {
  folders: ["~/code"],
  accounts: [
    { id: "github", kind: "github", baseUrl: "https://github.com", login: "you" },
    { id: "gitlab", kind: "gitlab", baseUrl: GITLAB, login: "you" },
  ],
  checkUpdates: false,
  language: new URLSearchParams(location.search).get("lang") ?? "en",
};

const label = {
  bug: { name: "bug", color: "#d9534f" },
  feature: { name: "feature", color: "#3a8a4a" },
  docs: { name: "docs", color: "#428bca" },
};
const samples: [string, keyof typeof label, string, number, string?][] = [
  ["Barcode scanner stays black on some Android phones", "bug", "mina", 3,
    "The camera permission is granted, but the preview stays black.\n\nSteps:\n1. Open the app\n2. Tap Scan"],
  ["Report totals differ from the invoice by one cent", "bug", "elif", 8],
  ["Export stock levels as CSV", "feature", "tom", 26],
  ["Let managers set a minimum quantity per product", "feature", "elif", 50],
  ["Explain how to run the API without Docker", "docs", "tom", 74],
  ["Search ignores Turkish characters", "bug", "elif", 120],
  ["Warn before two people edit the same delivery", "feature", "mina", 150],
];
const issues: Issue[] = samples.map(([title, kind, author, hours, body], i) => ({
  number: 48 - i,
  title,
  body: body ?? "",
  open: true,
  author,
  labels: [label[kind]],
  comments: i === 0 ? 1 : 0,
  createdAt: hoursAgo(hours + 30),
  updatedAt: hoursAgo(hours),
  url: "",
}));
const pulls: Pull[] = [
  { number: 31, title: "Export reports as CSV", state: "open", draft: false, author: "mina",
    source: "feature/reports", target: "main", updatedAt: hoursAgo(5), url: "" },
  { number: 29, title: "Keep working without a connection", state: "open", draft: true, author: "tom",
    source: "feature/offline-mode", target: "main", updatedAt: hoursAgo(48), url: "" },
];

const repo = (path: unknown) => repos.find((r) => `~/code/${r.name}` === path)!;
/** Only the first repository has issues; the rest show the empty state. */
const isMain = (project: unknown) => project === repos[0]!.project;

/** A changed file. Each changed line remembers whether it is staged. */
interface WorkFile {
  path: string;
  isNew: boolean;
  lines: { sign: string; text: string; staged: boolean }[];
}
const file = (path: string, source: string, isNew = false): WorkFile => ({
  path,
  isNew,
  lines: source.split("\n").map((l) => ({ sign: l[0]!, text: l.slice(1), staged: false })),
});
const work = new Map<string, WorkFile[]>(repos.map((r) => [r.name, Array.from({ length: r.changed }, (_, i) =>
  file(`notes/draft-${i + 1}.md`, "+# Draft\n+", true))]));
work.set("warehouse-api", [
  file("src/stock.py", ` class Stock:
     def __init__(self, sku, quantity=0):
         self.sku = sku
-        self.quantity = quantity
+        self.quantity = max(quantity, 0)
+        self.minimum = 0

     def remove(self, n):
         if n > self.quantity:
             raise ValueError('not enough stock')
         self.quantity -= n
+
+    def is_low(self):
+        return self.quantity <= self.minimum`.replace("\n\n", "\n \n")),
  file("docs/minimum.md", "+# Minimum quantity\n+\n+Managers can set a minimum for each product.", true),
]);

const changed = (l: WorkFile["lines"][number]) => l.sign !== " ";
/** Lines as one side sees them, with their place in the file. */
function view(f: WorkFile, area: Area) {
  const staged = area === "staged";
  return f.lines.flatMap((l, at) => {
    if (!changed(l) || l.staged === staged) return [{ at, text: l.sign + l.text }];
    // The other side's change is either already context here or not there yet.
    return l.sign === (staged ? "-" : "+") ? [{ at, text: ` ${l.text}` }] : [];
  });
}
function diffOf(f: WorkFile, area: Area) {
  const lines = view(f, area).map((l) => l.text);
  const count = (sign: string) => lines.filter((l) => l[0] !== sign).length;
  const start = f.isNew ? "0,0" : `1,${count("+")}`;
  return [`diff --git a/${f.path} b/${f.path}`, `--- a/${f.path}`, `+++ b/${f.path}`, `@@ -${start} +1,${count("-")} @@`, ...lines].join("\n");
}
const HEADER_LINES = 4;
const filesOf = (path: unknown) => work.get(repo(path).name)!;
const setStaged = (a: Args, staged: boolean) => {
  for (const f of filesOf(a.path)) if ((a.files as string[]).includes(f.path)) for (const l of f.lines) l.staged = staged;
};

type Args = Record<string, unknown>;
const commands: Record<string, (args: Args) => unknown> = {
  get_config: () => config,
  set_language: (a) => ({ ...Object.assign(config, { language: a.language }) }),
  remove_folder: () => Promise.reject({ kind: "invalid", message: "This is a demo with sample data." }),
  remove_account: () => Promise.reject({ kind: "invalid", message: "This is a demo with sample data." }),
  add_account: () => Promise.reject({ kind: "invalid", message: "This is a demo. Never paste a real token here." }),
  pick_folder: () => null,
  open_url: () => null,
  fetch_repo: () => new Promise((done) => setTimeout(done, 700)),
  set_check_updates: () => config,
  newer_version: () => null,
  repo_changes: (a) => {
    const list = (staged: boolean): Change[] => filesOf(a.path)
      .filter((f) => f.lines.some((l) => changed(l) && l.staged === staged))
      .map((f) => ({ path: f.path, oldPath: null, kind: !f.isNew ? "modified" : staged ? "added" : "untracked" }));
    return { staged: list(true), unstaged: list(false), preparedMessage: null };
  },
  change_diff: (a) => {
    const text = diffOf(filesOf(a.path).find((f) => f.path === a.file)!, a.area as Area);
    return { text, truncated: false, id: text };
  },
  stage: (a) => setStaged(a, true),
  unstage: (a) => setStaged(a, false),
  stage_lines: (a) => {
    const f = filesOf(a.path).find((f) => f.path === a.file)!;
    const seen = view(f, a.area as Area);
    for (const n of a.lines as number[]) f.lines[seen[n - HEADER_LINES]!.at]!.staged = a.area !== "staged";
  },
  last_message: (a) => repo(a.path).commits[0]!.subject,
  commit: (a) => {
    const r = repo(a.path);
    const [subject = ""] = String(a.message).split("\n");
    const files = filesOf(a.path).filter((f) => f.lines.some((l) => changed(l) && l.staged)).map((f) => ({
      path: f.path,
      oldPath: null,
      added: f.lines.filter((l) => l.sign === "+" && l.staged).length,
      removed: f.lines.filter((l) => l.sign === "-" && l.staged).length,
      diff: diffOf(f, "staged"),
    }));
    if (a.amend) Object.assign(r.commits[0]!, { subject, files: [...r.commits[0]!.files, ...files] });
    else {
      const last = r.commits.find((c) => c.refs.some((x) => x.head)) ?? r.commits[0]!;
      const moved = last.refs.filter((x) => x.head);
      last.refs = last.refs.filter((x) => !x.head);
      const sha = Array.from({ length: 40 }, () => Math.floor(Math.random() * 16).toString(16)).join("");
      r.commits.unshift({ sha, parents: [last.sha], author: "You", email: "you@example.com", age: 0, refs: moved, subject, files });
      r.ahead++;
    }
    for (const f of filesOf(a.path)) {
      f.lines = f.lines.filter((l) => !(l.sign === "-" && l.staged)).map((l) => (l.staged ? { ...l, sign: " ", staged: false } : l));
    }
    work.set(r.name, filesOf(a.path).filter((f) => f.lines.some(changed)));
    r.changed = work.get(r.name)!.length;
  },
  pull: (a) => new Promise<void>((done) => setTimeout(() => (repo(a.path).behind = 0, done()), 700)),
  push: (a) => new Promise<void>((done) => setTimeout(() => (repo(a.path).ahead = 0, done()), 700)),
  scan_repos: () => repos.map((r) => ({ name: r.name, path: `~/code/${r.name}` })).sort((a, b) => a.name.localeCompare(b.name)),
  repo_summary: (a): Summary => {
    const r = repo(a.path);
    const host = r.kind === "github" ? "github.com" : "gitlab.example.com";
    return {
      branch: r.branch,
      upstream: `origin/${r.branch}`,
      ahead: r.ahead,
      behind: r.behind,
      changed: r.changed,
      conflicted: 0,
      lastCommitAt: now - r.commits[0]!.age,
      hasRemote: true,
      remote: { host, path: r.project },
      webUrl: `https://${host}/${r.project}`,
      link: { accountId: r.kind, kind: r.kind as Link["kind"], project: r.project },
    };
  },
  repo_log: (a) =>
    repo(a.path)
      .commits.slice(Number(a.skip), Number(a.skip) + Number(a.limit))
      .map(({ age, files: _, ...c }) => ({ ...c, date: Math.round(now - age) })),
  commit_files: (a) => repo(a.path).commits.find((c) => c.sha === a.sha)!.files.map(({ diff: _, ...f }) => f),
  commit_diff: (a) => ({
    text: repo(a.path).commits.find((c) => c.sha === a.sha)!.files.find((f) => f.path === a.file)!.diff,
    truncated: false,
  }),
  list_issues: (a) => ({
    items: isMain(a.project) ? issues.filter((i) => i.open === (a.state === "open")) : [],
    next: null,
  }),
  create_issue: (a) => {
    const issue: Issue = { ...issues[0]!, number: 49 + issues.length - samples.length, title: String(a.title),
      body: String(a.body), open: true, author: "you", labels: [], comments: 0, createdAt: hoursAgo(0), updatedAt: hoursAgo(0) };
    issues.unshift(issue);
    return issue;
  },
  set_issue_state: (a) => Object.assign(issues.find((i) => i.number === a.number)!, { open: a.open }),
  list_comments: (a) => ({
    items: a.number === 48 ? [{ id: 1, author: "elif", body: "Same here, on a two-year-old phone.", createdAt: hoursAgo(20) }] : [],
    next: null,
  }),
  add_comment: (a) => ({ id: Math.random(), author: "you", body: a.body, createdAt: hoursAgo(0) }),
  list_pulls: (a) => ({ items: isMain(a.project) && a.state === "open" ? pulls : [], next: null }),
};

Object.assign(window, {
  isTauri: true,
  __TAURI_INTERNALS__: {
    // Copies, as the real bridge does: React must not see its own objects change.
    invoke: async (name: string, args: Args = {}) => structuredClone(await commands[name]!(args)),
  },
});

await import("../../src/main");
// There are no window buttons here to leave room for.
document.documentElement.classList.remove("mac");
