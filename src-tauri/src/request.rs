//! The local side of pull and merge requests: what a new one would contain, and getting the
//! branch of an existing one to try it.

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::{
    branches,
    config::Account,
    error::{AppError, Kind, Result},
    forge::ForgeKind,
    git, history, remote, work,
};

/// The remote that `project` of this account is reached through.
pub fn remote_of(repo: &Path, account: &Account, project: &str) -> Result<String> {
    let remotes = git::run_text(repo, &["remote"])?;
    let is_it = |name: &&str| {
        git::run_text(repo, &["remote", "get-url", "--", name])
            .ok()
            .and_then(|url| remote::project_for(&remote::parse(&url)?, account))
            .is_some_and(|p| p.eq_ignore_ascii_case(project))
    };
    let found = remotes.lines().find(is_it);
    found
        .map(str::to_owned)
        .ok_or_else(|| AppError::new(Kind::NoRemote, project))
}

/// What a new request can be made of, as far as this computer knows.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Start {
    /// The current branch, and its name on the server. Both are missing if it is not pushed to
    /// this project.
    pub branch: Option<String>,
    pub source: Option<String>,
    pub published: bool,
    /// Commits of the current branch that the server does not have.
    pub unpushed: u32,
    /// Branches of the project on the server, latest work first.
    pub branches: Vec<String>,
}

fn tracking(remote: &str, name: &str) -> String {
    format!("refs/remotes/{remote}/{name}")
}

fn commit_of(repo: &Path, name: &str) -> Option<String> {
    let commit = format!("{name}^{{commit}}");
    let id = git::run_text(repo, &["rev-parse", "--verify", "--quiet", &commit]).ok()?;
    Some(id.trim().to_owned())
}

fn count(repo: &Path, from: &str, to: &str) -> Result<u32> {
    let text = git::run_text(repo, &["rev-list", "--count", &format!("{from}..{to}"), "--"])?;
    Ok(text.trim().parse().unwrap_or(0))
}

/// Pushes can have an address of their own, for example that of a fork.
fn pushes_where_it_fetches(repo: &Path, remote: &str) -> bool {
    let url =
        |args: &[&str]| git::run_text(repo, &[&["remote", "get-url"], args, &["--", remote]].concat()).ok();
    let (Some(fetch), Some(push)) = (url(&[]), url(&["--push"])) else {
        return false;
    };
    match (remote::parse(&fetch), remote::parse(&push)) {
        (Some(a), Some(b)) => {
            let (x, y) = (a.path.to_lowercase(), b.path.to_lowercase());
            // A server under a sub-path names it only over HTTP. The public ones have none.
            let below = |http: &remote::Remote, long: &str, short: &str| {
                http.is_http && long.ends_with(&format!("/{short}"))
            };
            let public = matches!(a.host.as_str(), "github.com" | "gitlab.com");
            let differ = a.is_http != b.is_http && !public;
            a.host == b.host && (x == y || differ && (below(&a, &x, &y) || below(&b, &y, &x)))
        }
        _ => fetch == push,
    }
}

/// Pushes the current branch under its own name, whatever it follows. Never forces.
pub fn publish(repo: &Path) -> Result<()> {
    let branch = (git::summary(repo)?.branch).ok_or_else(|| AppError::new(Kind::Detached, ""))?;
    let to = work::push_target(repo, &branch)?;
    let here = format!("refs/heads/{branch}");
    if to.name == here {
        return work::push(repo);
    }
    let what = format!("{here}:{here}");
    git::write(
        repo,
        &["push", "--quiet", "--set-upstream", &to.remote, &what],
        b"",
    )
}

pub fn start(repo: &Path, remote: &str) -> Result<Start> {
    let prefix = format!("{remote}/");
    let branches = branches::list(repo)?
        .into_iter()
        .filter(|b| b.remote)
        .filter_map(|b| b.name.strip_prefix(&prefix).map(str::to_owned))
        .collect();
    let mut start = Start {
        branch: None,
        source: None,
        published: false,
        unpushed: 0,
        branches,
    };
    let Some(branch) = git::summary(repo)?.branch.filter(|_| git::has_head(repo)) else {
        return Ok(start);
    };
    let to = work::push_target(repo, &branch)?;
    if to.remote != remote || !pushes_where_it_fetches(repo, remote) {
        return Ok(start);
    }
    // Not the name of the upstream: a branch made from `origin/develop` follows that one, and
    // its commits must not go there unseen.
    let there = tracking(remote, &branch);
    start.published = commit_of(repo, &there).is_some();
    if start.published {
        start.unpushed = count(repo, &there, "HEAD")?;
    }
    start.source = Some(branch.clone());
    start.branch = Some(branch);
    Ok(start)
}

/// The commits a request would bring in. With just one, its message describes the request.
#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct Content {
    pub commits: u32,
    pub title: String,
    pub body: String,
}

pub fn content(repo: &Path, remote: &str, source: &str, target: &str) -> Result<Content> {
    branches::check_name(repo, source)?;
    branches::check_name(repo, target)?;
    let now = start(repo, remote)?;
    // What is not pushed yet will be, before the request is made.
    let is_ahead = now.source.as_deref() == Some(source) && (!now.published || now.unpushed > 0);
    let from = if is_ahead {
        "HEAD".to_owned()
    } else {
        tracking(remote, source)
    };
    let to = tracking(remote, target);
    let commits = count(repo, &to, &from)?;
    let (mut title, mut body) = (String::new(), String::new());
    if commits == 1 {
        let text = git::run_text(repo, &["log", "-1", "--format=%s%x00%b", &from, "--"])?;
        if let Some((subject, rest)) = text.split_once('\0') {
            title = subject.to_owned();
            body = rest.trim().to_owned();
        }
    }
    Ok(Content { commits, title, body })
}

/// A request as it was shown to the user.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Wanted {
    pub number: u64,
    pub source: String,
    pub from_fork: bool,
    pub head: String,
}

