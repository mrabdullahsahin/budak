//! The history of one file, and who last changed each of its lines.

use std::{collections::HashMap, path::Path};

use serde::Serialize;

use crate::{
    error::{AppError, Kind, Result},
    git::{self, Commit},
    work,
};

const MAX_BYTES: usize = 2_000_000;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Version {
    pub commit: Commit,
    /// The file's path in this commit, and before it if the commit moved the file.
    pub path: String,
    pub old_path: Option<String>,
}

/// Commits that changed the file, newest first, also under its earlier names.
pub fn versions(repo: &Path, path: &str, skip: u32, limit: u32) -> Result<Vec<Version>> {
    work::check_path(path)?;
    if !git::has_head(repo) {
        return Ok(Vec::new());
    }
    let (skip, limit) = (format!("--skip={skip}"), format!("--max-count={limit}"));
    let args = [
        "--literal-pathspecs",
        "log",
        "--follow",
        "--decorate=full",
        "--name-status",
        "-z",
        "--format=%x1e%H%x1f%P%x1f%an%x1f%ae%x1f%at%x1f%D%x1f%s%x1f",
        &skip,
        &limit,
        "--",
        path,
    ];
    let text = git::run_text(repo, &args)?;
    Ok(text.split('\x1e').filter_map(version).collect())
}

fn version(record: &str) -> Option<Version> {
    let (commit, files) = record.rsplit_once('\x1f')?;
    // Between the commit and its files Git writes a zero, a line break or both.
    let mut names = files.trim_start_matches(['\0', '\n']).split('\0');
    let status = names.next()?;
    let first = names.next()?.to_owned();
    let (path, old_path) = match status.as_bytes().first()? {
        b'R' | b'C' => (names.next()?.to_owned(), Some(first)),
        _ => (first, None),
    };
    Some(Version {
        commit: git::parse_commit(commit)?,
        path,
        old_path,
    })
}

#[derive(Debug, Serialize)]
pub struct Blame {
    /// Each commit once; lines name it by its position here.
    pub commits: Vec<BlameCommit>,
    pub lines: Vec<BlameLine>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub struct BlameCommit {
    /// `None` for lines that are not committed yet.
    pub sha: Option<String>,
    pub author: String,
    pub date: i64,
    pub subject: String,
}

#[derive(Debug, Serialize)]
pub struct BlameLine {
    pub commit: usize,
    pub text: String,
}

pub fn blame(repo: &Path, path: &str) -> Result<Blame> {
    work::check_path(path)?;
    let args = [
        "--literal-pathspecs",
        "blame",
        "--porcelain",
        "--no-textconv",
        "--",
        path,
    ];
    let raw = git::run(repo, &args)?;
    if raw.len() > MAX_BYTES * 2 || raw.contains(&0) {
        return Err(AppError::new(Kind::Invalid, "not a text file, or too large"));
    }
    Ok(parse_blame(&String::from_utf8_lossy(&raw)))
}

fn parse_blame(text: &str) -> Blame {
    let mut blame = Blame {
        commits: Vec::new(),
        lines: Vec::new(),
    };
    let mut known: HashMap<&str, usize> = HashMap::new();
    let mut at = 0;
    let mut in_header = false;
    for line in text.split('\n') {
        if let Some(content) = line.strip_prefix('\t') {
            blame.lines.push(BlameLine {
                commit: at,
                text: content.trim_end_matches('\r').to_owned(),
            });
            in_header = false;
        } else if !in_header {
            let Some(sha) = line.split(' ').next().filter(|s| s.len() >= 40) else {
                continue;
            };
            in_header = true;
            at = *known.entry(sha).or_insert_with(|| {
                blame.commits.push(BlameCommit {
                    sha: sha.bytes().any(|b| b != b'0').then(|| sha.to_owned()),
                    author: String::new(),
                    date: 0,
                    subject: String::new(),
                });
                blame.commits.len() - 1
            });
        } else {
            let commit = &mut blame.commits[at];
            if let Some(author) = line.strip_prefix("author ") {
                author.clone_into(&mut commit.author);
            } else if let Some(time) = line.strip_prefix("author-time ") {
                commit.date = time.parse().unwrap_or(0);
            } else if let Some(subject) = line.strip_prefix("summary ") {
                subject.clone_into(&mut commit.subject);
            }
        }
    }
    blame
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
        dir
    }

    #[test]
    fn follows_a_file_through_its_names() {
        let dir = repo();
        let p = dir.path();
        let body = "elma\narmut\nkiraz\nincir\nnar\n";
        add(p, "eski ad.txt", body);
        fs::create_dir(p.join("klasör")).unwrap();
        git(p, &["mv", "eski ad.txt", "klasör/yeni [1].txt"]);
        git(p, &["commit", "-qm", "taşındı"]);
        add(p, "başka", "x");
        add(p, "klasör/yeni [1].txt", &format!("{body}ayva\n"));

        let found = versions(p, "klasör/yeni [1].txt", 0, 10).unwrap();
        let short: Vec<_> = found
            .iter()
            .map(|v| (v.commit.subject.as_str(), v.path.as_str(), v.old_path.as_deref()))
            .collect();
        assert_eq!(
            short,
            [
                ("klasör/yeni [1].txt", "klasör/yeni [1].txt", None),
                ("taşındı", "klasör/yeni [1].txt", Some("eski ad.txt")),
                ("eski ad.txt", "eski ad.txt", None),
            ]
        );
        // Each version can be shown with the path it had.
        for v in &found {
            let d = git::commit_diff(p, &v.commit.sha, &v.path, v.old_path.as_deref()).unwrap();
            assert!(d.text.contains("diff --git"), "{}", d.text);
        }
        assert_eq!(
            versions(p, "klasör/yeni [1].txt", 1, 1).unwrap()[0]
                .commit
                .subject,
            "taşındı"
        );
        assert!(versions(p, "yok", 0, 10).unwrap().is_empty());
        assert!(versions(p, "../x", 0, 10).is_err());
    }

    #[test]
    fn names_the_author_of_each_line() {
        let dir = repo();
        let p = dir.path();
        add(p, "a", "1\n2\n3\n");
        add(p, "a", "1\niki\n3\n");
        fs::write(p.join("a"), "1\niki\n3\nauthor x\n\tsekme").unwrap();
        let b = blame(p, "a").unwrap();
        let text: Vec<&str> = b.lines.iter().map(|l| l.text.as_str()).collect();
        assert_eq!(text, ["1", "iki", "3", "author x", "\tsekme"]);
        let who: Vec<usize> = b.lines.iter().map(|l| l.commit).collect();
        assert_eq!(who[0], who[2]);
        assert_ne!(who[0], who[1]);
        assert!(b.commits[who[0]].sha.is_some());
        assert!(b.commits[who[0]].date > 0);
        // Not committed yet
        assert_eq!(b.commits[who[3]].sha, None);
        assert_eq!(who[3], who[4]);
        fs::write(p.join("ikili"), [0u8, 1, 2]).unwrap();
        git(p, &["add", "."]);
        git(p, &["commit", "-qm", "i"]);
        assert_eq!(blame(p, "ikili").unwrap_err().kind, Kind::Invalid);
        assert!(blame(p, "yok").is_err());
    }
}
