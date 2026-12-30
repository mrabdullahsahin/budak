import type {
  Area, Blame, Board, Branch, Change, Check, CheckState, Config, Discarded, Edit, Effort, FileDiff, Idea, Ideas, FileVersion, InboxItem, Issue, Link, Note,
  NewPull, NoteText, OwnCommit, PlanStep, Progress, Project, ProjectField, Pull, PullDetail, RemovedIdea, RequestContent, RequestStart, Solution, Stash, Status, Steps, Summary, UndoStep,
} from "../../src/api";
import repos from "./repos.json";

const now = Date.now() / 1000;
const hoursAgo = (h: number) => new Date((now - h * 3600) * 1000).toISOString();
const GITLAB = "https://gitlab.example.com";

const params = new URLSearchParams(location.search);
/** With `&new`, nobody has chosen a notes folder yet. The tests start there. */
const isNew = params.has("new");
const turkish = params.get("lang") === "tr";

const config: Config = {
  folders: ["~/code"],
  accounts: [
    { id: "github", kind: "github", baseUrl: "https://github.com", login: "you" },
    { id: "gitlab", kind: "gitlab", baseUrl: GITLAB, login: "you" },
  ],
  checkUpdates: false,
  notesFolder: isNew ? null : "~/notes",
  showProjects: true,
  language: params.get("lang") ?? "en",
};

const label = {
  bug: { name: "bug", color: "#d9534f" },
  feature: { name: "feature", color: "#3a8a4a" },
  docs: { name: "docs", color: "#428bca" },
};
const people = ["you", "mina", "elif", "tom"].map((login, i) => ({ id: i + 1, login }));
const milestones = ["January release", "Later"].map((title, i) => ({ id: i + 1, title }));
const samples: [string, keyof typeof label, string, number, string?][] = [
  ["Barcode scanner stays black on some Android phones", "bug", "mina", 3,
    `The camera permission is granted, but the preview **stays black**.

1. Open the app
2. Tap *Scan*

| Phone | Result |
| --- | --- |
| Pixel 9 | works |
| Older than two years | black |

- [x] Permission checked
- [ ] Tried with \`camera2\``],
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
  assignees: i === 0 || i === 3 ? [people[0]!] : [],
  milestone: i < 2 ? milestones[0]! : null,
  comments: i === 0 ? 1 : 0,
  createdAt: hoursAgo(hours + 30),
  updatedAt: hoursAgo(hours),
  url: "",
}));
const shaOf = (branch: string) =>
  repos[0]!.commits.find((c) => c.refs.some((x) => x.kind === "branch" && x.name === branch))?.sha ?? repos[0]!.commits[0]!.sha;
const pulls: PullDetail[] = (
  [
    [31, "Export reports as CSV", "mina", "feature/reports", 5, false,
      "Adds `to_csv` so that reports open in a spreadsheet.\n\nCloses the oldest request in the list.", "requested"],
    [29, "Read product barcodes", "tom", "feature/barcode", 48, true, "Works with the camera. Tests are missing.", null],
    [27, "Warn about low stock", "you", "feature/low-stock", 70, false, "Uses the minimum quantity of each product.", "approved"],
  ] as const
).map(([number, title, author, source, hours, draft, body, review]) => ({
  number, title, author, source, draft, body, state: "open", target: "main", headSha: shaOf(source), url: "",
  createdAt: hoursAgo(hours + 20), updatedAt: hoursAgo(hours), labels: [label.feature], assignees: [], milestone: null,
  reviewers: review ? [{ login: review === "requested" ? "you" : "elif", state: review }] : [],
  fromFork: false,
  merge: draft ? "draft" : "ready", methods: ["merge", "squash"], canDeleteSource: true, refs: { base: "b", start: "s", head: shaOf(source) },
  ci: { project: repos[0]!.project, sha: shaOf(source), result: null },
}));
const notes = new Map<unknown, Note[]>([
  [31, [
    { id: "1", author: "elif", body: "Does Excel open it with the right encoding?", createdAt: hoursAgo(4), review: null, path: null, line: null, oldSide: false },
    { id: "2", author: "tom", body: "A name with a comma would end up in two columns.", createdAt: hoursAgo(3), review: null, path: "src/reports.py", line: 5, oldSide: false },
  ]],
  [27, [{ id: "3", author: "elif", body: "Works well.", createdAt: hoursAgo(60), review: "approved", path: null, line: null, oldSide: false }]],
]);
const pullFiles: FileDiff[] = [
  { path: "src/reports.py", oldPath: null, added: 3, removed: 1, tooLarge: false, patch:
`@@ -1,3 +1,5 @@
 def daily():
-    return []
+    return rows()
+
+def to_csv(rows): return "\\n".join(",".join(r) for r in rows)
 # end` },
  { path: "docs/reports.md", oldPath: null, added: 1, removed: 0, tooLarge: false, patch: "@@ -1 +1,2 @@\n # Reports\n+Download them as CSV." },
];
const projectOf = (a: Record<string, unknown>) => (a.link as Link).project;
const pullOf = (a: Record<string, unknown>) => pulls.find((p) => p.number === a.number)!;
const say = (a: Record<string, unknown>, more: Partial<Note>) =>
  void notes.set(a.number, [...(notes.get(a.number) ?? []), {
    id: String(Math.random()), author: "you", body: String(a.body ?? ""), createdAt: new Date().toISOString(),
    review: null, path: null, line: null, oldSide: false, ...more,
  }]);
