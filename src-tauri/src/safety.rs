//! One test for the promise that matters most: whatever is done in whatever order, nothing the
//! user wrote disappears.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    aside, branches, conflict,
    error::{Kind, Result},
    forge::ForgeKind,
    git::{self, tests::git as run_git},
    history, rebase,
    request::{self, Wanted},
    stash, undo,
    work::{self, tests::team, PullMode},
};

/// Small and repeatable, so a failure can be replayed from its seed.
struct Random(u64);

impl Random {
    fn below(&mut self, n: usize) -> usize {
        self.0 = self.0.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        ((self.0 >> 33) as usize) % n
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len())]
    }
}

const FILES: [&str; 5] = ["a.txt", "b.txt", "klasör/c.txt", "gizli.env", "d.env"];

/// Contents are compared by the ids Git gives them.
type Ids = HashSet<String>;

/// All files on disk, ignored ones included.
fn on_disk(repo: &Path) -> Ids {
    let there: Vec<&str> = FILES.into_iter().filter(|f| repo.join(f).exists()).collect();
    let args = [&["hash-object", "--"], &there[..]].concat();
    let text = git::run_text(repo, &args).unwrap();
    text.lines().map(str::to_owned).collect()
}

fn in_index(repo: &Path) -> Ids {
    let text = git::run_text(repo, &["ls-files", "-s"]).unwrap();
    (text.lines().filter_map(|l| l.split_once('\t')))
        .filter(|(_, path)| FILES.contains(path))
        .filter_map(|(entry, _)| Some(entry.split(' ').nth(1)?.to_owned()))
        .collect()
}

/// What a branch, a stash, undo or the list of discarded changes leads to.
fn reachable(repo: &Path) -> Ids {
    let args = ["rev-list", "--objects", "--all", "--reflog", "HEAD"];
    let text = git::run_text(repo, &args).unwrap();
    text.lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(_, path)| FILES.contains(path))
        .map(|(id, _)| id.to_owned())
        .collect()
}

fn commits(repo: &Path, args: &[&str]) -> Ids {
    let text = git::run_text(repo, &[&["rev-list"], args].concat()).unwrap();
    text.lines().map(str::to_owned).collect()
}

/// Commits of the current branch that others have.
fn on_server(repo: &Path) -> Ids {
    &commits(repo, &["HEAD"]) & &commits(repo, &["--remotes"])
}

struct World {
    ali: PathBuf,
    veli: PathBuf,
    random: Random,
    count: u32,
    /// A branch that changed the same lines as the user.
    rival: Option<String>,
    /// What the colleague asked to merge, as the user last saw it.
    requests: Vec<Wanted>,
}

