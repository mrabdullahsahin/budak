//! Unusual repositories and settings that once lost work, or would have.

use std::{fs, path::Path};

use crate::{
    aside, branches, conflict,
    error::Kind,
    file, git,
    git::tests::{git as run_git, sample},
    history::{self, tests::text, Outcome},
    rebase::{self, Plan, What},
    undo,
    work::{
        self,
        tests::{add, identify, team},
        PullMode,
    },
};

fn repo() -> tempfile::TempDir {
    let dir = sample();
    identify(dir.path());
    dir
}

fn sha(repo: &Path, name: &str) -> String {
    let text = git::run_text(repo, &["rev-parse", name]).unwrap();
    text.trim().to_owned()
}

fn undo_last(repo: &Path) -> crate::error::Result<Option<String>> {
    undo::undo(repo, &undo::steps(repo).unwrap().undo.unwrap())
}

fn step(sha: &str, what: What, message: Option<&str>) -> Plan {
    Plan {
        sha: sha.to_owned(),
        what,
        message: message.map(str::to_owned),
    }
}

#[test]
fn a_file_in_the_place_of_a_folder_survives_a_discard() {
    let dir = repo();
    let p = dir.path();
    fs::create_dir(p.join("d")).unwrap();
    add(p, "d/f", "eski");
    fs::remove_dir_all(p.join("d")).unwrap();
    fs::write(p.join("d"), "yeni iş").unwrap();
    let e = aside::discard(p, &["d/f".into()]).unwrap_err();
    assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "d/f"));
    assert_eq!(text(p, "d"), "yeni iş");
}

/// Pushed: "taban". Own: a (1→2), b (2→1), c.
fn with_revert() -> (tempfile::TempDir, std::path::PathBuf, String, Vec<String>) {
    let (root, ali, _) = team();
    add(&ali, "x", "1");
    work::push(&ali).unwrap();
    let base = sha(&ali, "HEAD");
    add(&ali, "x", "2");
    add(&ali, "x", "1");
    add(&ali, "c", "c");
    let own = ["HEAD~2", "HEAD~1", "HEAD"].map(|n| sha(&ali, n)).to_vec();
    (root, ali, base, own)
}

fn is_ancestor(repo: &Path, old: &str) -> bool {
    git::run(repo, &["merge-base", "--is-ancestor", old, "HEAD"]).is_ok()
}

#[test]
fn a_commit_that_vanishes_does_not_change_the_pushed_one_before_it() {
    // b has nothing left without a; its new message must not go to the pushed commit.
    let (_root, ali, base, own) = with_revert();
    let plan = [
        step(&own[0], What::Drop, None),
        step(&own[1], What::Keep, Some("yeni")),
        step(&own[2], What::Keep, None),
    ];
    assert_eq!(rebase::rewrite(&ali, &plan).unwrap(), Outcome::Done);
    assert!(is_ancestor(&ali, &base));
    // The same with a commit that is joined.
    let (_root, ali, base, own) = with_revert();
    let plan = [
        step(&own[0], What::Drop, None),
        step(&own[1], What::Keep, None),
        step(&own[2], What::Combine, None),
    ];
    assert_eq!(rebase::rewrite(&ali, &plan).unwrap(), Outcome::Done);
    assert!(is_ancestor(&ali, &base));
    assert_eq!(text(&ali, "c"), "c");
}

