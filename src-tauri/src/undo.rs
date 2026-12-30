//! Undoing and redoing what moved a branch: commits, merges, resets, rebases.
//!
//! Git already writes down every position of a branch in its reflog, whichever program moved
//! it. Budak marks its own steps back and forth there, so the list tells what comes next.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, Kind, Result},
    git, history, work,
};

const UNDO: &str = "budak-undo";
const REDO: &str = "budak-redo";
/// Enough for any amount of clicking; older positions stay reachable through Git.
const DEPTH: &str = "--max-count=200";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Action {
    Commit,
    Amend,
    Merge,
    CherryPick,
    Revert,
    Reset,
    Rebase,
    Other,
}

/// The interface sends back the step it showed, so that nothing else is undone if the branch
/// was changed elsewhere in the meantime.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub branch: String,
    pub action: Action,
    /// Where the branch has to be now for this step to make sense.
    pub from: String,
    pub to: String,
    /// Subject of the commit the action led to.
    pub subject: String,
}

#[derive(Debug, Default, PartialEq, Eq, Serialize)]
pub struct Steps {
    pub undo: Option<Step>,
    pub redo: Option<Step>,
}

#[derive(Clone)]
struct Position {
    sha: String,
    /// `None` for the beginning of the branch, which cannot be undone.
    action: Option<Action>,
    /// The files stay as they are when this is undone or redone.
    soft: bool,
    /// Only took over commits that were there already.
    forward: bool,
}

impl Position {
    fn new(sha: &str, message: &str) -> Self {
        let action = action(message);
        Self {
            sha: sha.to_owned(),
            action,
            soft: matches!(action, Some(Action::Commit | Action::Amend))
                || message.starts_with(history::KEEP),
            // The second is what `request::take` leaves in the log.
            forward: message.contains("Fast-forward")
                || (message.starts_with("fetch") && message.ends_with(": fast-forward")),
        }
    }

    fn start(sha: &str) -> Self {
        Self {
            sha: sha.to_owned(),
            action: None,
            soft: false,
            forward: false,
        }
    }
}

fn action(message: &str) -> Option<Action> {
    let starts = |s: &str| message.starts_with(s);
    if starts("commit (amend)") {
        Some(Action::Amend)
    } else if starts("commit (merge)") || starts("merge ") || starts("pull") {
        Some(Action::Merge)
    } else if starts("commit (cherry-pick)") || starts("cherry-pick") {
        Some(Action::CherryPick)
    } else if starts("commit") {
        Some(Action::Commit)
    } else if starts("revert") {
        Some(Action::Revert)
    } else if starts("reset") {
        Some(Action::Reset)
    } else if starts("rebase") {
        Some(Action::Rebase)
    } else if starts("branch: Created") || starts("clone") {
        None
    } else {
        Some(Action::Other)
    }
}

#[derive(Default)]
struct Log {
    branch: String,
    done: Vec<Position>,
    undone: Vec<Position>,
}

/// Positions the branch went through and that were not undone, oldest first, and what was undone.
fn read(repo: &Path) -> Result<Log> {
    let Some(branch) = git::summary(repo)?.branch else {
        return Ok(Log::default());
    };
    let full = format!("refs/heads/{branch}");
    if git::run(repo, &["show-ref", "--verify", "--quiet", &full]).is_err() {
        return Ok(Log::default());
    }
    let args = ["log", "-g", "-z", DEPTH, "--format=%H%x1f%gs", &full, "--"];
    let text = git::run_text(repo, &args)?;
    let mut entries: Vec<(&str, &str)> = text.split('\0').filter_map(|r| r.split_once('\x1f')).collect();
    entries.reverse();

    let (mut done, mut undone): (Vec<Position>, Vec<Position>) = Default::default();
    done.extend(before_log(repo, &full, entries.len())?);
    for (sha, message) in entries {
        if message.starts_with(UNDO) && done.len() > 1 {
            undone.extend(done.pop());
        } else if message.starts_with(REDO) && !undone.is_empty() {
            done.extend(undone.pop());
        } else if done.last().is_none_or(|p| p.sha != sha) {
            // A rename writes an entry without moving anything.
            undone.clear();
            done.push(Position::new(sha, message));
        }
        // Marks and positions must agree; if not, someone edited the log and the list starts over.
        if done.last().is_none_or(|p| p.sha != sha) {
            undone.clear();
            done = vec![Position::start(sha)];
        }
    }
    Ok(Log { branch, done, undone })
}

/// Where the branch was before its log began, for example because logs were turned off. Git
/// does not list this position, but the first line of the file has it.
fn before_log(repo: &Path, full: &str, shown: usize) -> Result<Option<Position>> {
    let file = git::git_path(repo, &format!("logs/{full}"))?;
    let text = std::fs::read(file).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    if text.lines().count() != shown {
        return Ok(None);
    }
    let old = text.split(' ').next().unwrap_or_default();
    let named = old.bytes().any(|b| b != b'0') && git::check_sha(old).is_ok();
    let there = named && git::run(repo, &["cat-file", "-e", &format!("{old}^{{commit}}")]).is_ok();
    Ok(there.then(|| Position::start(old)))
}