/** CI ran on what is on the server; the state depends on the commit, so it never jumps. */
const checkOf = (sha: string): CheckState => (sha === shaOf("feature/barcode") ? "failure" : "success");
const toItem = (x: Issue | PullDetail, pull: boolean): InboxItem => ({
  project: repos[0]!.project, number: x.number, title: x.title, pull, draft: "draft" in x && x.draft,
  review: "reviewers" in x && x.reviewers.some((r) => r.login === "you" && r.state === "requested"),
  author: x.author, labels: x.labels, comments: 0, updatedAt: x.updatedAt, url: "",
});
const openItems = (): InboxItem[] => [
  ...issues.filter((i) => i.open).map((i) => toItem(i, false)),
  ...pulls.filter((p) => p.state === "open").map((p) => toItem(p, true)),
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

/** What is not in repos.json about branches: where the server is, and what others pushed there. */
const upstreams = new Map<string, Map<string, number>>(repos.map((r) => [r.name, new Map([[r.branch, r.ahead]])]));
upstreams.get("warehouse-api")!.set("feature/reports", 0);
const serverOnly = new Map([["warehouse-api", ["feature/labels"]]]);
const newSha = () => Array.from({ length: 40 }, () => Math.floor(Math.random() * 16).toString(16)).join("");
const fail = (kind: string, message = "") => Promise.reject({ kind, message });

type DemoRepo = (typeof repos)[number];
const tipOf = (r: DemoRepo, name: string) => r.commits.find((c) => c.refs.some((x) => x.kind === "branch" && x.name === name));
const headOf = (r: DemoRepo) => tipOf(r, r.branch) ?? r.commits[0]!;
function moveHead(r: DemoRepo, name: string) {
  for (const c of r.commits) for (const x of c.refs) x.head = x.kind === "branch" && x.name === name;
  r.branch = name;
  r.ahead = upstreams.get(r.name)!.get(name) ?? 0;
}

const stashes = new Map<string, (Stash & { files: WorkFile[] })[]>(repos.map((r) => [r.name, []]));
stashes.get("warehouse-api")!.push({
  sha: newSha(), untracked: null, date: now - 90_000, branch: "main", note: "Faster search, not finished",
  message: "On main: Faster search, not finished",
  files: [file("src/search.py", ` def search(items, text):
-    return [i for i in items if text in i.name]
+    wanted = text.casefold()
+    return [i for i in items if wanted in i.name.casefold()]`)],
});
const stashList = (path: unknown) => stashes.get(repo(path).name)!;
const saveStash = (path: unknown, note: string) => {
  const r = repo(path);
  const subject = headOf(r).subject;
  stashList(path).unshift({
    sha: newSha(), untracked: null, date: now, branch: r.branch, note: note || subject,
    message: note ? `On ${r.branch}: ${note}` : `WIP on ${r.branch}: ${headOf(r).sha.slice(0, 7)} ${subject}`, files: filesOf(path),
  });
  work.set(r.name, []);
  r.changed = 0;
};
let removedStash: (Stash & { files: WorkFile[] }) | undefined;

type Args = Record<string, unknown>;

/** Everything an action changes in a repository, so that undo can go back to it. */
interface Saved { step: UndoStep; before: string; after: string }
const past = new Map<string, { done: Saved[]; undone: Saved[] }>(repos.map((r) => [r.name, { done: [], undone: [] }]));
const freeze = (r: DemoRepo) =>
  JSON.stringify({ commits: r.commits, ahead: r.ahead, behind: r.behind, branch: r.branch, changed: r.changed, work: work.get(r.name) });
function thaw(r: DemoRepo, text: string) {
  const { work: files, ...rest } = JSON.parse(text) as DemoRepo & { work: WorkFile[] };
  Object.assign(r, rest);
  work.set(r.name, files);
}
/** Runs an action that moves the branch and remembers how to take it back. */
function moving(r: DemoRepo, action: UndoStep["action"], change: () => void) {
  const before = freeze(r);
  const from = headOf(r).sha;
  change();
  if (headOf(r).sha === from) return "nothing";
  const step = { branch: r.branch, action, from: headOf(r).sha, to: from, subject: headOf(r).subject };
  past.get(r.name)!.done.push({ step, before, after: freeze(r) });
  past.get(r.name)!.undone = [];
  return "done";
}
/** Puts a new commit on the current branch. */
function addCommit(r: DemoRepo, commit: Partial<DemoRepo["commits"][number]>) {
  const last = headOf(r);
  const moved = last.refs.filter((x) => x.kind === "head" || (x.kind === "branch" && x.name === r.branch));
  last.refs = last.refs.filter((x) => !moved.includes(x));
  r.commits.unshift({
    sha: newSha(), parents: [last.sha], author: "You", email: "you@example.com", age: 0, refs: moved, subject: "", files: [], ...commit,
  });
  r.ahead++;
  if (upstreams.get(r.name)!.has(r.branch)) upstreams.get(r.name)!.set(r.branch, r.ahead);
}
function moveBranch(r: DemoRepo, sha: string) {
  const last = headOf(r);
  const moved = last.refs.filter((x) => x.kind === "head" || (x.kind === "branch" && x.name === r.branch));
  last.refs = last.refs.filter((x) => !moved.includes(x));
  r.commits.find((c) => c.sha === sha)!.refs.unshift(...moved);
}
const isBehindHead = (r: DemoRepo, sha: string) => {
  const queue = [headOf(r).sha];
  const seen = new Set<string>();
  for (let next = queue.pop(); next; next = queue.pop()) {
    if (next === sha) return true;
    if (seen.has(next)) continue;
    seen.add(next);
    queue.push(...(r.commits.find((c) => c.sha === next)?.parents ?? []));
  }
  return false;
};

/** One merge in the demo conflicts, so that the conflict view can be tried. */
interface Unfinished { name: string; tip: string; files: Map<string, string>; before: string }
const unfinished = new Map<string, Unfinished>();
const CONFLICT = `from src.header import header

def daily(rows):
    return [header("Daily"), *rows]

<<<<<<< HEAD
def total(rows):
    return round(sum(r.price for r in rows), 2)
=======
def total(rows):
    return sum(r.price for r in rows)

def to_csv(rows):
    return "\\n".join(",".join(r) for r in rows)
>>>>>>> feature/reports

def monthly(rows):
    return [header("Monthly"), *rows]

def yearly(rows):
<<<<<<< HEAD
    return [header("Yearly"), total(rows)]
=======
    return [header("Year"), *rows]
>>>>>>> feature/reports
`;

const discarded = new Map<string, (Discarded & { file: WorkFile; taken: WorkFile })[]>(repos.map((r) => [r.name, []]));
const discardedList = (path: unknown) => discarded.get(repo(path).name)!;
const throwAway = (path: unknown, f: WorkFile, chosen: (l: WorkFile["lines"][number]) => boolean) => {
  const taken: WorkFile = { ...f, lines: f.lines.map((l) => (changed(l) && !chosen(l) ? { ...l, sign: l.sign === "-" ? " " : "" } : { ...l })) };
  taken.lines = taken.lines.filter((l) => l.sign !== "");
  const entry = { sha: newSha(), date: now, note: f.path, file: structuredClone(f), taken };
  discardedList(path).unshift(entry);
  f.lines = f.lines.filter((l) => !(chosen(l) && l.sign === "+")).map((l) => (chosen(l) && l.sign === "-" ? { ...l, sign: " " } : l));
  const r = repo(path);
  work.set(r.name, filesOf(path).filter((x) => x.lines.some(changed)));
  r.changed = filesOf(path).length;
  const { file: _, taken: __, ...shown } = entry;
  return shown;
};
/** Stash entries and what was discarded are shown like commits. */
const asFiles = (a: Args): { files: WorkFile[] } | undefined => {
  const thrown = discardedList(a.path).find((d) => d.sha === a.sha);
  return thrown ? { files: [thrown.taken] } : stashList(a.path).find((s) => s.sha === a.sha);
};
const ownCommits = (r: DemoRepo) => {
  const own = [];
  let c: DemoRepo["commits"][number] | undefined = headOf(r);
  const count = upstreams.get(r.name)!.has(r.branch) ? r.ahead : 3;
  while (c && own.length < count && c.parents.length < 2) {
    own.push(c);
    const parent: string | undefined = c.parents[0];
    c = r.commits.find((x) => x.sha === parent);
  }
  return own;
};

/** The notes folder. A version is just a number that grows. */
type DemoNote = Project & { text: string };
let noteVersion = 1;
const newVersion = () => String(++noteVersion);
const newProject = (name: string, status: Status, repo = "", next = "", text = "", more: Partial<Project> = {}): DemoNote => ({
  id: `Projects/${name}.md`, name, version: newVersion(), status, repo, next, url: "", extraHours: 0, locked: [],
  text: `# ${name}\n${text && `\n${text}\n`}`, ...more,
});
const projects: DemoNote[] = [
  newProject("Warehouse", "active", "warehouse-api", "Publish the January release",
    "Stock levels for small shops.\n\n- [x] Low stock warning\n- [ ] Barcode scanner\n\n> Ask Elif about the invoice totals.",
    { url: "https://example.com", extraHours: 20 }),
  newProject("Newsletter", "waiting", "", "Collect ten topics", "No code yet, only an idea and a name."),
];
if (!isNew) {
  const say = (en: string, tr: string) => (turkish ? tr : en);
  Object.assign(projects[0]!, {
    next: say("Publish the January release", "Ocak sürümünü yayınla"),
    text: say(
      "# Warehouse\n\nStock levels for small shops.\n\n- [x] Low stock warning\n- [ ] Barcode scanner\n\n> Ask Elif about the invoice totals.\n",
      "# Warehouse\n\nKüçük dükkânlar için stok takibi.\n\n- [x] Az stok uyarısı\n- [ ] Barkod okuyucu\n\n> Fatura toplamlarını Elif'e sor.\n",
    ),
  });
  Object.assign(projects[1]!, {
    next: say("Collect ten topics", "On konu topla"),
    text: say("# Newsletter\n\nNo code yet, only an idea and a name.\n", "# Newsletter\n\nHenüz kod yok, yalnızca bir fikir ve bir ad.\n"),
  });
  projects.push(
    newProject("Storefront", "active", "storefront", say("Test the new checkout on a phone", "Yeni ödeme sayfasını telefonda dene")),
    newProject("Mobile app", "waiting", "mobile-app", say("Wait for the store review", "Mağaza onayını bekle")),
    newProject("Design tokens", "maintenance", "design-tokens", say("Check contrast in dark mode", "Koyu temada kontrastı kontrol et")),
    newProject("Infrastructure", "maintenance", "infra", say("Renew the certificates in March", "Sertifikaları martta yenile")),
    newProject("Legacy import", "done", "legacy-import"),
  );
}
const ideaNotes: { id: string; name: string; version: string; text: string }[] = [
  { id: "Ideas/Reading list.md", name: "Reading list", version: "1", text: "# Reading list\n\nA page that shows what I read, one line each.\n" },
];
/** Each idea keeps its number, which is enough here to name it. */
const ideas = { version: "1", groups: [
  { title: "New", ideas: [{ line: 1, date: "2026-12-20", text: "Shopping list that sorts itself by shop" }] },
  { title: "Older", ideas: [{ line: 2, date: null, text: "Map of public water taps" }, { line: 3, date: null, text: "Dark theme for the blog" }] },
] as Ideas["groups"] };
let removedIdea: { idea: Idea; group: string } | undefined;
const showProject = ({ text: _, ...p }: DemoNote): Project => p;
const showIdeas = (): Ideas => ({
  version: ideas.version, groups: ideas.groups.filter((g) => g.ideas.length), notes: ideaNotes.map(({ id, name }) => ({ id, name })),
});
const noteOf = (id: unknown) => [...projects, ...ideaNotes].find((n) => n.id === id);
const takeIdea = (line: unknown) => {
  const group = ideas.groups.find((g) => g.ideas.some((i) => i.line === line))!;
  const at = group.ideas.findIndex((i) => i.line === line);
  const [idea] = group.ideas.splice(at, 1);
  ideas.version = newVersion();
  removedIdea = { idea: idea!, group: group.title };
  return idea!;
};
const addProject = (project: DemoNote) => {
  if (/[/\\:*?"<>|]|^[. ]|[. ]$|^$/.test(project.name)) return fail("fileName", project.name);
  if (projects.some((p) => p.name.toLowerCase() === project.name.toLowerCase())) return fail("fileExists", project.name);
  projects.push(project);
  return showProject(project);
};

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
    const open = unfinished.get(repo(a.path).name);
    const r = repo(a.path);
    const lastShared = r.ahead === 0 && upstreams.get(r.name)!.has(r.branch);
    if (!open) return { staged: list(true), unstaged: list(false), preparedMessage: null, lastShared };
    const files = [...open.files].map(([path, text]): Change => ({ path, oldPath: null, kind: text === CONFLICT ? "conflicted" : "modified" }));
    return {
      staged: files.filter((f) => f.kind !== "conflicted"), unstaged: files.filter((f) => f.kind === "conflicted"), preparedMessage: "Merge", lastShared,
    };
  },
  change_diff: (a) => {
    const solved = unfinished.get(repo(a.path).name)?.files.get(String(a.file));
    if (solved) return { text: diffOf(file(String(a.file), solved.trimEnd().split("\n").map((l) => ` ${l}`).join("\n")), "staged"), truncated: false, id: solved };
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
  discard: (a) => throwAway(a.path, filesOf(a.path).find((f) => f.path === (a.files as string[])[0])!, (l) => changed(l) && !l.staged),
  discard_lines: (a) => {
    const f = filesOf(a.path).find((f) => f.path === a.file)!;
    const seen = view(f, "unstaged");
    const chosen = new Set((a.lines as number[]).map((n) => f.lines[seen[n - HEADER_LINES]!.at]!));
    return throwAway(a.path, f, (l) => chosen.has(l));
  },
  list_discarded: (a) => discardedList(a.path).map(({ sha, date, note }) => ({ sha, date, note })),
  put_back: (a) => {
    const r = repo(a.path);
    const entry = discardedList(a.path).find((d) => d.sha === a.sha)!;
    work.set(r.name, [entry.file, ...filesOf(a.path).filter((f) => f.path !== entry.file.path)]);
    r.changed = filesOf(a.path).length;
    discarded.set(r.name, discardedList(a.path).filter((d) => d !== entry));
  },
  forget_discarded: (a) => void discarded.set(repo(a.path).name, discardedList(a.path).filter((d) => d.sha !== a.sha)),
  undo_steps: (a): Steps => {
    const { done, undone } = past.get(repo(a.path).name)!;
    const redo = undone.at(-1)?.step;
    return { undo: done.at(-1)?.step ?? null, redo: redo ? { ...redo, from: redo.to, to: redo.from } : null };
  },
  undo: (a) => {
    const r = repo(a.path);
    const { done, undone } = past.get(r.name)!;
    const last = done.pop()!;
    undone.push(last);
    thaw(r, last.before);
    return last.step.action === "commit" ? last.step.subject : null;
  },
  redo: (a) => {
    const r = repo(a.path);
    const { done, undone } = past.get(r.name)!;
    const next = undone.pop()!;
    done.push(next);
    thaw(r, next.after);
  },
  progress: (a): Progress | null => {
    const open = unfinished.get(repo(a.path).name);
    if (!open) return null;
    return { operation: "merge", what: open.name, step: null, conflicts: [...open.files.values()].filter((t) => t === CONFLICT).length };
  },
  merge_branch: (a) => {
    const r = repo(a.path);
    if (r.changed) return fail("uncommitted");
    const name = String(a.name);
    const tip = tipOf(r, name.replace(/^origin\//, ""));
    if (!tip || isBehindHead(r, tip.sha)) return "nothing";
    if (name === "feature/reports") {
      unfinished.set(r.name, { name, tip: tip.sha, files: new Map([["src/reports.py", CONFLICT]]), before: freeze(r) });
      r.changed = 1;
      return "conflicts";
    }
    return moving(r, "merge", () => addCommit(r, { subject: `Merge branch '${name}'`, parents: [headOf(r).sha, tip.sha] }));
  },
  rebase_onto: (a) => {
    const r = repo(a.path);
    if (r.changed) return fail("uncommitted");
    const tip = tipOf(r, String(a.name).replace(/^origin\//, ""));
    if (!tip || isBehindHead(r, tip.sha)) return "nothing";
    const own = ownCommits(r);
    return moving(r, "rebase", () => {
      moveBranch(r, tip.sha);
      for (const c of own.reverse()) addCommit(r, { ...c, sha: newSha(), parents: [headOf(r).sha], refs: headOf(r).refs.filter((x) => x.kind === "head" || x.name === r.branch) });
    });
  },
  cherry_pick: (a) => {
    const r = repo(a.path);
    if (r.changed) return fail("uncommitted");
    if (isBehindHead(r, String(a.sha))) return "nothing";
    const { subject, author, email, files } = r.commits.find((c) => c.sha === a.sha)!;
    return moving(r, "cherryPick", () => addCommit(r, { subject, author, email, files }));
  },
  revert: (a) => {
    const r = repo(a.path);
    if (r.changed) return fail("uncommitted");
    const { subject, files } = r.commits.find((c) => c.sha === a.sha)!;
    return moving(r, "revert", () => addCommit(r, { subject: `Revert "${subject}"`, files: files.map((f) => ({ ...f, added: f.removed, removed: f.added })) }));
  },
  reset: (a) => {
    const r = repo(a.path);
    moving(r, "reset", () => {
      const own = ownCommits(r);
      const at = own.findIndex((c) => c.sha === a.sha);
      moveBranch(r, String(a.sha));
      r.ahead = Math.max(0, at);
      r.commits = r.commits.filter((c) => !own.slice(0, Math.max(at, 0)).includes(c));
    });
  },
  abort: (a) => {
    const r = repo(a.path);
    thaw(r, unfinished.get(r.name)!.before);
    unfinished.delete(r.name);
  },
  resume: (a) => {
    const r = repo(a.path);
    const { name, tip, files, before } = unfinished.get(r.name)!;
    unfinished.delete(r.name);
    thaw(r, before);
    return moving(r, "merge", () => addCommit(r, {
      subject: `Merge branch '${name}'`, parents: [headOf(r).sha, tip],
      files: [...files.keys()].map((path) => ({ path, oldPath: null, added: 1, removed: 1, diff: "" })),
    }));
  },
  read_conflict: () => ({ text: CONFLICT, id: "1", ours: true, theirs: true }),
  solve_conflict: (a) => {
    const solution = a.solution as Solution;
    const text = solution.kind === "text" ? solution.text : `# ${solution.kind}\n`;
    unfinished.get(repo(a.path).name)!.files.set(String(a.file), text);
  },
  own_commits: (a): OwnCommit[] =>
    ownCommits(repo(a.path)).map((c) => ({ sha: c.sha, author: c.author, date: Math.round(now - c.age), message: c.subject })),
  rewrite: (a) => {
    const r = repo(a.path);
    if (r.changed) return fail("uncommitted");
    const plan = a.plan as PlanStep[];
    return moving(r, "rebase", () => {
      const old = new Map(plan.map((p) => [p.sha, r.commits.find((c) => c.sha === p.sha)!]));
      const oldest = ownCommits(r)[plan.length - 1]!;
      moveBranch(r, oldest.parents[0]!);
      r.commits = r.commits.filter((c) => !old.has(c.sha));
      r.ahead = Math.max(0, r.ahead - plan.length);
      for (const p of plan) {
        const c = old.get(p.sha)!;
        if (p.what === "drop") continue;
        if (p.what === "combine") {
          headOf(r).files = [...headOf(r).files, ...c.files.filter((f) => !headOf(r).files.some((x) => x.path === f.path))];
          if (p.message) headOf(r).subject = p.message.split("\n")[0]!;
        } else {
          const { author, email, age, files } = c;
          addCommit(r, { author, email, age, files, subject: (p.message ?? c.subject).split("\n")[0]! });
        }
      }
    });
  },
  file_versions: (a): FileVersion[] =>
    repo(a.path).commits.filter((c) => c.files.some((f) => f.path === a.file)).slice(Number(a.skip), Number(a.skip) + Number(a.limit))
      .map(({ age, files: _, ...c }) => ({ commit: { ...c, date: Math.round(now - age) } as FileVersion["commit"], path: String(a.file), oldPath: null })),
  blame: (a): Blame => {
    const found = repo(a.path).commits.filter((c) => c.files.some((f) => f.path === a.file));
    // Each commit gets the lines it added; good enough to show what the view looks like.
    const lines = found.flatMap((c, commit) =>
      c.files.find((f) => f.path === a.file)!.diff.split("\n").filter((l) => l[0] === "+" && !l.startsWith("+++"))
        .map((l) => ({ commit, text: l.slice(1) })));
    return { commits: found.map((c) => ({ sha: c.sha, author: c.author, date: Math.round(now - c.age), subject: c.subject })), lines };
  },
  last_message: (a) => headOf(repo(a.path)).subject,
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
    moving(r, a.amend ? "amend" : "commit", () => {
      if (a.amend) Object.assign(headOf(r), { sha: newSha(), subject, files: [...headOf(r).files, ...files] });
      else addCommit(r, { subject, files });
      for (const f of filesOf(a.path)) {
        f.lines = f.lines.filter((l) => !(l.sign === "-" && l.staged)).map((l) => (l.staged ? { ...l, sign: " ", staged: false } : l));
      }
      work.set(r.name, filesOf(a.path).filter((f) => f.lines.some(changed)));
      r.changed = work.get(r.name)!.length;
    });
  },
  pull: (a) => new Promise((done) => setTimeout(() => {
    const r = repo(a.path);
    const outcome = r.behind ? "done" : "nothing";
    r.behind = 0;
    done(outcome);
  }, 700)),
  push: (a) => new Promise<void>((done) => setTimeout(() => {
    const r = repo(a.path);
    r.ahead = 0;
    upstreams.get(r.name)!.set(r.branch, 0);
    done();
  }, 700)),
  push_branch: (a) => commands.push!(a),
  list_branches: (a): Branch[] => {
    const r = repo(a.path);
    const known = upstreams.get(r.name)!;
    const local = r.commits.flatMap((c) => c.refs.filter((x) => x.kind === "branch").map((x) => ({
      name: x.name, remote: false, current: x.name === r.branch, elsewhere: false, gone: false,
      upstream: known.has(x.name) ? `origin/${x.name}` : null, ahead: known.get(x.name) ?? 0,
      behind: x.name === r.branch ? r.behind : 0, date: Math.round(now - c.age),
    })));
    const remote = [...known.keys(), ...(serverOnly.get(r.name) ?? [])].map((name) => ({
      name: `origin/${name}`, remote: true, current: false, elsewhere: false, gone: false, upstream: null, ahead: 0,
      behind: 0, date: Math.round(now - headOf(r).age) - 7200,
    }));
    return [...local, ...remote];
  },
  create_branch: (a) => {
    const r = repo(a.path);
    const name = String(a.name);
    if (tipOf(r, name)) return fail("branchExists");
    if (/^[-./]|\.\.|[~^:?*[\\\s]|[/.]$|@\{/.test(name)) return fail("branchName", name);
    const at = r.commits.find((c) => c.sha === a.start) ?? headOf(r);
    at.refs.unshift({ kind: "branch", name, head: false });
    return moveHead(r, name);
  },
  switch_branch: (a) => {
    const r = repo(a.path);
    // One sample shows what happens when unfinished work is in the way.
    if (a.name === "fix/rounding" && r.changed && !a.stash) return fail("overwrite", filesOf(a.path)[0]!.path);
    if (a.stash) saveStash(a.path, "");
    const name = a.remote ? String(a.name).replace("origin/", "") : String(a.name);
    if (!tipOf(r, name)) {
      headOf(r).refs.unshift({ kind: "branch", name, head: false });
      upstreams.get(r.name)!.set(name, 0);
    }
    return moveHead(r, name);
  },
  rename_branch: (a) => {
    const r = repo(a.path);
    if (tipOf(r, String(a.newName))) return fail("branchExists");
    const ref = tipOf(r, String(a.name))!.refs.find((x) => x.kind === "branch" && x.name === a.name)!;
    ref.name = String(a.newName);
    if (ref.head) moveHead(r, ref.name);
  },
  delete_branch: (a) => {
    const r = repo(a.path);
    const tip = tipOf(r, String(a.name))!;
    if (a.name === "feature/reports" && !a.force) return fail("notMerged");
    tip.refs = tip.refs.filter((x) => x.kind !== "branch" || x.name !== a.name);
    return { name: a.name, sha: tip.sha, upstream: null };
  },
  restore_branch: (a) => {
    const { name, sha } = a.deleted as { name: string; sha: string };
    repo(a.path).commits.find((c) => c.sha === sha)!.refs.push({ kind: "branch", name, head: false });
  },
  list_stashes: (a) => stashList(a.path).map(({ files: _, ...s }) => s),
  save_stash: (a) => saveStash(a.path, String(a.note).trim()),
  apply_stash: (a) => {
    const list = stashList(a.path);
    const s = list.find((s) => s.sha === a.sha)!;
    const both = s.files.filter((f) => filesOf(a.path).some((x) => x.path === f.path));
    if (both.length) return fail("overwrite", both.map((f) => f.path).join("\n"));
    work.set(repo(a.path).name, [...filesOf(a.path), ...structuredClone(s.files)]);
    repo(a.path).changed = filesOf(a.path).length;
    if (a.remove) list.splice(list.indexOf(s), 1);
  },
  drop_stash: (a) => {
    const list = stashList(a.path);
    [removedStash] = list.splice(list.findIndex((s) => s.sha === a.sha), 1);
    const { files: _, ...s } = removedStash!;
    return s;
  },
  restore_stash: (a) => void stashList(a.path).unshift(removedStash!),
  search_log: (a) => {
    const words = String(a.text).toLowerCase().split(/\s+/);
    return repo(a.path).commits.filter((c) => {
      const text = a.within === "file" ? c.files.map((f) => f.path).join("\n") : `${c.subject}\n${c.author}\n${c.email}\n${c.sha}`;
      return words.every((w) => text.toLowerCase().includes(w));
    }).slice(Number(a.skip), Number(a.skip) + Number(a.limit))
      .map(({ age, files: _, ...c }) => ({ ...c, date: Math.round(now - age) }));
  },
  scan_repos: () => repos.map((r) => ({ name: r.name, path: `~/code/${r.name}` })).sort((a, b) => a.name.localeCompare(b.name)),
  repo_summary: (a): Summary => {
    const r = repo(a.path);
    const host = r.kind === "github" ? "github.com" : "gitlab.example.com";
    return {
      branch: r.branch,
      upstream: upstreams.get(r.name)!.has(r.branch) ? `origin/${r.branch}` : null,
      ahead: r.ahead,
      behind: r.behind,
      changed: r.changed,
      conflicted: [...(unfinished.get(r.name)?.files.values() ?? [])].filter((t) => t === CONFLICT).length,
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
  commit_files: (a) => {
    const stash = asFiles(a);
    if (!stash) return repo(a.path).commits.find((c) => c.sha === a.sha)!.files.map(({ diff: _, ...f }) => f);
    const count = (f: WorkFile, sign: string) => f.lines.filter((l) => l.sign === sign).length;
    return stash.files.map((f) => ({ path: f.path, oldPath: null, added: count(f, "+"), removed: count(f, "-") }));
  },
  commit_diff: (a) => {
    const stash = asFiles(a);
    const text = stash
      ? diffOf({ ...stash.files.find((f) => f.path === a.file)!, isNew: false }, "unstaged")
      : repo(a.path).commits.find((c) => c.sha === a.sha)!.files.find((f) => f.path === a.file)!.diff;
    return { text, truncated: false };
  },
  get_inbox: (a) => {
    // Everything belongs to the account of the first repository.
    if (a.accountId !== repos[0]!.kind) return [];
    const assigned = (i: InboxItem) => !i.pull && issues.find((x) => x.number === i.number)!.assignees.some((p) => p.login === "you");
    return openItems().filter((i) => (a.view === "created" ? i.author === "you" : i.review || assigned(i)));
  },
  open_items: (a) => (isMain(projectOf(a)) ? openItems() : []),
  list_issues: (a) => ({
    items: isMain(projectOf(a)) ? issues.filter((i) => i.open === (a.state === "open")) : [],
    next: null,
  }),
  get_issue: (a) => issues.find((i) => i.number === a.number),
  create_issue: (a) => {
    const issue: Issue = { ...issues[0]!, number: 49 + issues.length - samples.length, title: String(a.title), assignees: [], milestone: null,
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
  get_choices: () => ({ labels: Object.values(label), people, milestones }),
  edit_item: (a) => {
    const item = a.pull ? pullOf(a) : issues.find((i) => i.number === a.number)!;
    const edit = a.edit as Edit;
    const { labels, assignees } = edit;
    if (labels) {
      const has = (name: string) => item.labels.some((l) => l.name === name);
      item.labels = Object.values(label).filter((l) => !labels.remove.includes(l.name) && (has(l.name) || labels.add.includes(l.name)));
    }
    if (assignees) {
      const stay = item.assignees.filter((p) => !assignees.remove.some((x) => x.id === p.id));
      item.assignees = [...stay, ...assignees.add];
    }
    if (edit.milestone !== undefined) item.milestone = milestones.find((m) => m.id === edit.milestone) ?? null;
    return { labels: item.labels, assignees: item.assignees, milestone: item.milestone };
  },
  list_pulls: (a): { items: Pull[]; next: null } => ({
    items: isMain(projectOf(a)) ? pulls.filter((p) => (p.state === "open") === (a.state === "open")) : [], next: null,
  }),
  get_pull: (a) => pullOf(a),
  request_start: (a): RequestStart => {
    const r = repo(a.path);
    const known = upstreams.get(r.name)!;
    return {
      branch: r.branch, source: r.branch, published: known.has(r.branch), unpushed: known.has(r.branch) ? r.ahead : 0,
      branches: [...new Set(["main", ...known.keys(), ...(serverOnly.get(r.name) ?? [])])], target: "main",
    };
  },
  request_content: (a): RequestContent => {
    const r = repo(a.path);
    const reach = (name: unknown) => {
      const seen = new Set<string>();
      const queue = [tipOf(r, String(name))?.sha];
      for (let next = queue.pop(); next; next = queue.pop()) {
        if (seen.has(next)) continue;
        seen.add(next);
        queue.push(...(r.commits.find((c) => c.sha === next)?.parents ?? []));
      }
      return seen;
    };
    const old = reach(a.target);
    const fresh = [...reach(a.source)].filter((sha) => !old.has(sha));
    const only = fresh.length === 1 ? r.commits.find((c) => c.sha === fresh[0])! : null;
    return { commits: fresh.length, title: only?.subject ?? "", body: "" };
  },
  create_pull: (a) => {
    const { source, target, title, body, draft } = a.new as NewPull;
    if (pulls.some((p) => p.state === "open" && p.source === source)) return fail("refused", `A request already exists for ${source}.`);
    const r = repos.find((x) => x.project === projectOf(a))!;
    const sha = tipOf(r, source)?.sha ?? "";
    const pull: PullDetail = {
      ...pulls[0]!, number: Math.max(...pulls.map((p) => p.number), 48) + 1, title, body, draft, source, target, author: "you", state: "open",
      headSha: sha, createdAt: hoursAgo(0), updatedAt: hoursAgo(0), labels: [], reviewers: [], merge: draft ? "draft" : "ready",
      refs: { base: "b", start: "s", head: sha }, ci: { project: r.project, sha, result: null },
    };
    pulls.unshift(pull);
    return pull;
  },
  take_pull: (a) => {
    const { source } = a.wanted as { source: string };
    return Promise.resolve(commands.switch_branch!({ path: a.path, name: source, remote: false, stash: a.stash })).then(() => source);
  },
  list_notes: (a) => notes.get(a.number) ?? [],
  add_note: (a) => {
    const place = a.place as { path: string; oldLine: number | null; newLine: number | null } | null;
    say(a, place ? { path: place.path, line: place.newLine ?? place.oldLine, oldSide: place.newLine === null } : {});
  },
  pull_files: () => pullFiles,
  review_pull: (a) => {
    const state = a.verdict === "approve" ? "approved" : "changes";
    const pull = pullOf(a);
    pull.reviewers = pull.reviewers.filter((r) => r.login !== "you");
    if (a.verdict !== "withdraw") pull.reviewers.push({ login: "you", state });
    if (a.verdict !== "withdraw") say(a, { review: state });
  },
  merge_pull: (a) => {
    Object.assign(pullOf(a), { state: "merged" });
    return { sourceDeleted: true };
  },
  set_pull_state: (a) => void Object.assign(pullOf(a), { state: a.open ? "open" : "closed" }),
  list_checks: (a): Check[] => ["test", "lint", "build"].map((name) => ({
    name, url: "https://example.com", state: name === "test" ? checkOf(String(a.sha)) : "success",
  })),
  // The latest commit is not on the server yet.
  recent_checks: (a) => {
    const r = repos.find((x) => x.project === projectOf(a))!;
    return Object.fromEntries(r.commits.slice(r.ahead).map((c) => [c.sha, checkOf(c.sha)]));
  },

  pick_notes_folder: () => ({ ...Object.assign(config, { notesFolder: "~/notes" }) }),
  forget_notes_folder: () => ({ ...Object.assign(config, { notesFolder: null }) }),
  set_show_projects: (a) => ({ ...Object.assign(config, { showProjects: a.enabled }) }),
  read_board: (): Board => ({ projects: projects.map(showProject).sort((a, b) => a.name.localeCompare(b.name)), problems: [] }),
  create_project: (a) => addProject(newProject(String(a.name), a.status as Status, String(a.repo ?? ""))),
  set_project_field: (a) => {
    const project = projects.find((p) => p.id === a.id);
    if (project?.version !== a.version) return fail("outdated");
    return showProject(Object.assign(project!, { [a.field as ProjectField]: a.value, version: newVersion() }));
  },
  read_note: (a): NoteText | Promise<never> => {
    const note = noteOf(a.id);
    return note ? { text: note.text, version: note.version } : fail("fileGone", String(a.id));
  },
  save_note: (a) => {
    const note = noteOf(a.id);
    if (note?.version !== a.version) return fail("outdated");
    return Object.assign(note!, { text: String(a.text), version: newVersion() }).version;
  },
  hold_note: () => null,
  read_ideas: () => showIdeas(),
  add_idea: (a) => {
    ideas.version = newVersion();
    ideas.groups[0]!.ideas.push({ line: noteVersion, date: String(a.today), text: String(a.text) });
    return showIdeas();
  },
  remove_idea: (a) => {
    if (a.version !== ideas.version) return fail("outdated");
    const idea = takeIdea(a.line);
    return { ideas: showIdeas(), removed: { line: idea.line, text: idea.text } satisfies RemovedIdea };
  },
  put_back_idea: () => {
    ideas.groups.find((g) => g.title === removedIdea!.group)!.ideas.unshift(removedIdea!.idea);
    ideas.version = newVersion();
    return showIdeas();
  },
  idea_to_project: (a) => {
    if (a.version !== ideas.version) return fail("outdated");
    const { text } = ideas.groups.flatMap((g) => g.ideas).find((i) => i.line === a.line)!;
    const made = addProject(newProject(String(a.name), "waiting", "", "", text === a.name ? "" : text));
    if (!(made instanceof Promise)) takeIdea(a.line);
    return made;
  },
  repo_effort: (a): Effort => {
    const count = repo(a.path).commits.length;
    return { totalMinutes: count * 340, recentMinutes: count * 95, days: count * 2, bundled: count < 4 };
  },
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
