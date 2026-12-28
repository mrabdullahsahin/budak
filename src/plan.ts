import type { OwnCommit, PlanStep } from "./api";

/** A commit in the editor. The list runs like the history: newest first. */
export interface Row {
  commit: OwnCommit;
  /** `combine` joins it with the next one below that is kept. */
  what: PlanStep["what"];
  /** What the user typed; null leaves the message alone. */
  message: string | null;
}

export const toRows = (commits: OwnCommit[]): Row[] => commits.map((commit) => ({ commit, what: "keep", message: null }));

export function move(rows: Row[], from: number, to: number): Row[] {
  const next = [...rows];
  const [row] = next.splice(from, 1);
  next.splice(Math.max(0, Math.min(to, next.length)), 0, row!);
  return next;
}

/** The row a combined one becomes part of. */
export function target(rows: Row[], at: number): number | null {
  for (let i = at + 1; i < rows.length; i++) if (rows[i]!.what === "keep") return i;
  return null;
}

/** The message a kept commit ends up with: its own, or all of the group unless one was typed. */
export function messageOf(rows: Row[], at: number): string {
  const row = rows[at]!;
  if (row.message !== null) return row.message;
  const parts = [row.commit.message];
  for (let i = at - 1; i >= 0 && rows[i]!.what !== "keep"; i--) {
    if (rows[i]!.what === "combine") parts.push(rows[i]!.commit.message);
  }
  return parts.join("\n\n");
}

export type Problem = "nothingLeft" | "nothingBelow" | "emptyMessage";

export function problem(rows: Row[]): Problem | null {
  if (!rows.some((r) => r.what === "keep")) return "nothingLeft";
  if (rows.some((r, i) => r.what === "combine" && target(rows, i) === null)) return "nothingBelow";
  // One that never had a message may stay that way.
  if (rows.some((r) => r.what === "keep" && r.message !== null && !r.message.trim())) return "emptyMessage";
  return null;
}

/**
 * What Git has to do, oldest first. Commits at the old end that stay as they are are left out,
 * so their ids do not change. Empty if nothing would change.
 */
export function toPlan(original: OwnCommit[], rows: Row[]): PlanStep[] {
  let end = rows.length;
  while (end > 0) {
    const at = end - 1;
    const row = rows[at]!;
    const untouched =
      row.commit.sha === original[at]?.sha && row.what === "keep" && messageOf(rows, at) === row.commit.message;
    // Something above may still join this one, even without changing its message.
    const joined = rows.some((r, i) => r.what === "combine" && target(rows, i) === at);
    if (!untouched || joined) break;
    end--;
  }
  return rows
    .slice(0, end)
    .map((row, i): PlanStep => {
      const message = row.what === "keep" ? messageOf(rows, i) : null;
      return { sha: row.commit.sha, what: row.what, message: message === row.commit.message ? null : message };
    })
    .reverse();
}
