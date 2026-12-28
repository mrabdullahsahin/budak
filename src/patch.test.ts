import { expect, test } from "vitest";
import { parsePatch } from "./patch";

const short = (patch: string) => parsePatch(patch).map((l) => `${l.old ?? "·"} ${l.new ?? "·"} ${l.sign}${l.sign === "@" ? "" : l.text}`);

test("numbers the lines of both sides", () => {
  expect(short("@@ -3,3 +3,4 @@ def x():\n a\n-b\n+c\n+d\n e\n@@ -20 +21 @@\n-x\n+y\n\\ No newline at end of file\n")).toEqual([
    "· · @", "3 3  a", "4 · -b", "· 4 +c", "· 5 +d", "5 6  e", "· · @", "20 · -x", "· 21 +y", "· · \\\\ No newline at end of file",
  ]);
});

test("new and deleted files start at line 1", () => {
  expect(short("@@ -0,0 +1,2 @@\n+a\n+b")).toEqual(["· · @", "· 1 +a", "· 2 +b"]);
  expect(short("@@ -1,2 +0,0 @@\n-a\n-b")).toEqual(["· · @", "1 · -a", "2 · -b"]);
});

test("content that looks like a header is content", () => {
  expect(short("diff --git a b\n--- a\n+++ b\n@@ -1,2 +1,2 @@\n--- x\n+++ y\n\n")).toEqual(["· · @", "1 · --- x", "· 1 +++ y", "2 2  "]);
});

test("nothing to show", () => {
  expect(parsePatch("")).toEqual([]);
  expect(parsePatch("Binary files differ")).toEqual([]);
});
