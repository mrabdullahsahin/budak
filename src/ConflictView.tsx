import { useEffect, useMemo, useState } from "react";
import { api, type AppError, asError, type Conflict, type Progress, type Solution } from "./api";
import { both, joinSegments, lineBreak, parseConflicts } from "./conflicts";
import { useText } from "./i18n";
import { ErrorNote } from "./ui";

/** Lines of unchanged text around a conflict. */
const CONTEXT = 4;

interface Props {
  path: string;
  file: string;
  /** Null for a conflict that came from the stash. */
  progress: Progress | null;
  round: number;
  busy: boolean;
  onSolve: (id: string, solution: Solution) => void;
}

export function ConflictView({ path, file, progress, round, busy, onSolve }: Props) {
  const { t } = useText();
  const [conflict, setConflict] = useState<Conflict | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [choices, setChoices] = useState<(string | null)[]>([]);

  useEffect(() => {
    let current = true;
    api.readConflict(path, file).then(
      (next) => {
        if (!current) return;
        setError(null);
        // Choices belong to one version of the file.
        setConflict((old) => {
          if (old?.id === next.id) return old;
          const count = parseConflicts(next.text ?? "")?.filter((s) => s.kind === "conflict").length ?? 0;
          setChoices(Array.from({ length: count }, () => null));
          return next;
        });
      },
      (e: unknown) => current && setError(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [path, file, round]);

  const segments = useMemo(() => parseConflicts(conflict?.text ?? ""), [conflict]);
  if (error) return <ErrorNote error={error} />;
  if (!conflict) return null;

  // In a rebase, Git's two sides are the other way round from what people expect.
  const rebasing = progress?.operation === "rebase";
  const ours = t(rebasing ? "sideThere" : progress ? "sideMine" : "sideNow");
  const theirs = progress
    ? t(progress.operation === "revert" ? "sideBefore" : "sideOther", { name: progress.what })
    : t("stash");
  const editable = conflict.text !== null && conflict.ours && conflict.theirs;
  const open = choices.filter((c) => c === null).length;
  const choose = (n: number, text: string | null) => setChoices(choices.map((c, i) => (i === n ? text : c)));

  let n = -1;
  return (
    <>
      <header className="change-head">
        <h2>{file}</h2>
        {editable && segments && choices.length > 0 && (
          <button
            className="primary"
            disabled={busy || open > 0}
            onClick={() => onSolve(conflict.id, { kind: "text", text: joinSegments(segments, choices as string[]) })}
          >
            {open ? t("conflictsLeft", { n: open }) : t("saveSolution")}
          </button>
        )}
      </header>
      <div className="conflict-sides">
        <p>
          {t(
            !conflict.ours || !conflict.theirs
              ? "oneSideDeleted"
              : conflict.text === null
                ? "conflictNoText"
                : segments && choices.length
                  ? "conflictHelp"
                  : "conflictNoMarkers",
          )}
        </p>
        <button disabled={busy} onClick={() => onSolve(conflict.id, { kind: "ours" })}>
          {t(conflict.ours ? "takeAll" : "takeDeletion", { side: ours })}
        </button>
        <button disabled={busy} onClick={() => onSolve(conflict.id, { kind: "theirs" })}>
          {t(conflict.theirs ? "takeAll" : "takeDeletion", { side: theirs })}
        </button>
      </div>
      <div className="diff conflicts" tabIndex={0}>
        {editable && segments && choices.length > 0
          ? segments.map((s, i) => {
              if (s.kind === "same") return <Unchanged key={i} text={s.text} first={i === 0} last={i === segments.length - 1} />;
              const at = ++n;
              const choice = choices[at] ?? null;
              return (
                <section key={i} className={`conflict-block${choice === null ? "" : " solved"}`} aria-label={t("conflictN", { n: at + 1 })}>
                  <div className="conflict-pair">
                    <Side name={ours} text={s.ours} picked={choice === s.ours} onPick={() => choose(at, s.ours)} />
                    <Side name={theirs} text={s.theirs} picked={choice === s.theirs} onPick={() => choose(at, s.theirs)} />
                  </div>
                  <div className="actions">
                    <button onClick={() => choose(at, both(s.ours, s.theirs))}>{t("takeBoth")}</button>
                    {choice !== null && (
                      <button className="link" onClick={() => choose(at, null)}>
                        {t("chooseAgain")}
                      </button>
                    )}
                  </div>
                  {choice !== null && (
                    <label>
                      {t("result")}
                      <textarea
                        rows={Math.min(14, choice.split("\n").length + 1)}
                        spellCheck={false}
                        value={choice}
                        onChange={(e) => choose(at, e.target.value.replace(/\r?\n/g, lineBreak(conflict.text!)))}
                      />
                    </label>
                  )}
                </section>
              );
            })
          : conflict.text !== null && <pre>{conflict.text}</pre>}
      </div>
    </>
  );
}

function Side({ name, text, picked, onPick }: { name: string; text: string; picked: boolean; onPick: () => void }) {
  const { t } = useText();
  return (
    <div className={picked ? "side picked" : "side"}>
      <button aria-pressed={picked} onClick={onPick}>
        {t("takeSide", { side: name })}
      </button>
      <pre>{text || <span className="quiet">{t("nothingHere")}</span>}</pre>
    </div>
  );
}

/** Text both sides agree on, shortened to what is next to a conflict. */
function Unchanged({ text, first, last }: { text: string; first: boolean; last: boolean }) {
  const { t } = useText();
  const [all, setAll] = useState(false);
  const lines = text.replace(/\n$/, "").split("\n");
  const head = first ? [] : lines.slice(0, CONTEXT);
  const tail = last ? [] : lines.slice(-CONTEXT);
  const hidden = lines.length - head.length - tail.length;
  if (all || hidden < 2) return <pre>{lines.join("\n")}</pre>;
  return (
    <>
      {head.length > 0 && <pre>{head.join("\n")}</pre>}
      <button className="link more-lines" onClick={() => setAll(true)}>
        {t("linesHidden", { n: hidden })}
      </button>
      {tail.length > 0 && <pre>{tail.join("\n")}</pre>}
    </>
  );
}
