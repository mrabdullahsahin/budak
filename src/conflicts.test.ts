import { expect, test } from "vitest";
import { both, joinSegments, parseConflicts } from "./conflicts";

const text = "a\n<<<<<<< HEAD\nbizim\n=======\nonların\n>>>>>>> dal\nb\n";

test("splits a file and joins it again", () => {
  const parts = parseConflicts(text)!;
  expect(parts).toEqual([
    { kind: "same", text: "a\n" },
    { kind: "conflict", ours: "bizim\n", theirs: "onların\n", base: null },
    { kind: "same", text: "b\n" },
  ]);
  expect(joinSegments(parts, ["bizim\n"])).toBe("a\nbizim\nb\n");
  expect(joinSegments(parts, [""])).toBe("a\nb\n");
});

test("knows the style that also shows the original", () => {
  const parts = parseConflicts("<<<<<<< HEAD\nx\n||||||| abc123\neski\n=======\ny\n>>>>>>> dal\n");
  expect(parts).toEqual([{ kind: "conflict", ours: "x\n", theirs: "y\n", base: "eski\n" }]);
});

test("keeps line endings and a missing last line break", () => {
  const parts = parseConflicts("1\r\n<<<<<<< HEAD\r\nx\r\n=======\r\n>>>>>>> dal\r\nson")!;
  expect(joinSegments(parts, ["x\r\n"])).toBe("1\r\nx\r\nson");
  expect(parts[1]).toMatchObject({ ours: "x\r\n", theirs: "" });
});

test("text that only looks like a marker is left alone", () => {
  const doc = "Başlık\n=======\n||||||| tablo\n<<<<<<<yakın\n";
  expect(parseConflicts(doc)).toEqual([{ kind: "same", text: doc }]);
  expect(parseConflicts("")).toEqual([]);
});

test("half removed markers are not guessed at", () => {
  for (const broken of [
    "<<<<<<< HEAD\nx\n",
    "<<<<<<< HEAD\nx\n>>>>>>> dal\n",
    "<<<<<<< HEAD\n<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> dal\n",
    ">>>>>>> dal\n",
  ]) expect(parseConflicts(broken), broken).toBeNull();
});

test("any file comes back unchanged when its own sides are put back", () => {
  // The last line of a conflict can lack a line break only at the end of the file.
  const pieces = ["a\n", "\n", "uzun bir satır\n", "çğü\r\n", "= = =\n"];
  let seed = 7;
  const pick = (n: number) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
  for (let round = 0; round < 300; round++) {
    const some = () => Array.from({ length: pick(4) }, () => pieces[pick(pieces.length)]).join("");
    let marked = "";
    let ours = "";
    const choices: string[] = [];
    for (let i = 0; i < 5; i++) {
      const [same, x, y] = [some(), some(), some()];
      marked += `${same}<<<<<<< HEAD\n${x}=======\n${y}>>>>>>> dal\n`;
      ours += same + x;
      choices.push(x);
    }
    expect(joinSegments(parseConflicts(marked)!, choices)).toBe(ours);
  }
});

test("a side with a line like a marker is not split in the wrong place", () => {
  expect(parseConflicts("<<<<<<< HEAD\nBaşlık\n=======\nmetin\n=======\nonların\n>>>>>>> dal\n")).toBeNull();
});

test("a result without a last line break does not join two lines", () => {
  expect(joinSegments(parseConflicts(text)!, ["yeni"])).toBe("a\nyeni\nb\n");
  expect(joinSegments(parseConflicts(text.replace(/\n/g, "\r\n"))!, ["yeni"])).toBe("a\r\nyeni\r\nb\r\n");
  expect(joinSegments(parseConflicts("<<<<<<< HEAD\nx\n=======\ny\n>>>>>>> dal\n")!, ["son"])).toBe("son");
});

test("both sides stay on lines of their own", () => {
  expect(both("a", "b\n")).toBe("a\nb\n");
  expect(both("a\n", "b\n")).toBe("a\nb\n");
  expect(both("", "b")).toBe("b");
});
