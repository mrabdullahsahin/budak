//! Throwing changes away, with a way back.
//!
//! What is discarded is first saved as a commit under `refs/budak/discarded`. That ref is not a
//! branch: it is never shown, never pushed, and its log works like the stash, so Git itself
//! cleans up entries after about a month.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU32, Ordering},
};

use serde::Serialize;

use crate::{
    error::{AppError, Kind, Result},
    git,
    work::{self, Area, ChangeKind},
};

const REF: &str = "refs/budak/discarded";

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Discarded {
    /// Its difference to the parent is what was thrown away.
    pub sha: String,
    pub date: i64,
    pub note: String,
}

/// An index of our own, so the user's is not touched while something is being saved.
struct Scratch<'a> {
    repo: &'a Path,
    file: PathBuf,
}

impl<'a> Scratch<'a> {
    fn new(repo: &'a Path, tree: Option<&str>) -> Result<Self> {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let name = format!(
            "budak-index-{}-{}",
            std::process::id(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        );
        let file = std::path::absolute(git::git_path(repo, &name)?)?;
        let scratch = Self { repo, file };
        scratch.git(&["read-tree", tree.unwrap_or("--empty")], b"")?;
        Ok(scratch)
    }

    fn git(&self, args: &[&str], input: &[u8]) -> Result<String> {
        let env = [("GIT_INDEX_FILE", self.file.as_os_str())];
        let out = git::run_env(self.repo, args, input, &env)?;
        Ok(String::from_utf8_lossy(&out).trim().to_owned())
    }

    fn add(&self, list: &[u8]) -> Result<()> {
        let args = [
            "--literal-pathspecs",
            "add",
            "-A",
            "-f",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        self.git(&args, list).map(drop)
    }

    fn tree(&self) -> Result<String> {
        self.git(&["write-tree"], b"")
    }
}

impl Drop for Scratch<'_> {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.file);
        let _ = fs::remove_file(self.file.with_extension("lock"));
    }
}

fn commit_tree(repo: &Path, tree: &str, parent: Option<&str>, note: &str) -> Result<String> {
    let mut args = vec!["commit-tree", tree, "-m", note];
    if let Some(p) = parent {
        args.extend(["-p", p]);
    }
    // These commits are for Budak only, so they must not depend on the user's name being set.
    let env: Vec<(&str, &std::ffi::OsStr)> = [
        ("GIT_AUTHOR_NAME", "Budak"),
        ("GIT_AUTHOR_EMAIL", "budak@localhost"),
        ("GIT_COMMITTER_NAME", "Budak"),
        ("GIT_COMMITTER_EMAIL", "budak@localhost"),
    ]
    .iter()
    .map(|(k, v)| (*k, v.as_ref()))
    .collect();
    let out = git::run_env(repo, &args, b"", &env)?;
    Ok(String::from_utf8_lossy(&out).trim().to_owned())
}

fn record(repo: &Path, before: &str, after: &str, note: &str) -> Result<String> {
    // Git refuses an empty note, and commits can have an empty subject.
    let note = if note.trim().is_empty() { "…" } else { note };
    let head = git::run_text(repo, &["rev-parse", "--verify", "--quiet", "HEAD"]).ok();
    let base = commit_tree(repo, after, head.as_deref().map(str::trim), note)?;
    let sha = commit_tree(repo, before, Some(&base), note)?;
    let identity: [(&str, &std::ffi::OsStr); 2] = [
        ("GIT_COMMITTER_NAME", "Budak".as_ref()),
        ("GIT_COMMITTER_EMAIL", "budak@localhost".as_ref()),
    ];
    git::run_env(
        repo,
        &["update-ref", "--create-reflog", "-m", note, REF, &sha],
        b"",
        &identity,
    )?;
    Ok(sha)
}

