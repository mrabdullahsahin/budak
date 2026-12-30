//! Merging, cherry-picking, reverting and moving a branch, and finishing or giving up what
//! stopped at a conflict.
//!
//! All of these start only from a clean state, so giving up always leads back to it.

use std::{collections::HashSet, path::Path};

use serde::Serialize;

use crate::{
    aside,
    error::{AppError, Kind, Result},
    git, rebase, work,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Outcome {
    Done,
    /// There was nothing to do.
    Nothing,
    /// Stopped at a conflict; the user has to solve it or give up.
    Conflicts,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Operation {
    Merge,
    CherryPick,
    Revert,
    Rebase,
}

/// Something that was started and is not finished.
#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Progress {
    pub operation: Operation,
    /// What is being brought in: a branch, or the subject of a commit.
    pub what: String,
    /// Which commit of how many, in a rebase.
    pub step: Option<(u32, u32)>,
    pub conflicts: u32,
}

pub fn progress(repo: &Path) -> Result<Option<Progress>> {
    const PLACES: [&str; 5] = [
        "rebase-merge",
        "rebase-apply",
        "CHERRY_PICK_HEAD",
        "REVERT_HEAD",
        "MERGE_HEAD",
    ];
    let mut args = vec!["rev-parse"];
    args.extend(PLACES.iter().flat_map(|p| ["--git-path", p]));
    let text = git::run_text(repo, &args)?;
    let paths: Vec<_> = text.lines().map(|l| repo.join(l)).collect();
    let Some(at) = paths.iter().position(|p| p.exists()) else {
        return Ok(None);
    };
    let read = |name: &str| {
        let text = std::fs::read_to_string(paths[at].join(name)).ok()?;
        Some(text.trim().to_owned())
    };
    let subject = |name: &str| {
        git::run_text(repo, &["log", "-1", "--format=%s", name, "--"])
            .map(|s| s.trim().to_owned())
            .unwrap_or_default()
    };
    let (operation, what, step) = match at {
        0 | 1 => {
            let names = if at == 0 {
                ["msgnum", "end"]
            } else {
                ["next", "last"]
            };
            let number = |n: &str| read(n)?.parse().ok();
            (
                Operation::Rebase,
                subject("REBASE_HEAD"),
                number(names[0]).zip(number(names[1])),
            )
        }
        2 => (Operation::CherryPick, subject(PLACES[2]), None),
        3 => (Operation::Revert, subject(PLACES[3]), None),
        _ => {
            // "Merge branch 'x' into y"
            let message = std::fs::read_to_string(git::git_path(repo, "MERGE_MSG")?).unwrap_or_default();
            let name = message.lines().next().unwrap_or_default().split('\'').nth(1);
            let what = name.map_or_else(|| subject(PLACES[4]), str::to_owned);
            (Operation::Merge, what, None)
        }
    };
    let conflicts = git::run_text(repo, &["diff", "--name-only", "--diff-filter=U", "-z"])?;
    Ok(Some(Progress {
        operation,
        what,
        step,
        conflicts: conflicts.split('\0').filter(|p| !p.is_empty()).count() as u32,
    }))
}

/// Nothing unfinished and no uncommitted changes. New files do not matter here; they are
/// protected one by one.
pub fn check_clean(repo: &Path) -> Result<()> {
    if progress(repo)?.is_some() {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    let tracked = git::run_text(repo, &["status", "--porcelain", "--untracked-files=no"])?;
    if tracked.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(Kind::Uncommitted, ""))
    }
}

/// Weaker than `check_clean`: files may have changes, but none of them staged. `reset --keep`
/// carries the former along and forgets the latter.
pub fn check_index(repo: &Path) -> Result<()> {
    match git::run_allowing(repo, &["diff", "--cached", "--name-only"], &[]) {
        Ok(names) if names.is_empty() => Ok(()),
        Ok(_) => Err(AppError::new(Kind::Uncommitted, "")),
        Err(e) => Err(e),
    }
}

fn head(repo: &Path) -> Result<String> {
    Ok(git::run_text(repo, &["rev-parse", "HEAD"])?.trim().to_owned())
}