impl World {
    fn write(&mut self, repo: &Path) -> &'static str {
        // Mostly the same file, so that both sides often change it.
        let file = match self.random.below(2) {
            0 => FILES[0],
            _ => *self.random.pick(&FILES),
        };
        self.count += 1;
        fs::create_dir_all(repo.join("klasör")).unwrap();
        // Lines on both ends stay equal, so that some changes merge and others conflict.
        let text = match self.random.below(2) {
            0 => format!("{}\n1\n2\n3\nson\n", self.count),
            _ => format!("baş\n1\n2\n3\n{}\n", self.count),
        };
        fs::write(repo.join(file), text).unwrap();
        file
    }

    /// Someone else pushes, sometimes a file that is ignored on the user's side.
    fn colleague(&mut self) {
        let veli = self.veli.clone();
        run_git(&veli, &["fetch", "-q"]);
        run_git(&veli, &["reset", "-q", "--hard", "origin/main"]);
        let file = self.write(&veli);
        run_git(&veli, &["add", "-f", file]);
        run_git(&veli, &["commit", "-qm", "veli"]);
        run_git(&veli, &["push", "-q"]);
    }

    /// Someone else opens a request, or adds to one, or starts it over.
    fn request(&mut self) {
        let veli = self.veli.clone();
        let old = match self.requests.len() {
            // Few, so that the user meets the same one again.
            0 | 1 => self
                .requests
                .len()
                .checked_sub(1)
                .filter(|_| self.random.below(2) == 0),
            n => Some(self.random.below(n)),
        };
        let number = old.unwrap_or(self.requests.len());
        let from_fork = old.map_or_else(|| self.random.below(3) == 0, |at| self.requests[at].from_fork);
        let source = format!("istek-{number}");
        let place = if from_fork {
            format!("refs/pull/{number}/head")
        } else {
            format!("refs/heads/{source}")
        };
        let from = match old {
            Some(_) if self.random.below(2) == 0 => place.as_str(),
            _ => "refs/heads/main",
        };
        run_git(&veli, &["fetch", "-q", "origin", from]);
        run_git(&veli, &["switch", "-q", "--force", "--detach", "FETCH_HEAD"]);
        let file = self.write(&veli);
        run_git(&veli, &["add", "-f", file]);
        run_git(&veli, &["commit", "-qm", "istek"]);
        run_git(
            &veli,
            &["push", "-q", "--force", "origin", &format!("HEAD:{place}")],
        );
        let head = git::run_text(&veli, &["rev-parse", "HEAD"]).unwrap();
        run_git(&veli, &["switch", "-q", "--force", "main"]);
        let wanted = Wanted {
            number: number as u64,
            source,
            from_fork,
            head: head.trim().to_owned(),
        };
        match old {
            // Sometimes the user still looks at the old state.
            Some(_) if self.random.below(4) == 0 => {}
            Some(at) => self.requests[at] = wanted,
            None => self.requests.push(wanted),
        }
    }

    /// The user changes the same lines on two branches, which merging or rebasing has to solve.
    fn diverge(&mut self) {
        let ali = self.ali.clone();
        let Some(branch) = git::summary(&ali).unwrap().branch else {
            return;
        };
        if history::progress(&ali).unwrap().is_some()
            || (work::changes(&ali).unwrap().unstaged.iter()).any(|c| c.kind == work::ChangeKind::Conflicted)
        {
            return;
        }
        run_git(&ali, &["add", "-A"]);
        run_git(&ali, &["commit", "-q", "--allow-empty", "-m", "ali"]);
        self.count += 1;
        let rival = format!("rakip-{}", self.count);
        // A file in the way can refuse the switch; then there is just no rival.
        if !FILES[..2]
            .iter()
            .all(|f| git::run(&ali, &["ls-files", "--error-unmatch", f]).is_ok())
        {
            return;
        }
        run_git(&ali, &["switch", "-qc", &rival]);
        for _ in 0..=self.random.below(2) {
            self.count += 1;
            fs::write(ali.join(FILES[0]), format!("{}\n1\n2\n3\nson\n", self.count)).unwrap();
            run_git(&ali, &["commit", "-qam", "rakip"]);
        }
        run_git(&ali, &["switch", "-q", &branch]);
        for file in &FILES[..=self.random.below(2)] {
            self.count += 1;
            fs::write(ali.join(file), format!("{}\n1\n2\n3\nson\n", self.count)).unwrap();
            run_git(&ali, &["commit", "-qam", "ali"]);
        }
        self.rival = Some(rival);
    }

    fn other_branch(&mut self, names: &[(String, bool)]) -> (String, bool) {
        let rival = self.rival.take().map(|name| (name, false));
        rival
            .filter(|r| names.contains(r))
            .unwrap_or_else(|| self.random.pick(names).clone())
    }

    fn step(&mut self) -> (&'static str, Result<()>) {
        let ali = self.ali.clone();
        let names: Vec<(String, bool)> = (branches::list(&ali).unwrap().into_iter())
            .map(|b| (b.name, b.remote))
            .collect();
        let stashes = stash::list(&ali).unwrap();
        let all = git::run_text(&ali, &["rev-list", "--all", "--max-count=60"]).unwrap();
        let commits: Vec<String> = all.lines().map(str::to_owned).collect();
        let changes = work::changes(&ali).unwrap();
        let conflicted: Vec<String> = (changes.unstaged.iter())
            .filter(|c| c.kind == work::ChangeKind::Conflicted)
            .map(|c| c.path.clone())
            .collect();
        // Most of the time, an unfinished merge is worked on.
        if history::progress(&ali).unwrap().is_some() && self.random.below(4) > 0 {
            return match (conflicted.first(), self.random.below(5)) {
                (_, 0) => ("abort", history::abort(&ali)),
                (Some(path), n) => ("solve", {
                    let id = conflict::read(&ali, path).unwrap().id;
                    self.count += 1;
                    let solution = match n {
                        1 => conflict::Solution::Ours,
                        2 => conflict::Solution::Theirs,
                        _ => conflict::Solution::Text(format!("çözüm {}\n", self.count)),
                    };
                    conflict::solve(&ali, path, &id, &solution)
                }),
                (None, _) => ("resume", history::resume(&ali).map(drop)),
            };
        }
        let choice = match self.random.below(3) {
            // Right after both sides changed, they should meet.
            0 if self.rival.is_some() => *self.random.pick(&[16, 18, 21]),
            _ => self.random.below(31),
        };
        match choice {
            14 => (
                "undo",
                match undo::steps(&ali).unwrap().undo {
                    Some(step) => undo::undo(&ali, &step).map(drop),
                    None => Ok(()),
                },
            ),
            15 => (
                "redo",
                match undo::steps(&ali).unwrap().redo {
                    Some(step) => undo::redo(&ali, &step),
                    None => Ok(()),
                },
            ),
            16 | 17 => ("merge", {
                let (name, remote) = self.other_branch(&names);
                history::merge(&ali, &name, remote).map(drop)
            }),
            18 => ("cherry-pick", {
                let (name, remote) = self.other_branch(&names);
                let full = history::full_name(&ali, &name, remote).unwrap();
                let sha = git::run_text(&ali, &["rev-parse", &full])
                    .unwrap()
                    .trim()
                    .to_owned();
                history::cherry_pick(&ali, &sha).map(drop)
            }),
            19 => ("revert", {
                let sha = self.random.pick(&commits).clone();
                history::revert(&ali, &sha).map(drop)
            }),
            20 => ("reset", {
                let sha = self.random.pick(&commits).clone();
                let keep = self.random.below(2) == 0;
                history::reset(&ali, &sha, keep)
            }),
            21 => ("rebase onto", {
                let (name, remote) = self.other_branch(&names);
                rebase::onto(&ali, &name, remote).map(drop)
            }),
            22 | 23 => ("rewrite", {
                let mut own = rebase::own_commits(&ali).unwrap();
                own.truncate(4);
                let mut plan = Vec::new();
                while !own.is_empty() {
                    let at = self.random.below(own.len());
                    let what = *self.random.pick(&[
                        rebase::What::Keep,
                        rebase::What::Keep,
                        rebase::What::Combine,
                        rebase::What::Drop,
                    ]);
                    let message = (self.random.below(3) == 0).then(|| "yeni ileti".to_owned());
                    plan.push(rebase::Plan {
                        sha: own.remove(at).sha,
                        what,
                        message,
                    });
                }
                rebase::rewrite(&ali, &plan).map(drop)
            }),
            24 => ("pull and rebase", work::pull(&ali, PullMode::Rebase).map(drop)),
            25 | 26 => ("discard", {
                let files: Vec<String> = changes.unstaged.into_iter().map(|c| c.path).collect();
                aside::discard(&ali, &files).map(drop)
            }),
            27 => ("put back", {
                let saved = aside::list(&ali).unwrap();
                match saved.first() {
                    Some(d) => aside::put_back(&ali, &d.sha),
                    None => Ok(()),
                }
            }),
            28..=30 => ("take", {
                if self.requests.is_empty() {
                    return ("take", Ok(()));
                }
                let stash = self.random.below(3) == 0;
                let wanted = self.random.pick(&self.requests);
                let go = || request::take(&ali, "origin", ForgeKind::Github, wanted);
                if stash {
                    branches::after_stashing(&ali, go).map(drop)
                } else {
                    go().map(drop)
                }
            }),
            0 => ("stage", {
                let files: Vec<String> = (work::changes(&ali).unwrap().unstaged.into_iter())
                    .map(|c| c.path)
                    .collect();
                work::stage(&ali, &files)
            }),
            1 => ("unstage", {
                let files: Vec<String> = (work::changes(&ali).unwrap().staged.into_iter())
                    .map(|c| c.path)
                    .collect();
                work::unstage(&ali, &files)
            }),
            2 | 3 => ("commit", {
                let files: Vec<String> = changes.unstaged.into_iter().map(|c| c.path).collect();
                if conflicted.is_empty() && !files.is_empty() && self.random.below(3) > 0 {
                    work::stage(&ali, &files).unwrap();
                }
                work::commit(&ali, "ali", false)
            }),
            4 => ("amend", work::commit(&ali, "ali yine", true)),
            5 => ("pull", work::pull(&ali, PullMode::Ask).map(drop)),
            6 => ("pull and merge", work::pull(&ali, PullMode::Merge).map(drop)),
            7 => ("push", work::push(&ali)),
            8 | 9 => ("switch", {
                let (name, remote) = self.random.pick(&names).clone();
                branches::switch(&ali, &name, remote)
            }),
            10 => ("create", {
                self.count += 1;
                branches::create(&ali, &format!("dal-{}", self.count), None, true)
            }),
            11 => ("delete", {
                let (name, _) = self.random.pick(&names).clone();
                branches::delete(&ali, &name, false).map(drop)
            }),
            12 => ("stash", stash::save(&ali, "").map(drop)),
            _ => (
                "apply",
                match stashes.first() {
                    Some(_) => {
                        let sha = self.random.pick(&stashes).sha.clone();
                        let remove = self.random.below(2) == 0;
                        stash::apply(&ali, &sha, remove)
                    }
                    None => Ok(()),
                },
            ),
        }
    }
}

