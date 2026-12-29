//! Local repositories, read through the system `git`. What changes them is in `work`.
//!
//! Using the user's own git means their credentials, SSH setup and config just work.

use std::{
    collections::HashSet,
    ffi::OsStr,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::Duration,
};

use serde::{Deserialize, Serialize};

use crate::error::{AppError, Kind, Result};

const MAX_SCAN_DEPTH: usize = 5;
pub const MAX_DIFF_BYTES: usize = 1_000_000;
const SKIPPED_DIRS: [&str; 5] = ["node_modules", "target", "vendor", "Library", "AppData"];

#[derive(Debug, Clone, Serialize)]
pub struct Repo {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Summary {
    /// `None` when HEAD is detached.
    pub branch: Option<String>,
    /// `None` also when the branch is gone from the server, or not there yet.
    pub upstream: Option<String>,
    pub ahead: u32,
    pub behind: u32,
    pub changed: u32,
    pub conflicted: u32,
    pub remote_url: Option<String>,
    /// Also true for addresses that are not on a known kind of server.
    pub has_remote: bool,
    /// Unix time of the last commit, `None` in an empty repository.
    pub last_commit_at: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Commit {
    pub sha: String,
    pub parents: Vec<String>,
    pub author: String,
    pub email: String,
    pub date: i64,
    pub subject: String,
    pub refs: Vec<Ref>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Ref {
    pub kind: RefKind,
    pub name: String,
    pub head: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum RefKind {
    Head,
    Branch,
    Remote,
    Tag,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileChange {
    pub path: String,
    pub old_path: Option<String>,
    /// `None` for binary files.
    pub added: Option<u32>,
    pub removed: Option<u32>,
}

#[derive(Debug, Serialize)]
pub struct Diff {
    pub text: String,
    pub truncated: bool,
}

pub fn run(repo: &Path, args: &[&str]) -> Result<Vec<u8>> {
    run_allowing(repo, args, &[])
}

/// `allowed` lists exit codes that mean something other than failure.
pub fn run_allowing(repo: &Path, args: &[&str], allowed: &[i32]) -> Result<Vec<u8>> {
    let out = execute(repo, args, b"", &[])?;
    if out.status.success() || out.status.code().is_some_and(|c| allowed.contains(&c)) {
        Ok(out.stdout)
    } else {
        Err(failure(&out.stderr))
    }
}

type Env<'a> = [(&'a str, &'a OsStr)];

/// Like `run`, with input and extra environment variables.
pub fn run_env(repo: &Path, args: &[&str], input: &[u8], env: &Env) -> Result<Vec<u8>> {
    let out = execute(repo, args, input, env)?;
    if out.status.success() {
        Ok(out.stdout)
    } else {
        Err(failure(&out.stderr))
    }
}

/// Runs a command that changes the repository, with `input` on its standard input.
pub fn write(repo: &Path, args: &[&str], input: &[u8]) -> Result<()> {
    write_env(repo, args, input, &[])
}

pub fn write_env(repo: &Path, args: &[&str], input: &[u8], env: &Env) -> Result<()> {
    const TRIES: u32 = 6;
    for attempt in 1.. {
        let out = execute(repo, args, input, env)?;
        if out.status.success() {
            break;
        }
        let error = failure(&out.stderr);
        // An editor often holds the lock for a moment while it reads the status.
        if error.kind != Kind::Locked || attempt == TRIES {
            return Err(error);
        }
        std::thread::sleep(Duration::from_millis(250));
    }
    Ok(())
}

fn failure(stderr: &[u8]) -> AppError {
    let text = String::from_utf8_lossy(stderr);
    let has = |s: &str| text.contains(s);
    let kind = if has("index.lock") {
        Kind::Locked
    } else if has("user.email") || has("user.name") || has("empty ident") {
        Kind::NoIdentity
    } else if has("would be overwritten by") {
        // The indented lines name the files; the advice around them is about the command line.
        let files: Vec<&str> = text.lines().filter_map(|l| l.strip_prefix('\t')).collect();
        return AppError::new(Kind::Overwrite, files.join("\n"));
    } else if has("cannot switch branch while") {
        Kind::Unfinished
    } else if has("fatal: a branch named") {
        Kind::BranchExists
    } else if has("not fully merged") {
        Kind::NotMerged
    } else if has("worktree at") || has("already checked out at") || has("checked out at") {
        Kind::Elsewhere
    } else if has("[rejected]") {
        Kind::Rejected
    } else if has("Authentication failed")
        || has("could not read Username")
        || has("Permission denied (publickey")
    {
        Kind::NoAccess
    } else {
        Kind::Git
    };
    // For these, Git's long explanation only repeats what the interface says.
    let detail = match kind {
        Kind::Rejected | Kind::Unfinished | Kind::BranchExists | Kind::NotMerged => "",
        _ => text.trim(),
    };
    AppError::new(kind, detail)
}

fn execute(repo: &Path, args: &[&str], input: &[u8], env: &Env) -> Result<Output> {
    let mut child = start(repo, args, !input.is_empty(), env)?;
    if let Some(mut stdin) = child.stdin.take() {
        // Git may stop reading early when it fails; its own message is the useful one.
        let _ = stdin.write_all(input);
    }
    child.wait_with_output().map_err(not_run)
}

fn not_run(e: std::io::Error) -> AppError {
    let kind = if e.kind() == std::io::ErrorKind::NotFound {
        Kind::GitMissing
    } else {
        Kind::Git
    };
    AppError::new(kind, e.to_string())
}

fn start(repo: &Path, args: &[&str], with_input: bool, env: &Env) -> Result<Child> {
    let mut cmd = Command::new("git");
    cmd.arg("-C")
        .arg(repo)
        // A repository's own config must not be able to start programs just by being viewed.
        .args(["-c", "core.fsmonitor=false", "-c", "core.quotePath=false"])
        // Otherwise a merge can write to paths that neither side has, and over local files there.
        .args(["-c", "merge.directoryRenames=false"])
        // Undo needs these logs. Someone may have turned them off.
        .args(["-c", "core.logAllRefUpdates=true"])
        // Would mix its output into what is read, and start the signing program.
        .args(["-c", "log.showSignature=false"])
        // Keeps lines such as "#12: fix the total" in messages that Git finishes by itself.
        .args(["-c", "commit.cleanup=scissors", "-c", "core.commentChar=#"])
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_EDITOR", "true")
        .env("LC_ALL", "C")
        .envs(env.iter().copied())
        .stdin(if with_input { Stdio::piped() } else { Stdio::null() })
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if let Some(path) = shell_path() {
        cmd.env("PATH", path);
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd.spawn().map_err(not_run)
}

/// The PATH of the user's terminal. Apps opened from the macOS Dock get a short one, without
/// the places where hooks, Git LFS and signing programs are usually installed.
#[cfg(target_os = "macos")]
fn shell_path() -> Option<&'static str> {
    static PATH: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    PATH.get_or_init(|| {
        const MARK: &str = "__budak__";
        let shell = std::env::var("SHELL").ok()?;
        let child = Command::new(shell)
            .args(["-ilc", "printf '__budak__%s__budak__' \"$PATH\""])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .ok()?;
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || send.send(child.wait_with_output()));
        // A slow or waiting shell profile must not stop the app.
        let out = receive.recv_timeout(Duration::from_secs(5)).ok()?.ok()?;
        let text = String::from_utf8(out.stdout).ok()?;
        text.split(MARK)
            .nth(1)
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
    })
    .as_deref()
}

#[cfg(not(target_os = "macos"))]
fn shell_path() -> Option<&'static str> {
    None
}

/// Where Git keeps `name`; not always in `.git`, for example in a worktree.
pub fn git_path(repo: &Path, name: &str) -> Result<PathBuf> {
    let text = run_text(repo, &["rev-parse", "--git-path", name])?;
    Ok(repo.join(text.trim_end_matches(['\r', '\n'])))
}

/// The top folder of the working tree. Paths from Git start there.
pub fn root(repo: &Path) -> Result<PathBuf> {
    let text = run_text(repo, &["rev-parse", "--show-toplevel"])?;
    Ok(PathBuf::from(text.trim_end_matches(['\r', '\n'])))
}

pub fn has_head(repo: &Path) -> bool {
    run(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_ok()
}

pub fn run_text(repo: &Path, args: &[&str]) -> Result<String> {
    Ok(String::from_utf8_lossy(&run(repo, args)?).into_owned())
}

pub fn scan(folders: &[String]) -> Vec<Repo> {
    let mut found = Vec::new();
    let mut seen = HashSet::new();
    for folder in folders {
        walk(Path::new(folder), 0, &mut |path| {
            let key = path.canonicalize().unwrap_or_else(|_| path.clone());
            if seen.insert(key) {
                found.push(Repo {
                    name: path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string()),
                    path: path.to_string_lossy().into_owned(),
                });
            }
        });
    }
    found.sort_by_key(|r| r.name.to_lowercase());
    found
}

fn walk(dir: &Path, depth: usize, on_repo: &mut impl FnMut(PathBuf)) {
    // `.git` is a file, not a directory, in worktrees and submodules.
    if dir.join(".git").exists() {
        on_repo(dir.to_path_buf());
        return;
    }
    if depth == MAX_SCAN_DEPTH {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        // file_type() does not follow symlinks, so loops are impossible.
        if !entry.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || SKIPPED_DIRS.contains(&name.as_ref()) {
            continue;
        }
        walk(&entry.path(), depth + 1, on_repo);
    }
}

pub fn summary(repo: &Path) -> Result<Summary> {
    let status = run_text(repo, &["status", "--porcelain=v2", "--branch", "-z"])?;
    let mut s = parse_status(&status);
    s.remote_url = remote_url(repo, s.upstream.as_deref(), s.branch.as_deref());
    // Git counts ahead and behind only if the upstream branch exists.
    if !status.contains("\0# branch.ab ") {
        s.upstream = None;
    }
    s.has_remote = s.remote_url.is_some();
    s.last_commit_at = run_text(repo, &["log", "-1", "--format=%ct"])
        .ok()
        .and_then(|t| t.trim().parse().ok());
    Ok(s)
}

fn parse_status(text: &str) -> Summary {
    let mut s = Summary::default();
    let mut fields = text.split('\0');
    while let Some(field) = fields.next() {
        if let Some(head) = field.strip_prefix("# branch.head ") {
            s.branch = (head != "(detached)").then(|| head.to_owned());
        } else if let Some(up) = field.strip_prefix("# branch.upstream ") {
            s.upstream = Some(up.to_owned());
        } else if let Some(ab) = field.strip_prefix("# branch.ab ") {
            for part in ab.split(' ') {
                if let Some(n) = part.strip_prefix('+') {
                    s.ahead = n.parse().unwrap_or(0);
                } else if let Some(n) = part.strip_prefix('-') {
                    s.behind = n.parse().unwrap_or(0);
                }
            }
        } else {
            match field.as_bytes().first() {
                Some(b'1' | b'?') => s.changed += 1,
                Some(b'2') => {
                    s.changed += 1;
                    fields.next(); // the original path of a rename
                }
                Some(b'u') => {
                    s.changed += 1;
                    s.conflicted += 1;
                }
                _ => {}
            }
        }
    }
    s
}

/// The remote of the upstream or the branch if there is one, then `origin`, then whichever comes first.
fn remote_url(repo: &Path, upstream: Option<&str>, branch: Option<&str>) -> Option<String> {
    let remotes = run_text(repo, &["remote"]).ok()?;
    let remotes: Vec<&str> = remotes.lines().collect();
    let name = upstream
        .and_then(|up| {
            remotes
                .iter()
                .find(|r| up.strip_prefix(**r).is_some_and(|rest| rest.starts_with('/')))
        })
        .or_else(|| {
            let key = format!("branch.{}.remote", branch?);
            let name = run_text(repo, &["config", "--get", &key]).ok()?;
            remotes.iter().find(|r| **r == name.trim())
        })
        .or_else(|| remotes.iter().find(|r| **r == "origin"))
        .or_else(|| remotes.first())?;
    let url = run_text(repo, &["remote", "get-url", "--", name]).ok()?;
    Some(url.trim().to_owned())
}

const COMMIT_FORMAT: &str = "--format=%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1e";
const EVERYWHERE: [&str; 3] = ["--branches", "--remotes", "--tags"];

/// False only if there is no commit at all, which `git log` would report as an error.
fn has_commits(repo: &Path) -> Result<bool> {
    Ok(has_head(repo) || !run(repo, &["for-each-ref", "--count=1"])?.is_empty())
}

pub fn log(repo: &Path, skip: u32, limit: u32) -> Result<Vec<Commit>> {
    if !has_commits(repo)? {
        return Ok(Vec::new());
    }
    let skip = format!("--skip={skip}");
    let limit = format!("--max-count={limit}");
    let mut args = vec![
        "log",
        "--date-order",
        "--decorate=full",
        COMMIT_FORMAT,
        &skip,
        &limit,
    ];
    args.extend(EVERYWHERE);
    if has_head(repo) {
        args.push("HEAD"); // keeps a detached HEAD visible
    }
    args.push("--");
    let text = run_text(repo, &args)?;
    Ok(text.split('\x1e').filter_map(parse_commit).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SearchIn {
    /// Message, author, e-mail and the beginning of the commit id.
    Commit,
    /// Paths of the changed files.
    File,
}

/// Finds commits on all branches, latest first. Every word has to occur.
pub fn search(repo: &Path, text: &str, within: SearchIn, skip: usize, limit: usize) -> Result<Vec<Commit>> {
    let words: Vec<String> = text.split_whitespace().map(fold).collect();
    if words.is_empty() || limit == 0 || !has_commits(repo)? {
        return Ok(Vec::new());
    }
    // The searched text comes last, after the fields that are shown.
    let mut args = vec!["log", "--date-order", "--decorate=full"];
    args.extend(EVERYWHERE);
    if has_head(repo) {
        args.push("HEAD");
    }
    match within {
        SearchIn::Commit => {
            args.push("--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1f%b");
        }
        // Without renames, both the old and the new path of a moved file are found.
        SearchIn::File => args.extend([
            "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1f",
            "--name-only",
            "--no-renames",
            "--no-ext-diff",
            "-z",
        ]),
    }
    args.push("--");

    // The whole history can be large, so it is read piece by piece and only as far as needed.
    let mut child = start(repo, &args, false, &[])?;
    let mut out = BufReader::new(child.stdout.take().expect("stdout is piped"));
    let (mut found, mut skipped, mut record) = (Vec::new(), 0, Vec::new());
    loop {
        record.clear();
        let read = out.read_until(b'\x1e', &mut record).map_err(not_run)?;
        let text = String::from_utf8_lossy(&record);
        let text = text.trim_end_matches('\x1e');
        if matches(text, &words, within) {
            if skipped < skip {
                skipped += 1;
            } else {
                found.extend(
                    text.rsplit_once('\x1f')
                        .and_then(|(shown, _)| parse_commit(shown)),
                );
            }
        }
        if found.len() == limit {
            let _ = child.kill();
            let _ = child.wait();
            return Ok(found);
        }
        if read == 0 {
            break;
        }
    }
    let end = child.wait_with_output().map_err(not_run)?;
    if end.status.success() {
        Ok(found)
    } else {
        Err(failure(&end.stderr))
    }
}

fn matches(record: &str, words: &[String], within: SearchIn) -> bool {
    let fields: Vec<&str> = record.splitn(8, '\x1f').collect();
    let [sha, _, author, email, _, _, subject, rest] = fields[..] else {
        return false;
    };
    match within {
        SearchIn::Commit => {
            let text = fold(&[author, email, subject, rest].join("\n"));
            words.iter().all(|w| {
                let is_id = w.len() >= 4 && sha.starts_with(w.as_str());
                is_id || text.contains(w.as_str())
            })
        }
        SearchIn::File => rest.split('\0').any(|path| {
            let path = fold(path);
            words.iter().all(|w| path.contains(w.as_str()))
        }),
    }
}

/// Lower case for comparing. The Turkish dotted and dotless i count as one letter, so a search
/// works whichever keyboard or caps lock was used.
fn fold(text: &str) -> String {
    text.chars()
        .flat_map(char::to_lowercase)
        .filter(|c| *c != '\u{307}') // what is left of İ
        .map(|c| if c == 'ı' { 'i' } else { c })
        .collect()
}

pub fn parse_commit(record: &str) -> Option<Commit> {
    let mut f = record.trim_start_matches('\n').splitn(7, '\x1f');
    let sha = f.next().filter(|s| !s.is_empty())?.to_owned();
    Some(Commit {
        sha,
        parents: f.next()?.split_whitespace().map(str::to_owned).collect(),
        author: f.next()?.to_owned(),
        email: f.next()?.to_owned(),
        date: f.next()?.parse().ok()?,
        refs: parse_refs(f.next()?),
        subject: f.next()?.to_owned(),
    })
}

fn parse_refs(text: &str) -> Vec<Ref> {
    text.split(", ")
        .filter_map(|item| {
            let (head, item) = match item.strip_prefix("HEAD -> ") {
                Some(rest) => (true, rest),
                None => (item == "HEAD", item),
            };
            let item = item.strip_prefix("tag: ").unwrap_or(item);
            let (kind, name) = if item == "HEAD" {
                (RefKind::Head, "HEAD")
            } else if let Some(n) = item.strip_prefix("refs/heads/") {
                (RefKind::Branch, n)
            } else if let Some(n) = item.strip_prefix("refs/tags/") {
                (RefKind::Tag, n)
            } else {
                let n = item.strip_prefix("refs/remotes/")?;
                if n.ends_with("/HEAD") {
                    return None;
                }
                (RefKind::Remote, n)
            };
            Some(Ref {
                kind,
                name: name.to_owned(),
                head,
            })
        })
        .collect()
}

pub fn check_sha(sha: &str) -> Result<()> {
    if (7..=64).contains(&sha.len()) && sha.bytes().all(|b| b.is_ascii_hexdigit()) {
        Ok(())
    } else {
        Err(AppError::new(Kind::Invalid, "invalid commit id"))
    }
}

pub fn commit_files(repo: &Path, sha: &str) -> Result<Vec<FileChange>> {
    check_sha(sha)?;
    let text = run_text(
        repo,
        &[
            "show",
            "--first-parent",
            "-m",
            "--format=",
            "--numstat",
            "-z",
            "-M",
            "--no-ext-diff",
            "--no-textconv",
            sha,
            "--",
        ],
    )?;
    Ok(parse_numstat(&text))
}

fn parse_numstat(text: &str) -> Vec<FileChange> {
    let mut files = Vec::new();
    let mut fields = text.split('\0');
    while let Some(field) = fields.next() {
        let mut parts = field.trim_start_matches('\n').splitn(3, '\t');
        let (Some(added), Some(removed), Some(path)) = (parts.next(), parts.next(), parts.next()) else {
            continue;
        };
        // A rename has an empty path here, followed by the old and new paths.
        let (old_path, path) = if path.is_empty() {
            let old = fields.next().map(str::to_owned);
            (old, fields.next().unwrap_or_default().to_owned())
        } else {
            (None, path.to_owned())
        };
        files.push(FileChange {
            path,
            old_path,
            added: added.parse().ok(),
            removed: removed.parse().ok(),
        });
    }
    files
}

pub fn commit_diff(repo: &Path, sha: &str, path: &str, old_path: Option<&str>) -> Result<Diff> {
    check_sha(sha)?;
    let mut args = vec![
        "--literal-pathspecs",
        "show",
        "--first-parent",
        "-m",
        "--format=",
        "-M",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        sha,
        "--",
    ];
    args.extend(old_path);
    args.push(path);
    let mut out = run(repo, &args)?;
    let truncated = out.len() > MAX_DIFF_BYTES;
    out.truncate(MAX_DIFF_BYTES);
    Ok(Diff {
        text: String::from_utf8_lossy(&out).into_owned(),
        truncated,
    })
}

pub fn fetch(repo: &Path) -> Result<()> {
    run(repo, &["fetch", "--all", "--quiet"]).map(drop)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    pub fn git(dir: &Path, args: &[&str]) {
        let ok = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args([
                "-c",
                "user.name=Ayşe",
                "-c",
                "user.email=a@b.c",
                "-c",
                "commit.gpgsign=false",
            ])
            .args(args)
            .output()
            .unwrap();
        assert!(
            ok.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&ok.stderr)
        );
    }

    pub fn sample() -> tempfile::TempDir {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init", "-q", "-b", "main"]);
        fs::write(p.join("çay.txt"), "bir\niki\nüç\ndört\n").unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-qm", "first"]);
        dir
    }

    #[test]
    fn empty_repo_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        assert!(log(dir.path(), 0, 10).unwrap().is_empty());
        let s = summary(dir.path()).unwrap();
        assert_eq!(s.branch.as_deref(), Some("main"));
        assert_eq!(s.last_commit_at, None);
    }

    #[test]
    fn summary_counts_changes_and_reads_remote() {
        let dir = sample();
        let p = dir.path();
        git(p, &["remote", "add", "origin", "git@gitlab.firma.com:g/p.git"]);
        git(p, &["mv", "çay.txt", "kahve.txt"]);
        fs::write(p.join("yeni.txt"), "x").unwrap();
        let s = summary(p).unwrap();
        assert_eq!(s.changed, 2);
        assert_eq!(s.remote_url.as_deref(), Some("git@gitlab.firma.com:g/p.git"));
        assert!(s.last_commit_at.is_some());
    }

    #[test]
    fn log_has_merge_parents_and_refs() {
        let dir = sample();
        let p = dir.path();
        git(p, &["switch", "-qc", "feature/x"]);
        fs::write(p.join("b.txt"), "b").unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-qm", "on branch"]);
        git(p, &["switch", "-q", "main"]);
        git(p, &["merge", "-q", "--no-ff", "-m", "merge x", "feature/x"]);
        git(p, &["tag", "v1"]);
        let commits = log(p, 0, 10).unwrap();
        assert_eq!(commits.len(), 3);
        assert_eq!(commits[0].parents.len(), 2);
        assert_eq!(commits[0].author, "Ayşe");
        let refs = &commits[0].refs;
        assert!(refs
            .iter()
            .any(|r| r.kind == RefKind::Branch && r.name == "main" && r.head));
        assert!(refs.iter().any(|r| r.kind == RefKind::Tag && r.name == "v1"));
        assert_eq!(log(p, 1, 1).unwrap()[0].sha, commits[1].sha);
        // A merge lists what it brought into the first parent.
        let files = commit_files(p, &commits[0].sha).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "b.txt");
    }

    fn subjects(repo: &Path, text: &str, within: SearchIn) -> Vec<String> {
        let found = search(repo, text, within, 0, 100).unwrap();
        found.into_iter().map(|c| c.subject).collect()
    }

    /// Commits with subjects 1 to `n`; dates differ so that the order is certain.
    fn commit_at(repo: &Path, minute: u32, args: &[&str]) {
        let date = format!("2026-01-01T10:{minute:02}:00Z");
        let ok = Command::new("git")
            .arg("-C")
            .arg(repo)
            .args(["-c", "commit.gpgsign=false", "commit", "-q", "--allow-empty"])
            .args(args)
            .envs([
                ("GIT_AUTHOR_NAME", "Işıl İnce"),
                ("GIT_AUTHOR_EMAIL", "isil@ornek.com"),
                ("GIT_COMMITTER_NAME", "x"),
                ("GIT_COMMITTER_EMAIL", "x@x"),
                ("GIT_AUTHOR_DATE", &date),
                ("GIT_COMMITTER_DATE", &date),
            ])
            .status()
            .unwrap();
        assert!(ok.success());
    }

    #[test]
    fn searches_messages_authors_and_ids() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init", "-q", "-b", "main"]);
        assert!(search(p, "x", SearchIn::Commit, 0, 10).unwrap().is_empty());
        commit_at(
            p,
            1,
            &["-m", "Şifre sıfırlama", "-m", "Ayrıntı: 100% C++ (a|b) .*"],
        );
        commit_at(p, 2, &["-m", "GİRİŞ ekranı"]);
        git(p, &["switch", "-qc", "yan"]);
        commit_at(p, 3, &["-m", "yalnızca yan dalda"]);
        git(p, &["switch", "-q", "main"]);

        let s = |text: &str| subjects(p, text, SearchIn::Commit);
        assert_eq!(s("giriş"), ["GİRİŞ ekranı"]);
        assert_eq!(s("GIRIŞ"), ["GİRİŞ ekranı"]);
        assert_eq!(s("ŞİFRE"), ["Şifre sıfırlama"]);
        assert_eq!(s("ekrani giriş"), ["GİRİŞ ekranı"], "words in any order");
        assert_eq!(s("yan dal"), ["yalnızca yan dalda"]);
        assert_eq!(
            s("işıl"),
            ["yalnızca yan dalda", "GİRİŞ ekranı", "Şifre sıfırlama"]
        );
        assert_eq!(s("isil@ornek ayrıntı"), ["Şifre sıfırlama"]);
        // Nothing is read as a pattern or an option.
        for literal in ["100%", "c++", "(a|b)", ".*"] {
            assert_eq!(s(literal), ["Şifre sıfırlama"], "{literal}");
        }
        for none in ["g.riş", "--all", "", "  ", "olmayan"] {
            assert!(s(none).is_empty(), "{none:?}");
        }
        let sha = log(p, 1, 1).unwrap()[0].sha.clone();
        assert_eq!(s(&sha), ["GİRİŞ ekranı"]);
        assert_eq!(s(&sha[..7].to_uppercase()), ["GİRİŞ ekranı"]);
    }

