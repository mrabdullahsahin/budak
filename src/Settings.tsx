import { useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Config, type ForgeKind } from "./api";
import { type Language, languages, useText } from "./i18n";
import { ErrorNote, Icon, WebLink } from "./ui";

interface Props {
  config: Config;
  /** Host to prefill when opened from a repository without an account. */
  host: string | null;
  onChange: (config: Config) => void;
  onAddFolder: () => void;
  onClose: () => void;
}

export function Settings({ config, host, onChange, onAddFolder, onClose }: Props) {
  const { t, language } = useText();
  const dialog = useRef<HTMLDialogElement>(null);
  const [error, setError] = useState<AppError | null>(null);
  const [adding, setAdding] = useState(host !== null);
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    dialog.current?.showModal();
    // Otherwise the browser highlights the first button.
    heading.current?.focus();
  }, []);

  const apply = (change: Promise<Config>) => {
    setError(null);
    change.then(onChange).catch((e: unknown) => setError(asError(e)));
  };

  return (
    <dialog ref={dialog} onClose={onClose} aria-label={t("settings")}>
      <header>
        <h1 ref={heading} tabIndex={-1}>
          {t("settings")}
        </h1>
        <button className="plain-icon" onClick={() => dialog.current?.close()} aria-label={t("close")} title={t("close")}>
          <Icon name="close" />
        </button>
      </header>
      {error && <ErrorNote error={error} />}

      <section>
        <div className="bar">
          <h2>{t("folders")}</h2>
          <button onClick={onAddFolder}>{t("addFolder")}</button>
        </div>
        <ul className="plain">
          {config.folders.map((f) => (
            <li key={f}>
              <span className="grow">{f}</span>
              <button className="link" onClick={() => apply(api.removeFolder(f))}>
                {t("remove")}
              </button>
            </li>
          ))}
        </ul>
      </section>

      <section>
        <div className="bar">
          <h2>{t("accounts")}</h2>
          {!adding && <button onClick={() => setAdding(true)}>{t("addAccount")}</button>}
        </div>
        {!config.accounts.length && !adding && <p className="quiet">{t("noAccounts")}</p>}
        <ul className="plain">
          {config.accounts.map((a) => (
            <li key={a.id}>
              <span className="grow">
                <strong>{a.login}</strong> <span className="quiet">{a.baseUrl.replace(/^https:\/\//, "")}</span>
              </span>
              <button className="link" onClick={() => apply(api.removeAccount(a.id))}>
                {t("remove")}
              </button>
            </li>
          ))}
        </ul>
        {adding && (
          <AccountForm
            host={host}
            onCancel={() => setAdding(false)}
            onAdded={(next) => {
              setAdding(false);
              onChange(next);
            }}
          />
        )}
      </section>

      <section>
        <div className="bar">
          <h2>{t("projects")}</h2>
          <button onClick={() => apply(api.pickNotesFolder().then((c) => c ?? config))}>
            {t(config.notesFolder === null ? "chooseFolder" : "changeFolder")}
          </button>
        </div>
        {config.notesFolder !== null && (
          <ul className="plain">
            <li>
              <span className="grow">{config.notesFolder}</span>
              <button className="link" title={t("filesStay")} onClick={() => apply(api.forgetNotesFolder())}>
                {t("remove")}
              </button>
            </li>
          </ul>
        )}
        <label className="check">
          <input type="checkbox" checked={config.showProjects} onChange={(e) => apply(api.setShowProjects(e.target.checked))} />
          {t("showProjects")}
        </label>
      </section>

      <section>
        <label className="check">
          <input
            type="checkbox"
            checked={config.checkUpdates}
            onChange={(e) => apply(api.setCheckUpdates(e.target.checked))}
          />
          {t("checkUpdates")}
        </label>
        <p className="quiet check-help">{t("checkUpdatesHelp")}</p>
      </section>

      <section className="bar">
        <h2>{t("language")}</h2>
        <div className="segmented" role="group" aria-label={t("language")}>
        {(Object.keys(languages) as Language[]).map((l) => (
          <button key={l} lang={l} aria-pressed={l === language} onClick={() => apply(api.setLanguage(l))}>
            {languages[l]}
          </button>
        ))}
        </div>
      </section>
    </dialog>
  );
}

/** Fills in the form, so nobody has to look for the right boxes. */
const TOKEN = "name=Budak&issues=write&pull_requests=write&contents=write&actions=read&statuses=read";
const DEFAULTS: Record<ForgeKind, string> = { github: "https://github.com", gitlab: "https://gitlab.com" };

interface FormProps {
  host: string | null;
  onCancel: () => void;
  onAdded: (config: Config) => void;
}

function AccountForm({ host, onCancel, onAdded }: FormProps) {
  const { t } = useText();
  const [kind, setKind] = useState<ForgeKind>(host && host !== "github.com" ? "gitlab" : "github");
  const [server, setServer] = useState(host ? `https://${host}` : DEFAULTS.github);
  const [token, setToken] = useState("");
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState<AppError | null>(null);

  const choose = (next: ForgeKind) => {
    setKind(next);
    if (Object.values(DEFAULTS).includes(server)) setServer(DEFAULTS[next]);
  };

  const submit = async (e: React.FormEvent) => {
    e.preventDefault();
    setSaving(true);
    setError(null);
    try {
      onAdded(await api.addAccount(kind, server, token));
    } catch (e) {
      setError(asError(e));
      setSaving(false);
    }
  };

  const base = (server.includes("://") ? server : `https://${server}`).trim().replace(/\/+$/, "");
  const tokenPage =
    kind === "gitlab"
      ? `${base}/-/user_settings/personal_access_tokens?name=Budak&scopes=api`
      : `${base}/settings/personal-access-tokens/new?${TOKEN}`;

  return (
    <form className="form" onSubmit={(e) => void submit(e)}>
      <div className="segmented" role="group" aria-label={t("service")}>
        <button type="button" aria-pressed={kind === "github"} onClick={() => choose("github")}>
          GitHub
        </button>
        <button type="button" aria-pressed={kind === "gitlab"} onClick={() => choose("gitlab")}>
          GitLab
        </button>
      </div>
      <label>
        {t("server")}
        <input required spellCheck={false} value={server} onChange={(e) => setServer(e.target.value)} />
        <small>{t("serverHelp")}</small>
      </label>
      {server.trim().startsWith("http://") && <p className="warning">{t("httpWarning")}</p>}
      <label>
        {t("token")}
        <input
          required
          type="password"
          autoComplete="off"
          value={token}
          onChange={(e) => setToken(e.target.value)}
        />
        <small>
          {t(kind === "github" ? "tokenHelpGithub" : "tokenHelpGitlab")} {t("tokenStored")}
        </small>
      </label>
      {error && <ErrorNote error={error} />}
      <div className="actions">
        <WebLink url={tokenPage}>{t("createToken")}</WebLink>
        <span className="grow" />
        <button type="button" onClick={onCancel}>
          {t("cancel")}
        </button>
        <button className="primary" disabled={saving || !token.trim()}>
          {t(saving ? "connecting" : "add")}
        </button>
      </div>
    </form>
  );
}
