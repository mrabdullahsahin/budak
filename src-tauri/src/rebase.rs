//! Rewriting commits nobody else has: their order, messages and number; and moving them onto
//! another branch.
//!
//! Commits that are on a server are never rewritten, because that would need a forced push.

use std::{collections::HashSet, fs, path::Path};

use serde::{Deserialize, Serialize};

use crate::{
    error::{AppError, Kind, Result},
    git,
    history::{self, Outcome},
    work,
};

const MAX_COMMITS: usize = 300;

#[derive(Debug, Serialize)]
pub struct OwnCommit {
    pub sha: String,
    pub author: String,
    pub date: i64,
    pub message: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum What {
    Keep,
    /// Becomes part of the commit before it.
    Combine,
    Drop,
}

#[derive(Debug, Deserialize)]
pub struct Plan {
    pub sha: String,
    pub what: What,
    /// A new message for the commit, together with those combined into it.
    pub message: Option<String>,
}

/// The latest commits that are only on this computer, newest first. A merge ends the list,
/// because replaying one would flatten it.
pub fn own_commits(repo: &Path) -> Result<Vec<OwnCommit>> {
    if !git::has_head(repo) {
        return Ok(Vec::new());
    }
    let limit = format!("--max-count={MAX_COMMITS}");
    let args = [
        "log",
        "--first-parent",
        &limit,
        "-z",
        "--format=%H%x1f%P%x1f%an%x1f%at%x1f%B",
        "HEAD",
        "--not",
        "--remotes",
        "--",
    ];
    let text = git::run_text(repo, &args)?;
    let mut found = Vec::new();
    for record in text.split('\0') {
        let fields: Vec<&str> = record.splitn(5, '\x1f').collect();
        let [sha, parents, author, date, message] = fields[..] else {
            break;
        };
        if parents.contains(' ') {
            break;
        }
        found.push(OwnCommit {
            sha: sha.to_owned(),
            author: author.to_owned(),
            date: date.parse().unwrap_or(0),
            message: message.trim().to_owned(),
        });
    }
    Ok(found)
}

/// Files that some commit of the range adds or changes are written on the way, even if the last one
/// deletes them again.
fn protect_files_of(repo: &Path, range: &[&str], end: Option<&str>) -> Result<()> {
    let args = [
        &[
            "log",
            "--format=",
            "--name-only",
            "--no-renames",
            "--diff-filter=AMT",
            "-z",
        ],
        range,
        &["--"],
    ]
    .concat();
    let touched = git::run_text(repo, &args)?;
    let tracked = git::run_text(repo, &["ls-files", "-z"])?;
    let tracked: HashSet<&str> = tracked.split('\0').collect();
    let names = (touched.split(['\0', '\n'])).filter(|p| !p.is_empty() && !tracked.contains(p));
    work::protect_paths(repo, end, names)
}

/// A rebase resets all files several times, also those it has no reason to touch.
fn protect_hidden_edits(repo: &Path) -> Result<()> {
    let edited = work::hidden_edits(repo)?;
    if edited.is_empty() {
        Ok(())
    } else {
        Err(AppError::new(Kind::Overwrite, edited.join("\n")))
    }
}

/// Continues after a stop. `empty` says that nothing is staged.
pub fn go_on(repo: &Path, empty: bool) -> Result<()> {
    let read = |name: &str| -> Result<String> {
        let file = git::git_path(repo, &format!("rebase-merge/{name}"))?;
        Ok(fs::read_to_string(file).unwrap_or_default())
    };
    fn word(line: &str) -> &str {
        line.split(' ').next().unwrap_or_default()
    }
    let done = read("done")?;
    let last = done.lines().rfind(|l| !l.is_empty()).unwrap_or_default();
    // A new message that was refused, for example because signing failed, would be left out.
    if let Some((_, rest)) = last.split_once("budak-rebase/message-") {
        let number: String = rest.chars().take_while(char::is_ascii_digit).collect();
        let file = git::git_path(repo, &format!("budak-rebase/message-{number}"))?;
        if last.starts_with("exec git commit --amend") && file.exists() {
            git::write(repo, REWORD, &fs::read(file)?)?;
        }
    } else if empty && matches!(word(last), "pick" | "p" | "") {
        let latest = git::run_text(repo, &["log", "-g", "-1", "--format=%gs", "HEAD", "--"])?;
        // Otherwise the user has made the commit in a terminal.
        if !latest.starts_with("commit") {
            // What follows may belong to this commit. Without it, the one before would be changed.
            let todo = read("git-rebase-todo")?;
            let next = (todo.lines().map(word)).find(|w| !matches!(*w, "" | "drop" | "d" | "#" | "noop"));
            if !matches!(next, Some("fixup" | "f" | "squash" | "s" | "exec" | "x")) {
                return git::write(repo, &["rebase", "--skip"], b"");
            }
            let again = [
                "commit",
                "--quiet",
                "--no-verify",
                "--allow-empty",
                "--reuse-message=REBASE_HEAD",
            ];
            git::write(repo, &again, b"")?;
        }
    } else if empty && matches!(word(last), "fixup" | "f" | "squash" | "s") {
        return git::write(repo, &["rebase", "--skip"], b"");
    }
    git::write(repo, &["rebase", "--continue"], b"")
}

const REWORD: &[&str] = &[
    "commit",
    "--amend",
    "--quiet",
    "--no-verify",
    "--allow-empty",
    "--cleanup=whitespace",
    "--file=-",
];

/// Files that got in the way while a rebase was waiting for the user. Giving up brings the old
/// state back, going on takes the commits that are left.
pub fn protect_rest(repo: &Path) -> Result<()> {
    protect_hidden_edits(repo)?;
    for folder in ["rebase-merge", "rebase-apply"] {
        let name = git::git_path(repo, &format!("{folder}/orig-head"))?;
        if let Ok(old) = fs::read_to_string(name) {
            let old = old.trim();
            git::check_sha(old)?;
            work::protect_untracked_files(repo, "HEAD", old)?;
            return protect_files_of(repo, &[old, "--not", "HEAD"], Some(old));
        }
    }
    Ok(())
}

const OPTIONS: [&str; 12] = [
    "-c",
    "rebase.updateRefs=false",
    "-c",
    "rebase.missingCommitsCheck=ignore",
    "-c",
    "rebase.abbreviateCommands=false",
    "-c",
    "core.commentChar=#",
    "-c",
    "advice.mergeConflict=false",
    "rebase",
    "--no-autostash",
];

/// `plan` lists the commits after `base` in their new order, oldest first. All of them have to
/// be there, so that none gets lost by mistake.
pub fn rewrite(repo: &Path, plan: &[Plan]) -> Result<Outcome> {
    history::check_clean(repo)?;
    if git::summary(repo)?.branch.is_none() {
        return Err(AppError::new(Kind::Detached, ""));
    }
    let own = own_commits(repo)?;
    let range = own.get(..plan.len()).unwrap_or_default();
    let expected: HashSet<&str> = range.iter().map(|c| c.sha.as_str()).collect();
    let given: HashSet<&str> = plan.iter().map(|p| p.sha.as_str()).collect();
    if plan.is_empty() || expected != given || given.len() != plan.len() {
        return Err(AppError::new(Kind::Outdated, ""));
    }
    let mut kept = plan.iter().filter(|p| p.what != What::Drop);
    match kept.next() {
        None => return Err(AppError::new(Kind::Invalid, "nothing would be left")),
        Some(first) if first.what == What::Combine => {
            return Err(AppError::new(Kind::Invalid, "nothing to combine with"));
        }
        _ => {}
    }

    let oldest = &range[range.len() - 1].sha;
    let has_parent = git::run(repo, &["rev-parse", "--verify", "--quiet", &format!("{oldest}^")]).is_ok();
    let base = if has_parent {
        format!("{oldest}^")
    } else {
        "--root".to_owned()
    };
    let commits = if has_parent {
        format!("{base}..HEAD")
    } else {
        "HEAD".to_owned()
    };
    protect_files_of(repo, &[&commits], None)?;
    protect_hidden_edits(repo)?;

    // Kept inside .git until the next time, because a conflict can interrupt the work for days.
    let folder = std::path::absolute(git::git_path(repo, "budak-rebase")?)?;
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder)?;
    let mut todo = String::new();
    let mut message: Option<&str> = None;
    let mut count = 0;
    let mut finish = |todo: &mut String, message: &mut Option<&str>| -> Result<()> {
        if let Some(text) = message.take() {
            let file = folder.join(format!("message-{count}"));
            count += 1;
            fs::write(&file, text)?;
            todo.push_str(&format!(
                "exec git commit --amend --quiet --no-verify --allow-empty --cleanup=whitespace --file={}\n",
                quote(&file)
            ));
        }
        Ok(())
    };
    for step in plan {
        match step.what {
            What::Drop => {
                // Named, so that Git does not take the line for forgotten.
                todo.push_str(&format!("drop {}\n", step.sha));
                continue;
            }
            What::Keep => {
                finish(&mut todo, &mut message)?;
                todo.push_str(&format!("pick {}\n", step.sha));
                message = None;
            }
            What::Combine => todo.push_str(&format!("fixup {}\n", step.sha)),
        }
        if let Some(text) = step.message.as_deref().filter(|m| !m.trim().is_empty()) {
            message = Some(text);
        }
    }
    finish(&mut todo, &mut message)?;
    let list = folder.join("todo");
    fs::write(&list, todo)?;

