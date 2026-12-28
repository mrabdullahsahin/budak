export interface PatchLine {
  /** `@` starts a part, `\` is Git's remark about a missing newline at the end. */
  sign: "@" | "+" | "-" | " " | "\\";
  text: string;
  /** Line numbers in the old and the new file. */
  old: number | null;
  new: number | null;
}

/** Splits a unified diff, starting at its first part, and numbers its lines. */
export function parsePatch(patch: string): PatchLine[] {
  const lines: PatchLine[] = [];
  let before = 0;
  let after = 0;
  for (const line of patch.replace(/\n$/, "").split("\n")) {
    const start = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(line);
    if (start) {
      before = Number(start[1]);
      after = Number(start[2]);
      lines.push({ sign: "@", text: line, old: null, new: null });
    } else if (!lines.length) {
      continue; // file headers
    } else if (line[0] === "+") {
      lines.push({ sign: "+", text: line.slice(1), old: null, new: after++ });
    } else if (line[0] === "-") {
      lines.push({ sign: "-", text: line.slice(1), old: before++, new: null });
    } else if (line[0] === "\\") {
      lines.push({ sign: "\\", text: line, old: null, new: null });
    } else {
      // Some servers cut the space from empty lines.
      lines.push({ sign: " ", text: line.slice(1), old: before++, new: after++ });
    }
  }
  return lines;
}