#[test]
fn a_reworded_commit_solved_to_nothing_leaves_the_pushed_one_alone() {
    let (_root, ali, _) = team();
    add(&ali, "x", "1\n");
    work::push(&ali).unwrap();
    let base = sha(&ali, "HEAD");
    add(&ali, "x", "2\n");
    add(&ali, "x", "3\n");
    let own = [sha(&ali, "HEAD~1"), sha(&ali, "HEAD")];
    // Twice, because the first time leaves files of the rebase behind.
    for _ in 0..2 {
        let plan = [
            step(&own[0], What::Drop, None),
            step(&own[1], What::Keep, Some("yeni ileti")),
        ];
        assert_eq!(rebase::rewrite(&ali, &plan).unwrap(), Outcome::Conflicts);
        let c = conflict::read(&ali, "x").unwrap();
        conflict::solve(&ali, "x", &c.id, &conflict::Solution::Ours).unwrap();
        assert_eq!(history::resume(&ali).unwrap(), Outcome::Done);
        assert!(is_ancestor(&ali, &base));
        assert_eq!(work::last_message(&ali).unwrap(), "yeni ileti");
        undo_last(&ali).unwrap();
        assert_eq!(sha(&ali, "HEAD"), own[1]);
    }
}

#[test]
fn undo_works_even_if_logs_were_turned_off() {
    let dir = repo();
    let p = dir.path();
    run_git(p, &["config", "core.logAllRefUpdates", "false"]);
    fs::remove_dir_all(p.join(".git/logs")).unwrap();
    // Made elsewhere, without a log.
    fs::write(p.join("a"), "a").unwrap();
    run_git(p, &["add", "a"]);
    run_git(p, &["commit", "-qm", "a"]);
    let (top, below) = (sha(p, "HEAD"), sha(p, "HEAD~1"));
    history::reset(p, &below, false).unwrap();
    assert!(!p.join("a").exists());
    undo_last(p).unwrap();
    assert_eq!(sha(p, "HEAD"), top);
    assert_eq!(text(p, "a"), "a");
}

#[test]
fn edits_git_was_told_to_ignore_are_not_lost() {
    let dir = history::tests::diverged();
    let p = dir.path();
    add(p, "ayar", "ekip");
    run_git(p, &["update-index", "--assume-unchanged", "ayar"]);
    fs::write(p.join("ayar"), "benim").unwrap();
    // A rebase resets everything, a merge only what it touches.
    let e = rebase::onto(p, "dal", false).unwrap_err();
    assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "ayar"));
    assert_eq!(history::merge(p, "dal", false).unwrap(), Outcome::Conflicts);
    history::abort(p).unwrap();
    assert_eq!(text(p, "ayar"), "benim");
    let before = sha(p, "HEAD~1");
    assert_eq!(
        history::reset(p, &before, false).unwrap_err().kind,
        Kind::Overwrite
    );
    assert_eq!(text(p, "ayar"), "benim");
}

#[test]
fn a_pushed_commit_is_not_amended_from_another_branch() {
    let (_root, ali, _) = team();
    branches::create(&ali, "yeni", None, true).unwrap();
    assert!(work::changes(&ali).unwrap().last_shared);
    assert_eq!(
        work::commit(&ali, "x", true).unwrap_err().kind,
        Kind::AlreadyPushed
    );
    add(&ali, "a", "a");
    assert!(!work::changes(&ali).unwrap().last_shared);
    work::commit(&ali, "x", true).unwrap();
}

#[test]
fn lines_with_a_number_sign_stay_in_messages() {
    const MESSAGE: &str = "#12: düzelt\n\n#13 de öyle\nson";
    for action in ["merge", "pick", "rebase", "revert"] {
        let dir = history::tests::diverged();
        let p = dir.path();
        run_git(p, &["switch", "-q", "dal"]);
        work::commit(p, MESSAGE, true).unwrap();
        run_git(p, &["switch", "-q", "main"]);
        let outcome = match action {
            "merge" => history::merge(p, "dal", false),
            "pick" => history::cherry_pick(p, &sha(p, "dal")),
            "rebase" => {
                run_git(p, &["switch", "-q", "dal"]);
                rebase::onto(p, "main", false)
            }
            _ => history::revert(p, &sha(p, "main~1")),
        };
        assert_eq!(outcome.unwrap(), Outcome::Conflicts, "{action}");
        fs::write(p.join("ortak"), "çözüm").unwrap();
        work::stage(p, &["ortak".into()]).unwrap();
        assert_eq!(history::resume(p).unwrap(), Outcome::Done);
        let message = work::last_message(p).unwrap();
        match action {
            "merge" => assert_eq!(message, "Merge branch 'dal'"),
            "revert" => assert!(
                message.starts_with("Revert \"") && !message.contains("Conflicts"),
                "{message}"
            ),
            _ => assert_eq!(message, MESSAGE, "{action}"),
        }
        let expected = match action {
            "merge" => undo::Action::Merge,
            "pick" => undo::Action::CherryPick,
            "rebase" => undo::Action::Rebase,
            _ => undo::Action::Revert,
        };
        let step = undo::steps(p).unwrap().undo.unwrap();
        assert_eq!(step.action, expected);
        undo::undo(p, &step).unwrap();
        assert!(work::changes(p).unwrap().staged.is_empty());
    }
}

