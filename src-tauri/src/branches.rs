//! Creating, switching, renaming and deleting local branches.
//!
//! Uncommitted work moves along with a switch or stops it; it is never overwritten.
//! Deleting returns what is needed to bring the branch back.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, Kind, Result},
    git, stash,
};

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Branch {
    /// Without `refs/heads/` or `refs/remotes/`.
    pub name: String,
    pub remote: bool,
    pub current: bool,
    /// Open in another worktree, so it can be neither switched to nor deleted here.
    pub elsewhere: bool,
    pub upstream: Option<String>,
    /// The upstream was deleted on the server.
    pub gone: bool,
    pub ahead: u32,
    pub behind: u32,
    pub date: i64,
}

/// Local and remote branches, latest work first.
pub fn list(repo: &Path) -> Result<Vec<Branch>> {
    let text = git::run_text(
        repo,
        &[
            "for-each-ref",
            "--sort=-committerdate",
            "--format=%(refname)%00%(HEAD)%00%(upstream)%00%(upstream:track,nobracket)%00%(committerdate:unix)%00%(symref)%00%(worktreepath)",
            "refs/heads",
            "refs/remotes",
        ],
    )?;
    Ok(text.lines().filter_map(parse).collect())
}

fn parse(line: &str) -> Option<Branch> {
    let mut f = line.splitn(7, '\0');
    let name = f.next()?;
    let current = f.next()? == "*";
    let upstream = f.next()?;
    let track = f.next()?;
    let date = f.next()?.parse().unwrap_or(0);
    let symref = f.next()?;
    let worktree = f.next()?;
    let (remote, name) = match name.strip_prefix("refs/heads/") {
        Some(n) => (false, n),
        None => (true, name.strip_prefix("refs/remotes/")?),
    };
    // origin/HEAD only repeats another branch.
    if remote && !symref.is_empty() {
        return None;
    }
    let count = |word: &str| {
        track
            .split(", ")
            .find_map(|part| part.strip_prefix(word)?.trim().parse().ok())
            .unwrap_or(0)
    };
    Some(Branch {
        name: name.to_owned(),
        remote,
        current,
        elsewhere: !current && !worktree.is_empty(),
        upstream: upstream
            .strip_prefix("refs/remotes/")
            .or_else(|| upstream.strip_prefix("refs/heads/"))
            .map(str::to_owned),
        gone: track == "gone",
        ahead: count("ahead"),
        behind: count("behind"),
        date,
    })
}

/// Names come from the interface. They must be valid and must not read as an option or as `@{-1}`.
pub fn check_name(repo: &Path, name: &str) -> Result<()> {
    let valid = !name.starts_with('-')
        && name != "HEAD"
        && git::run(repo, &["check-ref-format", &format!("refs/heads/{name}")]).is_ok();
    if valid {
        Ok(())
    } else {
        Err(AppError::new(Kind::BranchName, name))
    }
}

fn exists(repo: &Path, full_ref: &str) -> bool {
    git::run(repo, &["show-ref", "--verify", "--quiet", full_ref]).is_ok()
}

/// Puts uncommitted work aside before `go`, and back where it was if that fails anyway.
pub fn after_stashing<T>(repo: &Path, go: impl FnOnce() -> Result<T>) -> Result<T> {
    let sha = stash::save(repo, "")?;
    go().inspect_err(|_| {
        // If even this fails, the work is still in the stash.
        let _ = stash::apply(repo, &sha, true);
    })
}

/// `start` is a commit id; without it the branch starts at the current commit.
pub fn create(repo: &Path, name: &str, start: Option<&str>, switch: bool) -> Result<()> {
    check_name(repo, name)?;
    if let Some(sha) = start {
        git::check_sha(sha)?;
    }
    if !git::has_head(repo) {
        // There is no commit to point at yet, so the unborn branch itself changes its name.
        return git::write(
            repo,
            &["symbolic-ref", "HEAD", &format!("refs/heads/{name}")],
            b"",
        );
    }
    let start = start.unwrap_or("HEAD");
    if switch {
        create_and_switch(repo, name, "--no-track", start)
    } else {
        git::write(repo, &["branch", "--no-track", name, start], b"")
    }
}

