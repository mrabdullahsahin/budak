//! GitHub.com and GitHub Enterprise Server (REST v3).

use reqwest::{Method, RequestBuilder};
use serde::Deserialize;
use serde_json::json;

use super::{next_page, send, Comment, Forge, Issue, Label, Page, Pull, PullState, StateFilter, PAGE_SIZE};
use crate::error::Result;

#[derive(Deserialize)]
struct User {
    login: String,
}

/// Deleted accounts come back as null.
fn login_of(user: Option<User>) -> String {
    user.map_or_else(|| "ghost".into(), |u| u.login)
}

#[derive(Deserialize)]
struct RawIssue {
    number: u64,
    title: String,
    body: Option<String>,
    state: String,
    user: Option<User>,
    labels: Vec<RawLabel>,
    comments: u32,
    created_at: String,
    updated_at: String,
    html_url: String,
    pull_request: Option<serde_json::Value>,
}

#[derive(Deserialize)]
struct RawLabel {
    name: String,
    color: Option<String>,
}

impl From<RawIssue> for Issue {
    fn from(i: RawIssue) -> Self {
        Self {
            number: i.number,
            title: i.title,
            body: i.body.unwrap_or_default(),
            open: i.state == "open",
            author: login_of(i.user),
            labels: i
                .labels
                .into_iter()
                .map(|l| Label {
                    name: l.name,
                    color: format!("#{}", l.color.as_deref().unwrap_or("888888")),
                })
                .collect(),
            comments: i.comments,
            created_at: i.created_at,
            updated_at: i.updated_at,
            url: i.html_url,
        }
    }
}

#[derive(Deserialize)]
struct RawComment {
    id: u64,
    body: Option<String>,
    user: Option<User>,
    created_at: String,
}

impl From<RawComment> for Comment {
    fn from(c: RawComment) -> Self {
        Self {
            id: c.id,
            author: login_of(c.user),
            body: c.body.unwrap_or_default(),
            created_at: c.created_at,
        }
    }
}

#[derive(Deserialize)]
struct RawPull {
    number: u64,
    title: String,
    state: String,
    #[serde(default)]
    draft: bool,
    merged_at: Option<String>,
    user: Option<User>,
    head: Branch,
    base: Branch,
    updated_at: String,
    html_url: String,
}

#[derive(Deserialize)]
struct Branch {
    r#ref: String,
}

fn api(forge: &Forge, method: Method, path: &str) -> RequestBuilder {
    forge
        .request(method, path)
        .header("accept", "application/vnd.github+json")
        .header("x-github-api-version", "2022-11-28")
}

fn state_name(state: StateFilter) -> &'static str {
    match state {
        StateFilter::Open => "open",
        StateFilter::Closed => "closed",
    }
}

pub async fn login(f: &Forge) -> Result<String> {
    let user: User = send(api(f, Method::GET, "/user")).await?.json().await?;
    Ok(user.login)
}

pub async fn issues(f: &Forge, project: &str, state: StateFilter, page: u32) -> Result<Page<Issue>> {
    let res = send(api(f, Method::GET, &format!("/repos/{project}/issues")).query(&[
        ("state", state_name(state)),
        ("sort", "updated"),
        ("per_page", &PAGE_SIZE.to_string()),
        ("page", &page.to_string()),
    ]))
    .await?;
    let next = next_page(&res);
    let raw: Vec<RawIssue> = res.json().await?;
    // This endpoint also returns pull requests.
    let items = raw
        .into_iter()
        .filter(|i| i.pull_request.is_none())
        .map(Issue::from)
        .collect();
    Ok(Page { items, next })
}

pub async fn create_issue(f: &Forge, project: &str, title: &str, body: &str) -> Result<Issue> {
    let req = api(f, Method::POST, &format!("/repos/{project}/issues"))
        .json(&json!({ "title": title, "body": body }));
    Ok(send(req).await?.json::<RawIssue>().await?.into())
}

pub async fn set_issue_open(f: &Forge, project: &str, number: u64, open: bool) -> Result<Issue> {
    let state = if open { "open" } else { "closed" };
    let req =
        api(f, Method::PATCH, &format!("/repos/{project}/issues/{number}")).json(&json!({ "state": state }));
    Ok(send(req).await?.json::<RawIssue>().await?.into())
}

pub async fn comments(f: &Forge, project: &str, number: u64, page: u32) -> Result<Page<Comment>> {
    let res = send(
        api(
            f,
            Method::GET,
            &format!("/repos/{project}/issues/{number}/comments"),
        )
        .query(&[("per_page", PAGE_SIZE), ("page", page)]),
    )
    .await?;
    let next = next_page(&res);
    let raw: Vec<RawComment> = res.json().await?;
    Ok(Page {
        items: raw.into_iter().map(Comment::from).collect(),
        next,
    })
}

pub async fn add_comment(f: &Forge, project: &str, number: u64, body: &str) -> Result<Comment> {
    let req = api(
        f,
        Method::POST,
        &format!("/repos/{project}/issues/{number}/comments"),
    )
    .json(&json!({ "body": body }));
    Ok(send(req).await?.json::<RawComment>().await?.into())
}

pub async fn pulls(f: &Forge, project: &str, state: StateFilter, page: u32) -> Result<Page<Pull>> {
    let res = send(api(f, Method::GET, &format!("/repos/{project}/pulls")).query(&[
        ("state", state_name(state)),
        ("sort", "updated"),
        ("direction", "desc"),
        ("per_page", &PAGE_SIZE.to_string()),
        ("page", &page.to_string()),
    ]))
    .await?;
    let next = next_page(&res);
    let raw: Vec<RawPull> = res.json().await?;
    let items = raw
        .into_iter()
        .map(|p| Pull {
            number: p.number,
            title: p.title,
            state: match (p.state.as_str(), &p.merged_at) {
                ("open", _) => PullState::Open,
                (_, Some(_)) => PullState::Merged,
                _ => PullState::Closed,
            },
            draft: p.draft,
            author: login_of(p.user),
            source: p.head.r#ref,
            target: p.base.r#ref,
            updated_at: p.updated_at,
            url: p.html_url,
        })
        .collect();
    Ok(Page { items, next })
}
