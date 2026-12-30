// @vitest-environment happy-dom
//
// Runs the whole interface against the sample data of the website's demo, so a broken screen,
// a missing translation or a command the demo does not know is found here.
import { act } from "react";
import type { Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
  interface Window {
    __TAURI_INTERNALS__: { invoke: (name: string, args: unknown, options?: unknown) => Promise<unknown> };
  }
}

const errors: unknown[] = [];

/** Every interface a test has started, so that it can be closed again. */
const roots = vi.hoisted((): Root[] => []);
vi.mock("react-dom/client", async (original) => {
  const real = await original<typeof import("react-dom/client")>();
  const createRoot: typeof real.createRoot = (...args) => {
    const root = real.createRoot(...args);
    roots.push(root);
    return root;
  };
  return { ...real, createRoot };
});

beforeEach(async () => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  errors.length = 0;
  vi.spyOn(console, "error").mockImplementation((...args) => void errors.push(args));
  vi.resetModules(); // the demo keeps its state in modules
  localStorage.clear();
  document.body.innerHTML = '<div id="root"></div>';
});

afterEach(async () => {
  // One that stays open answers every later focus event too, which makes each test slower than the last.
  await act(async () => roots.splice(0).forEach((root) => root.unmount()));
  expect(errors).toEqual([]);
  vi.restoreAllMocks();
});

const wait = (ms = 30) => act(() => new Promise((done) => setTimeout(done, ms)));

async function open(repo = "warehouse-api", language = "en") {
  window.history.replaceState(null, "", `/?lang=${language}&new`);
  await act(async () => void (await import("../site/demo/main")));
  await wait();
  await click(repo, ".repo");
}

const all = (selector: string) => [...document.querySelectorAll<HTMLElement>(selector)];
const shown = (selector: string) => all(selector).map((e) => e.textContent);

/** The first match whose text or label contains `text`. */
function find(text: string, selector = "button"): HTMLElement {
  const found = all(selector).find((e) => `${e.textContent} ${e.getAttribute("aria-label") ?? ""}`.includes(text));
  if (!found) throw new Error(`no ${selector} with "${text}" in: ${shown(selector).join(" | ")}`);
  return found;
}

async function click(text: string, selector?: string) {
  const target = find(text, selector) as HTMLButtonElement;
  expect(target.disabled ?? false, `"${text}" is disabled`).toBe(false);
  await act(async () => target.click());
  await wait();
}

