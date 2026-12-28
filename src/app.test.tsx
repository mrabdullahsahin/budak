// @vitest-environment happy-dom
//
// Runs the whole interface against the sample data of the website's demo, so a broken screen,
// a missing translation or a command the demo does not know is found here.
import { act } from "react";
import { afterEach, beforeEach, expect, test, vi } from "vitest";

declare global {
  var IS_REACT_ACT_ENVIRONMENT: boolean;
  interface Window {
    __TAURI_INTERNALS__: { invoke: (name: string, args: unknown, options?: unknown) => Promise<unknown> };
  }
}

const errors: unknown[] = [];

beforeEach(async () => {
  globalThis.IS_REACT_ACT_ENVIRONMENT = true;
  errors.length = 0;
  vi.spyOn(console, "error").mockImplementation((...args) => void errors.push(args));
  vi.resetModules(); // the demo keeps its state in modules
  localStorage.clear();
  document.body.innerHTML = '<div id="root"></div>';
});

afterEach(() => {
  expect(errors).toEqual([]);
  vi.restoreAllMocks();
});

const wait = (ms = 30) => act(() => new Promise((done) => setTimeout(done, ms)));

async function open(repo = "warehouse-api", language = "en") {
  window.history.replaceState(null, "", `/?lang=${language}`);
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
  await wait(750);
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
  await wait(350);
  expect(all(".commit")).toHaveLength(1);
  expect(all(".commit > svg"), "no graph with gaps").toHaveLength(0);
  await type(".search input", "nothing like this");
  await wait(350);
  expect(shown(".history > p")).toEqual(["No commit matches."]);
  await type(".search input", "reports.py");
  const select = document.querySelector<HTMLSelectElement>(".search select")!;
  await act(async () => {
    select.value = "file";
    select.dispatchEvent(new Event("change", { bubbles: true }));
  });
  await wait(350);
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
  await wait(350);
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