/// Runs something that moves HEAD, or stops at a conflict.
pub fn settle(repo: &Path, run: impl FnOnce() -> Result<()>) -> Result<Outcome> {
    let before = head(repo)?;
    let result = run();
    if let Some(now) = progress(repo)? {
        return match result {
            // Not a conflict, but for example a hook or signing that failed. Everything was
            // clean before, so going back loses nothing, and the reason can be shown.
            Err(e) if now.conflicts == 0 && !is_empty_stop(&e) => {
                git::write(repo, &[command(now.operation), "--abort"], b"")?;
                Err(e)
            }
            _ => Ok(Outcome::Conflicts),
        };
    }
    result?;
    Ok(if head(repo)? == before {
        Outcome::Nothing
    } else {
        Outcome::Done
    })
}

/// Git asks what to do with a commit that has nothing left.
fn is_empty_stop(e: &AppError) -> bool {
    let texts = ["is now empty", "make\nit empty", "make it empty"];
    texts.iter().any(|t| e.message.contains(t))
}

/// The full name of a branch the user picked, which must exist.
pub fn full_name(repo: &Path, name: &str, remote: bool) -> Result<String> {
    let full = format!("refs/{}/{name}", if remote { "remotes" } else { "heads" });
    git::run(repo, &["show-ref", "--verify", "--quiet", &full])
        .map_err(|_| AppError::new(Kind::Invalid, "unknown branch"))?;
    Ok(full)
}

/// Brings a branch into the current one.
pub fn merge(repo: &Path, name: &str, remote: bool) -> Result<Outcome> {
    let full = full_name(repo, name, remote)?;
    // Git writes the name into the message and the files, so it should be the one people know,
    // unless something else would be taken for it: a tag, another branch or the stash.
    let clear =
        git::run_text(repo, &["rev-parse", "--symbolic-full-name", name]).is_ok_and(|n| n.trim() == full);
    merge_ref(repo, if clear { name } else { &full })
}

pub fn merge_ref(repo: &Path, target: &str) -> Result<Outcome> {
    check_clean(repo)?;
    work::protect_from_merge(repo, target)?;
    settle(repo, || {
        git::write(
            repo,
            &[
                "merge",
                "--no-edit",
                "--quiet",
                "--no-autostash",
                // The user's settings could turn these around.
                "--ff",
                "--commit",
                "--no-squash",
                target,
            ],
            b"",
        )
    })
}

/// Commits with several parents are compared to the first, which is the branch they went into.
fn parent_args(repo: &Path, sha: &str) -> Result<(String, &'static [&'static str])> {
    git::check_sha(sha)?;
    let parents = git::run_text(repo, &["log", "-1", "--format=%P", sha, "--"])?;
    let parents: Vec<&str> = parents.split_whitespace().collect();
    match parents[..] {
        [] => {
            let empty = git::run_text(repo, &["hash-object", "-t", "tree", "--stdin"])?;
            Ok((empty.trim().to_owned(), &[]))
        }
        [one] => Ok((one.to_owned(), &[])),
        [first, ..] => Ok((first.to_owned(), &["--mainline", "1"])),
    }
}

/// Repeats the changes of one commit on the current branch.
pub fn cherry_pick(repo: &Path, sha: &str) -> Result<Outcome> {
    let (parent, mainline) = parent_args(repo, sha)?;
    check_clean(repo)?;
    work::protect_untracked_files(repo, &parent, sha)?;
    replay(repo, "cherry-pick", mainline, sha)
}

/// Adds a commit that takes the changes of another one back. Safe for shared commits.
pub fn revert(repo: &Path, sha: &str) -> Result<Outcome> {
    let (parent, mainline) = parent_args(repo, sha)?;
    check_clean(repo)?;
    // Files the commit deleted come back.
    work::protect_untracked_files(repo, sha, &parent)?;
    replay(repo, "revert", &[mainline, &["--no-edit"]].concat(), sha)
}

fn replay(repo: &Path, command: &str, options: &[&str], sha: &str) -> Result<Outcome> {
    let args = [&[command], options, &[sha]].concat();
    let outcome = settle(repo, || git::write(repo, &args, b""))?;
    // Git also stops if the branch has these changes already; there is nothing to solve then.
    let empty = outcome == Outcome::Conflicts
        && git::run_text(repo, &["status", "--porcelain", "--untracked-files=no"])?.is_empty();
    if empty {
        git::write(repo, &[command, "--skip"], b"")?;
        return Ok(Outcome::Nothing);
    }
    Ok(outcome)
}

/// Tells in the reflog that the files stayed as they were.
pub const KEEP: &str = "reset (keep)";