pub fn steps(repo: &Path) -> Result<Steps> {
    steps_of(repo, &read(repo)?)
}

fn steps_of(repo: &Path, Log { branch, done, undone }: &Log) -> Result<Steps> {
    let subject = |sha: &str| -> Result<String> {
        Ok(git::run_text(repo, &["log", "-1", "--format=%s", sha, "--"])?
            .trim()
            .to_owned())
    };
    let undo = match &done[..] {
        [.., to, now] => match now.action {
            Some(action) => Some(Step {
                branch: branch.clone(),
                action,
                from: now.sha.clone(),
                to: to.sha.clone(),
                subject: subject(&now.sha)?,
            }),
            None => None,
        },
        _ => None,
    };
    let redo = match (done.last(), undone.last()) {
        (Some(now), Some(next)) => Some(Step {
            branch: branch.clone(),
            action: next.action.unwrap_or(Action::Other),
            from: now.sha.clone(),
            to: next.sha.clone(),
            subject: subject(&next.sha)?,
        }),
        _ => None,
    };
    Ok(Steps { undo, redo })
}

/// Others may have these commits already, so taking them back here would only confuse.
pub fn is_shared(repo: &Path, sha: &str) -> Result<bool> {
    let args = ["for-each-ref", "--count=1", "--contains", sha, "refs/remotes"];
    Ok(!git::run(repo, &args)?.is_empty())
}

/// Takes back `step`, which has to be the latest one. Returns the message of a commit that was
/// taken back, so it can be used again.
pub fn undo(repo: &Path, step: &Step) -> Result<Option<String>> {
    let log = read(repo)?;
    let (true, Some(now)) = (steps_of(repo, &log)?.undo.as_ref() == Some(step), log.done.last()) else {
        return Err(AppError::new(Kind::Outdated, ""));
    };
    if step.action != Action::Reset && !now.forward && is_shared(repo, &step.from)? {
        return Err(AppError::new(Kind::Shared, ""));
    }
    let message = match step.action {
        Action::Commit => Some(work::last_message(repo)?),
        _ => None,
    };
    go(repo, step, now.soft, UNDO)?;
    Ok(message)
}

pub fn redo(repo: &Path, step: &Step) -> Result<()> {
    let log = read(repo)?;
    let (true, Some(next)) = (
        steps_of(repo, &log)?.redo.as_ref() == Some(step),
        log.undone.last(),
    ) else {
        return Err(AppError::new(Kind::Outdated, ""));
    };
    go(repo, step, next.soft, REDO)
}

