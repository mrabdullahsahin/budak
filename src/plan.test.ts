import { expect, test } from "vitest";
import type { OwnCommit } from "./api";
import { messageOf, move, problem, type Row, target, toPlan, toRows } from "./plan";

// Newest first, as in the list.
const commits: OwnCommit[] = ["d", "c", "b", "a"].map((sha, i) => ({ sha, author: "x", date: i, message: `ileti ${sha}` }));
const rows = (change: Record<string, Partial<Row>> = {}) =>
  toRows(commits).map((r) => ({ ...r, ...change[r.commit.sha] }));

test("nothing changed means nothing to do", () => {
  expect(toPlan(commits, rows())).toEqual([]);
  expect(toPlan(commits, rows({ b: { message: "ileti b" } }))).toEqual([]);
});

test("old commits that stay are left out", () => {
  expect(toPlan(commits, rows({ c: { message: "yeni" } }))).toEqual([
    { sha: "c", what: "keep", message: "yeni" },
    { sha: "d", what: "keep", message: null },
  ]);
  expect(toPlan(commits, rows({ d: { what: "drop" } }))).toEqual([{ sha: "d", what: "drop", message: null }]);
  expect(toPlan(commits, move(rows(), 3, 2)).map((p) => p.sha)).toEqual(["b", "a", "c", "d"]);
});

test("joining keeps both messages unless one is typed", () => {
  const joined = rows({ c: { what: "combine" } });
  expect(target(joined, 1)).toBe(2);
  expect(messageOf(joined, 2)).toBe("ileti b\n\nileti c");
  expect(toPlan(commits, joined)).toEqual([
    { sha: "b", what: "keep", message: "ileti b\n\nileti c" },
    { sha: "c", what: "combine", message: null },
    { sha: "d", what: "keep", message: null },
  ]);
  // The one it joins has to be in the plan even if its message stays.
  const same = rows({ c: { what: "combine" }, b: { message: "ileti b" } });
  expect(toPlan(commits, same).map((p) => [p.sha, p.message])).toEqual([["b", null], ["c", null], ["d", null]]);
});

test("a dropped commit between two does not lend its message", () => {
  const some = rows({ d: { what: "combine" }, c: { what: "drop" } });
  expect(target(some, 0)).toBe(2);
  expect(messageOf(some, 2)).toBe("ileti b\n\nileti d");
});

test("says what cannot work", () => {
  expect(problem(rows())).toBeNull();
  expect(problem(rows({ a: { what: "combine" } }))).toBe("nothingBelow");
  expect(problem(rows({ a: { what: "drop" }, b: { what: "combine" } }))).toBe("nothingBelow");
  expect(problem(commits.map((commit) => ({ commit, what: "drop", message: null })))).toBe("nothingLeft");
  expect(problem(rows({ a: { message: "  " } }))).toBe("emptyMessage");
  expect(problem(toRows([{ ...commits[0]!, message: "" }]))).toBeNull();
});

test("moving stops at both ends", () => {
  const order = (r: Row[]) => r.map((x) => x.commit.sha).join("");
  expect(order(move(rows(), 0, 9))).toBe("cbad");
  expect(order(move(rows(), 3, -1))).toBe("adcb");
});