async function type(selector: string, text: string) {
  const field = document.querySelector<HTMLInputElement>(selector)!;
  await act(async () => {
    const owner = field.tagName === "TEXTAREA" ? HTMLTextAreaElement : HTMLInputElement;
    Object.getOwnPropertyDescriptor(owner.prototype, "value")!.set!.call(field, text);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}

async function enter(selector: string) {
  await act(async () => document.querySelector<HTMLInputElement>(selector)!.form!.requestSubmit());
  await wait();
}

const branch = () => document.querySelector(".repo-head .branch")!.textContent;
const branchRow = (name: string) => find(name, ".branch-list li");
const icon = async (row: HTMLElement, label: string) => {
  const button = [...row.querySelectorAll("button")].find((b) => b.getAttribute("aria-label")?.startsWith(label))!;
  await act(async () => button.click());
  await wait();
};

test("stages a part of a file, commits and pushes it", async () => {
  await open();
  expect(shown(".tabs button")[0]).toBe("Changes 2");
  const signs = all("button.sign");
  expect(signs).toHaveLength(6);
  await act(async () => {
    signs[3]!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
    signs[5]!.dispatchEvent(new MouseEvent("mouseover", { bubbles: true }));
    window.dispatchEvent(new MouseEvent("mouseup"));
  });
  await click("Stage 3 lines");
  expect(all("button.sign")).toHaveLength(3);
  await type("textarea", "feat: low stock");
  await click("Commit 1 file");
  expect(document.querySelector("textarea")!.value).toBe("");
  await click("Push");
  await wait(1100);
  expect((find("Push") as HTMLButtonElement).disabled).toBe(true);
  await click("History", "[role=tab]");
  expect(shown(".commit")[0]).toContain("feat: low stock");
});

test("creates a branch by typing a new name", async () => {
  await open();
  await click("Branches", ".branch");
  await type(".branch-find input", "feature/new look");
  await enter(".branch-find input");
  expect(all("dialog")).toHaveLength(0);
  expect(branch()).toBe("feature/new-look");
  // It is not on the server yet.
  find("Publish branch");
  await click("Branches", ".branch");
  await type(".branch-find input", "main");
  // The name is taken, so it can only be switched to.
  expect((find("Create branch") as HTMLButtonElement).disabled).toBe(true);
  await enter(".branch-find input");
  expect(branch()).toBe("main");
});

test("reports an invalid name and stays open", async () => {
  await open();
  await click("Branches", ".branch");
  await type(".branch-find input", "a..b");
  await click("Create branch");
  expect(shown(".error p")).toEqual(["Git does not allow this branch name."]);
  expect(branch()).toBe("main");
});

test("follows a branch that is only on the server", async () => {
  await open();
  await click("Branches", ".branch");
  await click("origin/feature/labels", ".branch-row");
  expect(branch()).toBe("feature/labels");
  await click("Branches", ".branch");
  expect(shown(".branch-name")).not.toContain("origin/feature/labels");
});

test("offers to stash work that is in the way of a switch", async () => {
  await open();
  await click("Branches", ".branch");
  await click("fix/rounding", ".branch-row");
  expect(branch()).toBe("main");
  expect(shown(".error code")).toEqual(["src/stock.py"]);
  await click("Stash my changes and continue");
  expect(branch()).toBe("fix/rounding");
  expect(all("dialog")).toHaveLength(0);
  expect(all(".stash-list li")).toHaveLength(2);
});

test("renames a branch, and Escape only leaves the field", async () => {
  await open();
  await click("Branches", ".branch");
  await icon(branchRow("feature/barcode"), "Rename");
  await act(async () => {
    document.querySelector("dialog")!.dispatchEvent(new Event("cancel", { cancelable: true }));
  });
  expect(all(".branch-rename")).toHaveLength(0);
  expect(all("dialog")).toHaveLength(1);
  await icon(branchRow("feature/barcode"), "Rename");
  await type(".branch-rename input", "feature/scanner");
  await enter(".branch-rename input");
  expect(shown(".branch-name")).toContain("feature/scanner");
  expect(shown(".branch-name")).not.toContain("feature/barcode");
  await icon(branchRow("feature/scanner"), "Rename");
  await type(".branch-rename input", "main");
  await enter(".branch-rename input");
  expect(shown(".error p")).toEqual(["There is already a branch with this name."]);
});

test("deleting asks about unmerged commits and can be undone", async () => {
  await open();
  await click("Branches", ".branch");
  await icon(branchRow("feature/reports"), "Delete");
  expect(shown(".note p")[0]).toContain("not merged");
  expect(shown(".branch-name")).toContain("feature/reports");
  await click("Delete anyway");
  expect(shown(".branch-name")).not.toContain("feature/reports");
  await click("Undo", ".note button");
  expect(shown(".branch-name")).toContain("feature/reports");
  const own = [...branchRow("main").querySelectorAll("button")].at(-1)!;
  expect(own.disabled, "the current branch cannot be deleted").toBe(true);
});

test("starts a branch at an older commit", async () => {
  await open();
  await click("History", "[role=tab]");
  await act(async () => all(".commit")[4]!.click());
  await wait();
  await click("New branch here");
  expect(all(".branch-list")).toHaveLength(0);
  await type(".branch-find input", "from-here");
  await enter(".branch-find input");
  expect(branch()).toBe("from-here");
  expect(shown(".commit")[4]).toContain("from-here");
});

test("stashes with a note, shows it and brings it back", async () => {
  await open();
  await click("Stash", ".change-list header button");
  await type(".stash-form input", "half done");
  await enter(".stash-form input");
  expect(shown(".tabs button")[0]).toBe("Changes");
  await click("half done", ".stash-list .file");
  expect(shown(".files .path")).toEqual(["src/stock.py", "docs/minimum.md"]);
  await click("Bring back a copy");
  expect(shown(".tabs button")[0]).toBe("Changes 2");
  expect(all(".stash-list li")).toHaveLength(2);
  await click("half done", ".stash-list .file");
  // The same files are changed again, so a second copy would overwrite them.
  await click("Bring back", ".change-head .primary");
  expect(shown(".error code")[0]).toContain("src/stock.py");
  expect(all(".stash-list li")).toHaveLength(2);
});

test("deleting a stash entry can be undone", async () => {
  await open();
  await click("Faster search", ".stash-list .file");
  await click("Delete");
  expect(all(".stash-list")).toHaveLength(0);
  await click("Undo", ".note button");
  expect(shown(".stash-list .file-name")).toEqual(["Faster search, not finished"]);
  await click("Faster search", ".stash-list .file");
  await click("Bring back", ".change-head .primary");
  expect(all(".stash-list")).toHaveLength(0);
  expect(shown(".tabs button")[0]).toBe("Changes 3");
});

test("searches commits by author and message, and files by path", async () => {
  await open();
  await click("History", "[role=tab]");
  const everything = all(".commit").length;
  expect(everything).toBeGreaterThan(8);
  await type(".search input", "mina csv");
  await wait(500);
  expect(all(".commit")).toHaveLength(1);
  expect(all(".commit > svg"), "no graph with gaps").toHaveLength(0);
  await type(".search input", "nothing like this");
  await wait(500);
  expect(shown(".history > p")).toEqual(["No commit matches."]);
  await type(".search input", "reports.py");
  const select = document.querySelector<HTMLSelectElement>(".search select")!;
  await act(async () => {
    select.value = "file";
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await wait(500);
  expect(all(".commit").length).toBeGreaterThan(0);
  await type(".search input", "");
  await wait();
  expect(all(".commit")).toHaveLength(everything);
  expect(all(".commit > svg")).toHaveLength(everything);
});

test("a slow answer never replaces a newer one", async () => {
  await open();
  const real = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => {
    if (name === "search_log" && (args as { text: string }).text === "mina") await new Promise((r) => setTimeout(r, 500));
    return real(name, args, options);
  };
  await click("History", "[role=tab]");
  await type(".search input", "mina");
  await wait(330);
  await type(".search input", "nothing like this");
  await wait(900);
  expect(all(".commit")).toHaveLength(0);
});

test("a failed search shows the error and recovers", async () => {
  await open();
  const real = window.__TAURI_INTERNALS__.invoke;
  let broken = true;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) =>
    name === "search_log" && broken ? Promise.reject({ kind: "git", message: "boom" }) : real(name, args, options);
  await click("History", "[role=tab]");
  await type(".search input", "mina");
  await wait(500);
  expect(shown(".error code")).toEqual(["boom"]);
  broken = false;
  await click("Try again");
  expect(shown(".error")).toEqual([]);
  expect(all(".commit").length).toBeGreaterThan(0);
});

/** Lets a test answer for the server; `undefined` leaves it to the demo. */
function intercept(answer: (name: string, args: Record<string, unknown>) => unknown) {
  const real = window.__TAURI_INTERNALS__.invoke;
  const calls: [string, Record<string, unknown>][] = [];
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => {
    calls.push([name, args as Record<string, unknown>]);
    const own = answer(name, args as Record<string, unknown>);
    return own === undefined ? real(name, args, options) : own;
  };
  return (name: string) => calls.filter((c) => c[0] === name).map((c) => c[1]);
}

const refuse = (kind: string, message = "") => Promise.reject({ kind, message });

test("the inbox shows what waits and opens it", async () => {
  await open();
  expect(document.querySelector(".inbox-button strong")!.textContent).toBe("3");
  await click("Inbox", ".inbox-button");
  expect(all(".rows li")).toHaveLength(3);
  expect(shown(".rows li").filter((r) => r!.includes("Review requested"))).toHaveLength(1);
  await click("Created by me");
  expect(shown(".rows li")).toHaveLength(1);
  await click("Everything open");
  expect(all(".rows li").length).toBeGreaterThan(8);
  await type(".inbox-filter", "csv mina");
  expect(all(".rows li")).toHaveLength(1);
  await click("Export reports as CSV", ".rows button");
  expect(document.querySelector(".pull h2")!.textContent).toContain("Export reports as CSV");
  await click("Back to list");
  await type(".inbox-filter", "barcode scanner");
  await click("Barcode scanner", ".rows button");
  expect(document.querySelector(".markdown table")).not.toBeNull();
});

test("one unreachable account does not hide the others", async () => {
  await open();
  intercept((name, a) => (name === "get_inbox" && a.accountId === "github" ? refuse("network", "no route") : undefined));
  await click("Refresh");
  await click("Inbox", ".inbox-button");
  expect(shown(".error code")).toEqual(["github: no route"]);
  expect(all(".rows li")).toHaveLength(3);
});

const openPull = async (title: string) => {
  await click("requests", "[role=tab]");
  await click(title, ".rows button");
};

test("reviews a request: comments on a line and approves", async () => {
  await open();
  const sent = intercept(() => undefined);
  await openPull("Export reports");
  await click("Files 2", "[role=tab]");
  expect(shown(".line-notes .comment")[0]).toContain("two columns");
  // The removed line has an old number, the added one after it a new one.
  await click("Comment on line 2", ".code-line.del .gutter");
  await type(".line-notes textarea", "Why not keep this?");
  await enter(".line-notes textarea");
  expect(sent("add_note")[0]).toMatchObject({
    body: "Why not keep this?", place: { path: "src/reports.py", oldLine: 2, newLine: null, refs: { base: "b", start: "s" } },
  });
  expect(shown(".line-notes .comment").some((c) => c!.includes("Why not keep this?"))).toBe(true);
  await click("Conversation", "[role=tab]");
  expect(shown(".comment").some((c) => c!.includes("src/reports.py:2"))).toBe(true);
  await click("Approve");
  expect(sent("review_pull")[0]).toMatchObject({ verdict: "approve", body: "" });
  expect(shown(".reviewers li")).toEqual(["you Approved"]);
});

test("changes can only be requested with a reason", async () => {
  await open();
  await openPull("Export reports");
  // The demo's first repository is on GitLab, where this does not exist.
  const kind = document.querySelector(".pull .number")!.textContent![0];
  if (kind === "!") return expect(shown("button")).not.toContain("Request changes");
  expect((find("Request changes") as HTMLButtonElement).disabled).toBe(true);
  await type(".form textarea", "Please add a test.");
  await click("Request changes");
  expect(shown(".reviewers li")).toEqual(["you Requested changes"]);
});

test("merging asks first, and sends the version that was seen", async () => {
  await open();
  const sent = intercept(() => undefined);
  await openPull("Export reports");
  await click("Merge", ".merge-box .primary");
  expect(sent("merge_pull")).toEqual([]);
  await click("Cancel");
  await act(async () => document.querySelector<HTMLInputElement>(".merge-box input[type=checkbox]")!.click());
  await click("Merge", ".merge-box .primary");
  expect(shown(".merge-box .note p")[0]).toContain("feature/reports into main");
  await click("Merge now");
  const [call] = sent("merge_pull");
  expect(call).toMatchObject({ number: 31, method: "merge", deleteSource: true });
  expect(call!.head).toMatch(/^[0-9a-f]{40}$/);
  expect(shown(".pull .state")[0]).toBe("Merged");
  expect(all(".merge-box")).toHaveLength(0);
  // The local copy learns about it.
  expect(sent("fetch_repo")).toHaveLength(1);
  await click("Back to list");
  expect(shown(".rows li").some((r) => r!.includes("Export reports"))).toBe(false);
});

test("a refused merge explains itself and keeps everything", async () => {
  await open();
  await openPull("Export reports");
  await type(".form textarea", "half a thought");
  await click("Files 2", "[role=tab]");
  await click("Conversation", "[role=tab]");
  intercept((name) => (name === "merge_pull" ? refuse("headMoved", "409 Conflict") : undefined));
  await click("Merge", ".merge-box .primary");
  await click("Merge now");
  expect(shown(".error p")[0]).toContain("new commits in the meantime");
  expect(document.querySelector<HTMLTextAreaElement>(".form textarea")!.value).toBe("half a thought");
  expect(shown(".pull .state")[0]).toBe("Open");
});

test("a comment that could not be sent is not lost", async () => {
  await open();
  await openPull("Export reports");
  intercept((name) => (name === "add_note" ? refuse("network", "offline") : undefined));
  await type(".form textarea", "long text");
  await enter(".form textarea");
  expect(shown(".error code")).toEqual(["offline"]);
  expect(document.querySelector<HTMLTextAreaElement>(".form textarea")!.value).toBe("long text");
});

test("drafts, own requests and missing rights leave out what is not possible", async () => {
  await open();
  await openPull("Read product barcodes");
  expect(shown(".merge-box")[0]).toContain("still a draft");
  expect(all(".merge-box button")).toHaveLength(0);
  expect(document.querySelector<HTMLDetailsElement>(".checks")!.open, "a failure is open from the start").toBe(true);
  await click("Back to list");
  const real = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => {
    if (name === "list_checks") return refuse("forbidden");
    const answer = await real(name, args, options);
    return name === "get_pull" ? { ...(answer as object), methods: [] } : answer;
  };
  await click("Warn about low stock", ".rows button");
  expect(shown(".merge-box")[0]).toContain("do not have permission");
  expect(shown(".review > p")).toEqual(["The token cannot read CI results."]);
});

/** Changes what the server says about a request from now on. */
function alter(change: (name: string, answer: unknown) => unknown) {
  const real = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => change(name, await real(name, args, options));
}

test("new commits are never merged unseen", async () => {
  await open();
  const fresh = "f".repeat(40);
  let pushed = false;
  alter((name, answer) => {
    if (name === "get_pull") {
      return pushed ? { ...(answer as object), headSha: fresh, merge: "ready" } : { ...(answer as object), merge: "checking" };
    }
    if (name === "pull_files" && pushed) {
      return [{ path: "new.py", oldPath: null, added: 1, removed: 0, tooLarge: false, patch: "@@ -0,0 +1 @@\n+new" }];
    }
    return answer;
  });
  const sent = intercept(() => undefined);
  await openPull("Export reports");
  pushed = true;
  await wait(2200);
  // The files follow the version that would be merged.
  await click("Files 1", "[role=tab]");
  expect(shown(".files .path")).toEqual(["new.py"]);
  await click("Conversation", "[role=tab]");
  await click("Merge", ".merge-box .primary");
  await click("Merge now");
  expect(sent("merge_pull")[0]!.head).toBe(fresh);
});

test("comments that were started stay with their line", async () => {
  await open();
  await openPull("Export reports");
  await click("Files 2", "[role=tab]");
  await click("Comment on line 4", ".gutter");
  await type(".line-notes textarea", "half");
  await click("docs/reports.md", ".files button");
  await click("src/reports.py", ".files button");
  expect(document.querySelector<HTMLTextAreaElement>(".line-notes textarea")!.value).toBe("half");
  // Sending fails, and the page comes back with a line inserted above.
  alter((name, answer) =>
    name === "pull_files"
      ? (answer as { patch: string }[]).map((f, i) => (i ? f : { ...f, patch: f.patch.replace("+    return rows()", "+    # new\n+    return rows()") }))
      : answer,
  );
  intercept((name) => (name === "add_note" ? refuse("network") : undefined));
  await enter(".line-notes textarea");
  expect(all(".line-notes textarea"), "it must not slip to another line").toHaveLength(0);
  expect(shown(".note p").join()).toContain("half");
});

test("a slow label change does not bring an old state back", async () => {
  await open();
  await openPull("Export reports");
  let release = () => {};
  const held = new Promise<void>((done) => (release = done));
  const real = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => {
    const answer = await real(name, args, options);
    if (name === "edit_item") await held;
    return answer;
  };
  await click("Change: Labels");
  await click("Save");
  await click("Merge", ".merge-box .primary");
  await click("Merge now");
  expect(shown(".pull .state")[0]).toBe("Merged");
  await act(async () => release());
  await wait();
  expect(shown(".pull .state")[0]).toBe("Merged");
});

test("a request from a fork shows the result of its own pipeline", async () => {
  await open();
  alter((name, answer) =>
    name === "get_pull"
      ? { ...(answer as object), ci: { project: "89", sha: "a".repeat(40), result: { name: "Pipeline", state: "failure", url: null } } }
      : answer,
  );
  const sent = intercept((name) => (name === "list_checks" ? refuse("forbidden") : undefined));
  await openPull("Export reports");
  expect(sent("list_checks").at(-1)).toMatchObject({ link: { project: "89" }, sha: "a".repeat(40) });
  expect(shown(".checks li")).toEqual(["Pipeline"]);
});

test("asks again while the server is still checking", async () => {
  await open();
  const start = Date.now();
  const real = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => {
    const answer = await real(name, args, options);
    return name === "get_pull" ? { ...(answer as object), merge: Date.now() - start < 1500 ? "checking" : "ready" } : answer;
  };
  await openPull("Export reports");
  expect(shown(".merge-box")[0]).toContain("still checking");
  await wait(2100);
  expect(shown(".merge-box")[0]).toContain("Ready to merge");
});

test("edits labels, people and milestone of an issue", async () => {
  await open();
  const sent = intercept(() => undefined);
  await click("Issues", "[role=tab]");
  await click("Barcode scanner", ".rows button");
  const tick = async (name: string) => {
    await act(async () => find(name, ".picker label").querySelector("input")!.click());
  };
  await click("Change: Labels");
  await tick("docs");
  await click("Save");
  expect(sent("edit_item")[0]).toMatchObject({ number: 48, pull: false, edit: { labels: { add: ["docs"], remove: [] } } });
  expect(shown(".meta .label")).toEqual(["bug", "docs"]);
  await click("Change: Assigned to");
  await tick("you");
  await tick("elif");
  await click("Save");
  expect(sent("edit_item")[1]!.edit).toEqual({
    assignees: { add: [{ id: 3, login: "elif" }], remove: [{ id: 1, login: "you" }] },
  });
  await click("Change: Milestone");
  await tick("Later");
  expect(all(".picker input:checked"), "only one milestone at a time").toHaveLength(1);
  await tick("Later");
  await click("Save");
  expect(sent("edit_item")[2]!.edit).toEqual({ milestone: 0 });
  expect(shown(".meta dd")).toEqual(["bugdocs", "elif", "None"]);
  await click("Back to list");
  expect(shown(".rows li")[0]).toContain("docs");
});

test("CI marks appear in the history, but not on commits the server does not have", async () => {
  await open();
  await click("History", "[role=tab]");
  const marks = all(".commit").map((c) => c.querySelector(".check-icon")?.getAttribute("aria-label") ?? "");
  expect(marks[0]).toBe("");
  expect(marks.filter((m) => m === "Passed").length).toBeGreaterThan(3);
  await act(async () => all(".commit")[2]!.click());
  await wait();
  expect(shown(".detail .checks summary")[0]).toContain("checks passed");
});

test("every screen works in Turkish", async () => {
  await open("warehouse-api", "tr");
  expect(document.documentElement.lang).toBe("tr");
  await click("Stash'le");
  await click("Vazgeç");
  await click("Dallar", ".branch");
  await click("Kapat");
  for (const tab of ["Geçmiş", "Issue'lar", "Merge request'ler", "Değişiklikler"]) await click(tab, "[role=tab]");
  await click("Gelen kutusu", ".inbox-button");
  await click("Export reports", ".rows button");
  await click("Dosyalar", "[role=tab]");
  expect(document.body.textContent).not.toMatch(/undefined|\{\w+\}/);
  await click("Ayarlar");
  await click("Kapat", "dialog button");
  expect(document.body.textContent).not.toMatch(/undefined|\{\w+\}/);
});

const tip = () => shown(".commit .subject")[0]!;
async function putAside() {
  await click("Stash", ".change-list .link");
  await click("Stash everything");
}
async function onBranchRow(name: string, action: string) {
  await click("Branches", ".branch");
  await icon(branchRow(name), action);
}

test("undo takes a commit back, with its message, and redo makes it again", async () => {
  await open();
  await click("Stage all");
  await type("textarea", "feat: low stock\n\nWhy it matters");
  await click("Commit 2 files");
  await click("Undo commit: feat: low stock");
  expect(document.querySelector("textarea")!.value).toContain("feat: low stock");
  expect(shown(".tabs button")[0]).toBe("Changes 2");
  await click("Redo commit: feat: low stock");
  expect(shown(".tabs button")[0]).toBe("Changes");
  await click("History", "[role=tab]");
  expect(tip()).toContain("feat: low stock");
});

test("undo leaves a message alone that is being written", async () => {
  await open();
  await click("Stage all");
  await type("textarea", "one");
  await click("Commit 2 files");
  await type("textarea", "my new text");
  await click("Undo commit");
  expect(document.querySelector("textarea")!.value).toBe("my new text");
});

test("discards a file, a part and lines, and puts them back", async () => {
  await open();
  const sent = intercept(() => undefined);
  await click("Discard changes: docs/minimum.md");
  expect(sent("discard")[0]!.files).toEqual(["docs/minimum.md"]);
  expect(shown(".note p")).toEqual(["Discarded: docs/minimum.md"]);
  expect(shown(".tabs button")[0]).toBe("Changes 1");
  await click("Undo", ".note button");
  expect(shown(".tabs button")[0]).toBe("Changes 2");
  expect(all(".discarded-list")).toHaveLength(0);

  await click("stock.py", ".file");
  const signs = all("button.sign");
  await act(async () => {
    signs[2]!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, button: 0 }));
    window.dispatchEvent(new MouseEvent("mouseup"));
  });
  await click("Discard 1 line");
  expect(all("button.sign")).toHaveLength(5);
  await click("Discard", ".hunk-buttons button");
  expect(shown(".discarded-list .file-name")).toEqual(["src/stock.py", "src/stock.py"]);
  // An entry can be looked at before it is put back or deleted.
  await click("src/stock.py", ".discarded-list .file");
  expect(shown(".diff .add").length).toBeGreaterThan(0);
  await click("Delete", ".change-head button");
  expect(all(".discarded-list .file")).toHaveLength(1);
});

