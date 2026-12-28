import { createContext, useContext } from "react";

const en = {
  repositories: "Repositories",
  filter: "Filter repositories",
  settings: "Settings",
  refresh: "Refresh",
  sort: "Sort",
  sortRecent: "Latest first",
  sortName: "By name",
  sortChanged: "Changed first",
  addAccount: "Add account",
  close: "Close",
  noAccounts: "Add GitHub or GitLab to see issues and requests. The commit graph works without an account.",
  noFolders: "Add the folder that holds your projects and Budak lists every repository inside it.",
  addFolder: "Add folder",
  noRepos: "No Git repositories in these folders.",
  noMatch: "Nothing matches the filter.",
  pickRepo: "Pick a repository on the left.",
  history: "History",
  issues: "Issues",
  pulls: "Pull requests",
  mergeRequests: "Merge requests",
  fetch: "Fetch",
  fetching: "Fetching…",
  detached: "detached HEAD",
  noCommits: "No commits yet.",
  changedFiles: "{n} uncommitted",
  conflicts: "{n} conflicted",
  loading: "Loading…",
  loadMore: "Load more",
  retry: "Try again",
  open: "Open",
  closed: "Closed",
  merged: "Merged",
  draft: "Draft",
  newIssue: "New issue",
  title: "Title",
  description: "Description",
  create: "Create issue",
  cancel: "Cancel",
  back: "Back to list",
  closeIssue: "Close issue",
  reopenIssue: "Reopen issue",
  comment: "Comment",
  writeComment: "Write a comment",
  noDescription: "No description.",
  openInBrowser: "Open in browser",
  noIssuesOpen: "No open issues.",
  noIssuesClosed: "No closed issues.",
  noPulls: "Nothing here.",
  noRemote: "This repository has no GitHub or GitLab remote, so there are no issues to show.",
  noAccount: "Connect an account for {host} to see its issues and requests.",
  connect: "Connect account",
  folders: "Folders",
  accounts: "Accounts",
  language: "Language",
  remove: "Remove",
  done: "Done",
  service: "Service",
  server: "Server address",
  serverHelp: "Change this if your company runs its own server.",
  token: "Access token",
  tokenHelpGithub: "Fine-grained token with read and write access to Issues, and read access to Pull requests.",
  tokenHelpGitlab: "Personal access token with the api scope.",
  createToken: "Create a token",
  tokenStored: "The token is kept in your system's password store and sent only to this server.",
  httpWarning: "This address is not encrypted. Anyone on the network can read the token.",
  add: "Connect",
  connecting: "Connecting…",
  binary: "binary",
  noTextDiff: "No text changes to show.",
  truncated: "This diff is very large; only the beginning is shown.",
  merge: "merge",
  notInApp: "Budak runs in its own window, not in the browser. Look for the window that make dev opened.",
  err_git: "Git reported an error.",
  err_gitMissing: "Git is not installed, or Budak cannot find it.",
  err_unauthorized: "The server rejected the token. It may be wrong or expired.",
  err_forbidden: "The token does not have permission for this.",
  err_notFound: "Not found. The token may not have access to this project.",
  err_rateLimited: "The hourly request limit is used up. Try again later.",
  err_network: "Could not reach the server.",
  err_keychain: "The system's password store is unavailable.",
  err_invalid: "That value is not valid.",
  err_other: "Something went wrong.",
};

export type Key = keyof typeof en;

