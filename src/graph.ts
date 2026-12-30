/** Lays commits out in lanes. Commits must come children-first, as `git log` prints them. */

export interface GraphInput {
  sha: string;
  parents: string[];
}

export interface GraphRow {
  lane: number;
  color: number;
  /** Lines in the upper half of the row; `joins` means it ends at this commit. */
  top: { lane: number; color: number; joins: boolean }[];
  /** Lines in the lower half of the row; `starts` means it begins at this commit. */
  bottom: { lane: number; color: number; starts: boolean }[];
  /** Number of lanes this row needs. */
  width: number;
}

interface Lane {
  waitingFor: string;
  color: number;
}

export function layout(commits: GraphInput[]): GraphRow[] {
  const lanes: (Lane | null)[] = [];
  let nextColor = 0;

  const freeLane = () => {
    const i = lanes.indexOf(null);
    return i === -1 ? lanes.length : i;
  };

  return commits.map(({ sha, parents }) => {
    let lane = lanes.findIndex((l) => l?.waitingFor === sha);
    const isTip = lane === -1;
    if (isTip) lane = freeLane();
    const color = isTip ? nextColor++ : lanes[lane]!.color;

    const top: GraphRow["top"] = [];
    lanes.forEach((l, i) => {
      if (!l) return;
      const joins = l.waitingFor === sha;
      top.push({ lane: i, color: l.color, joins });
      if (joins) lanes[i] = null;
    });

    const passing = lanes.flatMap((l, i) => (l ? [i] : []));
    const bottom: GraphRow["bottom"] = [];
    parents.forEach((parent, n) => {
      // The first parent continues this line, so a branch keeps its lane until the ancestor.
      if (n === 0) {
        lanes[lane] = { waitingFor: parent, color };
        bottom.push({ lane, color, starts: true });
        return;
      }
      let target = lanes.findIndex((l) => l?.waitingFor === parent);
      if (target === -1) {
        target = freeLane();
        lanes[target] = { waitingFor: parent, color: nextColor++ };
      }
      bottom.push({ lane: target, color: lanes[target]!.color, starts: true });
    });
    for (const i of passing) bottom.push({ lane: i, color: lanes[i]!.color, starts: false });

    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    const width = 1 + Math.max(lane, ...top.map((t) => t.lane), ...bottom.map((b) => b.lane));
    return { lane, color, top, bottom, width };
  });
}