    #[test]
    fn searches_file_paths() {
        let dir = sample();
        let p = dir.path();
        fs::create_dir(p.join("Kaynak")).unwrap();
        fs::write(p.join("Kaynak/Giriş[1].ts"), "bir\niki\nüç\n").unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-qm", "ekle"]);
        git(p, &["mv", "Kaynak/Giriş[1].ts", "Kaynak/oturum.ts"]);
        git(p, &["commit", "-qm", "taşı"]);
        let s = |text: &str| {
            let mut found = subjects(p, text, SearchIn::File);
            found.sort();
            found
        };
        assert_eq!(s("kaynak/giriş"), ["ekle", "taşı"]);
        assert_eq!(s("[1]"), ["ekle", "taşı"]);
        assert_eq!(s("oturum"), ["taşı"]);
        assert_eq!(s("ts kaynak"), ["ekle", "taşı"]);
        assert_eq!(s("ÇAY"), ["first"]);
        assert!(s("ekle").is_empty(), "messages are not paths");
        assert!(s("*.ts").is_empty());
    }

    #[test]
    fn search_pages_do_not_overlap() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init", "-q"]);
        for i in 1..=9 {
            let kind = if i % 3 == 0 { "diğer" } else { "aranan" };
            commit_at(p, i, &["-m", &format!("{kind} {i}")]);
        }
        let page = |skip, limit| -> Vec<String> {
            let found = search(p, "aranan", SearchIn::Commit, skip, limit).unwrap();
            found.into_iter().map(|c| c.subject).collect()
        };
        assert_eq!(page(0, 4), ["aranan 8", "aranan 7", "aranan 5", "aranan 4"]);
        assert_eq!(page(4, 4), ["aranan 2", "aranan 1"]);
        assert!(page(6, 4).is_empty());
        let first = &search(p, "aranan 8", SearchIn::Commit, 0, 1).unwrap()[0];
        assert_eq!(first.author, "Işıl İnce");
        assert_eq!(first.parents.len(), 1);
    }