    let editor = format!("cp {}", quote(&list));
    let env = [("GIT_SEQUENCE_EDITOR", editor.as_ref())];
    let args = [
        &OPTIONS[..],
        &[
            "--interactive",
            "--no-autosquash",
            // A commit that vanished would leave its new message to the one before it.
            "--empty=keep",
            "--quiet",
            &base,
        ],
    ]
    .concat();
    history::settle(repo, || git::write_env(repo, &args, b"", &env))
}

/// For the shell that Git uses, also on Windows.
fn quote(path: &Path) -> String {
    let text = path.to_string_lossy();
    let text = if cfg!(windows) {
        text.trim_start_matches(r"\\?\").replace('\\', "/")
    } else {
        text.into_owned()
    };
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// Puts the commits of the current branch on top of another one.
pub fn onto(repo: &Path, name: &str, remote: bool) -> Result<Outcome> {
    let full = history::full_name(repo, name, remote)?;
    onto_ref(repo, &full)
}

pub fn onto_ref(repo: &Path, target: &str) -> Result<Outcome> {
    history::check_clean(repo)?;
    if git::summary(repo)?.branch.is_none() {
        return Err(AppError::new(Kind::Detached, ""));
    }
    let range = format!("{target}..HEAD");
    let some = |extra: &[&str]| -> Result<bool> {
        let args = [&["rev-list", "--max-count=1"], extra, &[range.as_str()]].concat();
        Ok(!git::run(repo, &args)?.is_empty())
    };
    if some(&["--merges"])? {
        return Err(AppError::new(Kind::HasMerges, ""));
    }
    let own = git::run_text(
        repo,
        &["rev-list", "--count", "HEAD", "--not", target, "--remotes"],
    )?;
    let all = git::run_text(repo, &["rev-list", "--count", &range])?;
    if own != all {
        return Err(AppError::new(Kind::Shared, ""));
    }
    work::protect_local_files(repo, "HEAD", target)?;
    protect_files_of(repo, &[&range], None)?;
    protect_hidden_edits(repo)?;
    let args = [
        &OPTIONS[..],
        &["--no-autosquash", "--empty=drop", "--quiet", target],
    ]
    .concat();
    history::settle(repo, || git::write(repo, &args, b""))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        branches,
        git::tests::{git, sample},
        history::tests::{diverged, text},
        undo,
        work::tests::{add, identify, team},
    };

    fn subjects(repo: &Path) -> Vec<String> {
        let out = git::run_text(repo, &["log", "--format=%s", "--reverse"]).unwrap();
        out.lines().map(str::to_owned).collect()
    }

    /// Commits a, b, c, d on top of "first", each with a file of its own.
    fn repo() -> (tempfile::TempDir, Vec<String>) {
        let dir = sample();
        let p = dir.path();
        identify(p);
        for n in ["a", "b", "c", "d"] {
            add(p, n, n);
        }
        let mut own: Vec<String> = own_commits(p).unwrap().into_iter().map(|c| c.sha).collect();
        own.reverse();
        (dir, own)
    }

    fn step(sha: &str, what: What) -> Plan {
        Plan {
            sha: sha.to_owned(),
            what,
            message: None,
        }
    }

    fn says(sha: &str, what: What, message: &str) -> Plan {
        Plan {
            message: Some(message.to_owned()),
            ..step(sha, what)
        }
    }

    #[test]
    fn reorders_combines_rewords_and_drops() {
        let (dir, c) = repo();
        let p = dir.path();
        assert_eq!(c.len(), 5, "the very first commit is nobody else's either");
        let plan = [
            step(&c[4], What::Keep),
            says(&c[1], What::Keep, "a ile c\n\n# ayrıntı 'tırnaklı' $HOME `x`"),
            step(&c[3], What::Combine),
            step(&c[2], What::Drop),
        ];
        assert_eq!(rewrite(p, &plan).unwrap(), Outcome::Done);
        assert_eq!(subjects(p), ["first", "d", "a ile c"]);
        assert_eq!(
            work::last_message(p).unwrap(),
            "a ile c\n\n# ayrıntı 'tırnaklı' $HOME `x`"
        );
        assert!(p.join("a").exists() && p.join("c").exists() && !p.join("b").exists());
        // One step back brings all of it back.
        let s = undo::steps(p).unwrap().undo.unwrap();
        assert_eq!(s.action, undo::Action::Rebase);
        undo::undo(p, &s).unwrap();
        assert_eq!(subjects(p), ["first", "a", "b", "c", "d"]);
        assert_eq!(text(p, "b"), "b");
    }

    #[test]
    fn can_reach_the_first_commit() {
        let (dir, c) = repo();
        let p = dir.path();
        let plan = [
            says(&c[0], What::Keep, "her şey"),
            step(&c[1], What::Combine),
            step(&c[2], What::Combine),
            step(&c[3], What::Combine),
            step(&c[4], What::Combine),
        ];
        assert_eq!(rewrite(p, &plan).unwrap(), Outcome::Done);
        assert_eq!(subjects(p), ["her şey"]);
        assert_eq!(text(p, "d"), "d");
    }

    #[test]
    fn a_plan_must_be_complete_and_make_sense() {
        let (dir, c) = repo();
        let p = dir.path();
        let kind = |plan: &[Plan]| rewrite(p, plan).unwrap_err().kind;
        assert_eq!(kind(&[]), Kind::Outdated);
        // d is missing, which would drop it unnoticed.
        assert_eq!(
            kind(&[step(&c[2], What::Keep), step(&c[3], What::Keep)]),
            Kind::Outdated
        );
        assert_eq!(
            kind(&[step(&c[4], What::Keep), step(&c[4], What::Keep)]),
            Kind::Outdated
        );
        assert_eq!(kind(&[step(&c[4], What::Drop)]), Kind::Invalid);
        assert_eq!(
            kind(&[step(&c[3], What::Combine), step(&c[4], What::Keep)]),
            Kind::Invalid
        );
        assert_eq!(
            kind(&[step(&c[3], What::Drop), step(&c[4], What::Combine)]),
            Kind::Invalid
        );
        fs::write(p.join("a"), "yarım").unwrap();
        assert_eq!(kind(&[step(&c[4], What::Keep)]), Kind::Uncommitted);
        assert_eq!(subjects(p).len(), 5);
    }

    #[test]
    fn a_conflict_stops_and_the_rest_follows() {
        let dir = sample();
        let p = dir.path();
        identify(p);
        add(p, "f", "1\n");
        add(p, "f", "2\n");
        add(p, "f", "3\n");
        let own = own_commits(p).unwrap();
        // The newest first: its context is not there yet.
        let plan = [
            step(&own[0].sha, What::Keep),
            says(&own[1].sha, What::Keep, "ortadaki"),
        ];
        assert_eq!(rewrite(p, &plan).unwrap(), Outcome::Conflicts);
        let now = history::progress(p).unwrap().unwrap();
        assert_eq!((now.operation, now.conflicts), (history::Operation::Rebase, 1));
        assert_eq!(now.step.unwrap().0, 1);
        fs::write(p.join("f"), "3\n").unwrap();
        work::stage(p, &["f".into()]).unwrap();
        assert_eq!(history::resume(p).unwrap(), Outcome::Conflicts);
        fs::write(p.join("f"), "son\n").unwrap();
        work::stage(p, &["f".into()]).unwrap();
        assert_eq!(history::resume(p).unwrap(), Outcome::Done);
        assert_eq!(subjects(p), ["first", "f", "f", "ortadaki"]);
        assert_eq!(text(p, "f"), "son\n");
    }

    #[test]
    fn giving_up_a_rebase_restores_the_branch() {
        let dir = diverged();
        let p = dir.path();
        let before = subjects(p);
        assert_eq!(onto(p, "dal", false).unwrap(), Outcome::Conflicts);
        history::abort(p).unwrap();
        assert_eq!(subjects(p), before);
        assert_eq!(git::summary(p).unwrap().branch.as_deref(), Some("main"));
        assert_eq!(text(p, "ortak"), "1\nana\n3\n");
        assert_eq!(undo::steps(p).unwrap().redo, None);
    }

    #[test]
    fn moves_commits_onto_another_branch() {
        let (dir, _) = repo();
        let p = dir.path();
        branches::create(p, "dal", None, true).unwrap();
        add(p, "x", "x");
        branches::switch(p, "main", false).unwrap();
        add(p, "y", "y");
        assert_eq!(onto(p, "dal", false).unwrap(), Outcome::Done);
        assert_eq!(subjects(p).last().unwrap(), "y");
        assert_eq!(subjects(p).len(), 7);
        assert!(p.join("x").exists());
        assert_eq!(onto(p, "dal", false).unwrap(), Outcome::Nothing);
    }

    #[test]
    fn shared_commits_and_merges_stay_as_they_are() {
        let (_root, ali, veli) = team();
        add(&ali, "a", "a");
        work::push(&ali).unwrap();
        add(&ali, "b", "b");
        // Only b is still Ali's own.
        let own = own_commits(&ali).unwrap();
        assert_eq!(own.len(), 1);
        assert_eq!(own[0].message, "b");
        let pushed = git::run_text(&ali, &["rev-parse", "HEAD~1"]).unwrap();
        let plan = [step(pushed.trim(), What::Keep), step(&own[0].sha, What::Keep)];
        assert_eq!(rewrite(&ali, &plan).unwrap_err().kind, Kind::Outdated);

        // A branch that is on the server cannot move onto another one.
        branches::create(&ali, "dal", None, true).unwrap();
        add(&ali, "c", "c");
        work::push(&ali).unwrap();
        branches::switch(&ali, "main", false).unwrap();
        add(&ali, "d", "d");
        branches::switch(&ali, "dal", false).unwrap();
        assert_eq!(onto(&ali, "main", false).unwrap_err().kind, Kind::Shared);

        add(&veli, "v", "v");
        assert_eq!(work::pull(&veli, work::PullMode::Merge).unwrap(), Outcome::Done);
        assert!(own_commits(&veli).unwrap().is_empty(), "a merge ends the list");
        add(&veli, "w", "w");
        assert_eq!(own_commits(&veli).unwrap().len(), 1);
        branches::create(&veli, "kök", Some(pushed.trim()), false).unwrap();
        assert_eq!(onto(&veli, "kök", false).unwrap_err().kind, Kind::HasMerges);
    }

    #[test]
    fn a_pull_can_put_own_commits_on_top() {
        let (_root, ali, veli) = team();
        add(&ali, "a", "a");
        work::push(&ali).unwrap();
        add(&veli, "v", "v");
        assert_eq!(work::pull(&veli, work::PullMode::Rebase).unwrap(), Outcome::Done);
        assert_eq!(subjects(&veli).last().unwrap(), "v");
        let s = git::summary(&veli).unwrap();
        assert_eq!((s.ahead, s.behind), (1, 0));
        work::push(&veli).unwrap();
    }

    #[test]
    fn local_files_are_never_replaced_on_the_way() {
        let (dir, _) = repo();
        let p = dir.path();
        // Added by one commit and deleted by the next: neither end has it.
        add(p, "gizli.env", "ekip");
        git(p, &["rm", "-q", "gizli.env"]);
        work::commit(p, "gizli çıkarıldı", false).unwrap();
        fs::write(p.join(".git/info/exclude"), "*.env\n").unwrap();
        fs::write(p.join("gizli.env"), "benim").unwrap();
        let own = own_commits(p).unwrap();
        let plan = [
            step(&own[2].sha, What::Keep),
            says(&own[1].sha, What::Keep, "x"),
            step(&own[0].sha, What::Keep),
        ];
        let e = rewrite(p, &plan).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "gizli.env"));
        assert_eq!(text(p, "gizli.env"), "benim");
    }

    #[test]
    fn works_with_difficult_settings_and_paths() {
        let root = tempfile::tempdir().unwrap();
        let p = root.path().join("it's a \"repo\" $x");
        fs::create_dir(&p).unwrap();
        git(&p, &["init", "-q", "-b", "main"]);
        identify(&p);
        for (k, v) in [
            ("core.commentChar", ";"),
            ("rebase.autoSquash", "true"),
            ("rebase.abbreviateCommands", "true"),
            ("rebase.missingCommitsCheck", "error"),
            ("sequence.editor", "false"),
            ("core.editor", "false"),
        ] {
            git(&p, &["config", k, v]);
        }
        add(&p, "a", "a");
        add(&p, "b", "b");
        fs::write(p.join("a"), "a2").unwrap();
        work::stage(&p, &["a".into()]).unwrap();
        work::commit(&p, "fixup! a", false).unwrap();
        let own = own_commits(&p).unwrap();
        let plan = [
            says(&own[1].sha, What::Keep, "b yeni"),
            step(&own[0].sha, What::Keep),
        ];
        assert_eq!(rewrite(&p, &plan).unwrap(), Outcome::Done);
        assert_eq!(subjects(&p), ["a", "b yeni", "fixup! a"]);
    }

    #[test]
    fn files_made_while_a_rebase_waits_are_safe() {
        let dir = diverged();
        let p = dir.path();
        // "dalda" comes back with the first commit of "dal" and "sonra" with a later one.
        branches::switch(p, "dal", false).unwrap();
        add(p, "sonra", "s");
        assert_eq!(onto(p, "main", false).unwrap(), Outcome::Conflicts);
        fs::write(p.join(".git/info/exclude"), "sonra\n").unwrap();
        fs::write(p.join("sonra"), "benim").unwrap();
        fs::write(p.join("ortak"), "çözüm").unwrap();
        work::stage(p, &["ortak".into()]).unwrap();
        for e in [history::resume(p).unwrap_err(), history::abort(p).unwrap_err()] {
            assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "sonra"));
            assert_eq!(text(p, "sonra"), "benim");
        }
        fs::rename(p.join("sonra"), p.join("başka")).unwrap();
        assert_eq!(history::resume(p).unwrap(), Outcome::Done);
        assert_eq!(text(p, "sonra"), "s");
    }
}
