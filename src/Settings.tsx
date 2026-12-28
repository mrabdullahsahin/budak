import { useEffect, useRef, useState } from "react";
import { api, type AppError, asError, type Config, type ForgeKind } from "./api";
import { type Language, languages, useText } from "./i18n";
import { ErrorNote, WebLink } from "./ui";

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
  useEffect(() => dialog.current?.showModal(), []);

  const apply = (change: Promise<Config>) => {
    setError(null);
    change.then(onChange).catch((e: unknown) => setError(asError(e)));
  };

  return (
    <dialog ref={dialog} onClose={onClose} aria-label={t("settings")}>
      <header className="bar">
        <h1>{t("settings")}</h1>
        <button onClick={() => dialog.current?.close()}>{t("done")}</button>
      </header>
      {error && <ErrorNote error={error} />}

      <h2>{t("folders")}</h2>
      <ul className="plain">
        {config.folders.map((f) => (
          <li key={f}>
            <span className="grow">{f}</span>
            <button onClick={() => apply(api.removeFolder(f))}>{t("remove")}</button>
          </li>
        ))}
      </ul>
      <button onClick={onAddFolder}>{t("addFolder")}</button>

      <h2>{t("accounts")}</h2>
      <ul className="plain">
        {config.accounts.map((a) => (
          <li key={a.id}>
            <span className="grow">
              {a.login} <span className="quiet">{a.baseUrl.replace(/^https:\/\//, "")}</span>
            </span>
            <button onClick={() => apply(api.removeAccount(a.id))}>{t("remove")}</button>
          </li>
        ))}
      </ul>
      <AccountForm key={config.accounts.length} host={host} onAdded={onChange} />

      <h2>{t("language")}</h2>
      <div className="segmented" role="group">
        {(Object.keys(languages) as Language[]).map((l) => (
          <button key={l} lang={l} aria-pressed={l === language} onClick={() => apply(api.setLanguage(l))}>
            {languages[l]}
          </button>
        ))}
      </div>
    </dialog>
  );
}

const DEFAULTS: Record<ForgeKind, string> = { github: "https://github.com", gitlab: "https://gitlab.com" };

function AccountForm({ host, onAdded }: { host: string | null; onAdded: (config: Config) => void }) {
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
      setToken("");
    } catch (e) {
      setError(asError(e));
    }
    setSaving(false);
  };

  const base = (server.includes("://") ? server : `https://${server}`).trim().replace(/\/+$/, "");
  const tokenPage =
    kind === "gitlab"
      ? `${base}/-/user_settings/personal_access_tokens?name=Budak&scopes=api`
      : `${base}/settings/personal-access-tokens/new`;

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
        <button className="primary" disabled={saving || !token.trim()}>
          {t(saving ? "connecting" : "add")}
        </button>
      </div>
    </form>
  );
}
