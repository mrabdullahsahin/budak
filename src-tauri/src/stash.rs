//! Putting uncommitted work aside and bringing it back.
//!
//! Entries are named by commit id: `stash@{0}` means something else as soon as another
//! program adds one.

use std::path::Path;

use serde::Serialize;

use crate::{
    error::{AppError, Kind, Result},
    git, work,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Stash {
    pub sha: String,
    /// Commit that holds the files Git did not know yet.
    pub untracked: Option<String>,
    pub date: i64,
    /// The branch it was made on; `None` on a detached HEAD.
    pub branch: Option<String>,
    /// The user's note, or else the subject of the commit it was made on.
    pub note: String,
    /// Git's own text for the entry, needed to restore it.
    pub message: String,
}

pub fn list(repo: &Path) -> Result<Vec<Stash>> {
    let text = git::run_text(repo, &["stash", "list", "-z", "--format=%H%x1f%P%x1f%ct%x1f%gs"])?;
    Ok(text.split('\0').filter_map(parse).collect())
}

fn parse(record: &str) -> Option<Stash> {
    let mut f = record.splitn(4, '\x1f');
    let sha = f.next().filter(|s| !s.is_empty())?.to_owned();
    let untracked = f.next()?.split(' ').nth(2).map(str::to_owned);
    let date = f.next()?.parse().ok()?;
    let message = f.next()?.to_owned();
    // "WIP on main: 1a2b3c4 subject" or "On main: note"
    let (branch, note) = if let Some((branch, rest)) = split_message(&message, "WIP on ") {
        (
            Some(branch),
            rest.split_once(' ').map_or(rest, |(_, subject)| subject),
        )
    } else if let Some((branch, note)) = split_message(&message, "On ") {
        (Some(branch), note)
    } else {
        (None, message.as_str())
    };
    Some(Stash {
        sha,
        untracked,
        date,
        branch: branch.filter(|b| *b != "(no branch)").map(str::to_owned),
        note: note.to_owned(),
        message,
    })
}

fn split_message<'a>(message: &'a str, start: &str) -> Option<(&'a str, &'a str)> {
    message.strip_prefix(start)?.split_once(": ")
}