#[cfg(unix)]
fn hook(repo: &Path, name: &str, body: &str) {
    use std::os::unix::fs::PermissionsExt;
    let file = repo.join(".git/hooks").join(name);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, format!("#!/bin/sh\n{body}\n")).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
}

#[cfg(unix)]
#[test]
fn what_a_hook_refuses_is_reported_and_taken_back() {
    let dir = history::tests::diverged();
    let p = dir.path();
    let before = sha(p, "HEAD");
    hook(p, "commit-msg", "echo olmaz >&2; exit 1");
    run_git(p, &["branch", "kolay", "main~1"]);
    run_git(p, &["switch", "-q", "kolay"]);
    fs::write(p.join("k"), "k").unwrap();
    run_git(p, &["add", "k"]);
    run_git(p, &["commit", "-qnm", "k"]);
    run_git(p, &["switch", "-q", "main"]);
    let e = history::merge(p, "kolay", false).unwrap_err();
    assert!(e.message.contains("olmaz"), "{e:?}");
    assert_eq!(history::progress(p).unwrap(), None);
    assert_eq!(sha(p, "HEAD"), before);

    // A conflict that was solved is not thrown away because of a hook.
    assert_eq!(history::merge(p, "dal", false).unwrap(), Outcome::Conflicts);
    fs::write(p.join("ortak"), "çözüm").unwrap();
    work::stage(p, &["ortak".into()]).unwrap();
    assert!(history::resume(p).unwrap_err().message.contains("olmaz"));
    assert_eq!(text(p, "ortak"), "çözüm");
    fs::remove_file(p.join(".git/hooks/commit-msg")).unwrap();
    assert_eq!(history::resume(p).unwrap(), Outcome::Done);
}

#[cfg(unix)]
#[test]
fn a_new_message_that_was_refused_is_not_forgotten() {
    let dir = repo();
    let p = dir.path();
    add(p, "a", "1\n");
    add(p, "a", "2\n");
    add(p, "a", "3\n");
    let own = [sha(p, "HEAD~1"), sha(p, "HEAD")];
    hook(
        p,
        "prepare-commit-msg",
        "test -e \"$(git rev-parse --git-path izin)\" || { echo olmaz >&2; exit 1; }",
    );
    // Refused at once: nothing has changed.
    let plan = [step(&own[1], What::Keep, Some("yeni"))];
    assert!(rebase::rewrite(p, &plan).is_err());
    assert_eq!(
        (sha(p, "HEAD"), history::progress(p).unwrap()),
        (own[1].clone(), None)
    );

    // Refused after a conflict: the solution stays, and so does the message.
    fs::write(p.join(".git/izin"), "").unwrap();
    let plan = [
        step(&own[1], What::Keep, Some("yeni")),
        step(&own[0], What::Drop, None),
    ];
    assert_eq!(rebase::rewrite(p, &plan).unwrap(), Outcome::Conflicts);
    fs::write(p.join("a"), "çözüm\n").unwrap();
    work::stage(p, &["a".into()]).unwrap();
    // The commit itself works, only the change of the message does not.
    hook(p, "prepare-commit-msg", "test \"$2\" != message || test -e \"$(git rev-parse --git-path yine)\" || { echo olmaz >&2; exit 1; }");
    let first = history::resume(p);
    if first.is_err() {
        assert!(history::progress(p).unwrap().is_some());
        fs::write(p.join(".git/yine"), "").unwrap();
        assert_eq!(history::resume(p).unwrap(), Outcome::Done);
    }
    assert_eq!(work::last_message(p).unwrap(), "yeni");
    assert_eq!(text(p, "a"), "çözüm\n");
}

