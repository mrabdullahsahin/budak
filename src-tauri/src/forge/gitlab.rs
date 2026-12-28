//! GitLab.com and self-managed GitLab servers (REST v4).

use reqwest::Method;
use serde::Deserialize;
use serde_json::json;

use super::{next_page, send, Comment, Forge, Issue, Label, Page, Pull, PullState, StateFilter, PAGE_SIZE};
use crate::error::Result;

#[derive(Deserialize)]
struct User {
    username: String,
}

/// Labels are objects with `with_labels_details`, plain names in every other response.
#[derive(Deserialize)]
#[serde(untagged)]
enum RawLabel {
    Full(Label),
    Name(String),
}

#[derive(Deserialize)]
struct RawIssue {
    iid: u64,
    title: String,
    description: Option<String>,
    state: String,
    author: User,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    user_notes_count: u32,
    created_at: String,
    updated_at: String,
    web_url: String,
}

impl From<RawIssue> for Issue {
    fn from(i: RawIssue) -> Self {
        Self {
            number: i.iid,
            title: i.title,
            body: i.description.unwrap_or_default(),
            open: i.state == "opened",
            author: i.author.username,
            labels: i
                .labels
                .into_iter()
                .map(|l| match l {
                    RawLabel::Full(label) => label,
                    RawLabel::Name(name) => Label {
                        name,
                        color: "#888888".into(),
                    },
                })
                .collect(),
            comments: i.user_notes_count,
            created_at: i.created_at,
            updated_at: i.updated_at,
            url: i.web_url,
        }
    }
}

#[derive(Deserialize)]
struct RawNote {
    id: u64,
    body: String,
    #[serde(default)]
    system: bool,
    author: User,
    created_at: String,
}

impl From<RawNote> for Comment {
    fn from(n: RawNote) -> Self {
        Self {
            id: n.id,
            author: n.author.username,
            body: n.body,
            created_at: n.created_at,
        }
    }
}

#[derive(Deserialize)]
struct RawMergeRequest {
    iid: u64,
    title: String,
    state: String,
    #[serde(default)]
    draft: bool,
    author: User,
    source_branch: String,
    target_branch: String,
    updated_at: String,
    web_url: String,
}

/// `group/sub/project` has to be sent as one path segment.
fn project_path(project: &str) -> String {
    let encoded: String = url::form_urlencoded::byte_serialize(project.as_bytes()).collect();
    format!("/projects/{}", encoded.replace('+', "%20"))
}

pub async fn login(f: &Forge) -> Result<String> {
    let user: User = send(f.get("/user")).await?.json().await?;
    Ok(user.username)
}

pub async fn issues(f: &Forge, project: &str, state: StateFilter, page: u32) -> Result<Page<Issue>> {
    let state = match state {
        StateFilter::Open => "opened",
        StateFilter::Closed => "closed",
    };
    let res = send(f.get(&format!("{}/issues", project_path(project))).query(&[
        ("state", state),
        ("order_by", "updated_at"),
        ("with_labels_details", "true"),
        ("per_page", &PAGE_SIZE.to_string()),
        ("page", &page.to_string()),
    ]))
    .await?;
    let next = next_page(&res);
    let raw: Vec<RawIssue> = res.json().await?;
    Ok(Page {
        items: raw.into_iter().map(Issue::from).collect(),
        next,
    })
}

pub async fn create_issue(f: &Forge, project: &str, title: &str, body: &str) -> Result<Issue> {
    let req = f
        .request(Method::POST, &format!("{}/issues", project_path(project)))
        .json(&json!({ "title": title, "description": body }));
    Ok(send(req).await?.json::<RawIssue>().await?.into())
}

pub async fn set_issue_open(f: &Forge, project: &str, number: u64, open: bool) -> Result<Issue> {
    let event = if open { "reopen" } else { "close" };
    let req = f
        .request(Method::PUT, &format!("{}/issues/{number}", project_path(project)))
        .json(&json!({ "state_event": event }));
    Ok(send(req).await?.json::<RawIssue>().await?.into())
}

pub async fn comments(f: &Forge, project: &str, number: u64, page: u32) -> Result<Page<Comment>> {
    let res = send(
        f.get(&format!("{}/issues/{number}/notes", project_path(project)))
            .query(&[
                ("sort", "asc"),
                ("order_by", "created_at"),
                ("per_page", &PAGE_SIZE.to_string()),
                ("page", &page.to_string()),
            ]),
    )
    .await?;
    let next = next_page(&res);
    let raw: Vec<RawNote> = res.json().await?;
    Ok(Page {
        // System notes are events such as "changed the description".
        items: raw.into_iter().filter(|n| !n.system).map(Comment::from).collect(),
        next,
    })
}

pub async fn add_comment(f: &Forge, project: &str, number: u64, body: &str) -> Result<Comment> {
    let req = f
        .request(
            Method::POST,
            &format!("{}/issues/{number}/notes", project_path(project)),
        )
        .json(&json!({ "body": body }));
    Ok(send(req).await?.json::<RawNote>().await?.into())
}

pub async fn pulls(f: &Forge, project: &str, state: StateFilter, page: u32) -> Result<Page<Pull>> {
    // Merged and closed are separate states here, while the interface shows them together.
    let state = match state {
        StateFilter::Open => "opened",
        StateFilter::Closed => "all",
    };
    let res = send(
        f.get(&format!("{}/merge_requests", project_path(project)))
            .query(&[
                ("state", state),
                ("order_by", "updated_at"),
                ("per_page", &PAGE_SIZE.to_string()),
                ("page", &page.to_string()),
            ]),
    )
    .await?;
    let next = next_page(&res);
    let raw: Vec<RawMergeRequest> = res.json().await?;
    let items = raw
        .into_iter()
        .map(|m| Pull {
            number: m.iid,
            title: m.title,
            state: match m.state.as_str() {
                "merged" => PullState::Merged,
                "closed" => PullState::Closed,
                _ => PullState::Open,
            },
            draft: m.draft,
            author: m.author.username,
            source: m.source_branch,
            target: m.target_branch,
            updated_at: m.updated_at,
            url: m.web_url,
        })
        .filter(|p| state == "opened" || p.state != PullState::Open)
        .collect();
    Ok(Page { items, next })
}