/// `soft` leaves files and index alone: what was committed is simply not committed yet.
fn go(repo: &Path, step: &Step, soft: bool, mark: &str) -> Result<()> {
    if history::progress(repo)?.is_some() {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    let mode = if soft {
        "--soft"
    } else {
        history::check_index(repo)?;
        work::protect_local_files(repo, "HEAD", &step.to)?;
        "--keep"
    };
    history::reset_marked(repo, mode, &step.to, Some(mark))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use crate::{
        branches,
        git::tests::{git, sample},
        work::tests::{add, identify, team},
    };

    fn head(repo: &Path) -> String {
        git::run_text(repo, &["rev-parse", "HEAD"])
            .unwrap()
            .trim()
            .to_owned()
    }

    fn latest(repo: &Path) -> Steps {
        steps(repo).unwrap()
    }

    fn undo_now(repo: &Path) -> Result<Option<String>> {
        undo(
            repo,
            &latest(repo)
                .undo
                .ok_or_else(|| AppError::new(Kind::Outdated, ""))?,
        )
    }

    fn redo_now(repo: &Path) -> Result<()> {
        redo(
            repo,
            &latest(repo)
                .redo
                .ok_or_else(|| AppError::new(Kind::Outdated, ""))?,
        )
    }

    fn repo() -> tempfile::TempDir {
        let dir = sample();
        identify(dir.path());
        dir
    }

    #[test]
    fn walks_back_and_forth_over_commits() {
        let dir = repo();
        let p = dir.path();
        let mut seen = vec![head(p)];
        for n in ["bir", "iki", "üç"] {
            add(p, n, n);
            seen.push(head(p));
        }
        assert_eq!(steps(p).unwrap().undo.unwrap().subject, "üç");
        assert_eq!(steps(p).unwrap().redo, None);
        assert_eq!(undo_now(p).unwrap().as_deref(), Some("üç"));
        // The content is staged again, not gone.
        assert_eq!(work::changes(p).unwrap().staged[0].path, "üç");
        undo_now(p).unwrap();
        assert_eq!(head(p), seen[1]);
        assert_eq!(steps(p).unwrap().redo.unwrap().subject, "iki");
        redo_now(p).unwrap();
        redo_now(p).unwrap();
        assert_eq!(head(p), seen[3]);
        assert_eq!(steps(p).unwrap().redo, None);
        assert!(work::changes(p).unwrap().staged.is_empty());
        for at in [2, 1, 0] {
            undo_now(p).unwrap();
            assert_eq!(head(p), seen[at]);
        }
        // The first commit is where it ends.
        assert_eq!(steps(p).unwrap().undo, None);
        assert_eq!(undo_now(p).unwrap_err().kind, Kind::Outdated);
        // Something new makes the undone steps go away.
        work::commit(p, "hepsi", false).unwrap();
        let s = steps(p).unwrap();
        assert_eq!((s.undo.unwrap().subject.as_str(), s.redo), ("hepsi", None));
    }

    #[test]
    fn an_amend_gives_the_old_commit_back() {
        let dir = repo();
        let p = dir.path();
        add(p, "a", "ilk\n");
        let old = head(p);
        fs::write(p.join("a"), "sonra\n").unwrap();
        work::stage(p, &["a".into()]).unwrap();
        work::commit(p, "a düzeltildi", true).unwrap();
        assert_eq!(steps(p).unwrap().undo.unwrap().action, Action::Amend);
        undo_now(p).unwrap();
        assert_eq!(head(p), old);
        assert_eq!(fs::read_to_string(p.join("a")).unwrap(), "sonra\n");
        redo_now(p).unwrap();
        assert_eq!(work::last_message(p).unwrap(), "a düzeltildi");
    }

    #[test]
    fn a_merge_is_undone_with_its_files_and_keeps_unfinished_work() {
        let dir = repo();
        let p = dir.path();
        branches::create(p, "dal", None, true).unwrap();
        add(p, "dalda", "x");
        branches::switch(p, "main", false).unwrap();
        add(p, "anada", "y");
        let before = head(p);
        history::merge(p, "dal", false).unwrap();
        let merged = head(p);
        fs::write(p.join("çay.txt"), "yarım\n").unwrap();
        assert_eq!(undo_now(p).unwrap(), None);
        assert_eq!(head(p), before);
        assert!(!p.join("dalda").exists());
        assert_eq!(fs::read_to_string(p.join("çay.txt")).unwrap(), "yarım\n");
        redo_now(p).unwrap();
        assert_eq!(head(p), merged);
        assert_eq!(fs::read_to_string(p.join("çay.txt")).unwrap(), "yarım\n");
        // Staged work could lose its second version, so it stops the step.
        work::stage(p, &["çay.txt".into()]).unwrap();
        assert_eq!(undo_now(p).unwrap_err().kind, Kind::Uncommitted);
        assert_eq!(head(p), merged);
    }

    #[test]
    fn work_in_the_way_stops_a_step() {
        let dir = repo();
        let p = dir.path();
        branches::create(p, "dal", None, true).unwrap();
        add(p, "çay.txt", "dal\n");
        branches::switch(p, "main", false).unwrap();
        history::merge(p, "dal", false).unwrap();
        fs::write(p.join("çay.txt"), "yarım\n").unwrap();
        assert!(undo_now(p).is_err());
        assert_eq!(fs::read_to_string(p.join("çay.txt")).unwrap(), "yarım\n");
    }

    #[test]
    fn shared_commits_are_not_taken_back() {
        let (_root, ali, _) = team();
        add(&ali, "a", "a");
        work::push(&ali).unwrap();
        let now = head(&ali);
        assert_eq!(undo_now(&ali).unwrap_err().kind, Kind::Shared);
        assert_eq!(head(&ali), now);
    }

    #[test]
    fn the_position_must_be_the_one_that_was_seen() {
        let dir = repo();
        let p = dir.path();
        add(p, "a", "a");
        let seen = latest(p).undo.unwrap();
        // Someone commits in a terminal in the meantime.
        add(p, "b", "b");
        assert_eq!(undo(p, &seen).unwrap_err().kind, Kind::Outdated);
        assert!(p.join("b").exists());
    }

    #[test]
    fn each_branch_has_its_own_steps() {
        let dir = repo();
        let p = dir.path();
        add(p, "a", "a");
        branches::create(p, "dal", None, true).unwrap();
        // Switching is no step, and a new branch has none.
        assert_eq!(steps(p).unwrap(), Steps::default());
        add(p, "b", "b");
        branches::rename(p, "dal", "yeni").unwrap();
        assert_eq!(steps(p).unwrap().undo.unwrap().subject, "b");
        branches::switch(p, "main", false).unwrap();
        assert_eq!(steps(p).unwrap().undo.unwrap().subject, "a");
        git(p, &["checkout", "-q", "--detach"]);
        assert_eq!(steps(p).unwrap(), Steps::default());
    }

    #[test]
    fn an_empty_repository_has_no_steps() {
        let dir = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q"]);
        assert_eq!(steps(dir.path()).unwrap(), Steps::default());
    }

    #[test]
    fn understands_moves_made_in_a_terminal() {
        let dir = repo();
        let p = dir.path();
        add(p, "a", "a");
        add(p, "b", "b");
        let top = head(p);
        git(p, &["reset", "-q", "--hard", "HEAD~1"]);
        assert_eq!(steps(p).unwrap().undo.unwrap().action, Action::Reset);
        undo_now(p).unwrap();
        assert_eq!(head(p), top);
        assert!(p.join("b").exists());
    }
}
