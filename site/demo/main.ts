import type { Config, Issue, Link, Pull, Summary } from "../../src/api";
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
