//! Turns a git remote URL into a host and project path, and matches it to an account.

use serde::Serialize;
use url::Url;

use crate::config::Account;

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Remote {
    pub host: String,
    pub path: String,
    #[serde(skip)]
    pub is_http: bool,
}

pub fn parse(raw: &str) -> Option<Remote> {
    let raw = raw.trim();
    let (host, path, is_http) = if raw.contains("://") {
        let url = Url::parse(raw).ok()?;
        let is_http = matches!(url.scheme(), "http" | "https");
        if !is_http && !matches!(url.scheme(), "ssh" | "git" | "git+ssh") {
            return None;
        }
        (url.host_str()?.to_owned(), url.path().to_owned(), is_http)
    } else {
        // scp-like syntax: git@host:group/project.git
        let (left, path) = raw.split_once(':')?;
        // A single letter is a Windows drive, a slash means a local path.
        if left.len() < 2 || left.contains(['/', '\\']) {
            return None;
        }
        let host = left.rsplit('@').next()?;
        (host.to_owned(), path.to_owned(), false)
    };
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    if host.is_empty() || !path.contains('/') {
        return None;
    }
    let mut host = host.to_ascii_lowercase();
    // SSH over port 443 uses a different host name.
    if host == "ssh.github.com" {
        host = "github.com".into();
    } else if host == "altssh.gitlab.com" {
        host = "gitlab.com".into();
    }
    Some(Remote {
        host,
        path: path.to_owned(),
        is_http,
    })
}

/// Project path as the account's API expects it, if the account serves this remote.
pub fn project_for(remote: &Remote, account: &Account) -> Option<String> {
    let base = Url::parse(&account.base_url).ok()?;
    if !base.host_str()?.eq_ignore_ascii_case(&remote.host) {
        return None;
    }
    // GitLab can be installed under a sub-path, which HTTP remotes include.
    let prefix = base.path().trim_matches('/');
    if remote.is_http && !prefix.is_empty() {
        return remote
            .path
            .strip_prefix(prefix)?
            .strip_prefix('/')
            .map(str::to_owned);
    }
    Some(remote.path.clone())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::forge::ForgeKind;

    fn check(raw: &str, host: &str, path: &str) {
        let r = parse(raw).unwrap_or_else(|| panic!("{raw} did not parse"));
        assert_eq!((r.host.as_str(), r.path.as_str()), (host, path), "{raw}");
    }

    #[test]
    fn parses_common_forms() {
        check("https://github.com/a/b.git", "github.com", "a/b");
        check("https://user:secret@github.com/a/b", "github.com", "a/b");
        check("git@github.com:a/b.git", "github.com", "a/b");
        check("ssh://git@ssh.github.com:443/a/b.git", "github.com", "a/b");
        check(
            "ssh://git@Git.Firma.com.tr:2222/ekip/alt/proje.git",
            "git.firma.com.tr",
            "ekip/alt/proje",
        );
        check("http://10.0.0.5:8080/g/p.git/", "10.0.0.5", "g/p");
    }

    #[test]
    fn rejects_local_paths() {
        for raw in [
            "/srv/a/b.git",
            "C:\\code\\b",
            "C:/code/b",
            "../a/b",
            "file:///a/b",
            "",
        ] {
            assert_eq!(parse(raw), None, "{raw}");
        }
    }

    #[test]
    fn matches_self_hosted_sub_path() {
        let account = Account {
            id: "1".into(),
            kind: ForgeKind::Gitlab,
            base_url: "https://firma.com/gitlab".into(),
            login: "x".into(),
        };
        let project = |raw: &str| project_for(&parse(raw).unwrap(), &account);
        assert_eq!(
            project("https://firma.com/gitlab/g/p.git").as_deref(),
            Some("g/p")
        );
        assert_eq!(project("git@firma.com:g/p.git").as_deref(), Some("g/p"));
        assert_eq!(project("https://firma.com/gitlabx/g/p.git"), None);
        assert_eq!(project("https://github.com/g/p.git"), None);
    }
}