test("a staged file offers no way to discard it", async () => {
  await open();
  await click("Stage all");
  expect(all('[aria-label^="Discard"]')).toHaveLength(0);
});

test("solves a merge conflict part by part", async () => {
  await open();
  await onBranchRow("feature/reports", "Merge feature/reports into main");
  expect(shown(".error p")[0]).toContain("You have uncommitted changes");
  await putAside();
  await onBranchRow("feature/reports", "Merge feature/reports into main");
  expect(shown(".note p")).toEqual(["Merging feature/reports. 1 file with conflicts left"]);
  // Until it is finished, nothing else can start.
  expect(all(".commit-box")).toHaveLength(0);
  expect((find("Continue") as HTMLButtonElement).disabled).toBe(true);
  expect((find("Undo") as HTMLButtonElement).disabled).toBe(true);
  expect((find("Push") as HTMLButtonElement).disabled).toBe(true);

  const sent = intercept(() => undefined);
  expect(all(".conflict-block")).toHaveLength(2);
  await click("Take: Your branch", ".conflict-block .side button");
  expect((find("1 left to choose") as HTMLButtonElement).disabled).toBe(true);
  const second = all(".conflict-block")[1]!;
  await act(async () => [...second.querySelectorAll("button")].find((b) => b.textContent === "Take both")!.click());
  await type(".conflict-block:last-of-type textarea", "    return []\n");
  await click("Save and mark as solved");
  const text = (sent("solve_conflict")[0]!.solution as { text: string }).text;
  expect(text).toContain("round(sum(r.price");
  expect(text).toContain("def yearly(rows):\n    return []\n");
  expect(text).not.toMatch(/<<<<|====|>>>>|to_csv/);
  expect(shown(".note p")).toEqual(["Merging feature/reports. Everything is solved."]);
  await click("Continue");
  expect(all(".note")).toHaveLength(0);
  await click("History", "[role=tab]");
  expect(tip()).toContain("Merge branch 'feature/reports'");
  await click("Undo merge");
  expect(tip()).toContain("perf: load stock");
});

test("takes a whole side, and gives up", async () => {
  await open();
  await putAside();
  await onBranchRow("feature/reports", "Merge feature/reports");
  const sent = intercept(() => undefined);
  await click("Whole file: “feature/reports”");
  expect(sent("solve_conflict")[0]!.solution).toEqual({ kind: "theirs" });
  await click("Give up");
  expect(all(".note")).toHaveLength(0);
  find("Stage files to include", ".pad");
});

test("a deleted or binary file can only be taken whole", async () => {
  await open();
  await putAside();
  alter((name, answer) => (name === "read_conflict" ? { text: null, id: "1", ours: true, theirs: false } : answer));
  await onBranchRow("feature/reports", "Merge feature/reports");
  expect(shown(".conflict-sides p")[0]).toBe("One side changed this file, the other deleted it.");
  find("Whole file: Your branch");
  find("Delete it, as in: “feature/reports”");
});

test("names the sides of a rebase the way people see them", async () => {
  await open();
  await putAside();
  alter((name, answer) =>
    name === "progress" && answer ? { ...(answer as object), operation: "rebase", what: "my commit", step: [2, 3] } : answer,
  );
  await onBranchRow("feature/reports", "Merge feature/reports");
  expect(shown(".note p")[0]).toContain("Rebasing, commit 2 of 3: “my commit”");
  expect(shown(".conflict-pair button").slice(0, 2)).toEqual(["Take: Already there", "Take: “my commit”"]);
});

async function menu(item: string) {
  await click("More", ".menu > button");
  await click(item, ".menu-items button");
}

