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
  await click("Undo");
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
  await click("Undo");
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
  expect(all(".commit svg"), "no graph with gaps").toHaveLength(0);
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
  expect(all(".commit svg")).toHaveLength(everything);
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

test("every screen works in Turkish", async () => {
  await open("warehouse-api", "tr");
  expect(document.documentElement.lang).toBe("tr");
  await click("Stash'le");
  await click("Vazgeç");
  await click("Dallar", ".branch");
  await click("Kapat");
  for (const tab of ["Geçmiş", "Issue'lar", "Merge request'ler", "Değişiklikler"]) await click(tab, "[role=tab]");
  await click("Ayarlar");
  await click("Kapat", "dialog button");
  expect(document.body.textContent).not.toMatch(/undefined|\{\w+\}/);
});
