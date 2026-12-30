export type Segment =
  | { kind: "same"; text: string }
  /** `base` is what both sides started from, if Git was told to write it. */
  | { kind: "conflict"; ours: string; theirs: string; base: string | null };

const START = /^<{7}( |\r?\n|$)/;
const BASE = /^\|{7}( |\r?\n|$)/;
const MIDDLE = /^={7}(\r?\n|$)/;
const END = /^>{7}( |\r?\n|$)/;

/**
 * Splits a file with Git's conflict markers. Joining the parts with a choice for each conflict
 * gives the solved file; nothing else is changed, not even line endings. Null if the markers do
 * not form pairs, for example after someone deleted one of them by hand.
 */
export function parseConflicts(text: string): Segment[] | null {
  const segments: Segment[] = [];
  let same = "";
  let open: { ours: string; theirs: string; base: string | null; part: "ours" | "base" | "theirs" } | null = null;
  for (const line of text.match(/[^\n]*\n|[^\n]+$/g) ?? []) {
    if (!open) {
      if (START.test(line)) {
        if (same) segments.push({ kind: "same", text: same });
        same = "";
        open = { ours: "", theirs: "", base: null, part: "ours" };
      } else if (END.test(line)) return null;
      else same += line;
    } else if (START.test(line)) return null;
    else if (open.part === "ours" && BASE.test(line)) {
      open.part = "base";
      open.base = "";
    } else if (open.part !== "theirs" && MIDDLE.test(line)) open.part = "theirs";
    else if (END.test(line)) {
      if (open.part !== "theirs") return null;
      segments.push({ kind: "conflict", ours: open.ours, theirs: open.theirs, base: open.base });
      open = null;
    } else if (open.part === "theirs" && (MIDDLE.test(line) || BASE.test(line))) {
      // A line of the text itself looks like a marker, so nobody can tell where a side ends.
      return null;
    } else if (open.part === "base") open.base += line;
    else open[open.part] += line;
  }
  if (open) return null;
  if (same) segments.push({ kind: "same", text: same });
  return segments;
}

/** `choices` has one text for each conflict, in order. */
export function joinSegments(segments: Segment[], choices: string[]): string {
  let n = 0;
  const parts = segments.map((s) => (s.kind === "same" ? s.text : choices[n++]!));
  // Someone who removes the last line break does not want to join two lines.
  return parts.reduceRight((after, p) => (p && after && !p.endsWith("\n") ? p + lineBreak(after) : p) + after, "");
}

/** What ends the lines of a text. Text fields only know "\n". */
export const lineBreak = (text: string) => (/\r\n/.test(text) ? "\r\n" : "\n");

/** Both versions, each on its own lines even if the file ends without a line break. */
export function both(first: string, second: string): string {
  return first && second && !first.endsWith("\n") ? `${first}\n${second}` : first + second;
}
