//! One test for the promise that matters most: whatever is done in whatever order, nothing the
//! user wrote disappears.

use std::{
    collections::HashSet,
    fs,
    path::{Path, PathBuf},
};

use crate::{
    branches,
    error::{Kind, Result},
    git::{self, tests::git as run_git},
    stash,
    work::{self, tests::team},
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
    text.lines()
        .filter_map(|l| Some(l.split(' ').nth(1)?.to_owned()))
        .collect()
}

/// What a branch or a stash leads to.
fn reachable(repo: &Path) -> Ids {
    let mut args = vec![
        "rev-list".to_owned(),
        "--objects".into(),
        "--all".into(),
        "HEAD".into(),
    ];
    args.extend(stash::list(repo).unwrap().into_iter().map(|s| s.sha));
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let text = git::run_text(repo, &args).unwrap();
    text.lines()
        .filter_map(|l| l.split_once(' '))
        .filter(|(_, path)| FILES.contains(path))
        .map(|(id, _)| id.to_owned())
        .collect()
}

struct World {
    ali: PathBuf,
    veli: PathBuf,
    random: Random,
    count: u32,
}

impl World {
    fn write(&mut self, repo: &Path) -> &'static str {
        let file = *self.random.pick(&FILES);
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

    fn step(&mut self) -> (&'static str, Result<()>) {
        let ali = self.ali.clone();
        let names: Vec<(String, bool)> = (branches::list(&ali).unwrap().into_iter())
            .map(|b| (b.name, b.remote))
            .collect();
        let stashes = stash::list(&ali).unwrap();
        match self.random.below(14) {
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
            2 | 3 => ("commit", work::commit(&ali, "ali", false)),
            4 => ("amend", work::commit(&ali, "ali yine", true)),
            5 => ("pull", work::pull(&ali, false)),
            6 => ("pull and merge", work::pull(&ali, true)),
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
    // One run takes half a minute. `BUDAK_SEEDS=25 cargo test safety` searches much further.
    let seeds = std::env::var("BUDAK_SEEDS").map_or(1, |n| n.parse().unwrap());
    for seed in 1..=seeds {
        let (_root, ali, veli) = team();
        fs::write(ali.join(".gitignore"), "*.env\n").unwrap();
        run_git(&ali, &["add", "."]);
        run_git(&ali, &["commit", "-qm", "ignore"]);
        work::push(&ali).unwrap();
        let mut world = World {
            ali: ali.clone(),
            veli,
            random: Random(seed),
            count: 0,
        };
        let mut trail = Vec::new();
        for _ in 0..80 {
            // Only the user's own edits may replace a text, so they happen outside the check.
            if world.random.below(3) == 0 {
                world.write(&ali);
            }
            if world.random.below(6) == 0 {
                world.colleague();
            }
            let (disk, index, saved) = (on_disk(&ali), in_index(&ali), reachable(&ali));
            let (name, result) = world.step();
            trail.push((name, result.as_ref().err().map(|e| e.kind)));

            // Three actions replace something on purpose: the staged version or the last commit.
            let mut before = disk;
            if !["stage", "unstage"].contains(&name) {
                before.extend(index);
            }
            if name != "amend" {
                before.extend(saved);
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
    if seeds >= 5 {
        assert_eq!(done.len(), 12, "{done:?}");
        for kind in ["Overwrite", "Diverged", "StashConflict", "Uncommitted"] {
            assert!(refused.contains(kind), "{kind} never happened: {refused:?}");
        }
    }
}
