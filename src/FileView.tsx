import { useCallback, useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Blame, type FileVersion } from "./api";
import { DiffView } from "./History";
import { ago, useText } from "./i18n";
import { ErrorNote } from "./ui";

const PAGE = 200;
const MAX_LINES = 8000;

interface Props {
  path: string;
  file: string;
  onBack: () => void;
}

export function FileView({ path, file, onBack }: Props) {
  const { t, language } = useText();
  const [tab, setTab] = useState<"versions" | "blame">("versions");
  const [versions, setVersions] = useState<FileVersion[] | null>(null);
  const [complete, setComplete] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  const alive = useRef(0);

  const load = useCallback(
    async (skip: number) => {
      const id = ++alive.current;
      try {
        const found = await api.fileVersions(path, file, skip, PAGE);
        if (id !== alive.current) return;
        setVersions((old) => (skip ? [...(old ?? []), ...found] : found));
        setComplete(found.length < PAGE);
      } catch (e) {
        if (id === alive.current) setError(asError(e));
      }
    },
    [path, file],
  );
  useEffect(() => {
    void load(0);
    return () => {
      alive.current++;
    };
  }, [load]);

  const version = versions?.find((v) => v.commit.sha === picked) ?? versions?.[0];
  return (
    <div className="pull">
      <header className="pull-head">
        <div className="bar">
          <button onClick={onBack}>{t("backPlain")}</button>
        </div>
        <h2>{file}</h2>
        <div className="tabs" role="tablist">
          <button role="tab" aria-selected={tab === "versions"} onClick={() => setTab("versions")}>
            {t("versions")}
          </button>
          <button role="tab" aria-selected={tab === "blame"} onClick={() => setTab("blame")}>
            {t("blame")}
          </button>
        </div>
      </header>
      {error && <ErrorNote error={error} />}
      {tab === "blame" ? (
        <BlameView
          path={path}
          file={file}
          onCommit={(sha) => {
            setPicked(sha);
            setTab("versions");
          }}
        />
      ) : (
        <div className="detail-body">
          <ul className="files versions">
            {versions?.map((v) => (
              <li key={v.commit.sha}>
                <button aria-pressed={v === version} onClick={() => setPicked(v.commit.sha)}>
                  <span className="grow">
                    {v.commit.subject}
                    <span className="item-project">
                      {v.commit.author}, {ago(v.commit.date, language)}
                      {v.oldPath && `, ${v.oldPath} → ${v.path}`}
                    </span>
                  </span>
                </button>
              </li>
            ))}
            {versions && !complete && (
              <li>
                <button onClick={() => void load(versions.length)}>{t("loadMore")}</button>
              </li>
            )}
          </ul>
          {version ? (
            <DiffView
              key={version.commit.sha}
              path={path}
              file={{ path: version.path, oldPath: version.oldPath, sha: version.commit.sha, added: null, removed: null }}
            />
          ) : (
            <p className="quiet pad">{t(versions ? "noVersions" : "loading")}</p>
          )}
        </div>
      )}
    </div>
  );
}

function BlameView({ path, file, onCommit }: { path: string; file: string; onCommit: (sha: string) => void }) {
  const { t, language } = useText();
  const [blame, setBlame] = useState<Blame | null>(null);
  const [error, setError] = useState<AppError | null>(null);
  useEffect(() => {
    let current = true;
    api.blame(path, file).then(
      (b) => current && setBlame(b),
      (e: unknown) => current && setError(asError(e)),
    );
    return () => {
      current = false;
    };
  }, [path, file]);
  if (error) return <ErrorNote error={error} />;
  if (!blame) return <p className="quiet pad">{t("loading")}</p>;
  return (
    <div className="diff blame" tabIndex={0}>
      {blame.lines.slice(0, MAX_LINES).map((l, i) => {
        const starts = l.commit !== blame.lines[i - 1]?.commit;
        const c = blame.commits[l.commit]!;
        return (
          <div key={i} className={`code-line${starts ? " blame-start" : ""}`}>
            {!starts ? (
              <span className="blame-who" />
            ) : c.sha ? (
              <button className="blame-who" title={c.subject} onClick={() => onCommit(c.sha!)}>
                <span>{c.subject}</span>
                <span className="quiet">
                  {c.author}, {ago(c.date, language)}
                </span>
              </button>
            ) : (
              <span className="blame-who quiet">{t("notCommitted")}</span>
            )}
            <span className="gutter">
              <span />
              <span>{i + 1}</span>
            </span>
            <pre>{l.text}</pre>
          </div>
        );
      })}
      {blame.lines.length > MAX_LINES && <p className="quiet pad">{t("truncated")}</p>}
    </div>
  );
}