/// Saves the current content of `paths` without changing anything. For actions that are about to
/// replace files while a merge is unfinished.
pub fn keep(repo: &Path, paths: &[String], note: &str) -> Result<()> {
    if paths.is_empty() {
        return Ok(());
    }
    let head = git::has_head(repo).then_some("HEAD");
    let scratch = Scratch::new(repo, head)?;
    let after = scratch.tree()?;
    // Git refuses names that are neither on disk nor in the last commit.
    let root = git::root(repo)?;
    let known = scratch.git(&["ls-files", "-z"], b"")?;
    let known: HashSet<&str> = known.split('\0').collect();
    let paths: Vec<String> = (paths.iter())
        .filter(|p| known.contains(p.as_str()) || root.join(p).symlink_metadata().is_ok())
        .cloned()
        .collect();
    if paths.is_empty() {
        return Ok(());
    }
    scratch.add(&work::path_list(&paths)?)?;
    let before = scratch.tree()?;
    if before != after {
        record(repo, &before, &after, note)?;
    }
    Ok(())
}

/// Saves what is staged but looks different on disk by now, so `keep` would miss it.
pub fn keep_staged(repo: &Path, note: &str) -> Result<()> {
    let known = git::run_text(repo, &["diff-files", "--name-only", "--no-renames", "-z", "--"])?;
    let known: HashSet<&str> = known.split('\0').filter(|p| !p.is_empty()).collect();
    let entries = git::run_text(repo, &["ls-files", "--stage", "-z"])?;
    // Stage 0 stands for files without a conflict.
    let picked: String = (entries.split('\0'))
        .filter(|e| (e.split_once('\t')).is_some_and(|(info, p)| info.ends_with(" 0") && known.contains(p)))
        .map(|e| format!("{e}\0"))
        .collect();
    if picked.is_empty() {
        return Ok(());
    }
    let scratch = Scratch::new(repo, git::has_head(repo).then_some("HEAD"))?;
    let after = scratch.tree()?;
    scratch.git(&["update-index", "-z", "--index-info"], picked.as_bytes())?;
    let before = scratch.tree()?;
    if before != after {
        record(repo, &before, &after, note)?;
    }
    Ok(())
}

