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

fn client() -> &'static Client {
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

async fn send(req: RequestBuilder) -> Result<Response> {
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
    use serde_json::json;
    use wiremock::{
        matchers::{body_json, header as has_header, method, path, query_param},
        Mock, MockServer, ResponseTemplate,
    };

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

    fn forge(kind: ForgeKind, server: &MockServer) -> Forge {
        Forge::new(kind, &server.uri(), "tok".into())
    }

    #[tokio::test]
    async fn github_issues_skip_pull_requests_and_page() {
        let server = MockServer::start().await;
        let issue = json!({
            "number": 7, "title": "Bug", "body": null, "state": "open", "user": null,
            "labels": [{"name": "bug", "color": "d73a4a"}], "comments": 2,
            "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z",
            "html_url": "https://x/7"
        });
        let mut pull = issue.clone();
        pull["pull_request"] = json!({});
        let link = format!(
            "<{}/x?page=2>; rel=\"next\", <{}/x?page=9>; rel=\"last\"",
            server.uri(),
            server.uri()
        );
        Mock::given(method("GET"))
            .and(path("/api/v3/repos/a/b/issues"))
            .and(query_param("state", "open"))
            .and(has_header("authorization", "Bearer tok"))
            .respond_with(
                ResponseTemplate::new(200)
                    .insert_header("link", link.as_str())
                    .set_body_json(json!([issue, pull])),
            )
            .mount(&server)
            .await;
        let page = forge(ForgeKind::Github, &server)
            .issues("a/b", StateFilter::Open, 1)
            .await
            .unwrap();
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].author, "ghost");
        assert_eq!(page.items[0].labels[0].color, "#d73a4a");
        assert_eq!(page.next, Some(2));
    }

    #[tokio::test]
    async fn gitlab_encodes_nested_groups_and_closes() {
        let server = MockServer::start().await;
        Mock::given(method("PUT"))
            .and(path("/api/v4/projects/ekip%2Falt%2Fproje/issues/3"))
            .and(body_json(json!({"state_event": "close"})))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({
                "iid": 3, "title": "T", "description": "d", "state": "closed",
                "author": {"username": "ayse"}, "labels": ["backend"], "user_notes_count": 0,
                "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "web_url": "u"
            })))
            .mount(&server)
            .await;
        let issue = forge(ForgeKind::Gitlab, &server)
            .set_issue_open("ekip/alt/proje", 3, false)
            .await
            .unwrap();
        assert!(!issue.open);
        assert_eq!(issue.labels[0].name, "backend");
    }

    #[tokio::test]
    async fn gitlab_merge_requests_and_system_notes() {
        let server = MockServer::start().await;
        Mock::given(method("GET"))
            .and(path("/api/v4/projects/g%2Fp/merge_requests"))
            .and(query_param("state", "opened"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
                "iid": 1, "title": "MR", "state": "opened", "draft": true, "author": {"username": "a"},
                "source_branch": "x", "target_branch": "main", "updated_at": "2026-01-01T00:00:00Z", "web_url": "u"
            }])))
            .mount(&server)
            .await;
        Mock::given(method("GET"))
            .and(path("/api/v4/projects/g%2Fp/issues/1/notes"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!([
                {"id": 1, "body": "closed", "system": true, "author": {"username": "a"}, "created_at": "x"},
                {"id": 2, "body": "merhaba", "system": false, "author": {"username": "a"}, "created_at": "x"}
            ])))
            .mount(&server)
            .await;
        let f = forge(ForgeKind::Gitlab, &server);
        let pulls = f.pulls("g/p", StateFilter::Open, 1).await.unwrap();
        assert_eq!(pulls.items[0].state, PullState::Open);
        assert!(pulls.items[0].draft);
        let notes = f.comments("g/p", 1, 1).await.unwrap();
        assert_eq!(notes.items.len(), 1);
    }

    #[tokio::test]
    async fn errors_are_classified() {
        let server = MockServer::start().await;
        Mock::given(path("/api/v3/user"))
            .respond_with(
                ResponseTemplate::new(403)
                    .insert_header("x-ratelimit-remaining", "0")
                    .set_body_json(json!({"message": "limit"})),
            )
            .mount(&server)
            .await;
        Mock::given(path("/api/v4/user"))
            .respond_with(ResponseTemplate::new(401).set_body_json(json!({"message": "401 Unauthorized"})))
            .mount(&server)
            .await;
        assert_eq!(
            forge(ForgeKind::Github, &server).login().await.unwrap_err().kind,
            Kind::RateLimited
        );
        assert_eq!(
            forge(ForgeKind::Gitlab, &server).login().await.unwrap_err().kind,
            Kind::Unauthorized
        );
    }
}
