//! Daily work: staging, committing, pulling and pushing.
//!
//! Nothing here can lose work. Files are never overwritten or deleted, and history is never
//! rewritten on the server.

use std::{
    collections::HashSet,
    hash::{DefaultHasher, Hash, Hasher},
    path::{Component, Path},
};

use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, Kind, Result},
    git::{self, Diff, MAX_DIFF_BYTES},
    history::{self, Outcome},
    rebase, undo,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum ChangeKind {
    Added,
    Modified,
    Deleted,
    Renamed,
    Untracked,
    Conflicted,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Change {
    pub path: String,
    pub old_path: Option<String>,
    pub kind: ChangeKind,
}

#[derive(Debug, Default, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    pub staged: Vec<Change>,
    pub unstaged: Vec<Change>,
    /// Text Git prepared for an unfinished merge.
    pub prepared_message: Option<String>,
    /// The last commit is on a server, on whichever branch, so it must not be changed.
    pub last_shared: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Area {
    Staged,
    Unstaged,
    Untracked,
}

pub fn changes(repo: &Path) -> Result<Changes> {
    let text = git::run_text(repo, &["status", "--porcelain=v2", "-z", "--untracked-files=all"])?;
    let mut changes = parse_changes(&text);
    let file = git::run_text(repo, &["rev-parse", "--git-path", "MERGE_MSG"])?;
    changes.prepared_message = std::fs::read_to_string(repo.join(file.trim())).ok().map(|m| {
        let lines: Vec<&str> = m.lines().filter(|l| !l.starts_with('#')).collect();
        lines.join("\n").trim().to_owned()
    });
    changes.last_shared = git::has_head(repo) && undo::is_shared(repo, "HEAD")?;
    Ok(changes)
}

fn parse_changes(text: &str) -> Changes {
    let mut changes = Changes::default();
    let mut records = text.split('\0');
    while let Some(record) = records.next() {
        let (tag, rest) = record.split_at(record.len().min(2));
        // The path is the last field and can contain spaces.
        let fields = match tag {
            "1 " => 7,
            "2 " => 8,
            "u " => 9,
            "? " => {
                changes.unstaged.push(Change {
                    path: rest.to_owned(),
                    old_path: None,
                    kind: ChangeKind::Untracked,
                });
                continue;
            }
            _ => continue,
        };
        let Some(path) = rest.splitn(fields + 1, ' ').nth(fields) else {
            continue;
        };
        let old_path = (tag == "2 ").then(|| records.next().unwrap_or_default().to_owned());
        if tag == "u " {
            changes.unstaged.push(Change {
                path: path.to_owned(),
                old_path: None,
                kind: ChangeKind::Conflicted,
            });
            continue;
        }
        let change = |code: u8| {
            let kind = match code {
                b'.' => return None,
                b'A' | b'C' => ChangeKind::Added,
                b'D' => ChangeKind::Deleted,
                b'R' => ChangeKind::Renamed,
                _ => ChangeKind::Modified,
            };
            Some(Change {
                path: path.to_owned(),
                old_path: old_path.clone().filter(|_| kind == ChangeKind::Renamed),
                kind,
            })
        };
        let codes = rest.as_bytes();
        changes.staged.extend(change(codes[0]));
        changes.unstaged.extend(change(codes[1]));
    }
    changes
}

/// Paths come from the interface and must stay inside the repository.
pub fn check_path(path: &str) -> Result<()> {
    let inside = !path.is_empty()
        && !path.contains('\0')
        && Path::new(path)
            .components()
            .all(|c| matches!(c, Component::Normal(_)));
    if inside {
        Ok(())
    } else {
        Err(AppError::new(Kind::Invalid, "invalid path"))
    }
}

/// A diff whose form does not depend on the user's Git settings.
fn raw_diff(repo: &Path, area: Area, path: &str, old_path: Option<&str>) -> Result<Vec<u8>> {
    check_path(path)?;
    let mut args = vec![
        "--literal-pathspecs",
        "-c",
        "diff.suppressBlankEmpty=false",
        "diff",
        "--no-color",
        "--no-ext-diff",
        "--no-textconv",
        "--src-prefix=a/",
        "--dst-prefix=b/",
        "--no-relative",
        "-M",
    ];
    match area {
        Area::Staged => args.push("--cached"),
        Area::Unstaged => {}
        Area::Untracked => {
            args.extend(["--no-index", "--", "/dev/null", path]);
            return git::run_allowing(repo, &args, &[1]);
        }
    }
    args.push("--");
    if let Some(old) = old_path {
        check_path(old)?;
        args.push(old);
    }
    args.push(path);
    git::run(repo, &args)
}

fn fingerprint(diff: &[u8]) -> String {
    let mut hasher = DefaultHasher::new();
    diff.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChangeDiff {
    #[serde(flatten)]
    pub diff: Diff,
    /// Proves to `stage_lines` which diff the line numbers belong to.
    pub id: String,
}

pub fn diff(repo: &Path, area: Area, path: &str, old_path: Option<&str>) -> Result<ChangeDiff> {
    let mut raw = raw_diff(repo, area, path, old_path)?;
    let id = fingerprint(&raw);
    let truncated = raw.len() > MAX_DIFF_BYTES;
    raw.truncate(MAX_DIFF_BYTES);
    Ok(ChangeDiff {
        diff: Diff {
            text: String::from_utf8_lossy(&raw).into_owned(),
            truncated,
        },
        id,
    })
}

pub fn path_list(paths: &[String]) -> Result<Vec<u8>> {
    if paths.is_empty() {
        // Git would read an empty list as "everything".
        return Err(AppError::new(Kind::Invalid, "no files"));
    }
    let mut list = Vec::new();
    for path in paths {
        check_path(path)?;
        list.extend_from_slice(path.as_bytes());
        list.push(0);
    }
    Ok(list)
}

const FROM_STDIN: [&str; 2] = ["--pathspec-from-file=-", "--pathspec-file-nul"];

pub fn stage(repo: &Path, paths: &[String]) -> Result<()> {
    let list = path_list(paths)?;
    let args = ["--literal-pathspecs", "add", "-A", FROM_STDIN[0], FROM_STDIN[1]];
    git::write(repo, &args, &list)
}

pub fn unstage(repo: &Path, paths: &[String]) -> Result<()> {
    let list = path_list(paths)?;
    // Before the first commit there is nothing to reset to.
    let command: &[&str] = if git::has_head(repo) {
        &["reset", "--quiet"]
    } else {
        &["rm", "--cached", "--quiet"]
    };
    let args = [&["--literal-pathspecs"], command, &FROM_STDIN].concat();
    git::write(repo, &args, &list)
}

/// Moves only the chosen lines of a file. `lines` are line numbers in the diff `id` belongs to.
pub fn stage_lines(repo: &Path, area: Area, path: &str, id: &str, lines: &[usize]) -> Result<()> {
    let undo = area == Area::Staged;
    let patch = chosen_patch(repo, area, path, id, lines, undo)?;
    let mut args = vec!["apply", "--cached", "--whitespace=nowarn"];
    if undo {
        args.push("--reverse");
    }
    args.push("-");
    git::write(repo, &args, &patch)
}

/// The chosen lines as a patch, if the diff is still the one the user saw. With `undo`, it is
/// made to be applied in reverse.
pub fn chosen_patch(
    repo: &Path,
    area: Area,
    path: &str,
    id: &str,
    lines: &[usize],
    undo: bool,
) -> Result<Vec<u8>> {
    let raw = raw_diff(repo, area, path, None)?;
    if fingerprint(&raw) != id {
        return Err(AppError::new(Kind::Outdated, "the file changed"));
    }
    partial_patch(&raw, lines, undo)
        .ok_or_else(|| AppError::new(Kind::Invalid, "these lines cannot be moved on their own"))
}

/// Keeps the chosen changes of a diff. The others are turned into what the index already has:
/// a line that stays becomes context, a line that is not there yet is left out.
fn partial_patch(diff: &[u8], chosen: &[usize], undo: bool) -> Option<Vec<u8>> {
    let lines: Vec<&[u8]> = diff.split_inclusive(|b| *b == b'\n').collect();
    let first = lines.iter().position(|l| l.starts_with(b"@@"))?;
    // Only plain changes: a new, deleted or renamed file moves as a whole.
    let header = &lines[..first];
    if header.iter().any(|l| {
        [&b"new file"[..], b"deleted file", b"rename ", b"copy "]
            .iter()
            .any(|p| l.starts_with(p))
    }) {
        return None;
    }
    let mut patch = Vec::new();
    for line in header {
        if line.starts_with(b"diff ") || line.starts_with(b"--- ") || line.starts_with(b"+++ ") {
            patch.extend_from_slice(line);
        }
    }

    // The side that already matches the index decides what an unchosen line becomes.
    let (present, absent) = if undo { (b'+', b'-') } else { (b'-', b'+') };
    let mut any = false;
    let mut shift: i64 = 0;
    let mut at = first;
    while at < lines.len() {
        let (old_start, new_start) = hunk_starts(lines[at])?;
        let end = lines[at + 1..]
            .iter()
            .position(|l| l.starts_with(b"@@"))
            .map_or(lines.len(), |n| at + 1 + n);
        let mut body = Vec::new();
        let (mut old, mut new, mut picked, mut kept) = (0i64, 0i64, false, false);
        for (n, line) in lines.iter().enumerate().take(end).skip(at + 1) {
            let sign = *line.first()?;
            if sign == b'\\' {
                if kept {
                    body.extend_from_slice(line);
                }
                continue;
            }
            let is_change = sign == b'+' || sign == b'-';
            let sign = if !is_change || chosen.contains(&n) {
                picked |= is_change;
                sign
            } else if sign == present {
                b' '
            } else {
                debug_assert_eq!(sign, absent);
                kept = false;
                continue;
            };
            kept = true;
            old += i64::from(sign != b'+');
            new += i64::from(sign != b'-');
            body.push(sign);
            body.extend_from_slice(&line[1..]);
        }
        if picked {
            any = true;
            // One side matches the index, so its start is right; the other moves with what was kept.
            let (from, to) = if undo {
                (new_start + shift_start(new, old) - shift, new_start)
            } else {
                (old_start, old_start + shift_start(old, new) + shift)
            };
            patch.extend_from_slice(format!("@@ -{from},{old} +{to},{new} @@\n").as_bytes());
            patch.extend_from_slice(&body);
            shift += new - old;
        }
        at = end;
    }
    any.then_some(patch)
}

/// A side with no lines is numbered by the line before it.
fn shift_start(known: i64, other: i64) -> i64 {
    match (known, other) {
        (0, n) if n > 0 => 1,
        (n, 0) if n > 0 => -1,
        _ => 0,
    }
}

/// `@@ -12,3 +14,4 @@` gives 12 and 14.
fn hunk_starts(line: &[u8]) -> Option<(i64, i64)> {
    let text = std::str::from_utf8(line.split(|b| *b == b'@').nth(2)?).ok()?;
    let mut sides = text.split_whitespace();
    let mut start = |sign| sides.next()?.strip_prefix(sign)?.split(',').next()?.parse().ok();
    Some((start('-')?, start('+')?))
}

pub fn last_message(repo: &Path) -> Result<String> {
    Ok(git::run_text(repo, &["log", "-1", "--format=%B"])?
        .trim()
        .to_owned())
}

pub fn commit(repo: &Path, message: &str, amend: bool) -> Result<()> {
    if message.trim().is_empty() {
        return Err(AppError::new(Kind::Invalid, "empty message"));
    }
    if amend {
        // Without a forced push, changing a commit that others have would only cause conflicts.
        if git::has_head(repo) && undo::is_shared(repo, "HEAD")? {
            return Err(AppError::new(Kind::AlreadyPushed, ""));
        }
    }
    // "whitespace" keeps lines that start with #, such as "#12: fix the total".
    let mut args = vec!["commit", "--quiet", "--cleanup=whitespace", "--file=-"];
    if amend {
        args.push("--amend");
    }
    git::write(repo, &args, message.as_bytes())
}

/// What to do if both sides have new commits.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PullMode {
    /// Report it, so the user can choose.
    Ask,
    Merge,
    /// Put the commits of this computer on top.
    Rebase,
}

/// Brings in the commits of the upstream branch.
pub fn pull(repo: &Path, mode: PullMode) -> Result<Outcome> {
    git::write(repo, &["fetch", "--quiet"], b"")?;
    let s = git::summary(repo)?;
    if s.upstream.is_none() {
        return Err(AppError::new(Kind::NoUpstream, ""));
    }
    if s.behind == 0 {
        return Ok(Outcome::Nothing);
    }
    if history::progress(repo)?.is_some() {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    if s.ahead == 0 {
        fast_forward(repo, "@{upstream}")?;
        return Ok(Outcome::Done);
    }
    match mode {
        PullMode::Ask => Err(AppError::new(Kind::Diverged, "")),
        PullMode::Merge => history::merge_ref(repo, "@{upstream}"),
        PullMode::Rebase => rebase::onto_ref(repo, "@{upstream}"),
    }
}

/// Moves the current branch forward to `to`, or changes nothing.
pub fn fast_forward(repo: &Path, to: &str) -> Result<()> {
    protect_local_files(repo, "HEAD", to)?;
    // The user's settings could stash and mix changes, or only stage the new commits.
    let args = [
        "merge",
        "--quiet",
        "--ff-only",
        "--no-autostash",
        "--commit",
        "--no-squash",
        to,
    ];
    git::write(repo, &args, b"")
}

/// Git treats ignored files as disposable: merging a commit that adds `.env` silently replaces
/// yours. This refuses when something new between `from` and `to` already exists on disk.
pub fn protect_local_files(repo: &Path, from: &str, to: &str) -> Result<()> {
    protect_hidden_edits(repo, from, to)?;
    protect_new_files(repo, from, to)
}

fn protect_new_files(repo: &Path, from: &str, to: &str) -> Result<()> {
    let new = names_between(repo, "--diff-filter=A", from, to)?;
    protect_paths(repo, Some(to), new.split('\0').filter(|p| !p.is_empty()))
}

/// The same for a merge into HEAD, which keeps what `to` never had.
pub fn protect_from_merge(repo: &Path, to: &str) -> Result<()> {
    let base = git::run_text(repo, &["merge-base", "HEAD", to]).unwrap_or_default();
    let base = base.lines().next().unwrap_or("HEAD");
    protect_hidden_edits(repo, base, to)?;
    protect_new_files(repo, "HEAD", to)
}

/// Like `protect_local_files`, for changes that are merged into files Git already manages. A file
/// that only changes counts too: where the branch does not have it, Git writes all of it.
pub fn protect_untracked_files(repo: &Path, from: &str, to: &str) -> Result<()> {
    protect_hidden_edits(repo, from, to)?;
    let touched = names_between(repo, "--diff-filter=AMT", from, to)?;
    let tracked = git::run_text(repo, &["ls-files", "-z"])?;
    let tracked: HashSet<&str> = tracked.split('\0').collect();
    protect_paths(
        repo,
        Some(to),
        touched
            .split('\0')
            .filter(|p| !p.is_empty() && !tracked.contains(p)),
    )
}

fn names_between(repo: &Path, filter: &str, from: &str, to: &str) -> Result<String> {
    git::run_text(
        repo,
        &[
            "diff",
            "--name-only",
            "--no-renames",
            filter,
            "-z",
            from,
            to,
            "--",
        ],
    )
}

/// Edited files that Git was told to take for unchanged (`--assume-unchanged`). It neither
/// reports them nor hesitates to replace them.
pub fn hidden_edits(repo: &Path) -> Result<Vec<String>> {
    let text = git::run_text(repo, &["ls-files", "-v", "-z"])?;
    // "h path"; a small letter stands for the mark.
    let marked = (text
        .split('\0')
        .filter(|r| r.starts_with(|c: char| c.is_ascii_lowercase())))
    .filter_map(|r| r.get(2..));
    let root = git::root(repo)?;
    let mut edited = Vec::new();
    for path in marked {
        let entry = git::run_text(repo, &["--literal-pathspecs", "ls-files", "-s", "-z", "--", path])?;
        let file = root.join(path);
        let same = file.symlink_metadata().is_ok_and(|m| m.is_file())
            && git::run_text(&root, &["hash-object", "--", path])
                .is_ok_and(|id| entry.split(' ').nth(1) == Some(id.trim()));
        if !same && file.symlink_metadata().is_ok() {
            edited.push(path.to_owned());
        }
    }
    Ok(edited)
}

fn protect_hidden_edits(repo: &Path, from: &str, to: &str) -> Result<()> {
    let edited = hidden_edits(repo)?;
    if edited.is_empty() {
        return Ok(());
    }
    let touched = names_between(repo, "--diff-filter=AMTD", from, to)?;
    let touched: HashSet<&str> = touched.split('\0').collect();
    let lost: Vec<&str> = (edited.iter().map(String::as_str))
        .filter(|p| touched.contains(p))
        .collect();
    if lost.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(Kind::Overwrite, lost.join("\n")))
    }
}

