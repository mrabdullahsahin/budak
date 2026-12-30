//! Reading and solving a file that both sides changed.

use std::{
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

use serde::{Deserialize, Serialize};

use crate::{
    aside,
    error::{AppError, Kind, Result},
    git, work,
};

const MAX_BYTES: u64 = 1_000_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Conflict {
    /// The file with Git's markers in it. `None` if it is not text or too large to edit.
    pub text: Option<String>,
    /// Names this version of the file.
    pub id: String,
    /// False if that side deleted the file.
    pub ours: bool,
    pub theirs: bool,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase", tag = "kind", content = "text")]
pub enum Solution {
    Text(String),
    Ours,
    Theirs,
}

fn fingerprint(content: Option<&[u8]>) -> String {
    let mut hasher = DefaultHasher::new();
    content.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Which sides still have the file.
fn sides(repo: &Path, path: &str) -> Result<(bool, bool)> {
    let args = ["--literal-pathspecs", "ls-files", "--unmerged", "-z", "--", path];
    let text = git::run_text(repo, &args)?;
    let has = |stage: &str| {
        text.split('\0').any(|r| {
            // mode, id, stage, tab, path
            r.split_once('\t')
                .is_some_and(|(info, p)| p == path && info.ends_with(stage))
        })
    };
    if text.contains("160000 ") {
        return Err(AppError::new(Kind::Invalid, "submodule"));
    }
    if !has(" 1") && !has(" 2") && !has(" 3") {
        return Err(AppError::new(Kind::Outdated, ""));
    }
    Ok((has(" 2"), has(" 3")))
}

fn content(file: &Path) -> Result<Option<Vec<u8>>> {
    match file.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(Some(fs::read(file)?)),
        // A link has no text of its own to edit.
        _ => Ok(None),
    }
}

pub fn read(repo: &Path, path: &str) -> Result<Conflict> {
    work::check_path(path)?;
    let (ours, theirs) = sides(repo, path)?;
    let content = content(&git::root(repo)?.join(path))?;
    let id = fingerprint(content.as_deref());
    let text = content
        .filter(|c| c.len() as u64 <= MAX_BYTES && !c.contains(&0))
        .and_then(|c| String::from_utf8(c).ok());
    Ok(Conflict {
        text,
        id,
        ours,
        theirs,
    })
}

/// Writes the solution and marks the file as solved. What was in the file before is kept aside,
/// because it can hold edits from another program.
pub fn solve(repo: &Path, path: &str, id: &str, solution: &Solution) -> Result<()> {
    work::check_path(path)?;
    let (ours, theirs) = sides(repo, path)?;
    let file = git::root(repo)?.join(path);
    if fingerprint(content(&file)?.as_deref()) != id {
        return Err(AppError::new(Kind::Outdated, ""));
    }
    let paths = [path.to_owned()];
    aside::keep(repo, &paths, path)?;
    let (side, there) = match solution {
        Solution::Text(text) => {
            if let Some(folder) = file.parent() {
                fs::create_dir_all(folder)?;
            }
            fs::write(&file, text)?;
            return work::stage(repo, &paths);
        }
        Solution::Ours => ("--ours", ours),
        Solution::Theirs => ("--theirs", theirs),
    };
    if there {
        let args = ["--literal-pathspecs", "checkout", "--quiet", side, "--", path];
        git::write(repo, &args, b"")?;
        work::stage(repo, &paths)
    } else {
        // This side deleted the file.
        let args = [
            "--literal-pathspecs",
            "rm",
            "--quiet",
            "--force",
            "--ignore-unmatch",
            "--",
            path,
        ];
        git::write(repo, &args, b"")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        branches,
        history::{
            self,
            tests::{diverged, text},
        },
        work::tests::add,
    };

    fn conflicted(repo: &Path) -> Vec<String> {
        let c = work::changes(repo).unwrap();
        (c.unstaged.into_iter())
            .filter(|c| c.kind == work::ChangeKind::Conflicted)
            .map(|c| c.path)
            .collect()
    }

    #[test]
    fn shows_and_solves_text() {
        let dir = diverged();
        let p = dir.path();
        history::merge(p, "dal", false).unwrap();
        let c = read(p, "ortak").unwrap();
        assert!(c.ours && c.theirs);
        let shown = c.text.unwrap();
        assert!(
            shown.contains("<<<<<<< HEAD\nana\n=======\ndal\n>>>>>>> dal\n"),
            "{shown}"
        );
        solve(p, "ortak", &c.id, &Solution::Text("1\r\niki tarafı da\n3".into())).unwrap();
        assert_eq!(text(p, "ortak"), "1\r\niki tarafı da\n3");
        assert!(conflicted(p).is_empty());
        assert_eq!(read(p, "ortak").unwrap_err().kind, Kind::Outdated);
        history::resume(p).unwrap();
    }

    #[test]
    fn takes_one_side_and_keeps_what_was_there() {
        for (solution, expected) in [(Solution::Ours, "1\nana\n3\n"), (Solution::Theirs, "1\ndal\n3\n")] {
            let dir = diverged();
            let p = dir.path();
            history::merge(p, "dal", false).unwrap();
            fs::write(p.join("ortak"), "editörde yarım çözüm").unwrap();
            let c = read(p, "ortak").unwrap();
            solve(p, "ortak", &c.id, &solution).unwrap();
            assert_eq!(text(p, "ortak"), expected);
            let saved = &aside::list(p).unwrap()[0];
            let old = git::run_text(p, &["show", &format!("{}:ortak", saved.sha)]).unwrap();
            assert_eq!(old, "editörde yarım çözüm");
        }
    }

    #[test]
    fn edits_from_elsewhere_are_not_overwritten() {
        let dir = diverged();
        let p = dir.path();
        history::merge(p, "dal", false).unwrap();
        let c = read(p, "ortak").unwrap();
        fs::write(p.join("ortak"), "başka bir programdan").unwrap();
        for s in [Solution::Text("x".into()), Solution::Ours, Solution::Theirs] {
            assert_eq!(solve(p, "ortak", &c.id, &s).unwrap_err().kind, Kind::Outdated);
        }
        assert_eq!(text(p, "ortak"), "başka bir programdan");
    }

    #[test]
    fn one_side_deleted_the_file() {
        let make = || {
            let dir = diverged();
            let p = dir.path();
            branches::create(p, "silen", None, true).unwrap();
            git::write(p, &["rm", "-q", "ortak"], b"").unwrap();
            work::commit(p, "sil", false).unwrap();
            branches::switch(p, "main", false).unwrap();
            add(p, "ortak", "ana 2\n");
            assert_eq!(
                history::merge(p, "silen", false).unwrap(),
                history::Outcome::Conflicts
            );
            dir
        };
        let dir = make();
        let c = read(dir.path(), "ortak").unwrap();
        assert!(c.ours && !c.theirs);
        solve(dir.path(), "ortak", &c.id, &Solution::Theirs).unwrap();
        assert!(!dir.path().join("ortak").exists());
        history::resume(dir.path()).unwrap();

        let dir = make();
        let c = read(dir.path(), "ortak").unwrap();
        solve(dir.path(), "ortak", &c.id, &Solution::Ours).unwrap();
        assert_eq!(text(dir.path(), "ortak"), "ana 2\n");
        assert!(conflicted(dir.path()).is_empty());
    }

    #[test]
    fn binary_files_offer_only_the_sides() {
        let dir = diverged();
        let p = dir.path();
        branches::switch(p, "dal", false).unwrap();
        fs::write(p.join("resim"), [0, 1]).unwrap();
        work::stage(p, &["resim".into()]).unwrap();
        work::commit(p, "r", false).unwrap();
        branches::switch(p, "main", false).unwrap();
        fs::write(p.join("resim"), [0, 2]).unwrap();
        work::stage(p, &["resim".into()]).unwrap();
        work::commit(p, "r", false).unwrap();
        history::merge(p, "dal", false).unwrap();
        let c = read(p, "resim").unwrap();
        assert!(c.text.is_none());
        solve(p, "resim", &c.id, &Solution::Theirs).unwrap();
        assert_eq!(fs::read(p.join("resim")).unwrap(), [0, 1]);
        assert_eq!(read(p, "../x").unwrap_err().kind, Kind::Invalid);
    }
}
