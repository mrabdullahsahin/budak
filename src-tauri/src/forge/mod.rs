//! One interface over the services that host repositories.
//!
//! To support another service, add a module with the same functions as `github`
//! and a variant to `ForgeKind`.

mod github;
mod gitlab;

use std::{sync::OnceLock, time::Duration};

use reqwest::{header, Client, RequestBuilder, Response, StatusCode};
use serde::{Deserialize, Serialize};
use url::Url;

use crate::error::{AppError, Kind, Result};

pub const PAGE_SIZE: u32 = 50;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ForgeKind {
    Github,
    Gitlab,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StateFilter {
    Open,
    Closed,
}

#[derive(Debug, Serialize)]
pub struct Page<T> {
    pub items: Vec<T>,
    pub next: Option<u32>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Issue {
    pub number: u64,
    pub title: String,
    pub body: String,
    pub open: bool,
    pub author: String,
    pub labels: Vec<Label>,
    pub comments: u32,
    pub created_at: String,
    pub updated_at: String,
    pub url: String,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct Label {
    pub name: String,
    /// `#rrggbb`
    pub color: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Comment {
    pub id: u64,
    pub author: String,
    pub body: String,
    pub created_at: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Pull {
    pub number: u64,
    pub title: String,
    pub state: PullState,
    pub draft: bool,
    pub author: String,
    pub source: String,
    pub target: String,
    pub updated_at: String,
    pub url: String,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum PullState {
    Open,
    Merged,
    Closed,
}

/// A connection to one account on one server.
pub struct Forge {
    kind: ForgeKind,
    api: String,
    token: String,
}

macro_rules! dispatch {
    ($self:ident, $f:ident($($arg:expr),*)) => {
        match $self.kind {
            ForgeKind::Github => github::$f($self $(, $arg)*).await,
            ForgeKind::Gitlab => gitlab::$f($self $(, $arg)*).await,
        }
    };
}

impl Forge {
    pub fn new(kind: ForgeKind, base_url: &str, token: String) -> Self {
        let api = match kind {
            ForgeKind::Github if base_url == "https://github.com" => "https://api.github.com".into(),
            ForgeKind::Github => format!("{base_url}/api/v3"),
            ForgeKind::Gitlab => format!("{base_url}/api/v4"),
        };
        Self { kind, api, token }
    }

    pub async fn login(&self) -> Result<String> {
        dispatch!(self, login())
    }

    pub async fn issues(&self, project: &str, state: StateFilter, page: u32) -> Result<Page<Issue>> {
        dispatch!(self, issues(project, state, page))
    }

    pub async fn create_issue(&self, project: &str, title: &str, body: &str) -> Result<Issue> {
        dispatch!(self, create_issue(project, title, body))
    }

    pub async fn set_issue_open(&self, project: &str, number: u64, open: bool) -> Result<Issue> {
        dispatch!(self, set_issue_open(project, number, open))
    }

    pub async fn comments(&self, project: &str, number: u64, page: u32) -> Result<Page<Comment>> {
        dispatch!(self, comments(project, number, page))
    }

    pub async fn add_comment(&self, project: &str, number: u64, body: &str) -> Result<Comment> {
        dispatch!(self, add_comment(project, number, body))
    }

    pub async fn pulls(&self, project: &str, state: StateFilter, page: u32) -> Result<Page<Pull>> {
        dispatch!(self, pulls(project, state, page))
    }

    fn request(&self, method: reqwest::Method, path: &str) -> RequestBuilder {
        // The Authorization header is dropped by reqwest on cross-host redirects,
        // unlike GitLab's own PRIVATE-TOKEN header.
        client()
            .request(method, format!("{}{path}", self.api))
            .bearer_auth(&self.token)
    }

    fn get(&self, path: &str) -> RequestBuilder {
        self.request(reqwest::Method::GET, path)
    }
}

pub fn client() -> &'static Client {
    static CLIENT: OnceLock<Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        Client::builder()
            .user_agent(concat!("Budak/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(Duration::from_secs(10))
            .timeout(Duration::from_secs(30))
            .build()
            .expect("HTTP client")
    })
}

/// Normalises what the user typed: `gitlab.firma.com/` becomes `https://gitlab.firma.com`.
pub fn normalize_base_url(input: &str) -> Result<String> {
    let invalid = || AppError::new(Kind::Invalid, "invalid server address");
    let input = input.trim();
    let with_scheme = if input.contains("://") {
        input.to_owned()
    } else {
        format!("https://{input}")
    };
    let mut url = Url::parse(&with_scheme).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https") || url.host_str().is_none() {
        return Err(invalid());
    }
    let _ = url.set_username("");
    let _ = url.set_password(None);
    url.set_query(None);
    url.set_fragment(None);
    let text = url.as_str().trim_end_matches('/');
    Ok(match text {
        "https://www.github.com" | "https://api.github.com" => "https://github.com".into(),
        _ => text.to_owned(),
    })
}

pub async fn send(req: RequestBuilder) -> Result<Response> {
    let res = req.send().await?;
    let status = res.status();
    if status.is_success() {
        return Ok(res);
    }
    let exhausted = res
        .headers()
        .get("x-ratelimit-remaining")
        .is_some_and(|v| v == "0");
    let kind = match status {
        StatusCode::UNAUTHORIZED => Kind::Unauthorized,
        StatusCode::TOO_MANY_REQUESTS => Kind::RateLimited,
        StatusCode::FORBIDDEN if exhausted => Kind::RateLimited,
        StatusCode::FORBIDDEN => Kind::Forbidden,
        StatusCode::NOT_FOUND => Kind::NotFound,
        _ => Kind::Other,
    };
    let detail = res
        .json::<serde_json::Value>()
        .await
        .ok()
        .and_then(|v| match v.get("message").or_else(|| v.get("error"))? {
            serde_json::Value::String(s) => Some(s.clone()),
            other => Some(other.to_string()),
        })
        .unwrap_or_default();
    Err(AppError::new(kind, format!("{status} {detail}").trim()))
}

/// Both services send `Link: <…page=2…>; rel="next"`.
fn next_page(res: &Response) -> Option<u32> {
    let link = res.headers().get(header::LINK)?.to_str().ok()?;
    let part = link.split(',').find(|p| p.contains("rel=\"next\""))?;
    let url = part.trim().strip_prefix('<')?.split_once('>')?.0;
    Url::parse(url)
        .ok()?
        .query_pairs()
        .find(|(k, _)| k == "page")?
        .1
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};
    use std::{
        io::{BufRead, BufReader, Read, Write},
        net::TcpListener,
        thread::JoinHandle,
    };
    use tauri::async_runtime::block_on;

    /// Answers one request and returns it, so a test can check what was sent.
    fn serve(status: &str, headers: &str, body: Value) -> (String, JoinHandle<Request>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let body = body.to_string();
        let answer = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n{headers}\r\n{body}",
            body.len()
        );
        let thread = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut request = Request {
                line: line.trim().to_owned(),
                ..Request::default()
            };
            let mut length = 0;
            loop {
                let mut header = String::new();
                reader.read_line(&mut header).unwrap();
                let Some((name, value)) = header.trim().split_once(": ") else {
                    break;
                };
                match name.to_ascii_lowercase().as_str() {
                    "authorization" => request.authorization = value.to_owned(),
                    "content-length" => length = value.parse().unwrap(),
                    _ => {}
                }
            }
            let mut sent = vec![0; length];
            reader.read_exact(&mut sent).unwrap();
            request.body = serde_json::from_slice(&sent).unwrap_or_default();
            reader.get_mut().write_all(answer.as_bytes()).unwrap();
            request
        });
        (url, thread)
    }

    #[derive(Default)]
    struct Request {
        line: String,
        authorization: String,
        body: Value,
    }

    fn forge(kind: ForgeKind, url: &str) -> Forge {
        Forge::new(kind, url, "tok".into())
    }

    #[test]
    fn base_urls() {
        let n = |s| normalize_base_url(s).unwrap();
        assert_eq!(n("gitlab.firma.com/"), "https://gitlab.firma.com");
        assert_eq!(n("http://10.0.0.5:8080"), "http://10.0.0.5:8080");
        assert_eq!(n("https://u:p@firma.com/gitlab/?x=1"), "https://firma.com/gitlab");
        assert_eq!(n("https://www.github.com"), "https://github.com");
        assert!(normalize_base_url("ftp://x").is_err());
        assert!(normalize_base_url("").is_err());
    }

    #[test]
    fn github_issues_skip_pull_requests_and_page() {
        let issue = json!({
            "number": 7, "title": "Bug", "body": null, "state": "open", "user": null,
            "labels": [{"name": "bug", "color": "d73a4a"}], "comments": 2,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z",
            "html_url": "https://x/7"
        });
        let mut pull = issue.clone();
        pull["pull_request"] = json!({});
        let link = "link: <http://x/?page=2>; rel=\"next\", <http://x/?page=9>; rel=\"last\"\r\n";
        let (url, server) = serve("200 OK", link, json!([issue, pull]));
        let page = block_on(forge(ForgeKind::Github, &url).issues("a/b", StateFilter::Open, 1)).unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].author, "ghost");
        assert_eq!(page.items[0].labels[0].color, "#d73a4a");
        assert_eq!(page.next, Some(2));
        let request = server.join().unwrap();
        assert!(
            request
                .line
                .starts_with("GET /api/v3/repos/a/b/issues?state=open&"),
            "{}",
            request.line
        );
        assert_eq!(request.authorization, "Bearer tok");
    }

    #[test]
    fn gitlab_encodes_nested_groups_and_closes() {
        let (url, server) = serve(
            "200 OK",
            "",
            json!({
                "iid": 3, "title": "T", "description": "d", "state": "closed",
                "author": {"username": "ayse"}, "labels": ["backend"], "user_notes_count": 0,
                "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "web_url": "u"
            }),
        );
        let issue =
            block_on(forge(ForgeKind::Gitlab, &url).set_issue_open("ekip/alt/proje", 3, false)).unwrap();
        assert!(!issue.open);
        assert_eq!(issue.labels[0].name, "backend");
        let request = server.join().unwrap();
        assert_eq!(
            request.line,
            "PUT /api/v4/projects/ekip%2Falt%2Fproje/issues/3 HTTP/1.1"
        );
        assert_eq!(request.body, json!({"state_event": "close"}));
    }

    #[test]
    fn gitlab_merge_requests() {
        let (url, server) = serve(
            "200 OK",
            "",
            json!([{
                "iid": 1, "title": "MR", "state": "opened", "draft": true, "author": {"username": "a"},
                "source_branch": "x", "target_branch": "main", "updated_at": "2026-01-01T00:00:00Z", "web_url": "u"
            }]),
        );
        let pulls = block_on(forge(ForgeKind::Gitlab, &url).pulls("g/p", StateFilter::Open, 1)).unwrap();
        assert_eq!(pulls.items[0].state, PullState::Open);
        assert!(pulls.items[0].draft);
        assert!(server
            .join()
            .unwrap()
            .line
            .contains("/projects/g%2Fp/merge_requests?state=opened"));
    }

    #[test]
    fn gitlab_comments_leave_out_system_notes() {
        let note = |id, system| json!({"id": id, "body": "b", "system": system, "author": {"username": "a"}, "created_at": "x"});
        let (url, _server) = serve("200 OK", "", json!([note(1, true), note(2, false)]));
        let notes = block_on(forge(ForgeKind::Gitlab, &url).comments("g/p", 1, 1)).unwrap();
        assert_eq!(notes.items.len(), 1);
        assert_eq!(notes.items[0].id, 2);
    }

    #[test]
    fn errors_are_classified() {
        let cases = [
            ("401 Unauthorized", "", Kind::Unauthorized),
            ("403 Forbidden", "", Kind::Forbidden),
            ("403 Forbidden", "x-ratelimit-remaining: 0\r\n", Kind::RateLimited),
            ("404 Not Found", "", Kind::NotFound),
        ];
        for (status, headers, kind) in cases {
            let (url, _server) = serve(status, headers, json!({"message": "why"}));
            let error = block_on(forge(ForgeKind::Github, &url).login()).unwrap_err();
            assert_eq!(error.kind, kind);
            assert!(error.message.ends_with("why"), "{}", error.message);
        }
    }
}