/// `switch --create` changes the files first and can then fail to create the branch, for example
/// "a/b" next to "a". In this order, nothing has changed if either fails.
pub fn create_and_switch(repo: &Path, name: &str, track: &str, start: &str) -> Result<()> {
    if !git::has_head(repo) {
        // The branch HEAD already names would exist from one moment to the next, without its files.
        let args = [
            "switch",
            "--quiet",
            "--no-overwrite-ignore",
            track,
            "--create",
            name,
            start,
        ];
        return git::write(repo, &args, b"");
    }
    git::write(repo, &["branch", "--quiet", track, name, start], b"")?;
    let switch = ["switch", "--quiet", "--no-overwrite-ignore", "--no-guess", name];
    git::write(repo, &switch, b"").inspect_err(|_| {
        let _ = git::write(repo, &["branch", "--quiet", "-D", name], b"");
    })
}

/// A remote branch gets a local one that follows it, unless a local one with that name exists.
pub fn switch(repo: &Path, name: &str, remote: bool) -> Result<()> {
    const SWITCH: [&str; 3] = ["switch", "--quiet", "--no-overwrite-ignore"];
    check_name(repo, name)?;
    if !remote {
        return git::write(repo, &[&SWITCH[..], &["--no-guess", name]].concat(), b"");
    }
    let remotes = git::run_text(repo, &["remote"])?;
    // Remote names can contain slashes, so the longest match wins.
    let local = remotes
        .lines()
        .filter_map(|r| name.strip_prefix(r)?.strip_prefix('/'))
        .min_by_key(|rest| rest.len())
        .ok_or_else(|| AppError::new(Kind::Invalid, "unknown remote"))?;
    check_name(repo, local)?;
    if exists(repo, &format!("refs/heads/{local}")) {
        return git::write(repo, &[&SWITCH[..], &["--no-guess", local]].concat(), b"");
    }
    let from = format!("refs/remotes/{name}");
    create_and_switch(repo, local, "--track", &from)
}

/// The branch on the server keeps its name, and this one goes on following it.
pub fn rename(repo: &Path, old: &str, new: &str) -> Result<()> {
    check_name(repo, old)?;
    check_name(repo, new)?;
    git::write(repo, &["branch", "--move", old, new], b"")
}

/// What `restore` needs to undo a deletion.
#[derive(Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Deleted {
    pub name: String,
    pub sha: String,
    pub upstream: Option<String>,
}

/// Without `force`, a branch with commits that exist nowhere else is refused.
pub fn delete(repo: &Path, name: &str, force: bool) -> Result<Deleted> {
    check_name(repo, name)?;
    let full = format!("refs/heads/{name}");
    let sha = git::run_text(repo, &["rev-parse", "--verify", "--quiet", &full])
        .map_err(|_| AppError::new(Kind::Invalid, "unknown branch"))?;
    let upstream = git::run_text(repo, &["for-each-ref", "--format=%(upstream:short)", &full])?;
    let flag = if force { "-D" } else { "-d" };
    git::write(repo, &["branch", "--quiet", flag, name], b"")?;
    Ok(Deleted {
        name: name.to_owned(),
        sha: sha.trim().to_owned(),
        upstream: Some(upstream.trim().to_owned()).filter(|u| !u.is_empty()),
    })
}