#[test]
fn a_commit_without_a_message_can_be_given_up() {
    let dir = history::tests::diverged();
    let p = dir.path();
    run_git(p, &["switch", "-q", "dal"]);
    run_git(p, &["commit", "-q", "--amend", "--allow-empty-message", "-m", ""]);
    run_git(p, &["switch", "-q", "main"]);
    assert_eq!(
        history::cherry_pick(p, &sha(p, "dal")).unwrap(),
        Outcome::Conflicts
    );
    history::abort(p).unwrap();
    assert_eq!(aside::list(p).unwrap()[0].note, "…");
    assert_eq!(
        history::cherry_pick(p, &sha(p, "dal")).unwrap(),
        Outcome::Conflicts
    );
    fs::write(p.join("ortak"), "çözüm").unwrap();
    work::stage(p, &["ortak".into()]).unwrap();
    assert_eq!(history::resume(p).unwrap(), Outcome::Done);
}

#[test]
fn files_renamed_on_both_sides_can_be_solved() {
    let dir = repo();
    let p = dir.path();
    add(p, "eski", "içerik\niki\nüç\n");
    branches::create(p, "dal", None, true).unwrap();
    run_git(p, &["mv", "eski", "onların"]);
    run_git(p, &["commit", "-qm", "taşı"]);
    branches::switch(p, "main", false).unwrap();
    run_git(p, &["mv", "eski", "bizim"]);
    run_git(p, &["commit", "-qm", "taşı"]);
    assert_eq!(history::merge(p, "dal", false).unwrap(), Outcome::Conflicts);
    for path in ["eski", "bizim", "onların"] {
        let c = conflict::read(p, path).unwrap();
        let side = if c.theirs {
            conflict::Solution::Theirs
        } else {
            conflict::Solution::Ours
        };
        conflict::solve(p, path, &c.id, &side).unwrap();
    }
    assert_eq!(history::resume(p).unwrap(), Outcome::Done);
    assert!(!p.join("eski").exists() && p.join("bizim").exists() && p.join("onların").exists());
}

#[test]
fn moving_a_branch_and_keeping_the_changes_can_be_undone() {
    let dir = repo();
    let p = dir.path();
    add(p, "a", "a");
    let (top, below) = (sha(p, "HEAD"), sha(p, "HEAD~1"));
    history::reset(p, &below, true).unwrap();
    undo_last(p).unwrap();
    assert_eq!(sha(p, "HEAD"), top);
    assert!(work::changes(p).unwrap().staged.is_empty());
    undo::redo(p, &undo::steps(p).unwrap().redo.unwrap()).unwrap();
    assert_eq!(sha(p, "HEAD"), below);
    assert_eq!(work::changes(p).unwrap().staged[0].path, "a");
}

#[test]
fn undo_stays_on_the_branch_it_was_shown_for() {
    let dir = repo();
    let p = dir.path();
    branches::create(p, "dal", None, true).unwrap();
    add(p, "a", "a");
    branches::switch(p, "main", false).unwrap();
    history::merge(p, "dal", false).unwrap();
    let seen = undo::steps(p).unwrap().undo.unwrap();
    run_git(p, &["switch", "-q", "dal"]);
    assert_eq!(undo::undo(p, &seen).unwrap_err().kind, Kind::Outdated);
}