/// What is staged, as a tree. With conflicts there is no such thing.
fn staged_tree(repo: &Path) -> Result<String> {
    if !git::run(repo, &["ls-files", "--unmerged"])?.is_empty() {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    Ok(git::run_text(repo, &["write-tree"])?.trim().to_owned())
}

fn note_for(paths: &[String]) -> String {
    match paths {
        [one] => one.clone(),
        [first, rest @ ..] => format!("{first} +{}", rest.len()),
        [] => String::new(),
    }
}

/// Returns files to what is staged, or to the last commit if nothing is. New files are deleted.
pub fn discard(repo: &Path, paths: &[String]) -> Result<Discarded> {
    let list = work::path_list(paths)?;
    let changes = work::changes(repo)?;
    let root = git::root(repo)?;
    let (mut new, mut known, mut announced) = (Vec::new(), Vec::new(), Vec::new());
    for path in paths {
        let change = (changes.unstaged.iter())
            .find(|c| c.path == *path)
            .ok_or_else(|| AppError::new(Kind::Outdated, path))?;
        // The content of another repository inside this one cannot be saved.
        if root.join(path).symlink_metadata().is_ok_and(|m| m.is_dir()) {
            return Err(AppError::new(Kind::Invalid, format!("{path} is a repository")));
        }
        match change.kind {
            ChangeKind::Conflicted => return Err(AppError::new(Kind::Unfinished, "")),
            ChangeKind::Untracked => new.push(path.clone()),
            // Announced with `git add -N`: the index has only its name.
            ChangeKind::Added => {
                announced.push(path.clone());
                new.push(path.clone());
            }
            _ => known.push(path.clone()),
        }
    }
    // Bringing a file back would delete whatever took the place of its folder.
    let covered: Vec<&str> = (known.iter().map(String::as_str))
        .filter(|p| work::file_above(&root, p).is_some())
        .collect();
    if !covered.is_empty() {
        return Err(AppError::new(Kind::Overwrite, covered.join("\n")));
    }
    let staged = staged_tree(repo)?;
    let scratch = Scratch::new(repo, Some(&staged))?;
    scratch.add(&list)?;
    let before = scratch.tree()?;
    let sha = record(repo, &before, &staged, &note_for(paths))?;

    if !known.is_empty() {
        let args = [
            "--literal-pathspecs",
            "restore",
            "--worktree",
            "--quiet",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        git::write(repo, &args, &work::path_list(&known)?)?;
    }
    if !announced.is_empty() {
        let args = ["update-index", "--force-remove", "-z", "--stdin"];
        git::write(repo, &args, &work::path_list(&announced)?)?;
    }
    for path in &new {
        fs::remove_file(root.join(path))?;
    }
    find(repo, &sha)
}

/// Throws away only the chosen lines. `lines` belong to the diff `id`, as in `stage_lines`.
pub fn discard_lines(repo: &Path, path: &str, id: &str, lines: &[usize]) -> Result<Discarded> {
    let patch = work::chosen_patch(repo, Area::Unstaged, path, id, lines, true)?;
    let staged = staged_tree(repo)?;
    let scratch = Scratch::new(repo, Some(&staged))?;
    scratch.add(&work::path_list(&[path.to_owned()])?)?;
    let before = scratch.tree()?;
    let apply = ["apply", "--reverse", "--whitespace=nowarn"];
    scratch.git(&[&apply[..], &["--cached", "-"]].concat(), &patch)?;
    let sha = record(repo, &before, &scratch.tree()?, path)?;
    git::write(repo, &[&apply[..], &["-"]].concat(), &patch)?;
    find(repo, &sha)
}

pub fn list(repo: &Path) -> Result<Vec<Discarded>> {
    if git::run(repo, &["show-ref", "--verify", "--quiet", REF]).is_err() {
        return Ok(Vec::new());
    }
    let text = git::run_text(repo, &["log", "-g", "-z", "--format=%H%x1f%ct%x1f%gs", REF, "--"])?;
    Ok(text
        .split('\0')
        .filter_map(|r| {
            let mut f = r.splitn(3, '\x1f');
            Some(Discarded {
                sha: f.next().filter(|s| !s.is_empty())?.to_owned(),
                date: f.next()?.parse().ok()?,
                note: f.next()?.to_owned(),
            })
        })
        .collect())
}

fn find(repo: &Path, sha: &str) -> Result<Discarded> {
    (list(repo)?.into_iter())
        .find(|d| d.sha == sha)
        .ok_or_else(|| AppError::new(Kind::StashGone, ""))
}

/// Puts the changes back into the files. Nothing happens if they do not fit any more; the entry
/// stays, so its content can still be read.
pub fn put_back(repo: &Path, sha: &str) -> Result<()> {
    find(repo, sha)?;
    let patch = git::run(
        repo,
        &[
            "diff",
            "--binary",
            "--full-index",
            "--no-renames",
            "--no-color",
            "--no-ext-diff",
            "--no-textconv",
            "--src-prefix=a/",
            "--dst-prefix=b/",
            &format!("{sha}^"),
            sha,
            "--",
        ],
    )?;
    if !patch.is_empty() {
        git::write(repo, &["apply", "--whitespace=nowarn", "-"], &patch)
            .map_err(|e| AppError::new(Kind::NoLongerFits, e.message))?;
    }
    forget(repo, sha)
}

/// Removes the entry for good.
pub fn forget(repo: &Path, sha: &str) -> Result<()> {
    let all = list(repo)?;
    let at = (all.iter().position(|d| d.sha == sha)).ok_or_else(|| AppError::new(Kind::StashGone, ""))?;
    if all.len() == 1 {
        return git::write(repo, &["update-ref", "-d", REF], b"");
    }
    let entry = format!("{REF}@{{{at}}}");
    git::write(
        repo,
        &["reflog", "delete", "--rewrite", "--updateref", &entry],
        b"",
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        git::tests::{git, sample},
        work::tests::{add, identify},
    };

    fn repo() -> tempfile::TempDir {
        let dir = sample();
        identify(dir.path());
        add(dir.path(), "a.txt", "1\n2\n3\n4\n5\n6\n7\n8\n");
        dir
    }

    fn text(repo: &Path, file: &str) -> String {
        fs::read_to_string(repo.join(file)).unwrap()
    }

    fn status(repo: &Path) -> String {
        git::run_text(repo, &["status", "--porcelain", "-uall"]).unwrap()
    }

    fn paths(names: &[&str]) -> Vec<String> {
        names.iter().map(|n| (*n).to_owned()).collect()
    }

    fn lines(repo: &Path, file: &str, wanted: &[&str]) -> Result<Discarded> {
        let d = work::diff(repo, Area::Unstaged, file, None).unwrap();
        let picked: Vec<usize> = (d.diff.text.lines().enumerate())
            .filter(|(_, l)| wanted.contains(l))
            .map(|(n, _)| n)
            .collect();
        assert_eq!(picked.len(), wanted.len());
        discard_lines(repo, file, &d.id, &picked)
    }

    #[test]
    fn every_kind_of_change_goes_and_comes_back() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "değişti\n").unwrap();
        fs::remove_file(p.join("çay.txt")).unwrap();
        fs::create_dir(p.join("yeni klasör")).unwrap();
        fs::write(p.join("yeni klasör/ü.bin"), [0, 159, 146, 150]).unwrap();
        fs::write(p.join("kalan.txt"), "kalsın").unwrap();
        let before = status(p);

        let d = discard(p, &paths(&["a.txt", "çay.txt", "yeni klasör/ü.bin"])).unwrap();
        assert_eq!(d.note, "a.txt +2");
        assert_eq!(status(p), "?? kalan.txt\n");
        assert_eq!(text(p, "a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n");
        assert!(!p.join("yeni klasör/ü.bin").exists());

        put_back(p, &d.sha).unwrap();
        assert_eq!(status(p), before);
        assert_eq!(text(p, "a.txt"), "değişti\n");
        assert_eq!(fs::read(p.join("yeni klasör/ü.bin")).unwrap(), [0, 159, 146, 150]);
        assert!(list(p).unwrap().is_empty());
        // Nothing of ours is left where the user could stumble over it.
        assert_eq!(git::run_text(p, &["for-each-ref", "refs/budak"]).unwrap(), "");
        let left = fs::read_dir(p.join(".git")).unwrap().flatten();
        assert_eq!(
            left.filter(|e| e.file_name().to_string_lossy().starts_with("budak"))
                .count(),
            0
        );
    }

    #[test]
    fn what_is_staged_stays() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "hazır\n").unwrap();
        work::stage(p, &paths(&["a.txt"])).unwrap();
        fs::write(p.join("a.txt"), "hazır\nyarım\n").unwrap();
        let d = discard(p, &paths(&["a.txt"])).unwrap();
        assert_eq!(
            (text(p, "a.txt").as_str(), status(p).as_str()),
            ("hazır\n", "M  a.txt\n")
        );
        put_back(p, &d.sha).unwrap();
        assert_eq!(status(p), "MM a.txt\n");
        assert_eq!(text(p, "a.txt"), "hazır\nyarım\n");
    }

    #[test]
    fn single_lines_go_and_come_back() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "1\nİKİ\n3\n4\n5\n6\n7\n8\n9\n").unwrap();
        let d = lines(p, "a.txt", &["-2", "+İKİ"]).unwrap();
        assert_eq!(text(p, "a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n");
        // The rest of the file goes on changing in the meantime.
        fs::write(p.join("a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n9\n10\n").unwrap();
        put_back(p, &d.sha).unwrap();
        assert_eq!(text(p, "a.txt"), "1\nİKİ\n3\n4\n5\n6\n7\n8\n9\n10\n");
        let d = work::diff(p, Area::Unstaged, "a.txt", None).unwrap();
        fs::write(p.join("a.txt"), "başka\n").unwrap();
        assert_eq!(
            discard_lines(p, "a.txt", &d.id, &[5]).unwrap_err().kind,
            Kind::Outdated
        );
        assert_eq!(text(p, "a.txt"), "başka\n");
    }

    #[test]
    fn never_replaces_newer_work_when_putting_back() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "eski iş\n").unwrap();
        fs::write(p.join("yeni"), "eski").unwrap();
        let d = discard(p, &paths(&["a.txt", "yeni"])).unwrap();
        fs::write(p.join("yeni"), "yepyeni").unwrap();
        assert_eq!(put_back(p, &d.sha).unwrap_err().kind, Kind::NoLongerFits);
        // All or nothing: the other file is not half restored either.
        assert_eq!(text(p, "a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n");
        assert_eq!(text(p, "yeni"), "yepyeni");
        // It can still be read.
        assert_eq!(
            git::run_text(p, &["show", &format!("{}:yeni", d.sha)]).unwrap(),
            "eski"
        );
        fs::remove_file(p.join("yeni")).unwrap();
        put_back(p, &d.sha).unwrap();
        assert_eq!(text(p, "a.txt"), "eski iş\n");
    }

    #[test]
    fn entries_are_independent() {
        let dir = repo();
        let p = dir.path();
        let mut saved = Vec::new();
        for n in ["bir", "iki", "üç"] {
            fs::write(p.join(n), n).unwrap();
            saved.push(discard(p, &paths(&[n])).unwrap());
        }
        let notes = |p: &Path| -> Vec<String> { list(p).unwrap().into_iter().map(|d| d.note).collect() };
        assert_eq!(notes(p), ["üç", "iki", "bir"]);
        put_back(p, &saved[1].sha).unwrap();
        assert_eq!(notes(p), ["üç", "bir"]);
        assert_eq!(text(p, "iki"), "iki");
        // A cleanup by Git keeps them.
        git(p, &["gc", "-q", "--prune=now"]);
        forget(p, &saved[2].sha).unwrap();
        put_back(p, &saved[0].sha).unwrap();
        assert_eq!(text(p, "bir"), "bir");
        assert_eq!(put_back(p, &saved[2].sha).unwrap_err().kind, Kind::StashGone);
    }

    #[test]
    fn refuses_what_it_cannot_save() {
        let dir = repo();
        let p = dir.path();
        git(p, &["init", "-q", "iç"]);
        fs::write(p.join("iç/x"), "x").unwrap();
        git(p, &["-C", "iç", "add", "."]);
        assert_eq!(discard(p, &paths(&["iç/"])).unwrap_err().kind, Kind::Invalid);
        assert!(p.join("iç/x").exists());
        assert_eq!(
            discard(p, &paths(&["a.txt"])).unwrap_err().kind,
            Kind::Outdated,
            "unchanged"
        );
        assert_eq!(
            discard(p, &paths(&["../dışarı"])).unwrap_err().kind,
            Kind::Invalid
        );
        assert_eq!(discard(p, &[]).unwrap_err().kind, Kind::Invalid);
    }

    #[test]
    fn works_before_the_first_commit_and_without_a_name() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init", "-q"]);
        fs::write(p.join("a"), "a").unwrap();
        let d = discard(p, &paths(&["a"])).unwrap();
        assert!(!p.join("a").exists());
        put_back(p, &d.sha).unwrap();
        assert_eq!(text(p, "a"), "a");
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_survive() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let dir = repo();
        let p = dir.path();
        symlink("a.txt", p.join("bağ")).unwrap();
        fs::write(p.join("betik"), "#!/bin/sh\n").unwrap();
        fs::set_permissions(p.join("betik"), fs::Permissions::from_mode(0o755)).unwrap();
        let d = discard(p, &paths(&["bağ", "betik"])).unwrap();
        assert!(p.join("bağ").symlink_metadata().is_err());
        put_back(p, &d.sha).unwrap();
        assert_eq!(fs::read_link(p.join("bağ")).unwrap(), Path::new("a.txt"));
        assert_ne!(
            fs::metadata(p.join("betik")).unwrap().permissions().mode() & 0o100,
            0
        );
        assert_eq!(text(p, "a.txt"), "1\n2\n3\n4\n5\n6\n7\n8\n");
    }
}