/// A file or link where a folder of `path` has to be.
pub fn file_above(root: &Path, path: &str) -> Option<String> {
    let folders = path.match_indices('/').map(|(at, _)| &path[..at]);
    (folders.into_iter())
        .find(|f| root.join(f).symlink_metadata().is_ok_and(|m| !m.is_dir()))
        .map(str::to_owned)
}

/// Refuses if one of `paths`, which Git is about to create, is on disk already. What Git manages
/// itself does not count: it checks that for unsaved changes. Nor does a file that already looks
/// like the one in `to`.
pub fn protect_paths<'a>(repo: &Path, to: Option<&str>, paths: impl Iterator<Item = &'a str>) -> Result<()> {
    let root = git::root(repo)?;
    let mut tracked: Option<HashSet<String>> = None;
    let mut is_tracked = |test: &dyn Fn(&HashSet<String>) -> bool| -> Result<bool> {
        if tracked.is_none() {
            let text = git::run_text(repo, &["ls-files", "-z"])?;
            tracked = Some(text.split('\0').map(str::to_owned).collect());
        }
        Ok(tracked.as_ref().is_some_and(test))
    };
    let mut taken = Vec::new();
    for path in paths {
        if let Some(file) = file_above(&root, path) {
            if !is_tracked(&|t| t.contains(&file))? {
                taken.push(path);
            }
            continue;
        }
        let Ok(there) = root.join(path).symlink_metadata() else {
            continue;
        };
        let managed = if there.is_dir() {
            // Lists ignored files as well.
            let folder = format!("{path}/");
            let args = ["--literal-pathspecs", "ls-files", "--others", "-z", "--", &folder];
            git::run(repo, &args)?.is_empty() && is_tracked(&|t| t.iter().any(|p| p.starts_with(&folder)))?
        } else {
            // On most Macs and on Windows, "Readme" is found where only "README" exists.
            !is_exact(&root.join(path))
                && is_tracked(&|t| t.iter().any(|p| p.to_lowercase() == path.to_lowercase()))?
        };
        let same = to.is_some_and(|to| there.is_file() && is_same(repo, &root, to, path));
        if !managed && !same {
            taken.push(path);
        }
    }
    taken.sort_unstable();
    taken.dedup();
    if taken.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(Kind::Overwrite, taken.join("\n")))
    }
}