test("reverts, cherry-picks and moves the branch from a commit", async () => {
  await open();
  await putAside();
  await click("History", "[role=tab]");
  await click("feat: export reports as CSV", ".commit");
  await menu("Cherry-pick to main");
  expect(tip()).toContain("feat: export reports as CSV");
  await click("Undo cherry-pick");
  await click("perf: load stock", ".commit");
  await menu("Revert");
  expect(tip()).toContain('Revert "perf: load stock');
  await click("Undo revert");

  await click("docs: explain local setup", ".commit");
  const sent = intercept((name) => (name === "reset" ? Promise.resolve(null) : undefined));
  await menu("Move main here");
  await click("Cancel", ".note button");
  expect(sent("reset")).toHaveLength(0);
  await menu("Move main here");
  await click("Keep their changes");
  await menu("Move main here");
  await click("Drop their changes");
  expect(sent("reset").map((a) => a.keep)).toEqual([true, false]);
});

test("says when there is nothing to bring in", async () => {
  await open();
  await putAside();
  await onBranchRow("fix/rounding", "Merge fix/rounding into main");
  expect(shown(".note p")).toEqual(["Already up to date. Nothing changed."]);
  await click("OK", ".note button");
  expect(all(".note")).toHaveLength(0);
});

test("puts the branch on top of another one", async () => {
  await open();
  await putAside();
  const sent = intercept(() => undefined);
  await onBranchRow("feature/reports", "Put main on top of feature/reports");
  expect(sent("rebase_onto")[0]).toMatchObject({ name: "feature/reports", remote: false });
  find("Undo rebase");
});

test("offers both ways when both sides have new commits", async () => {
  await open();
  const sent = intercept((name, a) =>
    name !== "pull" ? undefined : a.mode === "ask" ? refuse("diverged") : Promise.resolve("done"),
  );
  for (const [button, mode] of [["Merge both sides", "merge"], ["Put my commits on top", "rebase"]]) {
    await click("Pull");
    await click(button!);
    expect(sent("pull").at(-1)!.mode).toBe(mode);
    expect(all(".error")).toHaveLength(0);
  }
});