/// Takes everything that is not committed, new files included. Ignored files stay.
/// Returns the id of the new entry.
pub fn save(repo: &Path, note: &str) -> Result<String> {
    let changes = work::changes(repo)?;
    if changes.staged.is_empty() && changes.unstaged.is_empty() {
        return Err(AppError::new(Kind::Invalid, "nothing to stash"));
    }
    if (changes.unstaged.iter()).any(|c| c.kind == work::ChangeKind::Conflicted) {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    let newest = || -> Result<Option<String>> { Ok(list(repo)?.into_iter().next().map(|s| s.sha)) };
    let before = newest()?;
    let message = format!("--message={}", note.trim());
    let mut args = vec!["stash", "push", "--quiet", "--include-untracked"];
    if !note.trim().is_empty() {
        args.push(&message);
    }
    git::write(repo, &args, b"")?;
    // Git reports success when all it found was something it cannot stash.
    newest()?
        .filter(|sha| Some(sha) != before.as_ref())
        .ok_or_else(|| AppError::new(Kind::Invalid, "nothing to stash"))
}

fn find(repo: &Path, sha: &str) -> Result<(usize, Stash)> {
    list(repo)?
        .into_iter()
        .enumerate()
        .find(|(_, s)| s.sha == sha)
        .ok_or_else(|| AppError::new(Kind::StashGone, ""))
}

fn changed_files(repo: &Path, between: &[&str]) -> Result<Vec<String>> {
    let args = [&["diff", "--name-only", "--no-renames", "-z"], between, &["--"]].concat();
    let text = git::run_text(repo, &args)?;
    Ok(text
        .split('\0')
        .filter(|f| !f.is_empty())
        .map(str::to_owned)
        .collect())
}

/// Puts the work back. The entry goes away only if `remove` is set and everything fitted.
pub fn apply(repo: &Path, sha: &str, remove: bool) -> Result<()> {
    let (_, stash) = find(repo, sha)?;
    let conflicts = || -> Result<bool> { Ok(!git::run(repo, &["ls-files", "--unmerged"])?.is_empty()) };
    if conflicts()? {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    // Git checks these too late: it would refuse one part after it has restored the other, and
    // replace ignored files without a word.
    let parent = format!("{sha}^1");
    let mine = changed_files(repo, &["HEAD"])?;
    let both: Vec<String> = changed_files(repo, &[&parent, sha])?
        .into_iter()
        .filter(|f| mine.contains(f))
        .collect();
    if !both.is_empty() {
        return Err(AppError::new(Kind::Overwrite, both.join("\n")));
    }
    work::protect_local_files(repo, &parent, sha)?;
    if let Some(untracked) = &stash.untracked {
        let empty = git::run_text(repo, &["hash-object", "-t", "tree", "--stdin"])?;
        work::protect_local_files(repo, empty.trim(), untracked)?;
    }
    let run = |args: &[&str]| git::write(repo, args, b"");
    let mut result = run(&["stash", "apply", "--quiet", "--index", sha]);
    // Git has not touched anything in this case, and the changes themselves may still fit.
    let staged_lost = (result.as_ref()).is_err_and(|e| e.message.contains("without --index"));
    if staged_lost {
        result = run(&["stash", "apply", "--quiet", sha]);
    }
    if let Err(e) = result {
        return Err(if conflicts()? {
            AppError::new(Kind::StashConflict, "")
        } else {
            e
        });
    }
    if staged_lost {
        return Err(AppError::new(Kind::StashStaged, ""));
    }
    if remove {
        drop(repo, sha)?;
    }
    Ok(())
}

/// Returns the entry, so that it can be restored.
pub fn drop(repo: &Path, sha: &str) -> Result<Stash> {
    let (at, stash) = find(repo, sha)?;
    git::write(
        repo,
        &["stash", "drop", "--quiet", &format!("stash@{{{at}}}")],
        b"",
    )?;
    Ok(stash)
}

/// Undoes `drop`. The entry comes back as the newest one.
pub fn restore(repo: &Path, sha: &str, message: &str) -> Result<()> {
    git::check_sha(sha)?;
    let message = format!("--message={message}");
    git::write(repo, &["stash", "store", "--quiet", &message, sha], b"")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use crate::{
        git::tests::{git, sample},
        work::tests::{add, identify},
    };

    fn repo() -> tempfile::TempDir {
        let dir = sample();
        identify(dir.path());
        add(dir.path(), "a.txt", "1\n2\n3\n");
        dir
    }

    fn text(repo: &Path, file: &str) -> String {
        fs::read_to_string(repo.join(file)).unwrap()
    }

    fn status(repo: &Path) -> String {
        git::run_text(repo, &["status", "--porcelain", "-uall"]).unwrap()
    }

    fn only(repo: &Path) -> Stash {
        let mut all = list(repo).unwrap();
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    #[test]
    fn everything_goes_and_comes_back() {
        let dir = repo();
        let p = dir.path();
        add(p, ".gitignore", "*.log\n");
        fs::write(p.join("a.txt"), "1\nB\n3\n").unwrap();
        fs::write(p.join("yeni dosya.txt"), "yeni").unwrap();
        fs::write(p.join("x.log"), "günlük").unwrap();
        fs::remove_file(p.join("çay.txt")).unwrap();
        fs::write(p.join("b.txt"), "b").unwrap();
        work::stage(p, &["b.txt".into()]).unwrap();
        let before = status(p);

        save(p, "  yarım iş: giriş  ").unwrap();
        assert_eq!(status(p), "");
        assert_eq!(text(p, "x.log"), "günlük");
        let s = only(p);
        assert_eq!(
            (s.branch.as_deref(), s.note.as_str()),
            (Some("main"), "yarım iş: giriş")
        );
        assert!(s.untracked.is_some());

        apply(p, &s.sha, false).unwrap();
        // Staged files are staged again.
        assert_eq!(status(p), before);
        assert_eq!(text(p, "a.txt"), "1\nB\n3\n");
        assert_eq!(text(p, "yeni dosya.txt"), "yeni");
        assert_eq!(only(p).sha, s.sha);
    }

    #[test]
    fn names_entries_without_a_note() {
        let dir = repo();
        let p = dir.path();
        // This setting changes how Git prints entries.
        git(p, &["config", "log.date", "iso"]);
        fs::write(p.join("a.txt"), "x").unwrap();
        save(p, "").unwrap();
        let s = only(p);
        assert_eq!((s.branch.as_deref(), s.note.as_str()), (Some("main"), "a.txt"));
        git(p, &["checkout", "-q", "--detach"]);
        fs::write(p.join("a.txt"), "y").unwrap();
        save(p, "--all").unwrap();
        let all = list(p).unwrap();
        assert_eq!((all[0].branch.as_deref(), all[0].note.as_str()), (None, "--all"));
        assert_eq!(all[1].sha, s.sha);
    }

    #[test]
    fn nothing_to_stash_is_an_error() {
        let dir = repo();
        let p = dir.path();
        assert_eq!(save(p, "x").unwrap_err().kind, Kind::Invalid);
        assert!(list(p).unwrap().is_empty());
        let empty = tempfile::tempdir().unwrap();
        git(empty.path(), &["init", "-q"]);
        fs::write(empty.path().join("a"), "a").unwrap();
        assert!(save(empty.path(), "").is_err());
        assert_eq!(text(empty.path(), "a"), "a");
    }

    #[test]
    fn acts_on_the_named_entry_even_if_the_order_changed() {
        let dir = repo();
        let p = dir.path();
        for n in ["bir", "iki", "üç"] {
            fs::write(p.join("a.txt"), n).unwrap();
            save(p, n).unwrap();
        }
        let two = list(p).unwrap()[1].clone();
        assert_eq!(two.note, "iki");
        // Another program adds one in the meantime.
        fs::write(p.join("a.txt"), "dört").unwrap();
        git(p, &["stash", "-q"]);
        apply(p, &two.sha, true).unwrap();
        assert_eq!(text(p, "a.txt"), "iki");
        let notes: Vec<String> = list(p).unwrap().into_iter().map(|s| s.note).collect();
        assert_eq!(notes, ["a.txt", "üç", "bir"]);
        assert_eq!(apply(p, &two.sha, true).unwrap_err().kind, Kind::StashGone);
        assert_eq!(drop(p, &two.sha).unwrap_err().kind, Kind::StashGone);
        assert_eq!(drop(p, "stash@{0}").unwrap_err().kind, Kind::StashGone);
        assert_eq!(list(p).unwrap().len(), 3);
    }

    #[test]
    fn dropping_can_be_undone() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "x").unwrap();
        fs::write(p.join("yeni"), "yeni").unwrap();
        save(p, "not").unwrap();
        let s = drop(p, &only(p).sha).unwrap();
        assert!(list(p).unwrap().is_empty());
        restore(p, &s.sha, &s.message).unwrap();
        assert_eq!(only(p), s);
        apply(p, &s.sha, true).unwrap();
        assert_eq!((text(p, "a.txt"), text(p, "yeni")), ("x".into(), "yeni".into()));
        assert!(restore(p, "--all", "x").is_err());
    }

    #[test]
    fn a_conflict_keeps_the_entry_and_both_versions() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "1\nbenim\n3\n").unwrap();
        save(p, "").unwrap();
        add(p, "a.txt", "1\nonların\n3\n");
        let sha = only(p).sha;
        assert_eq!(apply(p, &sha, true).unwrap_err().kind, Kind::StashConflict);
        assert_eq!(only(p).sha, sha);
        let both = text(p, "a.txt");
        assert!(both.contains("benim") && both.contains("onların"), "{both}");
        // Until it is solved, neither another apply nor a new entry can mix things up.
        assert_eq!(apply(p, &sha, true).unwrap_err().kind, Kind::Unfinished);
        assert_eq!(save(p, "").unwrap_err().kind, Kind::Unfinished);
    }

    #[test]
    fn what_was_staged_may_no_longer_fit() {
        let dir = repo();
        let p = dir.path();
        // Staged and unstaged versions of one line; the commit after it matches the second.
        fs::write(p.join("a.txt"), "1\nX\n3\n").unwrap();
        work::stage(p, &["a.txt".into()]).unwrap();
        fs::write(p.join("a.txt"), "1\nY\n3\n").unwrap();
        save(p, "").unwrap();
        add(p, "a.txt", "1\nY\n3\n");
        let sha = only(p).sha;
        assert_eq!(apply(p, &sha, true).unwrap_err().kind, Kind::StashStaged);
        assert_eq!(text(p, "a.txt"), "1\nY\n3\n");
        // The staged version exists nowhere else.
        assert_eq!(only(p).sha, sha);
    }

    #[test]
    fn never_overwrites_files_when_applying() {
        let dir = repo();
        let p = dir.path();
        fs::write(p.join("a.txt"), "stash\n").unwrap();
        fs::write(p.join("yeni"), "stash").unwrap();
        save(p, "").unwrap();
        let sha = only(p).sha;

        // A new file with the same name: refused before anything else changes.
        fs::write(p.join("yeni"), "benim").unwrap();
        let e = apply(p, &sha, true).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "yeni"));
        assert_eq!(
            (text(p, "yeni"), text(p, "a.txt")),
            ("benim".into(), "1\n2\n3\n".into())
        );
        fs::remove_file(p.join("yeni")).unwrap();

        // Changes in the same tracked file.
        fs::write(p.join("a.txt"), "benim\n").unwrap();
        assert_eq!(apply(p, &sha, true).unwrap_err().kind, Kind::Overwrite);
        assert_eq!(text(p, "a.txt"), "benim\n");
        assert!(!p.join("yeni").exists());
        assert_eq!(only(p).sha, sha);

        // Changes elsewhere are fine.
        fs::write(p.join("a.txt"), "1\n2\n3\n").unwrap();
        fs::write(p.join("çay.txt"), "benim\n").unwrap();
        apply(p, &sha, true).unwrap();
        assert_eq!(
            (text(p, "a.txt"), text(p, "çay.txt")),
            ("stash\n".into(), "benim\n".into())
        );
    }

    #[test]
    fn ignored_files_are_safe_too() {
        let dir = repo();
        let p = dir.path();
        for f in ["izli.env", "izsiz.env"] {
            fs::write(p.join(f), "stash").unwrap();
        }
        work::stage(p, &["izli.env".into()]).unwrap();
        save(p, "").unwrap();
        let sha = only(p).sha;
        add(p, ".gitignore", "*.env\n");
        for f in ["izli.env", "izsiz.env"] {
            fs::write(p.join(f), "benim").unwrap();
            assert_eq!(apply(p, &sha, true).unwrap_err().kind, Kind::Overwrite, "{f}");
            assert_eq!(text(p, f), "benim");
            fs::remove_file(p.join(f)).unwrap();
        }
        apply(p, &sha, true).unwrap();
        assert_eq!(text(p, "izli.env") + &text(p, "izsiz.env"), "stashstash");
    }
}
