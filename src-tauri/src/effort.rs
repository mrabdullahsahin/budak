//! How long someone has worked on a repository, estimated from the times of their commits.
//!
//! Git does not record working time, so this is a lower limit.

use std::{collections::HashSet, path::Path};

use serde::Serialize;

use crate::{error::Result, git};

/// Commits closer together than this belong to one session.
const GAP: i64 = 90 * 60;
/// Work before the first commit of a session.
const START: i64 = 30 * 60;
const RECENT: i64 = 30 * 86_400;

#[derive(Debug, Default, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Effort {
    pub total_minutes: i64,
    /// The last 30 days.
    pub recent_minutes: i64,
    /// Different days, in the time zone of this computer.
    pub days: usize,
    /// Many commits were made at once, so the real time can be much longer.
    pub bundled: bool,
}

struct Commit {
    at: i64,
    day: String,
    name: String,
    email: String,
}

/// `logins` are the user's names on servers.
pub fn effort(repo: &Path, logins: &[String], now: i64) -> Result<Effort> {
    let config = |name: &str| -> Result<String> {
        let value = git::run_allowing(repo, &["config", "--get", name], &[1])?;
        Ok(String::from_utf8_lossy(&value).trim().to_lowercase())
    };
    let logins: Vec<String> = logins.iter().map(|l| l.to_lowercase()).collect();
    let log = git::run_text(
        repo,
        &[
            "log",
            "--branches",
            "--remotes",
            "--no-merges",
            "--date=short-local",
            "--format=%at%x1f%ad%x1f%an%x1f%ae",
        ],
    )?;
    let commits: Vec<Commit> = log.lines().filter_map(parse).collect();
    Ok(measure(
        &own(&commits, &config("user.name")?, &config("user.email")?, &logins),
        now,
    ))
}

fn parse(line: &str) -> Option<Commit> {
    let mut parts = line.split('\x1f');
    Some(Commit {
        at: parts.next()?.parse().ok()?,
        day: parts.next()?.to_owned(),
        name: parts.next()?.trim().to_lowercase(),
        email: parts.next()?.trim().to_lowercase(),
    })
}

fn own<'a>(commits: &'a [Commit], name: &str, email: &str, logins: &[String]) -> Vec<&'a Commit> {
    let is_name = |n: &str| !n.is_empty() && (n == name || logins.iter().any(|l| l == n));
    let is_person = |c: &&Commit| !c.name.ends_with("[bot]");
    let mut emails: HashSet<&str> = (commits.iter().filter(is_person))
        .filter(|c| is_name(&c.name))
        .map(|c| c.email.as_str())
        .collect();
    emails.insert(email);
    emails.remove("");
    let is_own = |c: &&Commit| {
        is_name(&c.name)
            || emails.contains(c.email.as_str())
            || logins.iter().any(|l| is_noreply(&c.email, l))
    };
    commits.iter().filter(is_person).filter(is_own).collect()
}

/// Servers offer addresses such as `123+login@users.noreply.github.com` to hide the real one.
fn is_noreply(email: &str, login: &str) -> bool {
    let Some((user, host)) = email.split_once('@') else {
        return false;
    };
    let user = user
        .trim_start_matches(|c: char| c.is_ascii_digit())
        .strip_prefix(['+', '-'])
        .unwrap_or(user);
    host.starts_with("users.noreply.") && user == login
}

fn measure(commits: &[&Commit], now: i64) -> Effort {
    let mut times: Vec<i64> = commits.iter().map(|c| c.at).collect();
    times.sort_unstable();
    times.dedup();
    let recent = times.partition_point(|t| *t <= now - RECENT);
    let days: HashSet<&str> = commits.iter().map(|c| c.day.as_str()).collect();
    Effort {
        total_minutes: minutes(&times),
        recent_minutes: minutes(&times[recent..]),
        days: days.len(),
        bundled: commits.len() >= 5 && times.len() * 10 < commits.len() * 6,
    }
}