/// Switches to the branch of a request and returns its local name. A branch that is here already
/// is only ever moved forward.
pub fn take(repo: &Path, remote: &str, kind: ForgeKind, wanted: &Wanted) -> Result<String> {
    git::check_sha(&wanted.head)?;
    branches::check_name(repo, &wanted.source)?;
    if history::progress(repo)?.is_some() {
        return Err(AppError::new(Kind::Unfinished, ""));
    }
    let number = wanted.number;
    // Commits of a fork are in the project as well, under a name that is not a branch.
    let there = match (wanted.from_fork, kind) {
        (false, _) => format!("refs/heads/{}", wanted.source),
        (true, ForgeKind::Github) => format!("refs/pull/{number}/head"),
        (true, ForgeKind::Gitlab) => format!("refs/merge-requests/{number}/head"),
    };
    let fetch = [
        "fetch",
        "--quiet",
        "--no-tags",
        "--no-prune",
        "--no-recurse-submodules",
        "--",
        remote,
        &there,
    ];
    git::write(repo, &fetch, b"").map_err(|e| {
        if e.message.contains("couldn't find remote ref") {
            AppError::new(Kind::HeadMoved, "")
        } else {
            e
        }
    })?;
    // Only what was looked at is taken.
    if commit_of(repo, "FETCH_HEAD").as_ref() != Some(&wanted.head) {
        return Err(AppError::new(Kind::HeadMoved, ""));
    }

    let name = match (wanted.from_fork, kind) {
        (false, _) => wanted.source.clone(),
        // The fork's own name for it is often "main".
        (true, ForgeKind::Github) => format!("pr-{number}"),
        (true, ForgeKind::Gitlab) => format!("mr-{number}"),
    };
    let here = format!("refs/heads/{name}");
    if commit_of(repo, &here).is_none() {
        let from = tracking(remote, &wanted.source);
        let follows = !wanted.from_fork && commit_of(repo, &from).as_ref() == Some(&wanted.head);
        if follows {
            match branches::create_and_switch(repo, &name, "--track", &from) {
                // A clone of a single branch does not follow the others.
                Err(e) if e.message.contains("cannot set up tracking information") => {}
                done => return done.map(|()| name),
            }
        }
        branches::create_and_switch(repo, &name, "--no-track", &wanted.head)?;
        // Tells which project it belongs to; `git::summary` reads it.
        let _ = git::write(repo, &["config", &format!("branch.{name}.remote"), remote], b"");
        return Ok(name);
    }
    // On most Macs and on Windows, "Fix" is found where only "fix" exists.
    let same = |b: &branches::Branch| !b.remote && b.name.to_lowercase() == name.to_lowercase();
    let alike: Vec<String> = (branches::list(repo)?.into_iter())
        .filter(same)
        .map(|b| b.name)
        .collect();
    if !alike.contains(&name) {
        return Err(AppError::new(Kind::BranchDiffers, alike.join("\n")));
    }

    let contains = |old: &str, new: &str| git::run(repo, &["merge-base", "--is-ancestor", old, new]).is_ok();
    let is_newer = contains(&wanted.head, &here);
    if !is_newer && !contains(&here, &wanted.head) {
        return Err(AppError::new(Kind::BranchDiffers, name));
    }
    let is_current = git::summary(repo)?.branch.as_ref() == Some(&name);
    if is_newer {
        if !is_current {
            branches::switch(repo, &name, false)?;
        }
    } else if is_current {
        work::fast_forward(repo, &wanted.head)?;
    } else {
        // Moved before the switch, so that a file in the way leaves everything where it is. A
        // fetch only ever moves a branch forward.
        let forward = format!("{}:{here}", wanted.head);
        let args = [
            "fetch",
            "--quiet",
            "--no-tags",
            "--no-prune",
            "--no-recurse-submodules",
            ".",
            &forward,
        ];
        git::write(repo, &args, b"")?;
        branches::switch(repo, &name, false)?;
    }
    Ok(name)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs, path::PathBuf};

    use crate::{
        git::tests::{git, sample},
        history::tests::text,
        stash, undo,
        work::tests::{add, identify, team},
    };

    const NO_COMMIT: &str = "0123456789012345678901234567890123456789";

    fn account(kind: ForgeKind, base_url: &str) -> Account {
        Account {
            id: "1".into(),
            kind,
            base_url: base_url.into(),
            login: "ayşe".into(),
        }
    }

    fn sha(repo: &Path, name: &str) -> String {
        commit_of(repo, name).unwrap_or_else(|| panic!("{name} is missing"))
    }

    fn current(repo: &Path) -> Option<String> {
        git::summary(repo).unwrap().branch
    }

    fn upstream(repo: &Path) -> Option<String> {
        git::summary(repo).unwrap().upstream
    }

    fn kind<T: std::fmt::Debug>(r: Result<T>) -> Kind {
        r.unwrap_err().kind
    }

    /// HEAD, index and files as the user sees them, and the stashes.
    fn place(repo: &Path) -> String {
        let commands: [&[&str]; 6] = [
            &["symbolic-ref", "--quiet", "HEAD"],
            &["rev-parse", "HEAD"],
            &["ls-files", "-s"],
            &["status", "--porcelain", "--ignored"],
            &["diff", "HEAD"],
            &["stash", "list"],
        ];
        let read = |args: &&[&str]| git::run_text(repo, args).unwrap_or_default();
        commands.iter().map(read).collect()
    }

    /// The same with all local branches and what they follow.
    fn state(repo: &Path) -> String {
        let format = "--format=%(refname) %(objectname) %(upstream)";
        place(repo) + &git::run_text(repo, &["for-each-ref", format, "refs/heads"]).unwrap()
    }

    /// The colleague pushes a branch from the latest `main` and returns its commit.
    fn ask(veli: &Path, name: &str, file: &str, content: &str) -> String {
        git(veli, &["fetch", "-q"]);
        git(veli, &["switch", "-q", "--no-track", "-C", name, "origin/main"]);
        more(veli, name, file, content)
    }

    fn more(veli: &Path, name: &str, file: &str, content: &str) -> String {
        fs::write(veli.join(file), content).unwrap();
        git(veli, &["add", "-f", file]);
        git(veli, &["commit", "-qm", file]);
        send(veli, &format!("refs/heads/{name}"))
    }

    /// A server keeps the requests of forks under names that are not branches.
    fn send(veli: &Path, place: &str) -> String {
        git(
            veli,
            &["push", "-q", "--force", "origin", &format!("HEAD:{place}")],
        );
        sha(veli, "HEAD")
    }

    fn own(source: &str, head: &str) -> Wanted {
        Wanted {
            number: 7,
            source: source.into(),
            from_fork: false,
            head: head.into(),
        }
    }

    fn forked(number: u64, head: &str) -> Wanted {
        Wanted {
            number,
            source: "main".into(),
            from_fork: true,
            head: head.into(),
        }
    }

    fn take_it(repo: &Path, wanted: &Wanted) -> Result<String> {
        take(repo, "origin", ForgeKind::Github, wanted)
    }

    /// `ali` has the branch "iş" as it was before the colleague added a commit to it, and is on
    /// `main`. Returns the old and the new commit.
    fn behind(file: &str, content: &str) -> (tempfile::TempDir, PathBuf, PathBuf, String, String) {
        let (root, ali, veli) = team();
        let old = ask(&veli, "iş", "v", "1\n");
        take_it(&ali, &own("iş", &old)).unwrap();
        branches::switch(&ali, "main", false).unwrap();
        fs::write(ali.join(".git/info/exclude"), ".env\n").unwrap();
        let new = more(&veli, "iş", file, content);
        (root, ali, veli, old, new)
    }

    #[test]
    fn finds_the_remote_of_a_project() {
        let dir = sample();
        let p = dir.path();
        for (name, url) in [
            ("a-yerel", "../server.git"),
            ("b-eski", "https://github.com/ekip/budak-eski.git"),
            ("fork", "git@github.com:Ayşe/Budak.git"),
            ("origin", "git@GitHub.com:Ekip/Budak.git"),
            ("port", "ssh://git@ssh.github.com:443/ekip/liman.git"),
            ("https", "https://ayse:gizli@github.com/ekip/site"),
            ("lab", "git@gitlab.firma.com:grup/alt/daha/proje.git"),
            ("yol", "https://firma.com/gitlab/grup/alt/proje.git"),
            ("yol-ssh", "ssh://git@firma.com:2222/grup/baska.git"),
        ] {
            git(p, &["remote", "add", name, url]);
        }
        let hub = account(ForgeKind::Github, "https://github.com");
        let find = |account: &Account, project: &str| remote_of(p, account, project);
        for (project, remote) in [
            ("ekip/budak", "origin"),
            ("EKIP/BUDAK", "origin"),
            ("ekip/liman", "port"),
            ("ekip/site", "https"),
            ("ekip/budak-eski", "b-eski"),
        ] {
            assert_eq!(find(&hub, project).unwrap(), remote, "{project}");
        }
        for missing in ["ekip/yok", "budak", "", "ekip/budak/alt", "--all"] {
            let e = find(&hub, missing).unwrap_err();
            assert_eq!((e.kind, e.message.as_str()), (Kind::NoRemote, missing));
        }

        let lab = account(ForgeKind::Gitlab, "https://gitlab.firma.com");
        assert_eq!(find(&lab, "grup/alt/daha/proje").unwrap(), "lab");
        // Part of a nested path is another project, and so is the same path on another server.
        assert_eq!(kind(find(&lab, "daha/proje")), Kind::NoRemote);
        assert_eq!(kind(find(&lab, "ekip/budak")), Kind::NoRemote);

        let sub = account(ForgeKind::Gitlab, "https://firma.com/gitlab");
        assert_eq!(find(&sub, "grup/alt/proje").unwrap(), "yol");
        assert_eq!(find(&sub, "grup/baska").unwrap(), "yol-ssh");
        assert_eq!(kind(find(&sub, "gitlab/grup/alt/proje")), Kind::NoRemote);
    }

    #[test]
    fn short_addresses_and_missing_remotes_are_understood() {
        let dir = sample();
        let p = dir.path();
        let hub = account(ForgeKind::Github, "https://github.com");
        assert_eq!(kind(remote_of(p, &hub, "ekip/budak")), Kind::NoRemote);
        git(p, &["config", "url.git@github.com:.insteadOf", "gh:"]);
        git(p, &["remote", "add", "origin", "gh:ekip/budak"]);
        // One without an address does not hide the others.
        git(p, &["config", "remote.a.fetch", "+refs/heads/*:refs/remotes/a/*"]);
        assert_eq!(remote_of(p, &hub, "ekip/budak").unwrap(), "origin");
    }

    #[test]
    fn describes_the_current_branch() {
        let (_root, ali, veli) = team();
        ask(&veli, "başka/iş", "b", "b");
        git(&ali, &["fetch", "-q"]);
        branches::create(&ali, "özellik/a", None, true).unwrap();
        add(&ali, "a", "a");
        let s = start(&ali, "origin").unwrap();
        assert_eq!(s.branch.as_deref(), Some("özellik/a"));
        assert_eq!(s.source.as_deref(), Some("özellik/a"));
        assert_eq!((s.published, s.unpushed), (false, 0));
        assert_eq!(s.branches.len(), 2, "{:?}", s.branches);
        assert!(s.branches.contains(&"başka/iş".to_owned()));
        // Not pushed yet, so its commits are counted from here.
        let commits = || content(&ali, "origin", "özellik/a", "main").unwrap().commits;
        assert_eq!(commits(), 1);

        publish(&ali).unwrap();
        let s = start(&ali, "origin").unwrap();
        assert_eq!((s.published, s.unpushed, s.branches.len()), (true, 0, 3));
        add(&ali, "a2", "a");
        add(&ali, "a3", "a");
        let s = start(&ali, "origin").unwrap();
        assert_eq!((s.published, s.unpushed), (true, 2));
        assert_eq!(commits(), 3);
        // From elsewhere only what is on the server counts.
        branches::switch(&ali, "main", false).unwrap();
        assert_eq!(commits(), 1);
    }

    #[test]
    fn without_a_branch_there_is_nothing_to_suggest() {
        let (_root, ali, _) = team();
        git(&ali, &["switch", "-q", "--detach"]);
        let s = start(&ali, "origin").unwrap();
        assert_eq!((s.branch, s.source, s.published), (None, None, false));
        assert_eq!(s.branches, ["main"]);
        assert_eq!(content(&ali, "origin", "main", "main").unwrap().commits, 0);

        let root = tempfile::tempdir().unwrap();
        git(root.path(), &["init", "-q", "--bare", "server.git"]);
        git(root.path(), &["clone", "-q", "server.git", "boş"]);
        let empty = root.path().join("boş");
        let s = start(&empty, "origin").unwrap();
        assert_eq!((s.branch, s.source, s.unpushed), (None, None, 0));
        assert!(s.branches.is_empty());
        assert!(content(&empty, "origin", "iş", "main").is_err());
    }

    #[test]
    fn a_branch_that_is_pushed_to_a_fork_belongs_there() {
        let (root, ali, _) = team();
        git(root.path(), &["init", "-q", "--bare", "fork.git"]);
        git(&ali, &["remote", "add", "fork", "../fork.git"]);
        for key in ["remote.pushDefault", "branch.iş.pushRemote"] {
            git(&ali, &["switch", "-q", "--no-track", "-C", "iş", "main"]);
            git(&ali, &["config", key, "fork"]);
            let s = start(&ali, "origin").unwrap();
            assert_eq!((s.branch, s.source), (None, None), "{key}");
            assert_eq!(s.branches, ["main"], "{key}");
            let s = start(&ali, "fork").unwrap();
            assert_eq!((s.source.as_deref(), s.published), (Some("iş"), false), "{key}");
            assert!(s.branches.is_empty(), "{key}");
            git(&ali, &["config", "--unset", key]);
        }
        // An address instead of a name is not one of the remotes.
        git(&ali, &["config", "remote.pushDefault", "../fork.git"]);
        assert_eq!(start(&ali, "origin").unwrap().source, None);
    }

    /// Whether a branch is offered that is fetched and pushed with these addresses.
    fn offered(fetch: &str, push: &str) -> bool {
        let dir = sample();
        let p = dir.path();
        git(p, &["remote", "add", "origin", fetch]);
        git(p, &["remote", "set-url", "--push", "origin", push]);
        start(p, "origin").unwrap().source.is_some()
    }

    #[test]
    fn pushes_can_go_to_another_project() {
        const HERE: &str = "https://github.com/corp/app.git";
        for push in [HERE, "https://github.com/corp/app", "git@github.com:corp/app.git"] {
            assert!(offered(HERE, push), "{push}");
        }
        for push in [
            "git@github.com:ayse/app.git",
            "git@github.com:mycorp/app.git",
            "git@github.com:corp/myapp.git",
            "git@gitlab.com:corp/app.git",
            "../app.git",
            "no-push",
        ] {
            assert!(!offered(HERE, push), "{push}");
        }
        assert!(!offered("git@github.com:mycorp/app.git", HERE));
        assert!(offered(
            "https://firma.com/gitlab/grup/alt/app.git",
            "git@firma.com:grup/alt/app.git"
        ));
        assert!(offered("../app.git", "../app.git"));
    }

    #[test]
    fn capital_letters_do_not_make_another_project() {
        assert!(offered(
            "https://github.com/Corp/App.git",
            "git@github.com:corp/app.git"
        ));
    }

    #[test]
    fn a_nested_group_is_another_project() {
        assert!(!offered(
            "https://gitlab.com/kurum/ekip/app.git",
            "git@gitlab.com:ekip/app.git"
        ));
    }

    #[test]
    fn publishes_under_its_own_name() {
        for commits in [0, 2] {
            for setting in [None, Some("remote.pushDefault"), Some("branch.yeni.pushRemote")] {
                let why = format!("{commits} {setting:?}");
                let (_root, ali, veli) = team();
                let develop = ask(&veli, "develop", "v", "v");
                git(&ali, &["fetch", "-q"]);
                git(&ali, &["switch", "-q", "-c", "yeni", "origin/develop"]);
                assert_eq!(upstream(&ali).as_deref(), Some("origin/develop"), "{why}");
                if let Some(key) = setting {
                    git(&ali, &["config", key, "origin"]);
                }
                for n in 0..commits {
                    add(&ali, "a", &n.to_string());
                }
                let s = start(&ali, "origin").unwrap();
                assert_eq!(s.source.as_deref(), Some("yeni"), "{why}");
                assert_eq!((s.published, s.unpushed), (false, 0), "{why}");
                let c = content(&ali, "origin", "yeni", "develop").unwrap();
                assert_eq!(c.commits, commits, "{why}");

                publish(&ali).unwrap();
                git(&veli, &["fetch", "-q"]);
                assert_eq!(sha(&veli, "origin/develop"), develop, "{why}");
                assert_eq!(sha(&veli, "origin/yeni"), sha(&ali, "HEAD"), "{why}");
                assert_eq!(upstream(&ali).as_deref(), Some("origin/yeni"), "{why}");
                let s = start(&ali, "origin").unwrap();
                assert_eq!((s.published, s.unpushed), (true, 0), "{why}");
                // From now on everything goes there.
                add(&ali, "son", "son");
                assert_eq!(start(&ali, "origin").unwrap().unpushed, 1, "{why}");
                work::push(&ali).unwrap();
                git(&veli, &["fetch", "-q"]);
                assert_eq!(sha(&veli, "origin/develop"), develop, "{why}");
                assert_eq!(sha(&veli, "origin/yeni"), sha(&ali, "HEAD"), "{why}");
            }
        }
    }

    #[test]
    fn publishes_to_the_fork_that_pushes_go_to() {
        for key in ["remote.pushDefault", "branch.yeni.pushRemote"] {
            let (root, ali, veli) = team();
            let develop = ask(&veli, "develop", "v", "v");
            git(root.path(), &["init", "-q", "--bare", "fork.git"]);
            git(&ali, &["remote", "add", "fork", "../fork.git"]);
            git(&ali, &["fetch", "-q"]);
            git(&ali, &["switch", "-q", "-c", "yeni", "origin/develop"]);
            git(&ali, &["config", key, "fork"]);
            add(&ali, "a", "a");
            publish(&ali).unwrap();
            let refs = |server: &str| {
                let args = ["for-each-ref", "--format=%(refname:short) %(objectname)"];
                git::run_text(&root.path().join(server), &args).unwrap()
            };
            assert_eq!(refs("fork.git"), format!("yeni {}\n", sha(&ali, "HEAD")), "{key}");
            assert!(!refs("server.git").contains("yeni"), "{key}");
            assert!(refs("server.git").contains(&develop), "{key}");
            assert!(start(&ali, "fork").unwrap().published, "{key}");
        }
    }

    #[test]
    fn publishing_never_forces() {
        let (_root, ali, veli) = team();
        // Someone else has taken the name.
        let theirs = ask(&veli, "yeni", "v", "v");
        ask(&veli, "develop", "d", "d");
        git(&ali, &["fetch", "-q"]);
        for from in ["main", "origin/develop"] {
            git(&ali, &["switch", "-q", "-C", "yeni", from]);
            add(&ali, "a", "a");
            let before = state(&ali);
            assert_eq!(kind(publish(&ali)), Kind::Rejected, "{from}");
            assert_eq!(state(&ali), before, "{from}");
            git(&veli, &["fetch", "-q"]);
            assert_eq!(sha(&veli, "origin/yeni"), theirs, "{from}");
        }
        git(&ali, &["switch", "-q", "--detach"]);
        assert_eq!(kind(publish(&ali)), Kind::Detached);
        assert_eq!(kind(publish(sample().path())), Kind::NoRemote);
        // A tag with the same name is something else.
        git(&ali, &["switch", "-q", "--no-track", "-c", "v1", "main"]);
        git(&ali, &["tag", "v1", "main~0"]);
        add(&ali, "b", "b");
        publish(&ali).unwrap();
        git(&veli, &["fetch", "-q", "--no-tags"]);
        assert_eq!(sha(&veli, "origin/v1"), sha(&ali, "HEAD"));
    }

    #[test]
    fn the_upstream_does_not_name_the_source() {
        let (_root, ali, veli) = team();
        ask(&veli, "uzak/ad", "v", "v");
        git(&ali, &["fetch", "-q"]);
        git(&ali, &["switch", "-q", "-c", "yerel", "origin/uzak/ad"]);
        add(&ali, "a", "a");
        let s = start(&ali, "origin").unwrap();
        assert_eq!(s.branch.as_deref(), Some("yerel"));
        assert_eq!(s.source.as_deref(), Some("yerel"));
        assert_eq!((s.published, s.unpushed), (false, 0));
        assert_eq!(content(&ali, "origin", "yerel", "main").unwrap().commits, 2);
        assert_eq!(content(&ali, "origin", "uzak/ad", "main").unwrap().commits, 1);
        // Neither does a local branch, nor a name on the server that is not a branch.
        git(&ali, &["switch", "-q", "-c", "üst", "--track", "main"]);
        assert_eq!(start(&ali, "origin").unwrap().source.as_deref(), Some("üst"));
        git(&ali, &["config", "branch.yerel.merge", "refs/pull/3/head"]);
        branches::switch(&ali, "yerel", false).unwrap();
        publish(&ali).unwrap();
        assert_eq!(upstream(&ali).as_deref(), Some("origin/yerel"));
    }

    #[test]
    fn one_commit_describes_the_request() {
        let (_root, ali, _) = team();
        branches::create(&ali, "iş", None, true).unwrap();
        let get = || content(&ali, "origin", "iş", "main").unwrap();
        let empty = |commits| Content {
            commits,
            title: String::new(),
            body: String::new(),
        };
        assert_eq!(get(), empty(0));
        fs::write(ali.join("a"), "a").unwrap();
        work::stage(&ali, &["a".into()]).unwrap();
        let message = "#12: toplamı düzelt\n\nİlk satır\n\n- madde\n  devamı\n\nCloses #12";
        work::commit(&ali, message, false).unwrap();
        for _ in 0..2 {
            let c = get();
            assert_eq!((c.commits, c.title.as_str()), (1, "#12: toplamı düzelt"));
            assert_eq!(c.body, "İlk satır\n\n- madde\n  devamı\n\nCloses #12");
            publish(&ali).unwrap();
        }
        add(&ali, "b", "b");
        assert_eq!(get(), empty(2));
        for n in 0..5 {
            add(&ali, "b", &n.to_string());
        }
        assert_eq!(get(), empty(7));
    }

    #[test]
    fn a_branch_behind_the_server_offers_what_is_there() {
        let (_root, ali, _veli, _old, new) = behind("v2", "2");
        branches::switch(&ali, "iş", false).unwrap();
        git(&ali, &["fetch", "-q"]);
        let s = start(&ali, "origin").unwrap();
        assert_eq!((s.published, s.unpushed), (true, 0));
        assert_eq!(content(&ali, "origin", "iş", "main").unwrap().commits, 2);
        assert_eq!(sha(&ali, "origin/iş"), new);
    }

    #[test]
    fn refuses_names_that_are_not_branches() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "iş", "v", "v");
        git(&ali, &["fetch", "-q"]);
        let before = state(&ali);
        for bad in [
            "",
            " ",
            "-",
            "-f",
            "--all",
            "--output=x",
            "@{-1}",
            "a b",
            "a..b",
            "HEAD",
            "a:b",
            "*",
            "a\nb",
            "../x",
            "a^{commit}",
        ] {
            let fork = Wanted {
                from_fork: true,
                ..own(bad, &head)
            };
            let results = [
                content(&ali, "origin", bad, "main").map(drop),
                content(&ali, "origin", "iş", bad).map(drop),
                take_it(&ali, &own(bad, &head)).map(drop),
                take_it(&ali, &fork).map(drop),
            ];
            for r in results {
                assert_eq!(kind(r), Kind::BranchName, "{bad:?}");
            }
        }
        for bad in [
            "",
            "-f",
            "--force",
            "main",
            "HEAD",
            "FETCH_HEAD",
            "abc",
            "0123456 -f",
        ] {
            assert_eq!(kind(take_it(&ali, &own("iş", bad))), Kind::Invalid, "{bad:?}");
        }
        for remote in ["--upload-pack=touch kötü", "-q", "--all", "yok"] {
            let r = take(&ali, remote, ForgeKind::Github, &own("iş", &head));
            assert!(r.is_err(), "{remote}");
        }
        assert!(content(&ali, "origin", "yok", "main").is_err());
        assert!(content(&ali, "origin", "iş", "yok").is_err());
        assert_eq!(state(&ali), before);
        assert!(!ali.join("kötü").exists());
        // Odd but valid: at the start of a refspec, a plus would mean force.
        let odd = ask(&veli, "+a", "o", "o");
        assert_eq!(take_it(&ali, &own("+a", &odd)).unwrap(), "+a");
        assert_eq!(sha(&ali, "HEAD"), odd);
    }

    #[test]
    fn a_new_branch_follows_the_server() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "özellik/a", "v", "v");
        // Could be taken for the branch.
        git(&ali, &["tag", "özellik/a"]);
        assert_eq!(take_it(&ali, &own("özellik/a", &head)).unwrap(), "özellik/a");
        assert_eq!(current(&ali).as_deref(), Some("özellik/a"));
        assert_eq!(upstream(&ali).as_deref(), Some("origin/özellik/a"));
        assert_eq!((sha(&ali, "HEAD"), text(&ali, "v").as_str()), (head, "v"));
        assert_eq!(undo::steps(&ali).unwrap().undo, None);
        // Pushing goes back to the request.
        add(&ali, "a", "a");
        work::push(&ali).unwrap();
        git(&veli, &["fetch", "-q"]);
        assert_eq!(sha(&veli, "origin/özellik/a"), sha(&ali, "HEAD"));
    }

    #[test]
    fn a_branch_that_is_here_only_moves_forward() {
        for from in ["iş", "main"] {
            let (_root, ali, _veli, _old, new) = behind("v2", "2\n");
            branches::switch(&ali, from, false).unwrap();
            // The second time nothing is new.
            for _ in 0..2 {
                assert_eq!(take_it(&ali, &own("iş", &new)).unwrap(), "iş");
                assert_eq!(current(&ali).as_deref(), Some("iş"));
                assert_eq!(
                    (sha(&ali, "HEAD"), text(&ali, "v2").as_str()),
                    (new.clone(), "2\n")
                );
                assert_eq!(git::summary(&ali).unwrap().changed, 0);
            }
            // Own commits on top stay.
            add(&ali, "a", "a");
            let mine = sha(&ali, "HEAD");
            branches::switch(&ali, "main", false).unwrap();
            assert_eq!(take_it(&ali, &own("iş", &new)).unwrap(), "iş");
            assert_eq!(sha(&ali, "HEAD"), mine);
        }
    }

    #[test]
    fn moving_forward_can_be_undone() {
        for from in ["iş", "main"] {
            let (_root, ali, _veli, old, new) = behind("v2", "2\n");
            branches::switch(&ali, from, false).unwrap();
            take_it(&ali, &own("iş", &new)).unwrap();
            let step = undo::steps(&ali).unwrap().undo.unwrap();
            assert_eq!((&step.from, &step.to), (&new, &old), "{from}");
            let undone = undo::undo(&ali, &step);
            assert!(undone.is_ok(), "from {from}: {undone:?}");
            assert_eq!(sha(&ali, "HEAD"), old);
            assert!(!ali.join("v2").exists());
            undo::redo(&ali, &undo::steps(&ali).unwrap().redo.unwrap()).unwrap();
            assert_eq!((sha(&ali, "HEAD"), text(&ali, "v2").as_str()), (new, "2\n"));
        }
    }

    #[test]
    fn a_branch_that_went_another_way_is_left_alone() {
        let (_root, ali, veli) = team();
        let old = ask(&veli, "iş", "v", "1\n");
        take_it(&ali, &own("iş", &old)).unwrap();
        add(&ali, "a", "a");
        let new = more(&veli, "iş", "v", "2\n");
        fs::write(ali.join("ortak.txt"), "yarım\n").unwrap();
        for from in ["iş", "main"] {
            branches::switch(&ali, from, false).unwrap();
            let before = state(&ali);
            let e = take_it(&ali, &own("iş", &new)).unwrap_err();
            assert_eq!((e.kind, e.message.as_str()), (Kind::BranchDiffers, "iş"));
            assert_eq!(state(&ali), before, "{from}");
        }
        assert_eq!(text(&ali, "ortak.txt"), "yarım\n");
    }

    #[test]
    fn a_follower_with_another_name_is_not_touched() {
        let (_root, ali, _veli, old, new) = behind("v", "2\n");
        branches::rename(&ali, "iş", "benim").unwrap();
        assert_eq!(take_it(&ali, &own("iş", &new)).unwrap(), "iş");
        assert_eq!((sha(&ali, "iş"), sha(&ali, "benim")), (new, old));
        assert_eq!(upstream(&ali).as_deref(), Some("origin/iş"));
    }

    #[test]
    fn takes_requests_of_forks() {
        for (forge, place, name) in [
            (ForgeKind::Github, "refs/pull/12/head", "pr-12"),
            (ForgeKind::Gitlab, "refs/merge-requests/12/head", "mr-12"),
        ] {
            let (_root, ali, veli) = team();
            let main = sha(&ali, "main");
            add(&veli, "v", "1\n");
            let first = send(&veli, place);
            let get = |head: &str| take(&ali, "origin", forge, &forked(12, head));
            assert_eq!(get(&first).unwrap(), name);
            assert_eq!(current(&ali).as_deref(), Some(name));
            assert_eq!((sha(&ali, "HEAD"), upstream(&ali)), (first.clone(), None));
            assert_eq!(sha(&ali, "main"), main, "its own main is another one");
            // Again after new commits, from the branch itself and from another one.
            add(&veli, "v2", "2\n");
            let second = send(&veli, place);
            assert_eq!(kind(get(&first)), Kind::HeadMoved);
            assert_eq!(get(&second).unwrap(), name);
            assert_eq!(sha(&ali, "HEAD"), second);
            branches::switch(&ali, "main", false).unwrap();
            add(&veli, "v3", "3\n");
            let third = send(&veli, place);
            assert_eq!(get(&third).unwrap(), name);
            let step = undo::steps(&ali).unwrap().undo.unwrap();
            assert_eq!((&step.from, &step.to), (&third, &second));
            undo::undo(&ali, &step).unwrap();
            // The author replaced the commits.
            git(&veli, &["reset", "-q", "--hard", &first]);
            add(&veli, "v2", "yeniden\n");
            let other = send(&veli, place);
            for from in [name, "main"] {
                branches::switch(&ali, from, false).unwrap();
                let before = state(&ali);
                let e = get(&other).unwrap_err();
                assert_eq!((e.kind, e.message.as_str()), (Kind::BranchDiffers, name));
                assert_eq!(state(&ali), before);
            }
        }
    }

    #[test]
    fn a_request_names_its_project() {
        let (root, ali, veli) = team();
        git(root.path(), &["init", "-q", "--bare", "fork.git"]);
        // As `gh repo fork` leaves it: origin is the user's copy.
        git(&ali, &["remote", "rename", "origin", "upstream"]);
        git(&ali, &["remote", "add", "origin", "../fork.git"]);
        git(&ali, &["branch", "--unset-upstream", "main"]);
        let url = |repo: &Path| git::summary(repo).unwrap().remote_url.unwrap();
        assert!(url(&ali).ends_with("fork.git"));
        let head = ask(&veli, "iş", "v", "v");
        send(&veli, "refs/pull/12/head");
        let get = |wanted: &Wanted| take(&ali, "upstream", ForgeKind::Github, wanted).unwrap();
        for (wanted, name) in [(own("iş", &head), "iş"), (forked(12, &head), "pr-12")] {
            assert_eq!(get(&wanted), name);
            assert!(url(&ali).ends_with("server.git"), "{name}");
        }
        assert_eq!(upstream(&ali), None);
        // Pushes still stay away from the original.
        add(&ali, "a", "a");
        work::push(&ali).unwrap();
        assert_eq!(upstream(&ali).as_deref(), Some("origin/pr-12"));
        assert!(url(&ali).ends_with("fork.git"));
    }

    #[test]
    fn takes_only_what_was_looked_at() {
        let (root, ali, veli) = team();
        let old = ask(&veli, "iş", "v", "1\n");
        let new = more(&veli, "iş", "v", "2\n");
        send(&veli, "refs/pull/12/head");
        fs::write(ali.join("ortak.txt"), "yarım\n").unwrap();
        let before = state(&ali);
        for wanted in [
            own("iş", &old),
            own("iş", NO_COMMIT),
            own("iş", &new[..10]),
            own("yok", &new),
            forked(12, &old),
            forked(13, &new),
        ] {
            assert_eq!(kind(take_it(&ali, &wanted)), Kind::HeadMoved, "{wanted:?}");
            assert_eq!(state(&ali), before, "{wanted:?}");
        }
        // Deleted since, although the branch is here.
        take_it(&ali, &own("iş", &new)).unwrap();
        let server = root.path().join("server.git");
        git(&server, &["update-ref", "-d", "refs/heads/iş"]);
        branches::switch(&ali, "main", false).unwrap();
        let before = state(&ali);
        assert_eq!(kind(take_it(&ali, &own("iş", &new))), Kind::HeadMoved);
        assert_eq!(state(&ali), before);
    }

    #[test]
    fn a_branch_open_in_another_worktree_stays_there() {
        let (root, ali, _veli, old, new) = behind("v2", "2\n");
        git(&ali, &["worktree", "add", "-q", "../yan", "iş"]);
        let side = root.path().join("yan");
        let (before, there) = (state(&ali), place(&side));
        assert_eq!(kind(take_it(&ali, &own("iş", &new))), Kind::Elsewhere);
        assert_eq!((state(&ali), place(&side)), (before, there));
        assert_eq!(sha(&side, "HEAD"), old);
        // There it can be taken.
        take_it(&side, &own("iş", &new)).unwrap();
        assert_eq!(sha(&side, "HEAD"), new);
        assert_eq!(current(&ali).as_deref(), Some("main"));
        assert_eq!(kind(take_it(&ali, &own("iş", &new))), Kind::Elsewhere);
    }

    #[test]
    fn unfinished_work_moves_along_or_stops_it() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "iş", "ortak.txt", "veli\n");
        fs::write(ali.join("ortak.txt"), "yarım\n").unwrap();
        let before = state(&ali);
        let e = take_it(&ali, &own("iş", &head)).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, "ortak.txt"));
        assert_eq!(state(&ali), before);
        // With a stash it works, and the work waits there.
        let get = || take_it(&ali, &own("iş", &head));
        assert_eq!(branches::after_stashing(&ali, get).unwrap(), "iş");
        assert_eq!(text(&ali, "ortak.txt"), "veli\n");
        assert_eq!(stash::list(&ali).unwrap().len(), 1);

        // What the request does not touch comes along, in every way there is to take one.
        for (from, exists) in [("main", false), ("main", true), ("iş", true)] {
            let (_root, ali, veli) = team();
            let mut head = ask(&veli, "iş", "v", "1");
            if exists {
                take_it(&ali, &own("iş", &head)).unwrap();
                branches::switch(&ali, from, false).unwrap();
                head = more(&veli, "iş", "v", "2");
            }
            fs::write(ali.join("ortak.txt"), "yarım").unwrap();
            fs::write(ali.join("yeni"), "yeni").unwrap();
            work::stage(&ali, &["yeni".into()]).unwrap();
            take_it(&ali, &own("iş", &head)).unwrap();
            assert_eq!(sha(&ali, "HEAD"), head);
            assert_eq!(text(&ali, "ortak.txt"), "yarım");
            assert_eq!(text(&ali, "yeni"), "yeni");
            assert_eq!(work::changes(&ali).unwrap().staged.len(), 1);
        }
    }

    #[test]
    fn local_files_in_the_way_of_a_new_branch_stay() {
        let (_root, ali, veli) = team();
        fs::write(ali.join(".git/info/exclude"), ".env\n").unwrap();
        for (file, fork) in [(".env", false), (".env", true), ("yeni", false), ("yeni", true)] {
            fs::write(ali.join(file), "benim").unwrap();
            let head = ask(&veli, "iş", file, "ekip");
            send(&veli, "refs/pull/12/head");
            let wanted = if fork {
                forked(12, &head)
            } else {
                own("iş", &head)
            };
            let before = state(&ali);
            let e = take_it(&ali, &wanted).unwrap_err();
            assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, file));
            assert_eq!((state(&ali), text(&ali, file).as_str()), (before, "benim"));
            fs::remove_file(ali.join(file)).unwrap();
        }
    }

    #[test]
    fn local_files_in_the_way_of_new_commits_stay() {
        for from in ["iş", "main"] {
            for file in [".env", "yeni", "ortak.txt"] {
                let (_root, ali, _veli, _old, new) = behind(file, "ekip");
                branches::switch(&ali, from, false).unwrap();
                fs::write(ali.join(file), "benim").unwrap();
                let before = place(&ali);
                let e = take_it(&ali, &own("iş", &new)).unwrap_err();
                assert_eq!((e.kind, e.message.as_str()), (Kind::Overwrite, file), "{from}");
                assert_eq!(text(&ali, file), "benim", "{from} {file}");
                assert_eq!(place(&ali), before, "{from} {file}");
                // Out of the way, it works.
                fs::rename(ali.join(file), ali.join("yedek")).unwrap();
                git(&ali, &["checkout", "-q", "--", "."]);
                take_it(&ali, &own("iş", &new)).unwrap();
                assert_eq!((sha(&ali, "HEAD"), text(&ali, file).as_str()), (new, "ekip"));
            }
        }
    }

    #[test]
    fn stashed_work_returns_to_the_branch_it_came_from() {
        for from in ["iş", "main"] {
            let (_root, ali, _veli, _old, new) = behind(".env", "ekip");
            branches::switch(&ali, "main", false).unwrap();
            // Different on both branches, so the work fits only where it was made.
            add(&ali, "v", "main\n");
            branches::switch(&ali, from, false).unwrap();
            fs::write(ali.join("v"), "yarım\n").unwrap();
            fs::write(ali.join("yeni"), "yeni").unwrap();
            work::stage(&ali, &["yeni".into()]).unwrap();
            // An ignored file is not stashed, so it stays in the way.
            fs::write(ali.join(".env"), "benim").unwrap();
            let before = place(&ali);
            let get = || take_it(&ali, &own("iş", &new));
            assert_eq!(kind(branches::after_stashing(&ali, get)), Kind::Overwrite);
            assert_eq!(place(&ali), before, "{from}");
            assert_eq!(current(&ali).as_deref(), Some(from));
            assert_eq!(
                [".env", "v", "yeni"].map(|f| text(&ali, f)),
                ["benim", "yarım\n", "yeni"]
            );
        }
    }

    #[test]
    fn stashed_work_returns_if_nothing_was_taken() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "iş", "v", "v");
        fs::write(ali.join("ortak.txt"), "yarım\n").unwrap();
        work::stage(&ali, &["ortak.txt".into()]).unwrap();
        fs::write(ali.join("yeni"), "yeni").unwrap();
        let before = state(&ali);
        let get = || take_it(&ali, &own("iş", NO_COMMIT));
        assert_eq!(kind(branches::after_stashing(&ali, get)), Kind::HeadMoved);
        assert_eq!(state(&ali), before);
        branches::after_stashing(&ali, || take_it(&ali, &own("iş", &head))).unwrap();
        assert!(!ali.join("yeni").exists());
        assert_eq!(stash::list(&ali).unwrap().len(), 1);
    }

    #[test]
    fn an_unfinished_merge_comes_first() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "iş", "ortak.txt", "veli\n");
        let easy = ask(&veli, "kolay", "k", "k");
        add(&ali, "ortak.txt", "ali\n");
        git(&ali, &["fetch", "-q"]);
        let outcome = history::merge(&ali, "origin/iş", true).unwrap();
        assert_eq!(outcome, history::Outcome::Conflicts);
        let before = state(&ali);
        for wanted in [own("iş", &head), own("kolay", &easy)] {
            assert_eq!(kind(take_it(&ali, &wanted)), Kind::Unfinished);
            assert_eq!(state(&ali), before);
        }
    }

    fn single_branch(root: &Path) -> PathBuf {
        git(root, &["clone", "-q", "--single-branch", "server.git", "tek"]);
        identify(&root.join("tek"));
        root.join("tek")
    }

    #[test]
    fn a_clone_of_one_branch_can_take_others() {
        let (root, _, veli) = team();
        let head = ask(&veli, "iş", "v", "1\n");
        let one = single_branch(root.path());
        assert_eq!(take_it(&one, &own("iş", &head)).unwrap(), "iş");
        assert_eq!((sha(&one, "HEAD"), upstream(&one)), (head, None));
        let new = more(&veli, "iş", "v", "2\n");
        branches::switch(&one, "main", false).unwrap();
        assert_eq!(take_it(&one, &own("iş", &new)).unwrap(), "iş");
        assert_eq!(sha(&one, "HEAD"), new);
        // It still goes to the right place.
        add(&one, "a", "a");
        work::push(&one).unwrap();
        git(&veli, &["fetch", "-q"]);
        assert_eq!(sha(&veli, "origin/iş"), sha(&one, "HEAD"));
    }

    /// Fetched once by hand: there is a trace of the branch, but the settings do not cover it.
    #[test]
    fn a_trace_outside_of_the_settings_is_no_obstacle() {
        let (root, _, veli) = team();
        let head = ask(&veli, "iş", "v", "1\n");
        let one = single_branch(root.path());
        git(&one, &["fetch", "-q", "origin", "iş:refs/remotes/origin/iş"]);
        assert_eq!(take_it(&one, &own("iş", &head)).unwrap(), "iş");
        assert_eq!(sha(&one, "HEAD"), head);
    }

    #[test]
    fn a_shallow_clone_can_take_requests() {
        let (root, ali, veli) = team();
        for n in 0..3 {
            add(&ali, "ortak.txt", &format!("{n}\n"));
        }
        work::push(&ali).unwrap();
        let head = ask(&veli, "iş", "v", "1\n");
        send(&veli, "refs/pull/12/head");
        let server = format!("file://{}", root.path().join("server.git").display());
        let args = ["clone", "-q", "--depth=1", "--no-single-branch", &server, "sığ"];
        git(root.path(), &args);
        let p = root.path().join("sığ");
        identify(&p);
        take_it(&p, &own("iş", &head)).unwrap();
        take_it(&p, &forked(12, &head)).unwrap();
        let new = more(&veli, "iş", "v", "2\n");
        let last = more(&veli, "iş", "v", "3\n");
        send(&veli, "refs/pull/12/head");
        assert_eq!(kind(take_it(&p, &own("iş", &new))), Kind::HeadMoved);
        assert_eq!(take_it(&p, &own("iş", &last)).unwrap(), "iş");
        assert_eq!(take_it(&p, &forked(12, &last)).unwrap(), "pr-12");
        assert_eq!((sha(&p, "iş"), sha(&p, "HEAD")), (last.clone(), last));
        assert_eq!(
            git::run_text(&p, &["rev-parse", "--is-shallow-repository"]).unwrap(),
            "true\n"
        );
    }

    #[test]
    fn a_repository_without_commits_can_take_one() {
        for source in ["iş", "main"] {
            let root = tempfile::tempdir().unwrap();
            git(root.path(), &["init", "-q", "--bare", "-b", "main", "server.git"]);
            for name in ["boş", "veli"] {
                git(root.path(), &["clone", "-q", "server.git", name]);
                identify(&root.path().join(name));
            }
            let (empty, veli) = (root.path().join("boş"), root.path().join("veli"));
            git(&veli, &["symbolic-ref", "HEAD", &format!("refs/heads/{source}")]);
            let head = more(&veli, source, "a", "ekip");
            // What is only staged exists nowhere else.
            fs::write(empty.join("a"), "benim").unwrap();
            for staged in [false, true] {
                if staged {
                    work::stage(&empty, &["a".into()]).unwrap();
                }
                let r = take_it(&empty, &own(source, &head));
                assert_eq!(text(&empty, "a"), "benim", "{source} {staged}");
                assert_eq!(kind(r), Kind::Overwrite, "{source} {staged}");
                assert!(!git::has_head(&empty));
            }
            git(&empty, &["rm", "-q", "--cached", "a"]);
            fs::rename(empty.join("a"), empty.join("b")).unwrap();
            assert_eq!(take_it(&empty, &own(source, &head)).unwrap(), source);
            assert_eq!((sha(&empty, "HEAD"), text(&empty, "b").as_str()), (head, "benim"));
        }
    }

    /// Git cannot have both "iş" and "iş/a".
    #[test]
    fn a_name_that_does_not_fit_changes_nothing() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "iş/a", "ortak.txt", "veli\n");
        branches::create(&ali, "iş", None, false).unwrap();
        let before = state(&ali);
        assert!(take_it(&ali, &own("iş/a", &head)).is_err());
        assert_eq!(text(&ali, "ortak.txt"), "1\n");
        assert_eq!(state(&ali), before);
    }

    #[test]
    fn stashed_work_returns_if_the_name_does_not_fit() {
        let (_root, ali, veli) = team();
        let head = ask(&veli, "iş/a", "ortak.txt", "veli\n");
        branches::create(&ali, "iş", None, false).unwrap();
        fs::write(ali.join("ortak.txt"), "yarım\n").unwrap();
        let before = state(&ali);
        let get = || take_it(&ali, &own("iş/a", &head));
        assert!(branches::after_stashing(&ali, get).is_err());
        let kept = stash::list(&ali).unwrap().len();
        assert_eq!(text(&ali, "ortak.txt"), "yarım\n", "{kept} stashed");
        assert_eq!(state(&ali), before);
    }

    /// On most Macs and on Windows, both names lead to the same branch.
    #[test]
    fn names_that_differ_in_capital_letters_are_not_mixed_up() {
        for from in ["konu", "main"] {
            let (_root, ali, veli) = team();
            let head = ask(&veli, "Konu", "v", "v\n");
            branches::create(&ali, "konu", None, true).unwrap();
            branches::switch(&ali, from, false).unwrap();
            let taken = take_it(&ali, &own("Konu", &head));
            let s = git::summary(&ali).unwrap();
            assert_eq!(s.changed, 0, "{from}: {taken:?}, now on {:?}", s.branch);
            if taken.is_ok() {
                assert_eq!(text(&ali, "v"), "v\n", "{from}");
            }
        }
    }

    /// Moving a branch that is not open uses a fetch from the repository itself.
    #[cfg(unix)]
    #[test]
    fn local_addresses_can_be_forbidden() {
        let (root, ali, veli) = team();
        let server = root.path().join("server.git");
        let url = format!("ext::git %s {}", server.display());
        for (key, value) in [
            ("remote.origin.url", url.as_str()),
            ("protocol.ext.allow", "always"),
            ("protocol.file.allow", "never"),
        ] {
            git(&ali, &["config", key, value]);
        }
        let old = ask(&veli, "iş", "v", "1");
        take_it(&ali, &own("iş", &old)).unwrap();
        branches::switch(&ali, "main", false).unwrap();
        let new = more(&veli, "iş", "v", "2");
        assert_eq!(take_it(&ali, &own("iş", &new)).unwrap(), "iş");
        assert_eq!(sha(&ali, "HEAD"), new);
    }

    #[test]
    fn edits_git_was_told_to_ignore_stay() {
        for from in ["iş", "main"] {
            let (_root, ali, _veli, _old, new) = behind("ortak.txt", "ekip\n");
            branches::switch(&ali, from, false).unwrap();
            git(&ali, &["update-index", "--assume-unchanged", "ortak.txt"]);
            fs::write(ali.join("ortak.txt"), "benim\n").unwrap();
            let r = take_it(&ali, &own("iş", &new));
            assert_eq!(text(&ali, "ortak.txt"), "benim\n", "{from}: {r:?}");
        }
    }

    #[test]
    fn settings_of_the_user_do_not_change_the_result() {
        const COMMON: [(&str, &str); 17] = [
            ("fetch.prune", "true"),
            ("fetch.pruneTags", "true"),
            ("fetch.all", "true"),
            ("fetch.recurseSubmodules", "true"),
            ("remote.origin.tagOpt", "--tags"),
            ("remote.origin.prune", "true"),
            ("branch.autoSetupRebase", "always"),
            ("checkout.guess", "false"),
            ("checkout.defaultRemote", "yok"),
            ("core.logAllRefUpdates", "false"),
            ("submodule.recurse", "true"),
            ("push.default", "nothing"),
            ("pull.rebase", "true"),
            ("color.ui", "always"),
            ("log.decorate", "full"),
            ("format.pretty", "oneline"),
            ("diff.noprefix", "true"),
        ];
        let mut wrong = Vec::new();
        // merge.ff, branch.<name>.mergeOptions, branch.autoSetupMerge, protocol.version
        for differing in [
            ["false", "--no-ff", "false", "0"],
            ["only", "--squash", "always", "1"],
            ["true", "--no-commit", "inherit", "2"],
            ["false", "--quiet", "simple", "2"],
        ] {
            let (_root, ali, veli) = team();
            git(&ali, &["tag", "yerel"]);
            git(&veli, &["tag", "uzak"]);
            git(&veli, &["push", "-q", "origin", "uzak"]);
            for (key, value) in COMMON {
                git(&ali, &["config", key, value]);
            }
            let keys = [
                "merge.ff",
                "branch.iş.mergeOptions",
                "branch.autoSetupMerge",
                "protocol.version",
            ];
            for (key, value) in keys.iter().zip(differing) {
                git(&ali, &["config", key, value]);
            }
            let mut check = |what: &str, ok: bool| {
                if !ok {
                    wrong.push(format!("{differing:?}: {what}"));
                }
            };
            let mut heads = vec![ask(&veli, "iş", "v", "1\n")];
            check("new", take_it(&ali, &own("iş", &heads[0])).is_ok());
            check("upstream", upstream(&ali).as_deref() == Some("origin/iş"));
            let c = content(&ali, "origin", "iş", "main");
            check("content", c.is_ok_and(|c| c.commits == 1 && c.title == "v"));
            for from in ["main", "iş"] {
                branches::switch(&ali, from, false).unwrap();
                let new = more(&veli, "iş", "v", from);
                let taken = take_it(&ali, &own("iş", &new));
                check(&format!("again from {from}: {taken:?}"), taken.is_ok());
                check(&format!("commit from {from}"), sha(&ali, "HEAD") == new);
                let clean = git::summary(&ali).unwrap().changed == 0;
                check(&format!("clean from {from}"), clean);
                git(&ali, &["reset", "-q", "--hard", &new]);
                heads.push(new);
            }
            check("own tag", commit_of(&ali, "refs/tags/yerel").is_some());
            check("no new tag", commit_of(&ali, "refs/tags/uzak").is_none());

            for from in ["new", "main", "pr-12"] {
                if from != "new" {
                    branches::switch(&ali, from, false).unwrap();
                }
                fs::write(veli.join("v"), format!("fork {from}")).unwrap();
                git(&veli, &["commit", "-qam", "v"]);
                let fork = send(&veli, "refs/pull/12/head");
                let taken = take_it(&ali, &forked(12, &fork));
                check(&format!("fork from {from}: {taken:?}"), taken.is_ok());
                check(&format!("fork commit from {from}"), sha(&ali, "HEAD") == fork);
                check("fork follows nothing", upstream(&ali).is_none());
                if taken.is_err() {
                    break;
                }
            }
        }
        assert!(wrong.is_empty(), "{wrong:#?}");
    }

    #[test]
    fn work_in_the_way_is_not_stashed_unasked() {
        let (_root, ali, _veli, old, new) = behind("ortak.txt", "ekip\n");
        git(&ali, &["config", "merge.autoStash", "true"]);
        branches::switch(&ali, "iş", false).unwrap();
        fs::write(ali.join("ortak.txt"), "benim\n").unwrap();
        let r = take_it(&ali, &own("iş", &new));
        assert_eq!(text(&ali, "ortak.txt"), "benim\n", "{r:?}");
        assert_eq!((kind(r), sha(&ali, "HEAD")), (Kind::Overwrite, old));
        assert!(stash::list(&ali).unwrap().is_empty());
    }
}