#[test]
fn no_sequence_of_actions_loses_work() {
    let mut done = std::collections::BTreeMap::<&str, u32>::new();
    let mut refused = HashSet::new();
    // One run takes about a minute. `BUDAK_SEEDS=25 cargo test safety` searches much further.
    // With `BUDAK_FROM=26` it starts there, so that several can run side by side.
    let number = |name: &str| std::env::var(name).map_or(1, |n| n.parse::<u64>().unwrap());
    let (from, seeds) = (number("BUDAK_FROM"), number("BUDAK_SEEDS"));
    for seed in from..from + seeds {
        let (_root, ali, veli) = team();
        fs::write(ali.join(".gitignore"), "*.env\n").unwrap();
        for file in &FILES[..2] {
            fs::write(ali.join(file), "baş\n1\n2\n3\nson\n").unwrap();
        }
        run_git(&ali, &["add", "."]);
        run_git(&ali, &["commit", "-qm", "ignore"]);
        work::push(&ali).unwrap();
        let mut world = World {
            ali: ali.clone(),
            veli,
            random: Random(seed),
            count: 0,
            rival: None,
            requests: Vec::new(),
        };
        let mut trail = Vec::new();
        for _ in 0..60 {
            // Only the user's own edits may replace a text, so they happen outside the check.
            if world.random.below(4) == 0 {
                world.write(&ali);
            }
            if world.random.below(6) == 0 {
                world.colleague();
            }
            if world.random.below(6) == 0 {
                world.request();
            }
            if world.random.below(6) == 0 {
                world.diverge();
            }
            let (disk, index, saved) = (on_disk(&ali), in_index(&ali), reachable(&ali));
            let shared = on_server(&ali);
            let started = history::progress(&ali).unwrap().is_none();
            let (name, result) = world.step();
            // Going elsewhere is up to the user, but nothing may change commits others have.
            let moves = [
                "undo",
                "redo",
                "reset",
                "switch",
                "take",
                "create",
                "rebase onto",
                "resume",
                "abort",
            ];
            if started && history::progress(&ali).unwrap().is_none() && !moves.contains(&name) {
                let now = commits(&ali, &["HEAD"]);
                // A colleague may have replaced some, which a pull brings to light.
                let shared = &shared & &commits(&ali, &["--remotes"]);
                assert!(
                    shared.is_subset(&now),
                    "seed {seed}: {name} rewrote after {trail:?}"
                );
            }
            trail.push((name, result.as_ref().err().map(|e| e.kind)));

            // Staging replaces an earlier staged version; that is what it is for.
            let mut before = disk;
            before.extend(saved);
            if !["stage", "unstage", "commit"].contains(&name) {
                before.extend(index);
            }
            let after = &(&on_disk(&ali) | &in_index(&ali)) | &reachable(&ali);
            let lost: Vec<_> = before.difference(&after).collect();
            assert!(lost.is_empty(), "seed {seed}: {lost:?} lost after {trail:?}");

            match result {
                Ok(()) => *done.entry(name).or_default() += 1,
                Err(e) => {
                    if e.kind == Kind::StashConflict {
                        // Solve it the way a user would, keeping both sides.
                        run_git(&ali, &["add", "-A"]);
                        work::commit(&ali, "çözüldü", false).unwrap();
                    }
                    refused.insert(format!("{:?}", e.kind));
                }
            }
        }
    }
    // The test is worth something only if all of this really happened.
    if seeds >= 15 {
        assert_eq!(done.len(), 27, "{done:?}");
        for name in ["solve", "resume", "abort"] {
            assert!(done[name] >= seeds as u32, "{name} is too rare: {done:?}");
        }
        for kind in [
            "Overwrite",
            "Diverged",
            "StashConflict",
            "Uncommitted",
            "Unfinished",
            "Shared",
            "NoLongerFits",
            "BranchDiffers",
            "HeadMoved",
        ] {
            assert!(refused.contains(kind), "{kind} never happened: {refused:?}");
        }
    }
}