pub fn restore(repo: &Path, deleted: &Deleted) -> Result<()> {
    create(repo, &deleted.name, Some(&deleted.sha), false)?;
    if let Some(up) = &deleted.upstream {
        // The upstream can be gone from the server; the commits are what matters.
        let _ = git::write(
            repo,
            &[
                "branch",
                "--quiet",
                &format!("--set-upstream-to={up}"),
                &deleted.name,
            ],
            b"",
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    use crate::{
        git::tests::{git, sample},
        work::{
            self,
            tests::{add, identify, team},
        },
    };

    fn names(repo: &Path) -> Vec<String> {
        let mut names: Vec<String> = (list(repo).unwrap().into_iter())
            .map(|b| b.name + if b.current { "*" } else { "" })
            .collect();
        names.sort();
        names
    }

    fn current(repo: &Path) -> Option<String> {
        git::summary(repo).unwrap().branch
    }

    fn kind<T: std::fmt::Debug>(r: Result<T>) -> Kind {
        r.unwrap_err().kind
    }

    #[test]
    fn creates_switches_renames_and_deletes() {
        let dir = sample();
        let p = dir.path();
        create(p, "özellik/giriş", None, true).unwrap();
        assert_eq!(current(p).as_deref(), Some("özellik/giriş"));
        create(p, "yan", None, false).unwrap();
        assert_eq!(names(p), ["main", "yan", "özellik/giriş*"]);
        rename(p, "özellik/giriş", "giriş").unwrap();
        assert_eq!(current(p).as_deref(), Some("giriş"));
        rename(p, "yan", "yan-2").unwrap();
        switch(p, "main", false).unwrap();
        delete(p, "giriş", false).unwrap();
        assert_eq!(names(p), ["main*", "yan-2"]);
        assert_eq!(kind(create(p, "main", None, true)), Kind::BranchExists);
        assert_eq!(kind(rename(p, "yan-2", "main")), Kind::BranchExists);
        assert_eq!(names(p), ["main*", "yan-2"]);
    }

    #[test]
    fn a_name_that_does_not_fit_changes_nothing() {
        let (_root, ali, veli) = team();
        let first = git::log(&ali, 0, 1).unwrap()[0].sha.clone();
        git(&veli, &["switch", "-qc", "iş/a"]);
        add(&veli, "yeni", "yeni");
        git(&veli, &["push", "-q", "origin", "iş/a"]);
        add(&ali, "b", "b");
        create(&ali, "iş", None, false).unwrap();
        git(&ali, &["fetch", "-q"]);
        assert!(create(&ali, "iş/b", Some(&first), true).is_err());
        assert!(switch(&ali, "origin/iş/a", true).is_err());
        assert_eq!(current(&ali).as_deref(), Some("main"));
        assert_eq!(git::summary(&ali).unwrap().changed, 0);
        assert!(ali.join("b").exists() && !ali.join("yeni").exists());
    }

    #[test]
    fn a_refused_switch_leaves_no_branch_behind() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        let first = git::log(p, 0, 1).unwrap()[0].sha.clone();
        add(p, "b", "b");
        fs::write(p.join("b"), "yarım").unwrap();
        assert_eq!(kind(create(p, "x", Some(&first), true)), Kind::Overwrite);
        assert_eq!(names(p), ["main*"]);
        assert_eq!(fs::read_to_string(p.join("b")).unwrap(), "yarım");
    }

    #[test]
    fn starts_at_a_chosen_commit() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        let first = git::log(p, 0, 1).unwrap()[0].sha.clone();
        add(p, "b", "b");
        create(p, "eski", Some(&first), true).unwrap();
        assert!(!p.join("b").exists());
        assert_eq!(kind(create(p, "x", Some("--force"), true)), Kind::Invalid);
        assert_eq!(kind(create(p, "x", Some("main"), true)), Kind::Invalid);
    }

    #[test]
    fn refuses_names_git_would_read_differently() {
        let dir = sample();
        let p = dir.path();
        git(p, &["switch", "-qc", "önceki"]);
        git(p, &["switch", "-q", "main"]);
        let bad = [
            "", " ", "-", "-f", "--force", "@{-1}", "a b", "a..b", "a~1", "HEAD", "x.lock", "a//b", "/a",
            "a/", "a\nb", "a:b", "*", ".a", "a\\b",
        ];
        for name in bad {
            assert_eq!(
                kind(create(p, name, None, true)),
                Kind::BranchName,
                "create {name:?}"
            );
            assert_eq!(kind(switch(p, name, false)), Kind::BranchName, "switch {name:?}");
            assert_eq!(kind(rename(p, "main", name)), Kind::BranchName, "rename {name:?}");
            assert_eq!(kind(delete(p, name, true)), Kind::BranchName, "delete {name:?}");
        }
        assert_eq!(names(p), ["main*", "önceki"]);
        // A tag or commit is not a branch, and switching to one would leave all branches.
        git(p, &["tag", "v1"]);
        assert!(switch(p, "v1", false).is_err());
        assert_eq!(kind(delete(p, "v1", true)), Kind::Invalid);
        // A branch and a tag with one name are not mixed up.
        create(p, "v1", None, true).unwrap();
        assert_eq!(current(p).as_deref(), Some("v1"));
    }

    #[test]
    fn a_new_repository_starts_on_the_chosen_branch() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path();
        git(p, &["init", "-q", "-b", "master"]);
        fs::write(p.join("a"), "a").unwrap();
        assert!(list(p).unwrap().is_empty());
        create(p, "main", None, true).unwrap();
        assert_eq!(current(p).as_deref(), Some("main"));
        assert!(p.join("a").exists());
    }

    #[test]
    fn uncommitted_work_moves_along_or_stops_the_switch() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        create(p, "dal", None, true).unwrap();
        add(p, "ortak", "dal\n");
        switch(p, "main", false).unwrap();
        // Nothing on the other branch touches this file, so it comes along.
        fs::write(p.join("çay.txt"), "yarım\n").unwrap();
        fs::write(p.join("yeni.txt"), "yeni").unwrap();
        switch(p, "dal", false).unwrap();
        assert_eq!(fs::read_to_string(p.join("çay.txt")).unwrap(), "yarım\n");
        assert_eq!(fs::read_to_string(p.join("yeni.txt")).unwrap(), "yeni");
        // This one differs between the branches.
        fs::write(p.join("ortak"), "yarım\n").unwrap();
        let e = switch(p, "main", false).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "ortak"));
        assert_eq!(current(p).as_deref(), Some("dal"));
        assert_eq!(fs::read_to_string(p.join("ortak")).unwrap(), "yarım\n");
    }

    #[test]
    fn work_in_the_way_can_be_stashed() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        add(p, ".gitignore", ".env\n");
        create(p, "dal", None, true).unwrap();
        add(p, "ortak", "dal\n");
        switch(p, "main", false).unwrap();
        fs::write(p.join("ortak"), "benim").unwrap();
        assert_eq!(kind(switch(p, "dal", false)), Kind::Overwrite);
        after_stashing(p, || switch(p, "dal", false)).unwrap();
        assert_eq!(current(p).as_deref(), Some("dal"));
        assert_eq!(fs::read_to_string(p.join("ortak")).unwrap(), "dal\n");
        assert_eq!(stash::list(p).unwrap().len(), 1);

        // An ignored file stays in the way, so everything returns to how it was.
        fs::write(p.join(".env"), "ekip").unwrap();
        git(p, &["add", "-f", ".env"]);
        work::commit(p, "env", false).unwrap();
        switch(p, "main", false).unwrap();
        fs::write(p.join(".env"), "benim").unwrap();
        fs::write(p.join("çay.txt"), "yarım").unwrap();
        work::stage(p, &["çay.txt".into()]).unwrap();
        assert_eq!(
            kind(after_stashing(p, || switch(p, "dal", false))),
            Kind::Overwrite
        );
        assert_eq!(current(p).as_deref(), Some("main"));
        assert_eq!(fs::read_to_string(p.join("çay.txt")).unwrap(), "yarım");
        assert_eq!(fs::read_to_string(p.join(".env")).unwrap(), "benim");
        assert_eq!(work::changes(p).unwrap().staged.len(), 1);
        assert_eq!(stash::list(p).unwrap().len(), 1);
    }

    #[test]
    fn a_switch_keeps_untracked_and_ignored_files() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        add(p, ".gitignore", ".env\n");
        create(p, "dal", None, true).unwrap();
        for f in [".env", "not"] {
            fs::write(p.join(f), "ekip").unwrap();
        }
        git(p, &["add", "-f", ".env", "not"]);
        work::commit(p, "ikisi", false).unwrap();
        switch(p, "main", false).unwrap();
        for f in [".env", "not"] {
            fs::write(p.join(f), "benim").unwrap();
            let e = switch(p, "dal", false).unwrap_err();
            assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, f));
            assert_eq!(fs::read_to_string(p.join(f)).unwrap(), "benim");
            let sha = git::run_text(p, &["rev-parse", "dal"]).unwrap();
            assert_eq!(kind(create(p, "yeni", Some(sha.trim()), true)), Kind::Overwrite);
            assert_eq!(names(p), ["dal", "main*"]);
            fs::remove_file(p.join(f)).unwrap();
        }
    }

    #[test]
    fn follows_remote_branches() {
        let (_root, ali, veli) = team();
        create(&ali, "özellik/a", None, true).unwrap();
        add(&ali, "a", "a");
        work::push(&ali).unwrap();
        git(&veli, &["fetch", "-q"]);
        assert!(names(&veli).contains(&"origin/özellik/a".to_owned()));
        switch(&veli, "origin/özellik/a", true).unwrap();
        let s = git::summary(&veli).unwrap();
        assert_eq!(s.branch.as_deref(), Some("özellik/a"));
        assert_eq!(s.upstream.as_deref(), Some("origin/özellik/a"));
        // The second time the local branch is there already, with its own commits.
        add(&veli, "v", "v");
        switch(&veli, "main", false).unwrap();
        switch(&veli, "origin/özellik/a", true).unwrap();
        let b = list(&veli).unwrap().into_iter().find(|b| b.current).unwrap();
        assert_eq!((b.name.as_str(), b.ahead, b.behind), ("özellik/a", 1, 0));
        assert_eq!(kind(switch(&veli, "yok/x", true)), Kind::Invalid);
    }

    #[test]
    fn remote_names_can_contain_slashes() {
        let (_root, ali, _) = team();
        git(&ali, &["remote", "add", "şirket/yedek", "../server.git"]);
        // Git itself refuses to nest these when adding, so this one is written to the config.
        git(&ali, &["config", "remote.şirket.url", "../server.git"]);
        create(&ali, "iş", None, true).unwrap();
        work::push(&ali).unwrap();
        switch(&ali, "main", false).unwrap();
        delete(&ali, "iş", false).unwrap();
        git(&ali, &["fetch", "-q", "şirket/yedek"]);
        switch(&ali, "şirket/yedek/iş", true).unwrap();
        assert_eq!(current(&ali).as_deref(), Some("iş"));
    }

    #[test]
    fn a_rename_keeps_following_the_server_branch() {
        let (root, ali, _) = team();
        create(&ali, "eski", None, true).unwrap();
        work::push(&ali).unwrap();
        rename(&ali, "eski", "yeni").unwrap();
        assert_eq!(
            git::summary(&ali).unwrap().upstream.as_deref(),
            Some("origin/eski")
        );
        add(&ali, "x", "x");
        work::push(&ali).unwrap();
        let server = root.path().join("server.git");
        assert_eq!(names(&server).len(), 2);
        assert_eq!(
            git::run_text(&server, &["log", "-1", "--format=%s", "eski"])
                .unwrap()
                .trim(),
            "x"
        );
    }

    #[test]
    fn deleting_can_be_undone() {
        let (_root, ali, _) = team();
        create(&ali, "iş", None, true).unwrap();
        work::push(&ali).unwrap();
        add(&ali, "x", "x");
        assert!(delete(&ali, "iş", true).is_err(), "the current branch stays");
        switch(&ali, "main", false).unwrap();
        assert_eq!(kind(delete(&ali, "iş", false)), Kind::NotMerged);
        assert!(names(&ali).contains(&"iş".to_owned()));
        let deleted = delete(&ali, "iş", true).unwrap();
        assert!(!names(&ali).contains(&"iş".to_owned()));
        restore(&ali, &deleted).unwrap();
        let b = list(&ali).unwrap().into_iter().find(|b| b.name == "iş").unwrap();
        assert_eq!((b.upstream.as_deref(), b.ahead), (Some("origin/iş"), 1));
        // Another branch may have taken the name since.
        assert_eq!(kind(restore(&ali, &deleted)), Kind::BranchExists);
    }

    #[test]
    fn shows_state_of_each_branch() {
        let (root, ali, veli) = team();
        create(&ali, "iş", None, true).unwrap();
        work::push(&ali).unwrap();
        add(&veli, "v", "v");
        work::push(&veli).unwrap();
        git(
            &root.path().join("server.git"),
            &["update-ref", "-d", "refs/heads/iş"],
        );
        git(&ali, &["fetch", "-q", "--prune"]);
        git(&ali, &["remote", "set-head", "origin", "main"]);
        git(&ali, &["worktree", "add", "-q", "../ali-2", "-b", "başka"]);
        let all = list(&ali).unwrap();
        let get = |name: &str| all.iter().find(|b| b.name == name).unwrap();
        assert_eq!((get("main").behind, get("main").gone), (1, false));
        assert!(get("iş").gone && get("iş").current && !get("iş").elsewhere);
        assert!(get("başka").elsewhere);
        assert!(get("origin/main").remote);
        assert_eq!(all.len(), 4, "origin/HEAD is not a branch: {all:?}");
        assert_eq!(kind(switch(&ali, "başka", false)), Kind::Elsewhere);
        assert_eq!(kind(delete(&ali, "başka", true)), Kind::Elsewhere);
    }

    #[test]
    fn an_unfinished_merge_blocks_switching() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        create(p, "dal", None, true).unwrap();
        add(p, "x", "dal\n");
        switch(p, "main", false).unwrap();
        add(p, "x", "main\n");
        let _ = git::run(p, &["merge", "dal"]);
        assert_eq!(kind(switch(p, "dal", false)), Kind::Unfinished);
        assert_eq!(kind(create(p, "yeni", None, true)), Kind::Unfinished);
        assert_eq!(current(p).as_deref(), Some("main"));
    }
}