fn minutes(times: &[i64]) -> i64 {
    let gaps = times.windows(2).map(|w| match w[1] - w[0] {
        gap if gap <= GAP => gap,
        _ => START,
    });
    let first = if times.is_empty() { 0 } else { START };
    (first + gaps.sum::<i64>()) / 60
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::git::tests::git;

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_800_000_000;

    fn total(minutes: &[i64]) -> i64 {
        let times: Vec<i64> = minutes.iter().map(|m| m * 60).collect();
        super::minutes(&times)
    }

    #[test]
    fn adds_up_sessions() {
        assert_eq!(total(&[]), 0);
        assert_eq!(total(&[5]), 30);
        assert_eq!(total(&[0, 90]), 120);
        assert_eq!(total(&[0, 91]), 60);
        assert_eq!(total(&[0, 10, 200, 260]), 130);
    }

    fn commit(at: i64, name: &str, email: &str) -> Commit {
        Commit {
            at,
            day: (at / DAY).to_string(),
            name: name.into(),
            email: email.into(),
        }
    }

    #[test]
    fn counts_same_times_once_and_says_so() {
        let commits: Vec<Commit> = [0, 0, 0, 0, 60]
            .iter()
            .map(|t| commit(NOW + t, "a", "a"))
            .collect();
        let all: Vec<&Commit> = commits.iter().collect();
        let e = measure(&all, NOW);
        assert_eq!((e.total_minutes, e.days, e.bundled), (31, 1, true));
        assert!(!measure(&all[..4], NOW).bundled);
    }

    #[test]
    fn knows_the_last_30_days() {
        let commits = [commit(NOW - 31 * DAY, "a", "a"), commit(NOW - DAY, "a", "a")];
        let e = measure(&commits.iter().collect::<Vec<_>>(), NOW);
        assert_eq!((e.total_minutes, e.recent_minutes, e.days), (60, 30, 2));
    }

    #[test]
    fn finds_the_users_own_commits() {
        let commits: Vec<Commit> = [
            ("ayşe", "work@x.y"),
            ("someone", "ayse@x.y"),
            ("old name", "work@x.y"),
            ("web", "12+ayse-dev@users.noreply.github.com"),
            ("web", "34-ayse-dev@users.noreply.gitlab.com"),
            ("ayse-dev", "phone@x.y"),
            ("other", "12+other@users.noreply.github.com"),
            ("mehmet", "m@x.y"),
            ("ayse-dev[bot]", "ayse@x.y"),
            ("", ""),
        ]
        .iter()
        .map(|(name, email)| commit(0, name, email))
        .collect();
        let found = own(&commits, "ayşe", "ayse@x.y", &["ayse-dev".into()]);
        assert_eq!(found.len(), 6);
        assert!(found.iter().zip(&commits).all(|(a, b)| std::ptr::eq(*a, b)));
        assert!(own(&commits[9..], "", "", &[]).is_empty());
    }

    #[test]
    fn reads_a_repository() {
        let dir = tempfile::tempdir().unwrap();
        let repo = dir.path();
        git(repo, &["init", "-q", "-b", "main"]);
        git(repo, &["config", "user.name", "AYŞE"]);
        git(repo, &["config", "user.email", "A@b.c"]);
        assert_eq!(effort(repo, &[], NOW).unwrap(), Effort::default());
        let commit = |date: &str, author: &str| {
            let (date, author) = (format!("--date={date}"), format!("--author={author}"));
            git(
                repo,
                &["commit", "-q", "--allow-empty", "-m", "x", &date, &author],
            );
        };
        commit("2020-01-01T10:00:00Z", "Ayşe <a@b.c>");
        commit("2020-01-01T10:45:00Z", "Ayşe <a@b.c>");
        commit("2020-01-01T11:00:00Z", "Mehmet <m@b.c>");
        git(repo, &["switch", "-q", "-c", "other"]);
        commit("2020-01-03T10:00:00Z", "Ayşe <a@b.c>");
        git(repo, &["switch", "-q", "main"]);
        let e = effort(repo, &[], NOW).unwrap();
        assert_eq!(
            (e.total_minutes, e.recent_minutes, e.days, e.bundled),
            (105, 0, 2, false)
        );
    }
}