/// Moves the current branch to another commit. With `keep`, the changes in between stay as
/// staged changes; without, they are only in the commits, which undo can bring back.
pub fn reset(repo: &Path, sha: &str, keep: bool) -> Result<()> {
    git::check_sha(sha)?;
    if git::summary(repo)?.branch.is_none() {
        return Err(AppError::new(Kind::Detached, ""));
    }
    if progress(repo)?.is_some() {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    // What is staged would become one with what the commits hold, or be forgotten.
    check_index(repo)?;
    if keep {
        return reset_marked(repo, "--soft", sha, Some(KEEP));
    }
    work::protect_local_files(repo, "HEAD", sha)?;
    reset_marked(repo, "--keep", sha, None)
}

/// `mark` replaces "reset" in the reflog.
pub fn reset_marked(repo: &Path, mode: &str, sha: &str, mark: Option<&str>) -> Result<()> {
    let env: Vec<(&str, &std::ffi::OsStr)> = mark.iter().map(|m| ("GIT_REFLOG_ACTION", m.as_ref())).collect();
    git::write_env(repo, &["reset", "--quiet", mode, sha], b"", &env)
}

/// Gives up and returns to the state before. What was already solved is kept aside.
pub fn abort(repo: &Path) -> Result<()> {
    let now = progress(repo)?.ok_or_else(|| AppError::new(Kind::Outdated, ""))?;
    let changed = git::run_text(repo, &["diff", "--name-only", "--no-renames", "-z", "HEAD", "--"])?;
    let paths: Vec<String> = (changed.split('\0').filter(|p| !p.is_empty()))
        .map(str::to_owned)
        .collect();
    if now.operation == Operation::Rebase {
        rebase::protect_rest(repo)?;
    }
    aside::keep_staged(repo, &now.what)?;
    aside::keep(repo, &paths, &now.what)?;
    // Git does not give up while a file differs from both the last commit and what is staged.
    // All of it was just kept aside, so what is staged can stand in its place.
    let names = |args: &[&str]| -> Result<HashSet<String>> {
        let text = git::run_text(repo, args)?;
        Ok(text
            .split('\0')
            .filter(|p| !p.is_empty())
            .map(str::to_owned)
            .collect())
    };
    let staged = names(&[
        "diff",
        "--cached",
        "--name-only",
        "--no-renames",
        "-z",
        "--diff-filter=AMT",
        "--",
    ])?;
    let edited = names(&[
        "diff-files",
        "--name-only",
        "--no-renames",
        "-z",
        "--diff-filter=MDT",
        "--",
    ])?;
    let both: Vec<String> = staged.intersection(&edited).cloned().collect();
    if !both.is_empty() {
        let args = [
            "--literal-pathspecs",
            "restore",
            "--worktree",
            "--quiet",
            "--pathspec-from-file=-",
            "--pathspec-file-nul",
        ];
        git::write(repo, &args, &work::path_list(&both)?)?;
    }
    git::write(repo, &[command(now.operation), "--abort"], b"")
}

fn command(operation: Operation) -> &'static str {
    match operation {
        Operation::Merge => "merge",
        Operation::CherryPick => "cherry-pick",
        Operation::Revert => "revert",
        Operation::Rebase => "rebase",
    }
}