const tr: Record<Key, string> = {
  repositories: "Repolar",
  filter: "Repo ara",
  settings: "Ayarlar",
  refresh: "Yenile",
  sort: "Sırala",
  sortRecent: "Son çalışılan",
  sortName: "Ada göre",
  sortChanged: "Değişen önce",
  addAccount: "Hesap ekle",
  close: "Kapat",
  noAccounts: "Issue ve istekleri görmek için GitHub veya GitLab ekle. Commit graph hesap olmadan da çalışır.",
  noFolders: "Projelerinin durduğu klasörü ekle, Budak içindeki bütün repoları listelesin.",
  addFolder: "Klasör ekle",
  noRepos: "Bu klasörlerde Git reposu yok.",
  noMatch: "Aramaya uyan repo yok.",
  pickRepo: "Soldan bir repo seç.",
  history: "Geçmiş",
  issues: "Issue'lar",
  pulls: "Pull request'ler",
  mergeRequests: "Merge request'ler",
  fetch: "Fetch",
  fetching: "Alınıyor…",
  detached: "ayrık HEAD",
  noCommits: "Henüz commit yok.",
  changedFiles: "{n} commit'lenmemiş",
  conflicts: "{n} çakışma",
  loading: "Yükleniyor…",
  loadMore: "Devamını yükle",
  retry: "Tekrar dene",
  open: "Açık",
  closed: "Kapalı",
  merged: "Birleşti",
  draft: "Taslak",
  newIssue: "Yeni issue",
  title: "Başlık",
  description: "Açıklama",
  create: "Issue oluştur",
  cancel: "Vazgeç",
  back: "Listeye dön",
  closeIssue: "Issue'yu kapat",
  reopenIssue: "Yeniden aç",
  comment: "Yorum yap",
  writeComment: "Yorum yaz",
  noDescription: "Açıklama yok.",
  openInBrowser: "Tarayıcıda aç",
  noIssuesOpen: "Açık issue yok.",
  noIssuesClosed: "Kapalı issue yok.",
  noPulls: "Burada bir şey yok.",
  noRemote: "Bu reponun GitHub veya GitLab bağlantısı yok, o yüzden gösterilecek issue da yok.",
  noAccount: "Issue ve istekleri görmek için {host} hesabını bağla.",
  connect: "Hesap bağla",
  folders: "Klasörler",
  accounts: "Hesaplar",
  language: "Dil",
  remove: "Kaldır",
  done: "Tamam",
  service: "Servis",
  server: "Sunucu adresi",
  serverHelp: "Şirketinin kendi sunucusu varsa adresini buraya yaz.",
  token: "Erişim token'ı",
  tokenHelpGithub: "Fine-grained token: Issues için okuma ve yazma, Pull requests için okuma izni ver.",
  tokenHelpGitlab: "api yetkili kişisel erişim token'ı.",
  createToken: "Token oluştur",
  tokenStored: "Token, sisteminin parola kasasında durur ve yalnızca bu sunucuya gönderilir.",
  httpWarning: "Bu adres şifreli değil. Aynı ağdaki biri token'ı okuyabilir.",
  add: "Bağla",
  connecting: "Bağlanıyor…",
  binary: "ikili dosya",
  noTextDiff: "Gösterilecek metin değişikliği yok.",
  truncated: "Bu fark çok büyük, yalnızca başı gösteriliyor.",
  merge: "merge",
  notInApp: "Budak tarayıcıda değil, kendi penceresinde çalışır. make dev komutunun açtığı pencereye bak.",
  err_git: "Git hata verdi.",
  err_gitMissing: "Git kurulu değil ya da Budak bulamıyor.",
  err_unauthorized: "Sunucu token'ı reddetti. Yanlış veya süresi dolmuş olabilir.",
  err_forbidden: "Token'ın buna izni yok.",
  err_notFound: "Bulunamadı. Token'ın bu projeye erişimi olmayabilir.",
  err_rateLimited: "Saatlik istek sınırı doldu. Biraz sonra tekrar dene.",
  err_network: "Sunucuya ulaşılamadı.",
  err_keychain: "Sistemin parola kasasına erişilemiyor.",
  err_invalid: "Bu değer geçerli değil.",
  err_other: "Bir şeyler ters gitti.",
};

export const languages = { en: "English", tr: "Türkçe" };
export type Language = keyof typeof languages;
const dictionaries: Record<Language, Record<Key, string>> = { en, tr };

export function pickLanguage(saved: string | null): Language {
  const wanted = saved ?? navigator.language.slice(0, 2);
  return wanted in languages ? (wanted as Language) : "en";
}

export const LanguageContext = createContext<Language>("en");

export function useText() {
  const language = useContext(LanguageContext);
  const t = (key: Key, values: Record<string, string | number> = {}) =>
    dictionaries[language][key].replace(/\{(\w+)\}/g, (_, name: string) => String(values[name] ?? ""));
  return { t, language };
}

const UNITS: [Intl.RelativeTimeFormatUnit, number][] = [
  ["day", 86_400],
  ["hour", 3600],
  ["minute", 60],
];

const WEEK = 604_800;

/** "3 days ago" within a week, then the date: "last year" on every row says nothing. */
export function ago(when: number | string, language: Language, now = Date.now()): string {
  const seconds = typeof when === "number" ? when : Date.parse(when) / 1000;
  const diff = seconds - now / 1000;
  if (Math.abs(diff) >= WEEK) {
    const date = new Date(seconds * 1000);
    const sameYear = date.getFullYear() === new Date(now).getFullYear();
    return date.toLocaleDateString(language, {
      day: "numeric",
      month: "short",
      year: sameYear ? undefined : "numeric",
    });
  }
  const format = new Intl.RelativeTimeFormat(language, { numeric: "auto", style: "short" });
  for (const [unit, size] of UNITS) {
    if (Math.abs(diff) >= size) return format.format(Math.trunc(diff / size), unit);
  }
  return format.format(0, "minute");
}
