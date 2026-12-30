import { expect, test } from "vitest";
import api from "./api.ts?raw";
import branches from "./Branches.tsx?raw";
import { branchName, sortBranches } from "./Branches";
import type { Branch } from "./api";
import demo from "../site/demo/main.ts?raw";
import errors from "../src-tauri/src/error.rs?raw";
import rust from "../src-tauri/src/main.rs?raw";
import texts from "./i18n.ts?raw";

const names = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].map((m) => m[1]!).sort();

test("the interface, the app and the demo know the same commands", () => {
  const used = names(api, /invoke<[^(]*>\(\s*"(\w+)"/g);
  expect(used.length).toBeGreaterThan(30);
  expect(names(rust, /commands::(\w+),/g)).toEqual(used);
  expect(names(demo, /^  (\w+): (?:\(|\w+ =>)/gm).filter((n) => used.includes(n))).toEqual(used);
});

test("every kind of error has a text", () => {
  const body = errors.slice(errors.indexOf("pub enum Kind {"), errors.indexOf("pub type Result"));
  for (const kind of names(body, /^    ([A-Z]\w+),$/gm)) {
    const key = `err_${kind[0]!.toLowerCase()}${kind.slice(1)}:`;
    expect(texts.split(key), key).toHaveLength(3); // once in each language
  }
  expect(branches).toContain('"overwrite"');
});

test("spaces in a new branch name become dashes", () => {
  expect(branchName("  yeni  giriş ekranı ")).toBe("yeni-giriş-ekranı");
});

test("a followed remote branch is not listed twice", () => {
  const branch = (name: string, upstream: string | null = null): Branch => ({
    name, upstream, remote: name.startsWith("origin/"), current: false, elsewhere: false, gone: false, ahead: 0, behind: 0, date: 0,
  });
  const all = [branch("main", "origin/main"), branch("eski", "origin/x"), branch("origin/main"), branch("origin/yeni"), branch("origin/x")];
  const list = (query: string) => {
    const { local, remote } = sortBranches(all, query);
    return [local.map((b) => b.name), remote.map((b) => b.name)];
  };
  expect(list("")).toEqual([["main", "eski"], ["origin/yeni"]]);
  expect(list("orig yen")).toEqual([[], ["origin/yeni"]]);
});