/// Goes on after everything was solved. A merge, cherry-pick or revert ends with a commit;
/// a rebase takes the next commit.
pub fn resume(repo: &Path) -> Result<Outcome> {
    let now = progress(repo)?.ok_or_else(|| AppError::new(Kind::Outdated, ""))?;
    if now.conflicts > 0 {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    // Changes that are not staged would be left out silently.
    if !git::run(repo, &["diff", "--name-only"])?.is_empty() {
        return Err(AppError::new(Kind::NotStaged, ""));
    }
    if now.operation == Operation::Rebase {
        rebase::protect_rest(repo)?;
    }
    let staged = git::run(repo, &["diff", "--cached", "--name-only"])?;
    let result = match now.operation {
        Operation::Rebase => rebase::go_on(repo, staged.is_empty()),
        // Solving a conflict can mean that nothing of the commit is left.
        Operation::CherryPick | Operation::Revert if staged.is_empty() => {
            git::write(repo, &[command(now.operation), "--skip"], b"")
        }
        _ => finish(repo, now.operation),
    };
    match progress(repo)? {
        // The next commit of a rebase can stop as well.
        Some(next) if next.conflicts > 0 => Ok(Outcome::Conflicts),
        Some(_) => result.map(|()| Outcome::Conflicts),
        None => result.map(|()| Outcome::Done),
    }
}

/// Ends a merge, cherry-pick or revert with a commit. Git's own `--continue` would remove lines
/// from the message that start with "#".
fn finish(repo: &Path, operation: Operation) -> Result<()> {
    let message = std::fs::read_to_string(git::git_path(repo, "MERGE_MSG")?).unwrap_or_default();
    // Below this, Git lists the files that had conflicts.
    let end = ["# ------------------------ >8", "# Conflicts:"];
    let kept: Vec<&str> = (message.lines())
        .take_while(|l| !end.iter().any(|e| l.starts_with(e)))
        .collect();
    let env: &[(&str, &std::ffi::OsStr)] = &[("GIT_REFLOG_ACTION", "revert".as_ref())];
    let env = if operation == Operation::Revert { env } else { &[] };
    let args = [
        "commit",
        "--quiet",
        "--cleanup=whitespace",
        "--allow-empty-message",
        "--file=-",
    ];
    // Input that is empty would not be sent at all.
    let text = format!("{}\n", kept.join("\n").trim());
    git::write_env(repo, &args, text.as_bytes(), env)
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use std::fs;

    use crate::{
        branches,
        git::tests::{git, sample},
        undo,
        work::tests::{add, identify, team},
    };

    pub fn text(repo: &Path, file: &str) -> String {
        fs::read_to_string(repo.join(file)).unwrap()
    }

    fn subjects(repo: &Path) -> Vec<String> {
        let out = git::run_text(repo, &["log", "--first-parent", "--format=%s"]).unwrap();
        out.lines().map(str::to_owned).collect()
    }

    /// `main` and `dal` both changed `ortak`; `dal` also has a file of its own.
    pub fn diverged() -> tempfile::TempDir {
        let dir = sample();
        let p = dir.path();
        identify(p);
        add(p, "ortak", "1\n2\n3\n");
        branches::create(p, "dal", None, true).unwrap();
        add(p, "dalda", "dal\n");
        add(p, "ortak", "1\ndal\n3\n");
        branches::switch(p, "main", false).unwrap();
        add(p, "ortak", "1\nana\n3\n");
        dir
    }

    fn sha(repo: &Path, name: &str) -> String {
        git::run_text(repo, &["rev-parse", name])
            .unwrap()
            .trim()
            .to_owned()
    }

    fn solve(repo: &Path) {
        fs::write(repo.join("ortak"), "1\nçözüm\n3\n").unwrap();
        work::stage(repo, &["ortak".into()]).unwrap();
    }

    #[test]
    fn a_merge_stops_and_can_be_finished() {
        let dir = diverged();
        let p = dir.path();
        assert_eq!(merge(p, "dal", false).unwrap(), Outcome::Conflicts);
        let now = progress(p).unwrap().unwrap();
        assert_eq!(
            (now.operation, now.what.as_str(), now.conflicts),
            (Operation::Merge, "dal", 1)
        );
        assert_eq!(resume(p).unwrap_err().kind, Kind::Unfinished);
        // Nothing else can start in between.
        assert_eq!(merge(p, "dal", false).unwrap_err().kind, Kind::Unfinished);
        assert_eq!(
            reset(p, &sha(p, "HEAD~1"), false).unwrap_err().kind,
            Kind::Unfinished
        );
        solve(p);
        assert_eq!(resume(p).unwrap(), Outcome::Done);
        assert_eq!(progress(p).unwrap(), None);
        assert_eq!(
            (text(p, "ortak").as_str(), text(p, "dalda").as_str()),
            ("1\nçözüm\n3\n", "dal\n")
        );
        assert_eq!(subjects(p)[0], "Merge branch 'dal'");
        assert_eq!(merge(p, "dal", false).unwrap(), Outcome::Nothing);
        assert_eq!(merge(p, "yok", false).unwrap_err().kind, Kind::Invalid);
    }

    #[test]
    fn giving_up_leads_back_and_keeps_what_was_solved() {
        let dir = diverged();
        let p = dir.path();
        fs::write(p.join("yeni"), "yeni").unwrap();
        let before = sha(p, "HEAD");
        merge(p, "dal", false).unwrap();
        solve(p);
        abort(p).unwrap();
        assert_eq!((sha(p, "HEAD"), progress(p).unwrap()), (before, None));
        assert_eq!(
            (text(p, "ortak").as_str(), text(p, "yeni").as_str()),
            ("1\nana\n3\n", "yeni")
        );
        assert!(!p.join("dalda").exists());
        let saved = aside::list(p).unwrap();
        assert_eq!(saved[0].note, "dal");
        aside::put_back(p, &saved[0].sha).unwrap();
        assert_eq!(
            (text(p, "ortak").as_str(), text(p, "dalda").as_str()),
            ("1\nçözüm\n3\n", "dal\n")
        );
        assert_eq!(abort(p).unwrap_err().kind, Kind::Outdated);

        // What was staged counts as well, even if the file was changed again after that.
        git(p, &["reset", "-q", "--hard"]);
        fs::remove_file(p.join("dalda")).ok();
        let saved = aside::list(p).unwrap().len();
        merge(p, "dal", false).unwrap();
        solve(p);
        fs::write(p.join("ortak"), "sonra\n").unwrap();
        abort(p).unwrap();
        let entries = aside::list(p).unwrap();
        assert_eq!(entries.len(), saved + 2);
        let kept = |n: usize| git::run_text(p, &["show", &format!("{}:ortak", entries[n].sha)]).unwrap();
        assert_eq!((kept(0).as_str(), kept(1).as_str()), ("sonra\n", "1\nçözüm\n3\n"));
    }

    #[test]
    fn picks_a_commit_with_its_author() {
        let dir = diverged();
        let p = dir.path();
        let own_file = sha(p, "dal~1");
        git(p, &["switch", "-q", "main"]);
        assert_eq!(cherry_pick(p, &own_file).unwrap(), Outcome::Done);
        assert_eq!(text(p, "dalda"), "dal\n");
        assert_eq!(text(p, "ortak"), "1\nana\n3\n");
        // The branch has it now.
        assert_eq!(cherry_pick(p, &own_file).unwrap(), Outcome::Nothing);
        assert_eq!(progress(p).unwrap(), None);
        assert_eq!(cherry_pick(p, &sha(p, "dal")).unwrap(), Outcome::Conflicts);
        assert_eq!(progress(p).unwrap().unwrap().operation, Operation::CherryPick);
        solve(p);
        // The commit box ends it as well, with the user's own message.
        work::commit(p, "seçildi", false).unwrap();
        assert_eq!(progress(p).unwrap(), None);
        assert_eq!(subjects(p)[0], "seçildi");
        assert_eq!(
            undo::steps(p).unwrap().undo.unwrap().action,
            undo::Action::CherryPick
        );
    }

    #[test]
    fn a_pick_that_dissolves_can_be_continued() {
        let dir = diverged();
        let p = dir.path();
        assert_eq!(cherry_pick(p, &sha(p, "dal")).unwrap(), Outcome::Conflicts);
        fs::write(p.join("ortak"), "1\nana\n3\n").unwrap();
        work::stage(p, &["ortak".into()]).unwrap();
        assert_eq!(resume(p).unwrap(), Outcome::Done);
        assert_eq!(progress(p).unwrap(), None);
    }

    #[test]
    fn reverts_commits_and_merges() {
        let dir = diverged();
        let p = dir.path();
        assert_eq!(revert(p, &sha(p, "HEAD")).unwrap(), Outcome::Done);
        assert_eq!(text(p, "ortak"), "1\n2\n3\n");
        assert_eq!(merge(p, "dal", false).unwrap(), Outcome::Done);
        assert!(p.join("dalda").exists());
        assert_eq!(revert(p, &sha(p, "HEAD")).unwrap(), Outcome::Done);
        assert!(!p.join("dalda").exists());
        assert_eq!(text(p, "ortak"), "1\n2\n3\n");
        // Even the very first commit has a before.
        let root = git::run_text(p, &["rev-list", "--max-parents=0", "HEAD"]).unwrap();
        assert_eq!(revert(p, root.trim()).unwrap(), Outcome::Done);
        assert!(!p.join("çay.txt").exists());
    }

    #[test]
    fn local_files_are_never_replaced() {
        let dir = diverged();
        let p = dir.path();
        fs::write(p.join(".git/info/exclude"), "dalda\n").unwrap();
        fs::write(p.join("dalda"), "benim").unwrap();
        for result in [
            merge(p, "dal", false),
            cherry_pick(p, &sha(p, "dal~1")),
            reset(p, &sha(p, "dal"), false).map(|()| Outcome::Done),
        ] {
            let e = result.unwrap_err();
            assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "dalda"));
            assert_eq!(text(p, "dalda"), "benim");
        }
        fs::write(p.join("ortak"), "yarım").unwrap();
        assert_eq!(merge(p, "dal", false).unwrap_err().kind, Kind::Uncommitted);
        assert_eq!(revert(p, &sha(p, "HEAD")).unwrap_err().kind, Kind::Uncommitted);
        assert_eq!(text(p, "ortak"), "yarım");
    }

    #[test]
    fn a_file_the_branch_does_not_have_is_not_replaced_by_a_change_to_it() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        add(p, "gizli.env", "1\n");
        add(p, "gizli.env", "2\n");
        let change = sha(p, "HEAD");
        git(p, &["rm", "-q", "gizli.env"]);
        fs::write(p.join(".gitignore"), "*.env\n").unwrap();
        git(p, &["add", ".gitignore"]);
        git(p, &["commit", "-qm", "yok"]);
        fs::write(p.join("gizli.env"), "benim").unwrap();
        for result in [cherry_pick(p, &change), revert(p, &change)] {
            assert_eq!(result.unwrap_err().kind, Kind::Overwrite);
            assert_eq!(text(p, "gizli.env"), "benim");
        }
        assert_eq!(progress(p).unwrap(), None);
    }

    #[test]
    fn a_folder_renamed_here_does_not_pull_files_over_local_ones() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        fs::create_dir(p.join("eski")).unwrap();
        for n in ["eski/a", "eski/b", "eski/c"] {
            add(p, n, n);
        }
        branches::create(p, "dal", None, true).unwrap();
        add(p, "eski/gizli.env", "onların");
        branches::switch(p, "main", false).unwrap();
        git(p, &["mv", "eski", "yeni"]);
        git(p, &["commit", "-qm", "taşı"]);
        fs::write(p.join(".git/info/exclude"), "*.env\n").unwrap();
        fs::write(p.join("yeni/gizli.env"), "benim").unwrap();
        // Git would move the new file into the renamed folder.
        assert_eq!(merge(p, "dal", false).unwrap(), Outcome::Done);
        assert_eq!(text(p, "yeni/gizli.env"), "benim");
        assert_eq!(text(p, "eski/gizli.env"), "onların");
    }

    #[test]
    fn moving_the_branch_keeps_or_drops_the_changes() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        add(p, "a", "a");
        add(p, "b", "b");
        let (top, start) = (sha(p, "HEAD"), sha(p, "HEAD~2"));
        reset(p, &start, true).unwrap();
        let staged: Vec<String> = (work::changes(p).unwrap().staged.into_iter())
            .map(|c| c.path)
            .collect();
        assert_eq!(staged, ["a", "b"]);
        // They are staged now, and a second move would mix them up with other things.
        assert_eq!(reset(p, &top, false).unwrap_err().kind, Kind::Uncommitted);
        git(p, &["reset", "-q", "--hard", &top]);
        fs::write(p.join("çay.txt"), "yarım\n").unwrap();
        reset(p, &start, false).unwrap();
        assert!(!p.join("a").exists());
        assert_eq!(text(p, "çay.txt"), "yarım\n");
        undo::undo(p, &undo::steps(p).unwrap().undo.unwrap()).unwrap();
        assert_eq!(sha(p, "HEAD"), top);
        assert_eq!(
            (text(p, "b").as_str(), text(p, "çay.txt").as_str()),
            ("b", "yarım\n")
        );
        assert_eq!(reset(p, "HEAD~1", false).unwrap_err().kind, Kind::Invalid);
        git(p, &["checkout", "-q", "--detach"]);
        assert_eq!(reset(p, &start, false).unwrap_err().kind, Kind::Detached);
    }

    #[test]
    fn half_solved_work_is_not_left_out() {
        let dir = diverged();
        let p = dir.path();
        merge(p, "dal", false).unwrap();
        solve(p);
        fs::write(p.join("ortak"), "1\nson dakika\n3\n").unwrap();
        assert_eq!(resume(p).unwrap_err().kind, Kind::NotStaged);
        assert_eq!(text(p, "ortak"), "1\nson dakika\n3\n");
    }

    #[test]
    fn names_the_other_side_of_a_pull() {
        let (_root, ali, veli) = team();
        add(&ali, "ortak.txt", "ali\n");
        work::push(&ali).unwrap();
        add(&veli, "ortak.txt", "veli\n");
        assert_eq!(
            work::pull(&veli, work::PullMode::Merge).unwrap(),
            Outcome::Conflicts
        );
        assert_eq!(progress(&veli).unwrap().unwrap().what, "origin/main");
    }
}