fn is_same(repo: &Path, root: &Path, to: &str, path: &str) -> bool {
    let theirs = git::run_text(
        repo,
        &["rev-parse", "--verify", "--quiet", &format!("{to}:{path}")],
    );
    let ours = git::run_text(root, &["hash-object", "--", path]);
    matches!((ours, theirs), (Ok(a), Ok(b)) if a == b)
}

/// The name on disk has the same capital letters.
fn is_exact(file: &Path) -> bool {
    let entries = file.parent().and_then(|folder| folder.read_dir().ok());
    entries
        .is_none_or(|mut e| e.any(|e| e.is_ok_and(|e| Some(e.file_name().as_os_str()) == file.file_name())))
}

fn config(repo: &Path, key: &str) -> Option<String> {
    let value = git::run_text(repo, &["config", "--get", key]).ok()?;
    Some(value.trim().to_owned()).filter(|v| !v.is_empty())
}

/// Where a branch is pushed to.
pub struct PushTarget {
    /// The name of a remote, or an address.
    pub remote: String,
    /// The full name of the branch there.
    pub name: String,
    /// It has no upstream yet, so this becomes one.
    is_new: bool,
}

pub fn push_target(repo: &Path, branch: &str) -> Result<PushTarget> {
    let here = format!("refs/heads/{branch}");
    let upstream = config(repo, &format!("branch.{branch}.remote"))
        .zip(config(repo, &format!("branch.{branch}.merge")))
        .filter(|(remote, _)| remote != ".");
    // Someone who works from a fork sets one of these to keep pushes away from the original.
    let push_remote =
        config(repo, &format!("branch.{branch}.pushRemote")).or_else(|| config(repo, "remote.pushDefault"));
    let is_new = push_remote.is_none() && upstream.is_none();
    let (remote, name) = match (push_remote, upstream) {
        (Some(remote), Some((up, merge))) if remote == up => (remote, merge),
        (Some(remote), _) => (remote, here),
        (None, Some(upstream)) => upstream,
        (None, None) => {
            let remotes = git::run_text(repo, &["remote"])?;
            let remote = remotes
                .lines()
                .find(|r| *r == "origin")
                .or_else(|| remotes.lines().next())
                .ok_or_else(|| AppError::new(Kind::NoRemote, ""))?;
            (remote.to_owned(), here)
        }
    };
    Ok(PushTarget { remote, name, is_new })
}