#[test]
fn a_pushed_merge_is_not_undone_but_a_pull_can_be() {
    let (_root, ali, veli) = team();
    add(&ali, "a", "a");
    work::push(&ali).unwrap();
    add(&veli, "v", "v");
    work::pull(&veli, PullMode::Merge).unwrap();
    work::push(&veli).unwrap();
    assert_eq!(undo_last(&veli).unwrap_err().kind, Kind::Shared);
    work::pull(&ali, PullMode::Ask).unwrap();
    undo_last(&ali).unwrap();
    assert!(!ali.join("v").exists());
}

#[test]
fn an_announced_file_can_be_discarded_and_put_back() {
    let dir = repo();
    let p = dir.path();
    fs::write(p.join("yeni"), "içerik").unwrap();
    run_git(p, &["add", "-N", "yeni"]);
    let d = aside::discard(p, &["yeni".into()]).unwrap();
    assert!(!p.join("yeni").exists());
    assert!(work::changes(p).unwrap().unstaged.is_empty());
    aside::put_back(p, &d.sha).unwrap();
    assert_eq!(text(p, "yeni"), "içerik");
}

#[test]
fn a_file_that_became_a_folder_is_not_in_the_way() {
    let dir = repo();
    let p = dir.path();
    add(p, "x", "dosya");
    branches::create(p, "dal", None, true).unwrap();
    run_git(p, &["rm", "-q", "x"]);
    fs::create_dir(p.join("x")).unwrap();
    add(p, "x/y", "klasör");
    branches::switch(p, "main", false).unwrap();
    assert_eq!(history::merge(p, "dal", false).unwrap(), Outcome::Done);
    assert_eq!(text(p, "x/y"), "klasör");
    // And back, but not if the folder holds something of the user's.
    fs::write(p.join(".git/info/exclude"), "x/gizli\n").unwrap();
    fs::write(p.join("x/gizli"), "benim").unwrap();
    assert_eq!(undo_last(p).unwrap_err().kind, Kind::Overwrite);
    assert_eq!(text(p, "x/gizli"), "benim");
    fs::remove_file(p.join("x/gizli")).unwrap();
    undo_last(p).unwrap();
    assert_eq!(text(p, "x"), "dosya");
}

#[test]
fn a_branch_named_stash_is_not_the_stash() {
    let dir = repo();
    let p = dir.path();
    run_git(p, &["switch", "-qc", "stash"]);
    add(p, "dalda", "d");
    run_git(p, &["switch", "-q", "main"]);
    add(p, "a", "a");
    fs::write(p.join("a"), "yarım").unwrap();
    crate::stash::save(p, "").unwrap();
    assert_eq!(history::merge(p, "stash", false).unwrap(), Outcome::Done);
    assert_eq!((text(p, "a").as_str(), text(p, "dalda").as_str()), ("a", "d"));
}

#[test]
fn settings_of_the_user_do_not_turn_actions_around() {
    let dir = repo();
    let p = dir.path();
    for (key, value) in [
        ("merge.ff", "only"),
        ("branch.main.mergeOptions", "--squash"),
        ("log.showSignature", "true"),
        ("merge.conflictStyle", "diff3"),
        ("core.commentChar", ";"),
        ("rebase.autoSquash", "true"),
        ("commit.template", "yok"),
        ("diff.noprefix", "true"),
        ("diff.mnemonicPrefix", "true"),
    ] {
        run_git(p, &["config", key, value]);
    }
    branches::create(p, "dal", None, true).unwrap();
    add(p, "d", "d");
    branches::switch(p, "main", false).unwrap();
    add(p, "m", "m");
    assert_eq!(history::merge(p, "dal", false).unwrap(), Outcome::Done);
    assert!(work::changes(p).unwrap().staged.is_empty());
    assert_eq!(git::log(p, 0, 1).unwrap()[0].parents.len(), 2);
    assert_eq!(file::blame(p, "m").unwrap().lines[0].text, "m");
    undo_last(p).unwrap();
    fs::write(p.join("m"), "değişti").unwrap();
    let d = aside::discard(p, &["m".into()]).unwrap();
    aside::put_back(p, &d.sha).unwrap();
    assert_eq!(text(p, "m"), "değişti");
}
