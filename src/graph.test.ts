import { expect, test } from "vitest";
import { layout } from "./graph";

const c = (sha: string, ...parents: string[]) => ({ sha, parents });

test("a straight history stays in one lane", () => {
  const rows = layout([c("c", "b"), c("b", "a"), c("a")]);
  expect(rows.map((r) => r.lane)).toEqual([0, 0, 0]);
  expect(new Set(rows.map((r) => r.color)).size).toBe(1);
  expect(rows[0]!.top).toEqual([]);
  expect(rows[2]!.bottom).toEqual([]);
});

test("a merge opens a lane that closes at the common ancestor", () => {
  const rows = layout([c("m", "x", "y"), c("y", "a"), c("x", "a"), c("a")]);
  expect(rows.map((r) => r.lane)).toEqual([0, 1, 0, 0]);
  expect(rows[0]!.bottom).toHaveLength(2);
  // Both lines end at the ancestor.
  expect(rows[3]!.top.filter((t) => t.joins).length).toBeGreaterThan(0);
  expect(rows[3]!.bottom).toEqual([]);
});

test("lines connect between neighbouring rows", () => {
  const rows = layout([
    c("f", "d"), c("e", "c", "b"), c("d", "c"), c("c", "a"), c("b", "a"), c("a"), c("orphan"),
  ]);
  for (let i = 1; i < rows.length; i++) {
    const below = [...new Set(rows[i - 1]!.bottom.map((l) => l.lane))].sort();
    const above = rows[i]!.top.map((l) => l.lane).sort();
    expect(above).toEqual(below);
  }
});

test("a freed lane is reused", () => {
  const rows = layout([c("t1"), c("t2"), c("t3")]);
  expect(rows.map((r) => r.lane)).toEqual([0, 0, 0]);
});