    #[test]
    fn renames_and_diffs() {
        let dir = sample();
        let p = dir.path();
        git(p, &["mv", "çay.txt", "kahve.txt"]);
        fs::write(p.join("kahve.txt"), "bir\niki\nüç\nbeş\n").unwrap();
        git(p, &["commit", "-qam", "rename"]);
        let sha = &log(p, 0, 1).unwrap()[0].sha;
        let files = commit_files(p, sha).unwrap();
        assert_eq!(files.len(), 1);
        assert_eq!(files[0].path, "kahve.txt");
        assert_eq!(files[0].old_path.as_deref(), Some("çay.txt"));
        let diff = commit_diff(p, sha, "kahve.txt", Some("çay.txt")).unwrap();
        assert!(
            diff.text.contains("-dört") && diff.text.contains("+beş"),
            "{}",
            diff.text
        );
    }

    #[test]
    fn rejects_option_like_ids() {
        assert!(commit_files(Path::new("."), "--output=/tmp/x").is_err());
    }

    #[test]
    fn scan_finds_nested_repos_once() {
        let root = tempfile::tempdir().unwrap();
        for sub in ["a", "grup/b", "node_modules/c", ".gizli/d"] {
            let p = root.path().join(sub);
            fs::create_dir_all(&p).unwrap();
            git(&p, &["init", "-q"]);
        }
        let folder = root.path().to_string_lossy().into_owned();
        let repos = scan(&[folder.clone(), folder]);
        let names: Vec<_> = repos.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["a", "b"]);
    }
}