/// Never forces: if the server has commits we lack, the push is refused.
pub fn push(repo: &Path) -> Result<()> {
    let branch = git::summary(repo)?
        .branch
        .ok_or_else(|| AppError::new(Kind::Detached, ""))?;
    let to = push_target(repo, &branch)?;
    let mut args = vec!["push", "--quiet"];
    if to.is_new {
        args.push("--set-upstream");
    }
    let what = format!("refs/heads/{branch}:{}", to.name);
    args.extend([to.remote.as_str(), &what]);
    git::write(repo, &args, b"")
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    use crate::git::tests::{git, sample};

    fn read(repo: &Path, spec: &str) -> String {
        git::run_text(repo, &["show", spec]).unwrap()
    }

    fn numbered(n: std::ops::RangeInclusive<u32>) -> String {
        n.map(|i| format!("{i}\n")).collect()
    }

    fn with_file(content: &str) -> tempfile::TempDir {
        let dir = sample();
        fs::write(dir.path().join("a.txt"), content).unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-qm", "a"]);
        dir
    }

    /// Numbers of the diff lines that equal one of `wanted`.
    fn pick(diff: &str, wanted: &[&str]) -> Vec<usize> {
        let found: Vec<usize> = (diff.lines().enumerate())
            .filter(|(_, l)| wanted.contains(l))
            .map(|(n, _)| n)
            .collect();
        assert_eq!(found.len(), wanted.len(), "{diff}");
        found
    }

    fn move_lines(repo: &Path, area: Area, wanted: &[&str]) {
        let d = diff(repo, area, "a.txt", None).unwrap();
        let lines = pick(&d.diff.text, wanted);
        stage_lines(repo, area, "a.txt", &d.id, &lines).unwrap();
    }

    #[test]
    fn lists_both_sides_of_a_file() {
        let dir = with_file("1\n");
        let p = dir.path();
        fs::write(p.join("a.txt"), "2\n").unwrap();
        stage(p, &["a.txt".into()]).unwrap();
        fs::write(p.join("a.txt"), "3\n").unwrap();
        fs::write(p.join("iki kelime.txt"), "x").unwrap();
        git(p, &["mv", "çay.txt", "kahve.txt"]);
        let c = changes(p).unwrap();
        let found = |list: &[Change], path: &str| list.iter().find(|c| c.path == path).map(|c| c.kind);
        assert_eq!(found(&c.staged, "a.txt"), Some(ChangeKind::Modified));
        assert_eq!(found(&c.staged, "kahve.txt"), Some(ChangeKind::Renamed));
        assert_eq!(
            c.staged.iter().find_map(|c| c.old_path.as_deref()),
            Some("çay.txt")
        );
        assert_eq!(found(&c.unstaged, "a.txt"), Some(ChangeKind::Modified));
        assert_eq!(found(&c.unstaged, "iki kelime.txt"), Some(ChangeKind::Untracked));
        assert_eq!(c.unstaged.len(), 2);
    }

    #[test]
    fn stages_and_unstages_odd_names() {
        let dir = sample();
        let p = dir.path();
        // `*` would match everything if it were read as a pattern.
        let names = ["[a]b.txt", "-x", "son boşluk "];
        for n in names {
            fs::write(p.join(n), "x\n").unwrap();
        }
        stage(p, &["[a]b.txt".into(), "-x".into()]).unwrap();
        assert_eq!(changes(p).unwrap().staged.len(), 2);
        unstage(p, &["-x".into()]).unwrap();
        assert_eq!(changes(p).unwrap().staged.len(), 1);
        let d = diff(p, Area::Untracked, "-x", None).unwrap();
        assert!(d.diff.text.contains("+x"), "{}", d.diff.text);
    }

    #[test]
    fn unstages_before_the_first_commit() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        fs::write(dir.path().join("a"), "x").unwrap();
        stage(dir.path(), &["a".into()]).unwrap();
        unstage(dir.path(), &["a".into()]).unwrap();
        assert!(changes(dir.path()).unwrap().staged.is_empty());
        assert!(dir.path().join("a").exists());
    }

    #[test]
    fn rejects_paths_outside_and_empty_lists() {
        let dir = sample();
        for path in ["../x", "/etc/passwd", "", "a/../../x", "."] {
            assert!(stage(dir.path(), &[path.into()]).is_err(), "{path}");
            assert!(diff(dir.path(), Area::Untracked, path, None).is_err(), "{path}");
        }
        assert!(stage(dir.path(), &[]).is_err());
        assert!(unstage(dir.path(), &[]).is_err());
    }

    #[test]
    fn moves_single_lines_between_index_and_file() {
        let dir = with_file("1\n2\n3\n");
        let p = dir.path();
        fs::write(p.join("a.txt"), "1\nB\n3\nyeni\n").unwrap();
        move_lines(p, Area::Unstaged, &["+yeni"]);
        assert_eq!(read(p, ":a.txt"), "1\n2\n3\nyeni\n");
        move_lines(p, Area::Unstaged, &["-2", "+B"]);
        assert_eq!(read(p, ":a.txt"), "1\nB\n3\nyeni\n");
        move_lines(p, Area::Staged, &["-2", "+B"]);
        assert_eq!(read(p, ":a.txt"), "1\n2\n3\nyeni\n");
        // The file itself is never touched.
        assert_eq!(fs::read_to_string(p.join("a.txt")).unwrap(), "1\nB\n3\nyeni\n");
    }

    #[test]
    fn moves_lines_from_a_later_hunk() {
        let dir = with_file(&numbered(1..=40));
        let p = dir.path();
        let edited = numbered(1..=40)
            .replacen("3\n", "3\nx\ny\n", 1)
            .replacen("\n20\n", "\n", 1)
            .replacen("\n35\n", "\n35\nz\n", 1);
        fs::write(p.join("a.txt"), &edited).unwrap();
        move_lines(p, Area::Unstaged, &["+z"]);
        assert_eq!(
            read(p, ":a.txt"),
            numbered(1..=40).replacen("\n35\n", "\n35\nz\n", 1)
        );
        move_lines(p, Area::Unstaged, &["+x", "-20"]);
        move_lines(p, Area::Unstaged, &["+y"]);
        assert_eq!(read(p, ":a.txt"), edited);
        move_lines(p, Area::Staged, &["+z"]);
        move_lines(p, Area::Staged, &["+x", "+y", "-20"]);
        assert_eq!(read(p, ":a.txt"), numbered(1..=40));
    }

    /// Every choice of lines must give the index exactly those changes, in both directions.
    #[test]
    fn any_choice_of_lines_is_exact() {
        let (before, after) = ("a\nb\nc\nd\n", "a\nX\nc\nY\nd\nZ\n");
        for mask in 1u32..32 {
            let dir = with_file(before);
            let p = dir.path();
            fs::write(p.join("a.txt"), after).unwrap();
            let d = diff(p, Area::Unstaged, "a.txt", None).unwrap();
            let all = pick(&d.diff.text, &["-b", "+X", "+Y", "+Z"]);
            let chosen: Vec<usize> = (0..4).filter(|i| mask & (1 << i) != 0).map(|i| all[i]).collect();
            if chosen.is_empty() {
                continue;
            }
            let has = |i: usize| chosen.contains(&all[i]);
            let expect = |b: bool, x: bool, y: bool, z: bool| {
                let part = |on: bool, s: &'static str| if on { s } else { "" };
                [
                    "a\n",
                    part(b, "b\n"),
                    part(x, "X\n"),
                    "c\n",
                    part(y, "Y\n"),
                    "d\n",
                    part(z, "Z\n"),
                ]
                .concat()
            };
            stage_lines(p, Area::Unstaged, "a.txt", &d.id, &chosen).unwrap();
            assert_eq!(
                read(p, ":a.txt"),
                expect(!has(0), has(1), has(2), has(3)),
                "{mask}"
            );

            stage(p, &["a.txt".into()]).unwrap();
            let d = diff(p, Area::Staged, "a.txt", None).unwrap();
            stage_lines(p, Area::Staged, "a.txt", &d.id, &chosen).unwrap();
            assert_eq!(
                read(p, ":a.txt"),
                expect(has(0), !has(1), !has(2), !has(3)),
                "undo {mask}"
            );
        }
    }

    #[test]
    fn lines_without_final_newline_and_with_crlf() {
        let dir = with_file("1\r\n2");
        let p = dir.path();
        git(p, &["config", "core.autocrlf", "false"]);
        fs::write(p.join("a.txt"), "0\r\n1\r\n2").unwrap();
        move_lines(p, Area::Unstaged, &["+0"]);
        assert_eq!(read(p, ":a.txt"), "0\r\n1\r\n2");
    }

    #[test]
    fn refuses_lines_of_an_outdated_diff() {
        let dir = with_file("1\n");
        let p = dir.path();
        fs::write(p.join("a.txt"), "2\n").unwrap();
        let d = diff(p, Area::Unstaged, "a.txt", None).unwrap();
        fs::write(p.join("a.txt"), "3\n").unwrap();
        let e = stage_lines(p, Area::Unstaged, "a.txt", &d.id, &[5]).unwrap_err();
        assert_eq!(e.kind, Kind::Outdated);
    }

    pub fn identify(repo: &Path) {
        git(repo, &["config", "user.name", "Ayşe"]);
        git(repo, &["config", "user.email", "a@b.c"]);
        git(repo, &["config", "commit.gpgsign", "false"]);
    }

    #[test]
    fn commits_and_amends() {
        let dir = with_file("1\n");
        let p = dir.path();
        identify(p);
        fs::write(p.join("a.txt"), "2\n").unwrap();
        assert!(commit(p, "nothing staged", false).is_err());
        stage(p, &["a.txt".into()]).unwrap();
        commit(p, "#12: toplamı düzelt\n\nayrıntı", false).unwrap();
        assert_eq!(last_message(p).unwrap(), "#12: toplamı düzelt\n\nayrıntı");
        commit(p, "yeni metin", true).unwrap();
        assert_eq!(last_message(p).unwrap(), "yeni metin");
        assert_eq!(git::log(p, 0, 10).unwrap().len(), 3);
        assert!(commit(p, "  ", true).is_err());
    }

    /// A server and two clones of it.
    pub fn team() -> (tempfile::TempDir, std::path::PathBuf, std::path::PathBuf) {
        let root = tempfile::tempdir().unwrap();
        let p = root.path();
        git(p, &["init", "-q", "--bare", "-b", "main", "server.git"]);
        for name in ["ali", "veli"] {
            git(p, &["clone", "-q", "server.git", name]);
            identify(&p.join(name));
        }
        let (ali, veli) = (p.join("ali"), p.join("veli"));
        git(&ali, &["switch", "-qC", "main"]);
        add(&ali, "ortak.txt", "1\n");
        push(&ali).unwrap();
        git(&veli, &["fetch", "-q"]);
        git(&veli, &["switch", "-qC", "main", "origin/main"]);
        (root, ali, veli)
    }

    pub fn add(repo: &Path, file: &str, content: &str) {
        fs::write(repo.join(file), content).unwrap();
        stage(repo, &[file.into()]).unwrap();
        commit(repo, file, false).unwrap();
    }

    #[test]
    fn settings_do_not_change_what_a_pull_does() {
        for (key, value) in [
            ("merge.autoStash", "true"),
            ("branch.main.mergeOptions", "--squash"),
        ] {
            let (_root, ali, veli) = team();
            add(&ali, "ortak.txt", "2\n");
            push(&ali).unwrap();
            git(&veli, &["config", key, value]);
            fs::write(veli.join("ortak.txt"), "yarım\n").unwrap();
            assert_eq!(pull(&veli, PullMode::Ask).unwrap_err().kind, Kind::Overwrite);
            assert_eq!(fs::read_to_string(veli.join("ortak.txt")).unwrap(), "yarım\n");
            git(&veli, &["restore", "ortak.txt"]);
            pull(&veli, PullMode::Ask).unwrap();
            let s = git::summary(&veli).unwrap();
            assert_eq!((s.behind, s.changed), (0, 0), "{key}");
        }
    }

    #[test]
    fn publishes_then_pushes_and_pulls() {
        let (_root, ali, veli) = team();
        assert_eq!(
            git::summary(&ali).unwrap().upstream.as_deref(),
            Some("origin/main")
        );
        add(&ali, "a", "a");
        push(&ali).unwrap();
        // Files that are not committed yet survive a pull.
        fs::write(veli.join("yarım.txt"), "iş").unwrap();
        pull(&veli, PullMode::Ask).unwrap();
        assert!(veli.join("a").exists());
        assert_eq!(fs::read_to_string(veli.join("yarım.txt")).unwrap(), "iş");
        assert_eq!(commit(&veli, "x", true).unwrap_err().kind, Kind::AlreadyPushed);
    }

    #[test]
    fn diverged_branches_need_a_decision() {
        let (_root, ali, veli) = team();
        add(&ali, "a", "a");
        push(&ali).unwrap();
        add(&veli, "v", "v");
        assert_eq!(push(&veli).unwrap_err().kind, Kind::Rejected);
        assert_eq!(pull(&veli, PullMode::Ask).unwrap_err().kind, Kind::Diverged);
        assert!(!veli.join("a").exists());
        fs::write(veli.join("ortak.txt"), "yarım\n").unwrap();
        assert_eq!(pull(&veli, PullMode::Merge).unwrap_err().kind, Kind::Uncommitted);
        fs::write(veli.join("ortak.txt"), "1\n").unwrap();
        pull(&veli, PullMode::Merge).unwrap();
        assert!(veli.join("a").exists() && veli.join("v").exists());
        push(&veli).unwrap();
    }

    #[test]
    fn a_conflicting_merge_is_undone() {
        let (_root, ali, veli) = team();
        add(&ali, "ortak.txt", "ali\n");
        push(&ali).unwrap();
        add(&veli, "ortak.txt", "veli\n");
        let before = git::log(&veli, 0, 1).unwrap()[0].sha.clone();
        assert_eq!(pull(&veli, PullMode::Merge).unwrap(), Outcome::Conflicts);
        assert_eq!(pull(&veli, PullMode::Ask).unwrap_err().kind, Kind::Unfinished);
        history::abort(&veli).unwrap();
        assert_eq!(fs::read_to_string(veli.join("ortak.txt")).unwrap(), "veli\n");
        assert_eq!(
            git::run_text(&veli, &["rev-parse", "HEAD"]).unwrap().trim(),
            before
        );
        let c = changes(&veli).unwrap();
        assert!(c.staged.is_empty() && c.unstaged.is_empty());
    }

    #[test]
    fn a_pull_keeps_ignored_files() {
        let (_root, ali, veli) = team();
        add(&ali, ".gitignore", ".env\nbuild\n");
        push(&ali).unwrap();
        pull(&veli, PullMode::Ask).unwrap();
        fs::write(veli.join(".env"), "gizli").unwrap();
        fs::write(veli.join("build"), "dosya").unwrap();
        fs::write(ali.join(".env"), "ekip").unwrap();
        fs::create_dir(ali.join("build")).unwrap();
        fs::write(ali.join("build/x"), "x").unwrap();
        git(&ali, &["add", "-f", ".env", "build/x"]);
        commit(&ali, "env", false).unwrap();
        push(&ali).unwrap();

        let kept = || {
            assert_eq!(fs::read_to_string(veli.join(".env")).unwrap(), "gizli");
            assert_eq!(fs::read_to_string(veli.join("build")).unwrap(), "dosya");
        };
        let e = pull(&veli, PullMode::Ask).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, ".env\nbuild/x"));
        kept();
        add(&veli, "v", "v");
        assert_eq!(pull(&veli, PullMode::Merge).unwrap_err().kind, Kind::Overwrite);
        kept();
        fs::remove_file(veli.join("build")).unwrap();
        fs::rename(veli.join(".env"), veli.join("yedek")).unwrap();
        pull(&veli, PullMode::Merge).unwrap();
        assert_eq!(fs::read_to_string(veli.join(".env")).unwrap(), "ekip");
    }

    #[test]
    fn a_pull_keeps_uncommitted_changes() {
        let (_root, ali, veli) = team();
        add(&ali, "ortak.txt", "ali\n");
        push(&ali).unwrap();
        fs::write(veli.join("ortak.txt"), "yarım\n").unwrap();
        let e = pull(&veli, PullMode::Ask).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "ortak.txt"));
        assert_eq!(fs::read_to_string(veli.join("ortak.txt")).unwrap(), "yarım\n");
    }

    /// In both cases the interface has to offer publishing, not a disabled push.
    #[test]
    fn a_missing_server_branch_can_be_published() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path();
        git(p, &["init", "-q", "--bare", "-b", "main", "server.git"]);
        git(p, &["clone", "-q", "server.git", "ali"]);
        let ali = p.join("ali");
        identify(&ali);
        add(&ali, "a", "a");
        assert_eq!(git::summary(&ali).unwrap().upstream, None);
        push(&ali).unwrap();
        let branch = git::summary(&ali).unwrap().branch.unwrap();
        assert_eq!(
            git::summary(&ali).unwrap().upstream,
            Some(format!("origin/{branch}"))
        );
        // Deleted on the server, for example after its request was merged.
        git(
            &p.join("server.git"),
            &["update-ref", "-d", &format!("refs/heads/{branch}")],
        );
        git(&ali, &["fetch", "-q", "--prune"]);
        let s = git::summary(&ali).unwrap();
        assert_eq!((s.upstream, s.has_remote), (None, true));
        commit(&ali, "still only here", true).unwrap();
        push(&ali).unwrap();
        assert!(git::summary(&ali).unwrap().upstream.is_some());
    }

    #[test]
    fn a_fork_pushes_to_its_own_remote() {
        let (root, ali, _) = team();
        git(root.path(), &["init", "-q", "--bare", "fork.git"]);
        git(&ali, &["remote", "add", "fork", "../fork.git"]);
        git(&ali, &["config", "remote.pushDefault", "fork"]);
        add(&ali, "a", "a");
        push(&ali).unwrap();
        let count = |repo: &str| {
            let refs = git::run_text(&root.path().join(repo), &["rev-list", "--count", "main"]).unwrap();
            refs.trim().to_owned()
        };
        assert_eq!(
            (count("fork.git").as_str(), count("server.git").as_str()),
            ("2", "1")
        );
    }

    #[test]
    fn needs_a_branch_and_a_remote_to_push() {
        let dir = sample();
        assert_eq!(push(dir.path()).unwrap_err().kind, Kind::NoRemote);
        git(dir.path(), &["checkout", "-q", "--detach"]);
        assert_eq!(push(dir.path()).unwrap_err().kind, Kind::Detached);
    }
}
