import type { Repo } from "./api";

const parts = (path: string) => path.split(/[\\/]/).filter(Boolean);
const endsWith = (path: string[], end: string[]) => end.every((p, i) => p === path[path.length - end.length + i]);

/** The repositories a project can mean: `name`, or `folder/name` if several have that name. */
export function matching(value: string, repos: Repo[]): Repo[] {
  const wanted = parts(value);
  if (wanted.length < 2) return repos.filter((r) => r.name === value);
  return repos.filter((r) => endsWith(parts(r.path), wanted));
}

/** How a project names a repository: never by its full path, which differs between computers. */
export function repoValue(repo: Repo, repos: Repo[]): string {
  if (matching(repo.name, repos).length === 1) return repo.name;
  const path = parts(repo.path);
  for (let n = 2; n <= path.length; n++) {
    const value = path.slice(-n).join("/");
    if (matching(value, repos).length === 1) return value;
  }
  return path.slice(-2).join("/");
}

/** Makes a file name out of any text, following `check_name` in `notes.rs`. */
export function fileName(text: string): string {
  const clean = text.replace(/[/\\:*?"<>|\p{Cc}]+/gu, " ").replace(/\s+/g, " ");
  return clean.replace(/^[. ]+|[. ]+$/g, "");
}