async function commitTwice() {
  await click("Stage: src/stock.py");
  await type("textarea", "feat: minimum");
  await click("Commit 1 file");
  await click("Stage: docs/minimum.md");
  await type("textarea", "docs: minimum");
  await click("Commit 1 file");
  await click("History", "[role=tab]");
  await click("Edit commits");
}
const planned = () => shown(".plan-message");
const choose = async (at: number, value: string) => {
  const select = all(".plan select")[at] as HTMLSelectElement;
  await act(async () => {
    select.value = value;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
};

test("edits commits: order, message, joining and dropping", async () => {
  await open();
  await commitTwice();
  expect(planned()).toEqual(["docs: minimum", "feat: minimum", "perf: load stock in batches of 500"]);
  expect((find("Apply") as HTMLButtonElement).disabled).toBe(true);
  // With the keyboard, and the focus stays on the commit that moves.
  const grip = all(".plan .grip")[0]!;
  await act(async () => void grip.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowDown", bubbles: true })));
  expect(planned()[0]).toBe("feat: minimum");
  expect(document.activeElement?.getAttribute("aria-label")).toContain("docs: minimum");
  await choose(2, "combine");
  expect(shown("[role=alert]")).toEqual(["There is no commit below to join with."]);
  await choose(2, "keep");
  await choose(0, "combine");
  expect(planned()[0]).toContain("→ docs: minimum");
  await click("Edit message: docs: minimum");
  await type(".plan textarea", "feat: minimum with docs");

  const sent = intercept(() => undefined);
  await click("Apply");
  const plan = sent("rewrite")[0]!.plan as { what: string; message: string | null }[];
  expect(plan.map((p) => [p.what, p.message])).toEqual([["keep", "feat: minimum with docs"], ["combine", null]]);
  expect(all(".rebase")).toHaveLength(0);
  expect(tip()).toContain("feat: minimum with docs");
  await click("Undo rebase");
  expect(tip()).toContain("docs: minimum");
});

test("says why there is nothing to edit", async () => {
  await open();
  alter((name, answer) => (name === "own_commits" ? [] : answer));
  await click("History", "[role=tab]");
  await click("Edit commits");
  expect(shown(".rebase .pad")[0]).toContain("There is nothing to edit");
});

test("what was arranged survives a refresh", async () => {
  await open();
  await commitTwice();
  await choose(0, "drop");
  await act(async () => void window.dispatchEvent(new Event("focus")));
  await wait();
  expect(all(".plan-drop")).toHaveLength(1);
  await click("Cancel", ".rebase button");
  expect(tip()).toContain("docs: minimum");
});

test("shows the history of a file and who wrote each line", async () => {
  await open();
  await click("File history: src/stock.py");
  expect(shown(".versions button").length).toBeGreaterThan(1);
  await click("Line by line", "[role=tab]");
  const who = all("button.blame-who");
  expect(who.length).toBeGreaterThan(1);
  await act(async () => who.at(-1)!.click());
  await wait();
  expect(shown('.versions [aria-pressed="true"]')[0]).toContain("feat: add stock model");
  await click("Back", ".pull-head button");
  // The changes are as they were left.
  expect(all(".pull-head")).toHaveLength(0);
  expect(shown(".tabs button")[0]).toBe("Changes 2");
});

const newPull = async () => {
  await click("requests", "[role=tab]");
  await click("New request");
};
const field = (selector: string) => document.querySelector<HTMLInputElement>(`.new-pull ${selector}`)!;
const formButton = (text: string) => find(text, ".new-pull button") as HTMLButtonElement;
const picker = (label: string) => find(label, ".from-to label").querySelector("select")!;
const pickBranch = async (label: string, name: string) => {
  const select = picker(label);
  expect([...select.options].map((o) => o.text)).toContain(name);
  await act(async () => {
    select.value = name;
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await wait();
};
const refocus = async () => {
  await act(async () => void window.dispatchEvent(new Event("focus")));
  await wait();
};
/** A promise that the test settles when it wants to. */
function hold<T = undefined>() {
  let release!: (value: T) => void;
  const held = new Promise<T>((done) => (release = done));
  return { held, release: async (value: T) => (await act(async () => release(value)), await wait()) };
}

const started = {
  branch: "feature/x" as string | null, source: "feature/x" as string | null, published: true, unpushed: 0,
  branches: ["main", "feature/x", "feature/labels"], target: "main" as string | null,
};
const texts: Record<string, { commits: number; title: string; body: string }> = {
  "feature/x": { commits: 1, title: "feat: x", body: "Why x." },
  "feature/labels": { commits: 1, title: "feat: labels", body: "Why labels." },
};
/** Answers what the form asks for. A push succeeds, and the server has the branch afterwards. */
function requestOf(start: Partial<typeof started> = {}, own: (name: string, args: Record<string, unknown>) => unknown = () => undefined) {
  let now = { ...started, ...start };
  return intercept((name, args) => {
    const answer = own(name, args);
    if (answer !== undefined) return answer;
    if (name === "request_start") return { ...now }; // a new object each time, as from the real bridge
    if (name === "request_content") return texts[String(args.source)] ?? { commits: 3, title: "", body: "" };
    if (name !== "push_branch") return undefined;
    now = { ...now, published: true, unpushed: 0 };
    return Promise.resolve(null);
  });
}

test("makes a request of a new branch: pushes it first, then creates and opens it", async () => {
  await open();
  await click("Branches", ".branch");
  await type(".branch-find input", "feature/minimum");
  await enter(".branch-find input");
  await click("Stage all");
  await type("textarea", "feat: minimum");
  await click("Commit 2 files");
  const order: string[] = [];
  const sent = intercept((name) => {
    if (name === "push_branch" || name === "create_pull") order.push(name);
    return undefined;
  });
  await newPull();
  expect([picker("From").value, picker("Into").value]).toEqual(["feature/minimum", "main"]);
  expect(field("input").value).toBe("feat: minimum");
  expect(shown(".new-pull p")).toEqual(["Brings in 1 commit.", expect.stringContaining("feature/minimum is not on the server yet. It is pushed first.")]);
  await click("Push and create request");
  // The push of the demo takes a while.
  expect(order).toEqual(["push_branch"]);
  await wait(1100);
  expect(order).toEqual(["push_branch", "create_pull"]);
  expect(sent("push_branch")[0]).toEqual({ path: "~/code/warehouse-api", branch: "feature/minimum" });
  expect(sent("create_pull")[0]).toEqual({
    link: { accountId: "gitlab", kind: "gitlab", project: "platform/warehouse/warehouse-api" },
    new: { source: "feature/minimum", target: "main", title: "feat: minimum", body: "", draft: false },
  });
  expect(all(".new-pull")).toHaveLength(0);
  expect(document.querySelector(".pull h2")!.textContent).toBe("feat: minimum !49");
  await click("Back to list");
  expect(shown(".rows li")[0]).toContain("feature/minimum → main");
  // The local branch follows the one on the server now.
  expect(shown("button")).not.toContain("Publish branch");
});

test("pushes only commits the server does not have", async () => {
  await open();
  const sent = requestOf({ unpushed: 2 });
  await newPull();
  expect(shown(".new-pull p")[1]).toContain("2 commits are not on the server yet. They are pushed first.");
  // Another branch is requested as the server has it.
  await pickBranch("From", "feature/labels");
  expect(shown(".new-pull p")).toEqual(["Brings in 1 commit."]);
  await click("Create request");
  expect(sent("push_branch")).toEqual([]);
  expect(sent("create_pull")[0]!.new).toMatchObject({ source: "feature/labels", title: "feat: labels" });

  await click("Back to list");
  await wait(1100); // the list was followed by a fetch
  await newPull();
  await click("Push and create request");
  // The name on this computer is what is pushed.
  expect(sent("push_branch").map((a) => a.branch)).toEqual(["feature/x"]);
  expect(sent("create_pull")).toHaveLength(2);
});

test("a published branch is not pushed, and a draft is created as one", async () => {
  await open();
  const sent = requestOf();
  await newPull();
  await act(async () => field("input[type=checkbox]").click());
  await click("Create request");
  expect(sent("push_branch")).toEqual([]);
  expect(sent("create_pull")[0]!.new).toEqual({ source: "feature/x", target: "main", title: "feat: x", body: "Why x.", draft: true });
  expect(shown(".pull .state")[0]).toBe("Draft");
});

test("the text follows the branch until it is edited", async () => {
  await open();
  const sent = requestOf();
  await newPull();
  expect([field("input").value, field("textarea").value]).toEqual(["feat: x", "Why x."]);
  await pickBranch("From", "feature/labels");
  expect([field("input").value, field("textarea").value]).toEqual(["feat: labels", "Why labels."]);
  // Each part on its own.
  await type(".new-pull input", "  My title ");
  await pickBranch("From", "feature/x");
  expect([field("input").value, field("textarea").value]).toEqual(["  My title ", "Why x."]);
  await type(".new-pull textarea", "");
  await refocus();
  await pickBranch("From", "feature/labels");
  expect([field("input").value, field("textarea").value]).toEqual(["  My title ", ""]);
  expect(picker("From").value).toBe("feature/labels");
  await click("Create request");
  expect(sent("create_pull")[0]!.new).toMatchObject({ source: "feature/labels", title: "My title", body: "" });
});

test("several commits suggest no title, and none is not accepted", async () => {
  await open();
  const sent = requestOf({ branch: null, source: null, branches: ["main", "feature/reports"] });
  await newPull();
  await pickBranch("From", "feature/reports");
  expect(shown(".new-pull p")).toEqual(["Brings in 3 commits."]);
  expect(field("input").value).toBe("");
  await type(".new-pull input", "   ");
  expect(formButton("Create request").disabled).toBe(true);
  await act(async () => field("input").form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
  await wait();
  expect(sent("create_pull")).toEqual([]);
});

test("a failed push creates nothing and keeps the text", async () => {
  await open();
  const sent = requestOf({ unpushed: 1 }, (name) => (name === "push_branch" ? refuse("rejected", "fetch first") : undefined));
  await newPull();
  await type(".new-pull input", "My title");
  await type(".new-pull textarea", "My words");
  await click("Push and create request");
  expect(shown(".new-pull .error code")).toEqual(["fetch first"]);
  expect(all(".error"), "it is reported once").toHaveLength(1);
  expect(sent("create_pull")).toEqual([]);
  expect([field("input").value, field("textarea").value]).toEqual(["My title", "My words"]);
  expect(formButton("Push and create request").disabled).toBe(false);
});

test("what was pushed is not pushed again when creating failed", async () => {
  await open();
  let broken = true;
  const sent = requestOf({ published: false }, (name) => (name === "create_pull" && broken ? refuse("network", "offline") : undefined));
  await newPull();
  await type(".new-pull textarea", "My words");
  await click("Push and create request");
  expect(shown(".new-pull .error code")).toEqual(["offline"]);
  expect([field("input").value, field("textarea").value]).toEqual(["feat: x", "My words"]);
  expect(all(".pull")).toHaveLength(0);
  await refocus();
  expect(field("textarea").value).toBe("My words");
  broken = false;
  await click("Create request");
  expect(sent("push_branch")).toHaveLength(1);
  expect(sent("create_pull")).toHaveLength(2);
  expect(sent("create_pull")[1]).toEqual(sent("create_pull")[0]);
  expect(document.querySelector(".pull h2")!.textContent).toContain("feat: x");
});

test("what is being sent stays as it was agreed to", async () => {
  await open();
  const push = hold<null>();
  const content = hold<unknown>();
  const { held, release } = hold();
  let pushing = false;
  const sent = requestOf({ unpushed: 1 }, (name) => {
    if (name === "push_branch") return (pushing = true), push.held;
    if (name === "create_pull") return held.then(() => refuse("network", "offline"));
    return name === "request_content" && pushing ? content.held : undefined;
  });
  await newPull();
  const text = () => [field("input").value, field("textarea").value];
  await click("Push and create request");
  // The repository is in use, but by this very push.
  expect(shown(".new-pull p").join()).not.toContain("Something is not finished yet");
  expect(text()).toEqual(["feat: x", "Why x."]);
  // The push reads the repository again, first without an answer and then with another one.
  await push.release(null);
  expect(sent("create_pull")[0]!.new).toMatchObject({ title: "feat: x", body: "Why x." });
  expect(text()).toEqual(["feat: x", "Why x."]);
  await content.release({ commits: 2, title: "other", body: "other" });
  expect(text()).toEqual(["feat: x", "Why x."]);
  await release(undefined);
  expect(shown(".new-pull .error code")).toEqual(["offline"]);
});

test("after a refusal, only what was typed stays when another branch is chosen", async () => {
  await open();
  requestOf({}, (name) => (name === "create_pull" ? refuse("refused", "exists already") : undefined));
  await newPull();
  await click("Create request");
  expect(shown(".new-pull .error code")).toEqual(["exists already"]);
  await pickBranch("From", "feature/labels");
  expect(all(".error"), "it was about the other branch").toHaveLength(0);
  expect([field("input").value, field("textarea").value]).toEqual(["feat: labels", "Why labels."]);
  await type(".new-pull textarea", "My words");
  await click("Create request");
  await pickBranch("From", "feature/x");
  expect([field("input").value, field("textarea").value]).toEqual(["feat: x", "My words"]);
});

test("a default branch that is not known here is not suggested", async () => {
  await open();
  const sent = requestOf({ target: "trunk" });
  await newPull();
  expect(picker("Into").selectedOptions[0]!.text).toBe("Choose a branch");
  expect([picker("From").value, picker("Into").value]).toEqual(["feature/x", ""]);
  expect(sent("request_content")).toEqual([]);
  expect(all(".error")).toHaveLength(0);
  expect(formButton("Create request").disabled).toBe(true);
  await pickBranch("Into", "main");
  expect(sent("request_content").every((a) => a.target === "main")).toBe(true);
  expect(formButton("Create request").disabled).toBe(false);
});

test("needs two branches with something between them", async () => {
  await open();
  const sent = requestOf({}, (name, a) =>
    name === "request_content" && a.target === "feature/labels" ? { commits: 0, title: "", body: "" } : undefined,
  );
  await newPull();
  await type(".new-pull input", "My title");
  await pickBranch("Into", "feature/labels");
  expect(shown(".new-pull p")).toEqual([expect.stringContaining("There are no new commits between these branches.")]);
  expect(formButton("Create request").disabled).toBe(true);
  const asked = sent("request_content").length;
  await pickBranch("From", "feature/labels");
  expect(shown(".new-pull p")).toEqual(["Choose two different branches."]);
  expect(formButton("Create request").disabled).toBe(true);
  expect(sent("request_content"), "there is nothing to ask about").toHaveLength(asked);
  await pickBranch("Into", "main");
  expect(formButton("Create request").disabled).toBe(false);
});

test("suggests no branch on main or without a branch", async () => {
  await open();
  await newPull();
  expect([picker("From").value, picker("Into").value]).toEqual(["", "main"]);
  expect(picker("From").selectedOptions[0]!.text).toBe("Choose a branch");
  expect(shown(".new-pull p")).toEqual([""]);
  expect(formButton("Create request").disabled).toBe(true);
  await click("Cancel");
  const sent = requestOf({ branch: null, source: null, published: false });
  await newPull();
  expect(picker("From").value).toBe("");
  await pickBranch("From", "feature/labels");
  await click("Create request");
  expect(sent("push_branch")).toEqual([]);
  expect(sent("create_pull")[0]!.new).toMatchObject({ source: "feature/labels", target: "main" });
});

test("a project without a default branch leaves the choice open", async () => {
  await open();
  const sent = requestOf({ target: null });
  await newPull();
  expect([picker("From").value, picker("Into").value]).toEqual(["feature/x", ""]);
  expect(sent("request_content")).toEqual([]);
  await type(".new-pull input", "My title");
  expect(formButton("Create request").disabled).toBe(true);
  await pickBranch("Into", "main");
  await click("Create request");
  expect(sent("create_pull")[0]!.new).toMatchObject({ source: "feature/x", target: "main", title: "My title" });
});

test("sending twice creates one request, and nothing can be changed meanwhile", async () => {
  await open();
  const { held, release } = hold();
  const push = hold<null>();
  const sent = requestOf({ unpushed: 1 }, (name) =>
    name === "push_branch" ? push.held : name === "create_pull" ? held.then(() => refuse("network", "offline")) : undefined,
  );
  await newPull();
  const { form } = field("input");
  const submit = () => act(async () => void form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
  await submit();
  await submit();
  expect(sent("push_branch")).toHaveLength(1);
  const fields = [...form!.elements] as HTMLInputElement[];
  expect(fields.length).toBeGreaterThan(6);
  expect(fields.every((f) => f.disabled)).toBe(true);
  await push.release(null);
  await submit();
  expect(sent("push_branch")).toHaveLength(1);
  expect(sent("create_pull")).toHaveLength(1);
  await release(undefined);
  expect(([...form!.elements] as HTMLInputElement[]).some((f) => f.disabled)).toBe(false);
});

test("cancelling a request sends nothing and starts afresh", async () => {
  await open();
  const sent = requestOf({ unpushed: 1 });
  await newPull();
  expect((find("New request") as HTMLButtonElement).disabled).toBe(true);
  await type(".new-pull input", "My title");
  await click("Cancel");
  expect(all(".new-pull")).toHaveLength(0);
  expect([...sent("push_branch"), ...sent("create_pull")]).toEqual([]);
  await click("New request");
  expect(field("input").value).toBe("feat: x");
});

test("a slow answer for an earlier choice of branch is ignored", async () => {
  await open();
  const slow = hold<unknown>();
  requestOf({}, (name, a) => (name === "request_content" && a.source === "feature/x" ? slow.held : undefined));
  await newPull();
  expect(formButton("Create request").disabled, "not before the commits are known").toBe(true);
  await pickBranch("From", "feature/labels");
  expect(field("input").value).toBe("feat: labels");
  await slow.release({ commits: 9, title: "old", body: "old" });
  expect([field("input").value, field("textarea").value]).toEqual(["feat: labels", "Why labels."]);
  expect(shown(".new-pull p")).toEqual(["Brings in 1 commit."]);
});

test("a late failure for an earlier choice of branch is ignored", async () => {
  await open();
  const slow = hold();
  requestOf({}, (name, a) =>
    name === "request_content" && a.source === "feature/x" ? slow.held.then(() => refuse("git", "old")) : undefined,
  );
  await newPull();
  await pickBranch("From", "feature/labels");
  await slow.release(undefined);
  expect(all(".error")).toHaveLength(0);
  expect(formButton("Create request").disabled).toBe(false);
});

test("a request created after leaving the screen opens nothing, but is in the list", async () => {
  await open();
  const { held, release } = hold();
  requestOf();
  const real = window.__TAURI_INTERNALS__.invoke;
  window.__TAURI_INTERNALS__.invoke = async (name, args, options) => {
    if (name === "create_pull") await held;
    return real(name, args, options);
  };
  await newPull();
  await click("Create request");
  await click("History", "[role=tab]");
  await release(undefined);
  expect(all(".commit").length).toBeGreaterThan(8);
  expect(all(".pull, .error")).toHaveLength(0);
  await click("requests", "[role=tab]");
  expect(all(".new-pull")).toHaveLength(0);
  expect(shown(".rows li")[0]).toContain("feat: x");
});

test("a request created while another one is read does not replace it", async () => {
  await open();
  const { held, release } = hold();
  const sent = requestOf({}, (name) => (name === "create_pull" ? held.then(() => ({ number: 27 })) : undefined));
  await newPull();
  await click("Create request");
  await click("Export reports", ".rows button");
  await release(undefined);
  expect(sent("create_pull")).toHaveLength(1);
  expect(document.querySelector(".pull h2")!.textContent).toContain("Export reports");
  // Otherwise the form would still be there, ready to create it again.
  await click("Back to list");
  expect(all(".new-pull")).toHaveLength(0);
});

test("looking at another request keeps what was typed", async () => {
  await open();
  requestOf();
  await newPull();
  await type(".new-pull input", "Mine");
  await click("Export reports", ".rows button");
  await click("Back to list");
  expect([field("input").value, field("textarea").value]).toEqual(["Mine", "Why x."]);
  await click("Cancel");
  expect(document.activeElement).toBe(find("New request"));
});

test("the form does not go blank while the repository is read again", async () => {
  await open();
  let slow: ReturnType<typeof hold<unknown>> | null = null;
  requestOf({}, (name) => (name === "request_content" && slow ? slow.held : undefined));
  await newPull();
  slow = hold<unknown>();
  await refocus();
  expect([field("input").value, field("textarea").value]).toEqual(["feat: x", "Why x."]);
  expect(formButton("Create request").disabled).toBe(false);
  await slow.release({ commits: 1, title: "feat: x, better", body: "" });
  expect(field("input").value).toBe("feat: x, better");
});

test("commits that could not be read can be asked for again, and the error goes away", async () => {
  await open();
  let broken = true;
  requestOf({}, (name) => (name === "request_content" && broken ? refuse("git", "why") : undefined));
  await newPull();
  expect(shown(".form .error code")).toEqual(["why"]);
  broken = false;
  await click("Try again");
  expect(all(".error")).toHaveLength(0);
  expect(field("input").value).toBe("feat: x");
});

test("an unfinished merge keeps the branch from being pushed or left", async () => {
  await open();
  await putAside();
  await onBranchRow("feature/reports", "Merge feature/reports into main");
  const sent = requestOf({ unpushed: 1 });
  await newPull();
  expect(shown(".new-pull p").at(-1)).toContain("Something is not finished yet");
  expect(formButton("Push and create request").disabled).toBe(true);
  await act(async () => field("input").form!.dispatchEvent(new Event("submit", { bubbles: true, cancelable: true })));
  await wait();
  expect([...sent("push_branch"), ...sent("create_pull")]).toEqual([]);
  // What is on the server already does not depend on it.
  await pickBranch("From", "feature/labels");
  expect(formButton("Create request").disabled).toBe(false);
  await click("Cancel");

  await click("Export reports", ".rows button");
  expect((find("Try on this computer") as HTMLButtonElement).disabled).toBe(true);
  await click("Give up");
  expect((find("Try on this computer") as HTMLButtonElement).disabled).toBe(false);
});

test("a form that could not start can be tried again or closed", async () => {
  await open();
  let broken = true;
  requestOf({}, (name) => (name === "request_start" && broken ? refuse("network", "offline") : undefined));
  await newPull();
  expect(shown(".form .error code")).toEqual(["offline"]);
  await click("Cancel");
  expect(all(".form, .error")).toHaveLength(0);
  await click("New request");
  broken = false;
  await click("Try again");
  expect(all(".error")).toHaveLength(0);
  expect(field("input").value).toBe("feat: x");
});

const TRY = "Try on this computer";

test("tries a request on this computer as it is shown", async () => {
  await open();
  const sent = intercept(() => undefined);
  await openPull("Export reports");
  await click(TRY);
  const [call] = sent("take_pull");
  expect(call).toEqual({
    path: "~/code/warehouse-api",
    link: { accountId: "gitlab", kind: "gitlab", project: "platform/warehouse/warehouse-api" },
    wanted: { number: 31, source: "feature/reports", fromFork: false, head: expect.stringMatching(/^81b48d4[0-9a-f]{33}$/) },
    stash: false,
  });
  expect(branch()).toBe("feature/reports");
  expect(shown(".note p")).toEqual(["You are on feature/reports now."]);
  // The request stays open.
  expect(document.querySelector(".pull h2")!.textContent).toContain("Export reports");
  await click("OK", ".note button");
  expect(all(".note")).toHaveLength(0);
});

test("a request from a fork says so, and shows the name its branch got", async () => {
  await open();
  const head = "a".repeat(40);
  alter((name, answer) => (name === "get_pull" ? { ...(answer as object), fromFork: true, source: "main", headSha: head } : answer));
  const sent = intercept((name) => (name === "take_pull" ? Promise.resolve("mr-31") : undefined));
  await openPull("Export reports");
  await click(TRY);
  expect(sent("take_pull")[0]!.wanted).toEqual({ number: 31, source: "main", fromFork: true, head });
  expect(shown(".note p")).toEqual(["You are on mr-31 now."]);
});

test("offers to stash work that is in the way of trying a request", async () => {
  await open();
  alter((name, answer) => (name === "get_pull" ? { ...(answer as object), source: "fix/rounding" } : answer));
  const sent = intercept(() => undefined);
  await openPull("Export reports");
  await click(TRY);
  expect(shown(".error code")).toEqual(["src/stock.py"]);
  expect(branch()).toBe("main");
  await click("Stash my changes and continue");
  expect(sent("take_pull").map((a) => a.stash)).toEqual([false, true]);
  expect(sent("take_pull")[1]!.wanted).toEqual(sent("take_pull")[0]!.wanted);
  expect(all(".error")).toHaveLength(0);
  expect(branch()).toBe("fix/rounding");
  expect(shown(".note p")).toEqual(["You are on fix/rounding now."]);
  await click("Changes", "[role=tab]");
  expect(all(".stash-list li")).toHaveLength(2);
});

test("a branch that went another way is left alone and explained", async () => {
  await open();
  await openPull("Export reports");
  intercept((name) => (name === "take_pull" ? refuse("branchDiffers", "feature/reports") : undefined));
  await click(TRY);
  expect(shown(".error p")[0]).toContain("Your branch with this name has other commits than the request");
  expect(shown(".error code")).toEqual(["feature/reports"]);
  expect(shown(".error button"), "stashing would not help").toEqual([]);
  expect(all(".note")).toHaveLength(0);
  expect(branch()).toBe("main");
});

test("a request that moved on is shown again before it is tried", async () => {
  await open();
  const fresh = "f".repeat(40);
  let moved = false;
  alter((name, answer) => (name === "get_pull" && moved ? { ...(answer as object), headSha: fresh } : answer));
  await openPull("Export reports");
  moved = true;
  const sent = intercept((name, a) =>
    name === "take_pull" && (a.wanted as { head: string }).head !== fresh ? refuse("headMoved") : undefined,
  );
  await click(TRY);
  expect(shown(".error p")[0]).toContain("new commits in the meantime");
  expect(branch()).toBe("main");
  await click(TRY);
  expect(sent("take_pull").map((a) => (a.wanted as { head: string }).head === fresh)).toEqual([false, true]);
  expect(all(".error")).toHaveLength(0);
  expect(branch()).toBe("feature/reports");
});

test("only open requests of a repository on this computer can be tried", async () => {
  await open();
  let state = "open";
  alter((name, answer) => (name === "get_pull" ? { ...(answer as object), state } : answer));
  await openPull("Export reports");
  find(TRY);
  for (state of ["closed", "merged"]) {
    await click("Back to list");
    await click("Export reports", ".rows button");
    expect(shown("button")).not.toContain(TRY);
  }
  state = "open";
  await click("Inbox", ".inbox-button");
  await click("Export reports", ".rows button");
  find("Open in browser", ".pull button");
  expect(shown("button")).not.toContain(TRY);
});

test("a branch of another project never shows a request of the old one", async () => {
  await open();
  await putAside();
  alter((name, answer) => {
    const summary = answer as { branch: string; link: object };
    return name === "repo_summary" && summary.branch === "fix/rounding"
      ? { ...summary, link: { ...summary.link, project: "you/fork" } }
      : answer;
  });
  const sent = intercept(() => undefined);
  await openPull("Export reports");
  const switchTo = async (name: string) => {
    await click("Branches", ".branch");
    await click(name, ".branch-row");
    expect(branch()).toBe(name);
  };
  const ofFork = (name: string) => sent(name).filter((a) => (a.link as { project: string }).project === "you/fork");
  await switchTo("fix/rounding");
  expect(all(".pull")).toHaveLength(0);
  expect(ofFork("list_pulls")).not.toHaveLength(0);
  expect(ofFork("get_pull")).toEqual([]);
  expect(all(".rows li")).toHaveLength(0);
  // Neither does a form that was started.
  await click("New request");
  await type(".new-pull input", "For the fork");
  await switchTo("main");
  expect(all(".new-pull")).toHaveLength(0);
  expect(all(".rows li")).toHaveLength(3);
});

test("requests can be made and tried in Turkish", async () => {
  await open("warehouse-api", "tr");
  const start = { published: false, unpushed: 0 };
  let failure = "branchDiffers";
  requestOf({}, (name, a) => {
    if (name === "request_start") return { ...started, ...start };
    if (name === "take_pull" && failure) return refuse(failure);
    if (name === "request_content" && a.target === "feature/labels") return { commits: 0, title: "", body: "" };
    if (name === "request_content" && a.source === "main") return { commits: 4, title: "", body: "" };
    return undefined;
  });
  await click("Merge request'ler", "[role=tab]");
  await click("Yeni istek");
  const labels = shown(".new-pull label").map((l) => l!.trim());
  expect(labels[0]).toMatch(/^Kaynak dal/);
  expect(labels[1]).toMatch(/^Hedef dal/);
  expect(labels.slice(2)).toEqual(["Başlık", expect.stringMatching(/^Açıklama/), "Henüz hazır değil (taslak)"]);
  expect(shown(".new-pull p").map((p) => p!.trim())).toEqual(["1 commit getiriyor.", "feature/x henüz sunucuda yok. Önce push yapılır."]);
  expect(shown(".new-pull .actions button")).toEqual(["Vazgeç", "Push yap ve istek oluştur"]);
  for (const [unpushed, text] of [[1, "1 commit henüz sunucuda değil. Önce push yapılır."], [5, "5 commit henüz sunucuda değil. Önce push yapılır."]] as const) {
    Object.assign(start, { published: true, unpushed });
    await refocus();
    expect(shown(".new-pull p")[1]).toBe(text);
  }
  await pickBranch("Hedef dal", "feature/labels");
  expect(shown(".new-pull p")[0]).toBe("Bu dallar arasında yeni commit yok. Başkası push yaptıysa önce fetch yap.");
  await pickBranch("Kaynak dal", "feature/labels");
  expect(shown(".new-pull p")).toEqual(["İki farklı dal seç."]);
  await pickBranch("Kaynak dal", "main");
  await pickBranch("Hedef dal", "feature/x");
  expect(shown(".new-pull p")).toEqual(["4 commit getiriyor."]);
  find("İstek oluştur", ".new-pull button");
  await click("Vazgeç");
  Object.assign(start, { branch: null, source: null });
  await click("Yeni istek");
  expect(picker("Kaynak dal").selectedOptions[0]!.text).toBe("Dal seç");
  await click("Vazgeç");

  await click("Export reports", ".rows button");
  expect(find("Bu bilgisayarda dene").title).toBe("Bu isteğin dalına geçer; böylece çalıştırıp deneyebilirsin");
  for (const [kind, text] of [["branchDiffers", "istektekinden farklı commit'ler"], ["headMoved", "yeni commit'ler gelmiş"], ["overwrite", "üzerlerine yazılacaktı"]] as const) {
    failure = kind;
    await click("Bu bilgisayarda dene");
    expect(shown(".error p")[0]).toContain(text);
  }
  failure = "";
  await click("Değişikliklerimi stash'le ve devam et");
  expect(shown(".note p")).toEqual(["Şu an feature/reports dalındasın."]);
  expect(document.body.textContent).not.toMatch(/undefined|\{\w+\}/);
});

const cards = (column: string) => {
  const found = all(".column").find((c) => c.getAttribute("aria-label") === column);
  return [...(found?.querySelectorAll(".card-name") ?? [])].map((e) => e.textContent);
};
const board = () => ["Active", "Waiting", "Maintenance", "Done"].map(cards);
async function openBoard() {
  await click("Projects", ".inbox-button");
  await click("Choose folder");
}
async function selectValue(selector: string, value: string) {
  const field = document.querySelector<HTMLSelectElement>(selector)!;
  await act(async () => {
    field.value = value;
    field.dispatchEvent(new Event("change", { bubbles: true }));
  });
}

test("projects ask for a folder once and then show the board", async () => {
  await open();
  await click("Projects", ".inbox-button");
  expect(shown("main .blank p")).toEqual(["Where should your notes be kept?"]);
  const calls = intercept((name) => (name === "pick_notes_folder" ? null : undefined));
  await click("Choose folder");
  expect(calls("read_board"), "closing the dialog changes nothing").toHaveLength(0);
});

test("a project moves through its menu and shows what its repository says", async () => {
  await open();
  await openBoard();
  expect(board()).toEqual([["Warehouse"], ["Newsletter"], [], []]);
  const card = find("Warehouse", ".card");
  expect(card.textContent).toContain("Publish the January release");
  expect(card.querySelector(".counts")!.textContent).toBe("↑12");
  expect(find("Newsletter", ".card").querySelector(".card-foot")).toBeNull();
  await click("Change status: Newsletter");
  expect(shown(".menu-items button")).toEqual(["Move to Active", "Move to Maintenance", "Move to Done"]);
  await click("Move to Active");
  // The one with the latest commit comes first.
  expect(board()).toEqual([["Warehouse", "Newsletter"], [], [], []]);
  expect(find("Newsletter", ".card").textContent).toContain("Collect ten topics");
  expect(document.activeElement!.getAttribute("aria-label")).toBe("Change status: Newsletter");

  await click("Change status: Newsletter");
  await click("Move to Done");
  // This column is closed, but counts.
  expect(board()).toEqual([["Warehouse"], [], [], []]);
  expect(document.activeElement!.textContent).toBe("Done 1");
  await click("Done", ".column-toggle");
  expect(cards("Done")).toEqual(["Newsletter"]);

  await click("Change status: Warehouse");
  await click("Open repository");
  expect(shown(".repo-head h1")).toEqual(["warehouse-api"]);
});

test("a project that cannot be saved goes back to its column", async () => {
  await open();
  await openBoard();
  let finish = (_: unknown) => {};
  intercept((name) => (name === "set_project_field" ? new Promise((_, reject) => (finish = reject)) : undefined));
  await click("Change status: Warehouse");
  await click("Move to Waiting");
  expect(board()).toEqual([[], ["Warehouse", "Newsletter"], [], []]);
  await act(async () => window.dispatchEvent(new Event("focus")));
  await wait();
  expect(cards("Waiting"), "a refresh does not undo it early").toContain("Warehouse");
  await act(async () => finish({ kind: "outdated", message: "Projects/Warehouse.md" }));
  await wait();
  expect(board()).toEqual([["Warehouse"], ["Newsletter"], [], []]);
  expect(shown(".error p")[0]).toContain("changed in the meantime");
});

test("a project can be dragged to another column", async () => {
  await open();
  await openBoard();
  all("[data-status]").forEach((column, i) => {
    column.getBoundingClientRect = () => new DOMRect(i * 100, 0, 99, 500);
  });
  const calls = intercept(() => undefined);
  const pointer = (target: EventTarget, type: string, x: number) =>
    act(async () => void target.dispatchEvent(new PointerEvent(type, { bubbles: true, button: 0, clientX: x, clientY: 50 })));
  const drag = async (name: string, from: number, to: number, end = "pointerup") => {
    await pointer(find(name, ".card"), "pointerdown", from);
    await pointer(window, "pointermove", to);
    await pointer(window, end, to);
    await wait();
  };
  await drag("Warehouse", 50, 53);
  await drag("Warehouse", 50, 90);
  await drag("Warehouse", 50, 150, "pointercancel");
  await drag("Warehouse", 50, 950);
  expect(calls("set_project_field")).toEqual([]);
  await drag("Warehouse", 50, 250);
  expect(board()).toEqual([[], ["Newsletter"], ["Warehouse"], []]);
  await drag("Newsletter", 150, 350);
  expect(shown(".column-toggle")).toEqual(["Done 1"]);
  expect(all(".card.dragged, .column.over")).toHaveLength(0);
});

test("adds a project with a repository", async () => {
  await open();
  await openBoard();
  await click("Add project");
  await selectValue(".new-project select", "~/code/storefront");
  expect(document.querySelector<HTMLInputElement>(".new-project input")!.value).toBe("storefront");
  await type(".new-project input", "Newsletter");
  await enter(".new-project input");
  expect(shown(".error p")).toEqual(["There is already a file with this name."]);
  await type(".new-project input", "Shop");
  await enter(".new-project input");
  expect(all(".new-project")).toHaveLength(0);
  expect(board()[0]).toEqual(["Warehouse", "Shop"]);
  expect(find("Shop", ".card").textContent).toContain("No next step written");
});

test("an empty folder offers the repositories, and bad files do not hide the rest", async () => {
  await open();
  const found = { projects: [] as object[], problems: [] as object[] };
  const calls = intercept((name) => (name === "read_board" ? structuredClone(found) : undefined));
  await openBoard();
  expect(all(".pick input")).toHaveLength(8);
  expect(all(".pick input:checked")).toHaveLength(0);
  expect((find("Add 0") as HTMLButtonElement).disabled).toBe(true);
  for (const name of ["infra", "docs-site"]) await act(async () => find(name, ".pick label").querySelector("input")!.click());
  const project = { version: "1", status: null, next: "", repo: "", url: "", extraHours: 0, locked: [] };
  found.projects = ["A", "B", "C", "D"].map((name) => ({ ...project, id: name, name, status: "active" }));
  found.projects.push({ ...project, id: "E", name: "E" });
  found.problems = [{ name: "Projects/Bad.md", error: { kind: "notText", message: "Projects/Bad.md" } }];
  await click("Add 2");
  expect(calls("create_project")).toEqual([
    { name: "docs-site", repo: "docs-site", status: "waiting" },
    { name: "infra", repo: "infra", status: "waiting" },
  ]);
  expect(cards("No status")).toEqual(["E"]);
  expect(find("Active", ".column h2").parentElement!.textContent).toContain("4 projects are active");
  expect(shown(".error code")).toEqual(["Projects/Bad.md"]);
});

test("the settings change the notes folder and hide the projects", async () => {
  await open();
  await openBoard();
  await click("Settings");
  expect(find("~/notes", "dialog li").textContent).toContain("Remove");
  await act(async () => find("~/notes", "dialog li").querySelector("button")!.click());
  await wait();
  expect(shown("main .blank p")).toEqual(["Where should your notes be kept?"]);
  await act(async () => find("Show Projects", "dialog label").querySelector("input")!.click());
  await wait();
  expect(shown(".inbox-button span")).toEqual(["Inbox"]);
  expect(shown("main .blank p")).toEqual(["Pick a repository on the left."]);
});

test("projects work in Turkish", async () => {
  await open("warehouse-api", "tr");
  await click("Projeler", ".inbox-button");
  expect(shown("main .blank p")).toEqual(["Notların nerede dursun?"]);
  await click("Klasör seç");
  expect(shown(".column h2")).toEqual(["Aktif 1", "Beklemede 1", "Bakımda 0", "Bitti 0"]);
  await click("Durumu değiştir: Warehouse");
  await click("Taşı: Bakımda");
  expect(cards("Bakımda")).toEqual(["Warehouse"]);
  await click("Proje ekle");
  expect(document.body.textContent).not.toMatch(/undefined|\{\w+\}/);
});

async function openProject(name = "Warehouse", language = "en") {
  await open("warehouse-api", language);
  await click(language === "en" ? "Projects" : "Projeler", ".inbox-button");
  await click(language === "en" ? "Choose folder" : "Klasör seç");
  await click(name, ".card-name");
}
const NOTE = ".note-editor textarea";
const noteText = () => document.querySelector<HTMLTextAreaElement>(NOTE)!.value;
const leave = (selector: string) =>
  act(async () => void document.querySelector(selector)!.dispatchEvent(new FocusEvent("focusout", { bubbles: true })));
const facts = () => Object.fromEntries(all(".facts > div").map((d) => [d.querySelector("dt")!.textContent, d.querySelector("dd")!.textContent]));

test("a project page shows the note and what the repository says", async () => {
  await open();
  await click("Projects", ".inbox-button");
  const calls = intercept(() => undefined);
  await click("Choose folder");
  expect([...calls("open_items"), ...calls("recent_checks"), ...calls("repo_effort")], "the board asks no server").toEqual([]);
  await click("Warehouse", ".card-name");
  expect(shown(".markdown li")).toHaveLength(2);
  expect(facts()).toMatchObject({ Branch: "main", "Files not committed": "2", "Commits not pushed": "1" });
  expect(facts()["Total time"]).toMatch(/^at least ~\d+ h$/);
  expect(facts()["Last commit"]).toContain("load stock in batches");
  expect(all(".project .rows li")).toHaveLength(10);
  const asked = calls("open_items").length;
  await refocus();
  expect(calls("open_items"), "coming back does not ask again").toHaveLength(asked);

  await click("Export reports", ".project .rows button");
  await click("Back");
  await selectValue(".project-head select", "maintenance");
  await wait();
  await click("Back");
  expect(cards("Maintenance")).toEqual(["Warehouse"]);
  // The board knows the new version of the file.
  await click("Change status: Warehouse");
  await click("Move to Done");
  expect(all(".error")).toHaveLength(0);
});

test("a note and the next step save themselves", async () => {
  await openProject();
  const calls = intercept(() => undefined);
  await click("Write", ".segmented button");
  await type(NOTE, "# New");
  await type(NOTE, "# New text");
  expect(shown("[role=status]")[0]).toBe("Saving…");
  expect(calls("hold_note").at(-1)).toMatchObject({ draft: { text: "# New text" } });
  expect(calls("save_note")).toHaveLength(0);
  await wait(1100);
  expect(calls("save_note").map((c) => c.text)).toEqual(["# New text"]);
  expect(calls("hold_note").at(-1)).toMatchObject({ draft: null });
  expect(shown("[role=status]")[0]).toBe("Saved");

  await type(NOTE, "left the field");
  await leave(NOTE);
  await wait();
  await type(".next-step input", "Call Elif: today");
  await type(NOTE, "left the page");
  await click("Back");
  expect(calls("save_note").map((c) => c.text)).toEqual(["# New text", "left the field", "left the page"]);
  expect(find("Warehouse", ".card").textContent).toContain("Call Elif: today");
  await click("Warehouse", ".card-name");
  expect(shown(".markdown")).toEqual(["left the page"]);

  await click("Write", ".segmented button");
  await type(NOTE, "went elsewhere");
  await click("storefront", ".repo");
  expect(calls("save_note").at(-1)).toMatchObject({ text: "went elsewhere" });
  expect(Object.keys(localStorage).filter((k) => k.startsWith("note:"))).toEqual([]);
});

test("a change from elsewhere never replaces what was typed", async () => {
  await openProject();
  const disk = { text: "from elsewhere", version: "x1" };
  const saved: unknown[] = [];
  let version = 1;
  intercept((name, a) => {
    if (name === "read_note") return { ...disk };
    if (name !== "save_note") return undefined;
    if (a.version !== disk.version) return refuse("outdated");
    saved.push(a.text);
    Object.assign(disk, { text: a.text, version: `x${++version}` });
    return disk.version;
  });
  // Nothing was typed, so the new text is simply shown.
  await refocus();
  expect(shown(".markdown")).toEqual(["from elsewhere"]);

  await click("Write", ".segmented button");
  await type(NOTE, "mine");
  Object.assign(disk, { text: "theirs", version: "y" });
  await wait(1100);
  expect(shown(".note p")[0]).toContain("changed elsewhere");
  expect(noteText()).toBe("mine");
  await type(NOTE, "mine and more");
  await wait(1100);
  await refocus();
  expect(saved).toEqual([]);
  await click("Save mine");
  expect(saved).toEqual(["mine and more"]);
  expect(all(".note")).toHaveLength(0);

  await type(NOTE, "mine again");
  Object.assign(disk, { text: "theirs again", version: "z" });
  await refocus();
  await click("Take the version on disk");
  expect(noteText()).toBe("theirs again");

  // Only the fields above the note changed: that is no conflict.
  await type(NOTE, "third");
  disk.version = "fields";
  await wait(1100);
  expect(saved).toEqual(["mine and more", "third"]);
  expect(all(".note, .error")).toHaveLength(0);
}, 15_000); // It waits for the pause before saving three times.

test("text that could not be saved is there at the next start", async () => {
  await openProject();
  intercept((name) => (name === "save_note" ? refuse("other", "disk full") : undefined));
  await click("Write", ".segmented button");
  await type(NOTE, "precious");
  await leave(NOTE);
  await wait();
  expect(shown(".error code")).toEqual(["disk full"]);
  expect(shown("[role=status]")[0]).toBe("Not saved");
  await click("Back");
  await click("Warehouse", ".card-name");
  expect(shown(".markdown")).toEqual(["precious"]);

  const kept = localStorage.getItem("note:~/notes:Projects/Warehouse.md")!;
  document.body.innerHTML = '<div id="root"></div>';
  vi.resetModules();
  // Another program has written since.
  localStorage.setItem("note:~/notes:Projects/Warehouse.md", JSON.stringify({ ...JSON.parse(kept), version: "older" }));
  await openProject();
  expect(noteText()).toBe("precious");
  await click("Save mine");
  await click("Read", ".segmented button");
  expect(shown(".markdown")).toEqual(["precious"]);
});

test("a next step that was also changed elsewhere is not replaced silently", async () => {
  await openProject();
  const tried: unknown[] = [];
  let refused = true;
  intercept((name, a) => {
    if (name === "set_project_field") {
      tried.push(a.value);
      return refused ? refuse("outdated") : undefined;
    }
    if (name !== "read_board") return undefined;
    const project = { id: "Projects/Warehouse.md", name: "Warehouse", version: "2", status: "active", repo: "", url: "", extraHours: 0, locked: [] };
    return { projects: [{ ...project, next: "Theirs" }], problems: [] };
  });
  await type(".next-step input", "Mine");
  await leave(".next-step input");
  await wait();
  await leave(".next-step input");
  await wait();
  expect(tried).toEqual(["Mine"]);
  expect(document.querySelector<HTMLInputElement>(".next-step input")!.value).toBe("Mine");
  refused = false;
  await click("Try again", ".error button");
  expect(tried).toEqual(["Mine", "Mine"]);
});

test("a project without a clear repository asks which one it is, and the server may fail", async () => {
  await openProject("Newsletter");
  expect(shown(".project .quiet")).toContain("This project has no repository.");
  const calls = intercept((name) => (name === "open_items" ? refuse("network", "no route") : undefined));
  await selectValue(".project .framed", "storefront");
  await wait();
  expect(calls("set_project_field")).toMatchObject([{ field: "repo", value: "storefront" }]);
  expect(facts().Branch).toBe("main");
  expect(shown(".error code")).toEqual(["no route"]);
  await click("Write", ".segmented button");
  await type(NOTE, "still works");
  await leave(NOTE);
  await wait();
  expect(calls("save_note")).toHaveLength(1);
});

test("the project page works in Turkish", async () => {
  await openProject("Warehouse", "tr");
  expect(facts()["Toplam süre"]).toMatch(/^en az ~\d+ sa$/);
  await click("Yaz", ".segmented button");
  await type(NOTE, "");
  await leave(NOTE);
  await wait();
  expect(shown("[role=status]")[0]).toBe("Kaydedildi");
  expect(document.body.textContent).not.toMatch(/undefined|\{\w+\}/);
});

test("the demo of the website opens with a filled board", async () => {
  for (const language of ["en", "tr"]) {
    document.body.innerHTML = '<div id="root"></div>';
    vi.resetModules();
    window.history.replaceState(null, "", `/?lang=${language}`);
    await act(async () => void (await import("../site/demo/main")));
    await wait();
    await click(language === "en" ? "Projects" : "Projeler", ".inbox-button");
    expect(all(".card")).toHaveLength(6);
    expect(find("Warehouse", ".card").textContent).toContain(language === "en" ? "January release" : "Ocak sürümünü");
  }
});
