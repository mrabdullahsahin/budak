//! GitHub.com and GitHub Enterprise Server (REST v3).

use std::collections::HashMap;

use reqwest::{Method, RequestBuilder};
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Map, Value};

use super::{
    all, next_page, page_of, segment, send, Check, CheckState, Choices, CiPlace, Comment, DiffRefs, Edit,
    Edited, FileDiff, Forge, InboxView, Issue, Item, Label, MergeMethod, MergeState, Merged, Milestone,
    NewPull, Note, Page, Person, Place, Pull, PullDetail, PullState, ReviewState, Reviewer, StateFilter,
    Verdict, FULL_PAGE, PAGE_SIZE,
};
use crate::error::{AppError, Kind, Result};

#[derive(Deserialize)]
struct User {
    #[serde(default)]
    id: u64,
    login: String,
}

impl From<User> for Person {
    fn from(u: User) -> Self {
        Self {
            id: u.id,
            login: u.login,
        }
    }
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
    #[serde(default)]
    assignees: Vec<User>,
    milestone: Option<RawMilestone>,
    comments: u32,
    created_at: String,
    updated_at: String,
    html_url: String,
    pull_request: Option<Value>,
    #[serde(default)]
    draft: bool,
    /// Ends in `/repos/owner/name`.
    #[serde(default)]
    repository_url: String,
}

impl RawIssue {
    fn into_item(self, review: bool) -> Item {
        let project = self
            .repository_url
            .rsplit_once("/repos/")
            .map_or_else(String::new, |(_, p)| p.to_owned());
        Item {
            project,
            number: self.number,
            title: self.title,
            pull: self.pull_request.is_some(),
            draft: self.draft,
            review,
            author: login_of(self.user),
            labels: self.labels.into_iter().map(Label::from).collect(),
            comments: self.comments,
            updated_at: self.updated_at,
            url: self.html_url,
        }
    }
}

#[derive(Deserialize)]
struct RawMilestone {
    number: u64,
    title: String,
}

impl From<RawMilestone> for Milestone {
    fn from(m: RawMilestone) -> Self {
        Self {
            id: m.number,
            title: m.title,
        }
    }
}

#[derive(Deserialize)]
struct RawLabel {
    name: String,
    color: Option<String>,
}

impl From<RawLabel> for Label {
    fn from(l: RawLabel) -> Self {
        Self {
            name: l.name,
            color: format!("#{}", l.color.as_deref().unwrap_or("888888")),
        }
    }
}

impl From<RawIssue> for Issue {
    fn from(i: RawIssue) -> Self {
        Self {
            number: i.number,
            title: i.title,
            body: i.body.unwrap_or_default(),
            open: i.state == "open",
            author: login_of(i.user),
            labels: i.labels.into_iter().map(Label::from).collect(),
            assignees: i.assignees.into_iter().map(Person::from).collect(),
            milestone: i.milestone.map(Milestone::from),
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

impl From<RawPull> for Pull {
    fn from(p: RawPull) -> Self {
        Self {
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
            head_sha: p.head.sha,
            updated_at: p.updated_at,
            url: p.html_url,
        }
    }
}

#[derive(Deserialize)]
struct Branch {
    r#ref: String,
    #[serde(default)]
    sha: String,
    /// Null if the fork was deleted.
    repo: Option<BranchRepo>,
}

#[derive(Deserialize)]
struct BranchRepo {
    full_name: String,
    #[serde(default)]
    default_branch: String,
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
    Ok(Page {
        items: raw.into_iter().map(Pull::from).collect(),
        next,
    })
}

pub async fn default_branch(f: &Forge, project: &str) -> Result<Option<String>> {
    let repo: RawRepo = send(api(f, Method::GET, &format!("/repos/{project}")))
        .await?
        .json()
        .await?;
    Ok(repo.default_branch)
}

pub async fn create_pull(f: &Forge, project: &str, new: &NewPull) -> Result<Pull> {
    let req = api(f, Method::POST, &format!("/repos/{project}/pulls")).json(&json!({
        "head": new.source, "base": new.target, "title": new.title, "body": new.body, "draft": new.draft,
    }));
    Ok(send(req).await?.json::<RawPull>().await?.into())
}

/// All pages of a list that needs no other parameters.
async fn full<T: DeserializeOwned>(f: &Forge, path: &str) -> Result<Vec<T>> {
    all(|page| page_of(api(f, Method::GET, path).query(&[("per_page", FULL_PAGE), ("page", page)]))).await
}

pub async fn issue(f: &Forge, project: &str, number: u64) -> Result<Issue> {
    let req = api(f, Method::GET, &format!("/repos/{project}/issues/{number}"));
    Ok(send(req).await?.json::<RawIssue>().await?.into())
}

pub async fn choices(f: &Forge, project: &str) -> Result<Choices> {
    let labels: Vec<RawLabel> = full(f, &format!("/repos/{project}/labels")).await?;
    let people: Vec<User> = full(f, &format!("/repos/{project}/assignees")).await?;
    let milestones: Vec<RawMilestone> = full(f, &format!("/repos/{project}/milestones")).await?;
    Ok(Choices {
        labels: labels.into_iter().map(Label::from).collect(),
        people: people.into_iter().map(Person::from).collect(),
        milestones: milestones.into_iter().map(Milestone::from).collect(),
    })
}

/// Pull requests are issues here, so both are changed in the same place.
pub async fn edit(f: &Forge, project: &str, number: u64, _pull: bool, edit: &Edit) -> Result<Edited> {
    let mut body = Map::new();
    // Lists can only be replaced as a whole, so they are built from how they are right now.
    if edit.labels.is_some() || edit.assignees.is_some() {
        let now = issue(f, project, number).await?;
        if let Some(labels) = &edit.labels {
            let names: Vec<String> = now.labels.into_iter().map(|l| l.name).collect();
            body.insert("labels".into(), json!(labels.apply(&names)));
        }
        if let Some(people) = &edit.assignees {
            let people = people.apply(&now.assignees);
            let logins: Vec<&str> = people.iter().map(|p| p.login.as_str()).collect();
            body.insert("assignees".into(), json!(logins));
        }
    }
    if let Some(id) = edit.milestone {
        body.insert("milestone".into(), if id == 0 { Value::Null } else { json!(id) });
    }
    let req = api(f, Method::PATCH, &format!("/repos/{project}/issues/{number}")).json(&body);
    let issue: Issue = send(req).await?.json::<RawIssue>().await?.into();
    Ok(Edited {
        labels: issue.labels,
        assignees: issue.assignees,
        milestone: issue.milestone,
    })
}

#[derive(Deserialize)]
struct Found {
    items: Vec<RawIssue>,
}

pub async fn inbox(f: &Forge, _login: &str, view: InboxView) -> Result<Vec<Item>> {
    let filter = match view {
        InboxView::ForMe => "assigned",
        InboxView::Created => "created",
    };
    let list = all(|page| {
        page_of::<RawIssue>(api(f, Method::GET, "/issues").query(&[
            ("filter", filter),
            ("state", "open"),
            ("sort", "updated"),
            ("per_page", &FULL_PAGE.to_string()),
            ("page", &page.to_string()),
        ]))
    })
    .await?;
    let mut items: Vec<Item> = list.into_iter().map(|i| i.into_item(false)).collect();
    if view == InboxView::ForMe {
        let req = api(f, Method::GET, "/search/issues")
            .query(&[("q", "is:open is:pr review-requested:@me"), ("per_page", "100")]);
        for found in send(req).await?.json::<Found>().await?.items {
            let found = found.into_item(true);
            match (items.iter_mut()).find(|i| i.project == found.project && i.number == found.number) {
                Some(known) => known.review = true,
                None => items.push(found),
            }
        }
    }
    Ok(items)
}

pub async fn open_items(f: &Forge, project: &str) -> Result<Vec<Item>> {
    let req = api(f, Method::GET, &format!("/repos/{project}/issues")).query(&[
        ("state", "open"),
        ("sort", "updated"),
        ("per_page", "100"),
    ]);
    let raw: Vec<RawIssue> = send(req).await?.json().await?;
    Ok(raw
        .into_iter()
        .map(|i| Item {
            project: project.to_owned(),
            ..i.into_item(false)
        })
        .collect())
}

#[derive(Deserialize)]
struct RawDetail {
    #[serde(flatten)]
    pull: RawPull,
    body: Option<String>,
    created_at: String,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    assignees: Vec<User>,
    milestone: Option<RawMilestone>,
    #[serde(default)]
    requested_reviewers: Vec<User>,
    #[serde(default)]
    requested_teams: Vec<Team>,
    mergeable: Option<bool>,
    #[serde(default)]
    mergeable_state: String,
}

#[derive(Deserialize)]
struct Team {
    name: String,
}

/// The settings are left out if the user may not merge.
#[derive(Deserialize)]
struct RawRepo {
    default_branch: Option<String>,
    #[serde(default)]
    allow_merge_commit: bool,
    #[serde(default)]
    allow_squash_merge: bool,
    #[serde(default)]
    allow_rebase_merge: bool,
}

#[derive(Deserialize)]
struct RawReview {
    id: u64,
    user: Option<User>,
    body: Option<String>,
    state: String,
    submitted_at: Option<String>,
}

fn review_state(state: &str) -> Option<ReviewState> {
    match state {
        "APPROVED" => Some(ReviewState::Approved),
        "CHANGES_REQUESTED" => Some(ReviewState::Changes),
        "COMMENTED" => Some(ReviewState::Commented),
        // DISMISSED no longer counts, PENDING is not sent yet.
        _ => None,
    }
}

/// Each person's latest opinion. A later comment does not take back an approval.
fn reviewers(reviews: Vec<RawReview>, requested: Vec<String>, author: &str) -> Vec<Reviewer> {
    let mut found: Vec<Reviewer> = Vec::new();
    for review in reviews {
        let login = login_of(review.user);
        if login == author || review.state == "PENDING" {
            continue;
        }
        let at = found.iter().position(|r| r.login == login);
        match (review_state(&review.state), at) {
            (Some(ReviewState::Commented), Some(_)) => {}
            (Some(state), Some(at)) => found[at].state = state,
            (Some(state), None) => found.push(Reviewer { login, state }),
            (None, Some(at)) => found[at].state = ReviewState::Commented,
            (None, None) => {}
        }
    }
    for login in requested {
        found.retain(|r| r.login != login);
        found.push(Reviewer {
            login,
            state: ReviewState::Requested,
        });
    }
    found
}

pub async fn pull(f: &Forge, project: &str, number: u64) -> Result<PullDetail> {
    let path = format!("/repos/{project}/pulls/{number}");
    let raw: RawDetail = send(api(f, Method::GET, &path)).await?.json().await?;
    let reviews: Vec<RawReview> = full(f, &format!("{path}/reviews")).await?;
    let repo: RawRepo = send(api(f, Method::GET, &format!("/repos/{project}")))
        .await?
        .json()
        .await?;

    let merge = match (raw.mergeable, raw.mergeable_state.as_str()) {
        (_, "draft") => MergeState::Draft,
        (Some(false), _) | (_, "dirty") => MergeState::Conflicts,
        (_, "blocked") => MergeState::Blocked,
        (_, "behind") => MergeState::Behind,
        (Some(true), _) => MergeState::Ready,
        (None, _) => MergeState::Checking,
    };
    let methods = [
        (repo.allow_merge_commit, MergeMethod::Merge),
        (repo.allow_squash_merge, MergeMethod::Squash),
        (repo.allow_rebase_merge, MergeMethod::Rebase),
    ];
    let same_project = |b: &Branch| {
        (b.repo.as_ref())
            .is_some_and(|r| r.full_name.eq_ignore_ascii_case(project) && r.default_branch != b.r#ref)
    };
    let requested = (raw.requested_reviewers.into_iter().map(|u| u.login))
        .chain(raw.requested_teams.into_iter().map(|t| t.name))
        .collect();
    let refs = DiffRefs {
        base: raw.pull.base.sha.clone(),
        start: raw.pull.base.sha.clone(),
        head: raw.pull.head.sha.clone(),
    };
    let can_delete_source = same_project(&raw.pull.head);
    // Compared with each other: the project can have a new name by now.
    let project_of = |b: &Branch| b.repo.as_ref().map(|r| r.full_name.clone());
    let from_fork = project_of(&raw.pull.head).is_none_or(|p| Some(p) != project_of(&raw.pull.base));
    let pull = Pull::from(raw.pull);
    Ok(PullDetail {
        reviewers: reviewers(reviews, requested, &pull.author),
        body: raw.body.unwrap_or_default(),
        created_at: raw.created_at,
        labels: raw.labels.into_iter().map(Label::from).collect(),
        assignees: raw.assignees.into_iter().map(Person::from).collect(),
        milestone: raw.milestone.map(Milestone::from),
        merge,
        methods: methods.into_iter().filter(|m| m.0).map(|m| m.1).collect(),
        can_delete_source,
        from_fork,
        refs,
        ci: CiPlace {
            project: project.to_owned(),
            sha: pull.head_sha.clone(),
            result: None,
        },
        pull,
    })
}

#[derive(Deserialize)]
struct RawLineComment {
    id: u64,
    user: Option<User>,
    body: Option<String>,
    created_at: String,
    path: String,
    line: Option<u32>,
    side: Option<String>,
}

/// Comments, reviews and comments on lines live in three places.
pub async fn notes(f: &Forge, project: &str, number: u64) -> Result<Vec<Note>> {
    let comments: Vec<RawComment> = full(f, &format!("/repos/{project}/issues/{number}/comments")).await?;
    let reviews: Vec<RawReview> = full(f, &format!("/repos/{project}/pulls/{number}/reviews")).await?;
    let lines: Vec<RawLineComment> = full(f, &format!("/repos/{project}/pulls/{number}/comments")).await?;

    let mut notes: Vec<Note> = comments
        .into_iter()
        .map(|c| Note {
            id: format!("comment-{}", c.id),
            author: login_of(c.user),
            body: c.body.unwrap_or_default(),
            created_at: c.created_at,
            review: None,
            path: None,
            line: None,
            old_side: false,
        })
        .collect();
    notes.extend(reviews.into_iter().filter_map(|r| {
        let state = review_state(&r.state);
        let body = r.body.unwrap_or_default();
        let submitted = r.submitted_at?;
        // A review that only holds comments on lines says nothing itself.
        let empty = body.is_empty() && !matches!(state, Some(ReviewState::Approved | ReviewState::Changes));
        (!empty).then(|| Note {
            id: format!("review-{}", r.id),
            author: login_of(r.user),
            body,
            created_at: submitted,
            review: state.filter(|s| *s != ReviewState::Commented),
            path: None,
            line: None,
            old_side: false,
        })
    }));
    notes.extend(lines.into_iter().map(|c| Note {
        id: format!("line-{}", c.id),
        author: login_of(c.user),
        body: c.body.unwrap_or_default(),
        created_at: c.created_at,
        review: None,
        path: Some(c.path),
        line: c.line,
        old_side: c.side.as_deref() == Some("LEFT"),
    }));
    Ok(notes)
}

#[derive(Deserialize)]
struct RawFile {
    filename: String,
    previous_filename: Option<String>,
    #[serde(default)]
    additions: u32,
    #[serde(default)]
    deletions: u32,
    patch: Option<String>,
}

pub async fn pull_files(f: &Forge, project: &str, number: u64) -> Result<Vec<FileDiff>> {
    let raw: Vec<RawFile> = full(f, &format!("/repos/{project}/pulls/{number}/files")).await?;
    Ok(raw
        .into_iter()
        .map(|r| FileDiff {
            path: r.filename,
            old_path: r.previous_filename,
            added: r.additions,
            removed: r.deletions,
            // Binary files have no numbers, files that are too large do.
            too_large: r.patch.is_none() && r.additions + r.deletions > 0,
            patch: r.patch,
        })
        .collect())
}

pub async fn add_note(
    f: &Forge,
    project: &str,
    number: u64,
    body: &str,
    place: Option<&Place>,
) -> Result<()> {
    let req = match place {
        None => api(
            f,
            Method::POST,
            &format!("/repos/{project}/issues/{number}/comments"),
        )
        .json(&json!({ "body": body })),
        Some(p) => {
            // Removed lines are on the left. Unchanged ones exist on both sides; GitHub wants the right.
            let (line, side) = match p.new_line {
                Some(line) => (Some(line), "RIGHT"),
                None => (p.old_line, "LEFT"),
            };
            api(
                f,
                Method::POST,
                &format!("/repos/{project}/pulls/{number}/comments"),
            )
            .json(&json!({
                "body": body, "commit_id": p.refs.head, "path": p.path, "line": line, "side": side
            }))
        }
    };
    send(req).await?;
    Ok(())
}

pub async fn review(
    f: &Forge,
    project: &str,
    number: u64,
    verdict: Verdict,
    body: &str,
    head: &str,
) -> Result<()> {
    let event = match verdict {
        Verdict::Approve => "APPROVE",
        Verdict::Changes => "REQUEST_CHANGES",
        Verdict::Withdraw => return Err(AppError::new(Kind::Invalid, "not on GitHub")),
    };
    // GitHub accepts reviews of old commits, and they count for the new ones as well.
    let now: RawPull = send(api(f, Method::GET, &format!("/repos/{project}/pulls/{number}")))
        .await?
        .json()
        .await?;
    if now.head.sha != head {
        return Err(AppError::new(Kind::HeadMoved, ""));
    }
    let req = api(
        f,
        Method::POST,
        &format!("/repos/{project}/pulls/{number}/reviews"),
    )
    .json(&json!({ "event": event, "body": body, "commit_id": head }));
    send(req).await?;
    Ok(())
}

pub async fn merge(
    f: &Forge,
    project: &str,
    number: u64,
    method: MergeMethod,
    head: &str,
    delete_source: bool,
) -> Result<Merged> {
    // Asked before merging, so a wrong name cannot be deleted afterwards.
    let source = if delete_source {
        let detail = pull(f, project, number).await?;
        detail.can_delete_source.then_some(detail.pull.source)
    } else {
        None
    };
    let method = match method {
        MergeMethod::Merge => "merge",
        MergeMethod::Squash => "squash",
        MergeMethod::Rebase => "rebase",
    };
    let req = api(f, Method::PUT, &format!("/repos/{project}/pulls/{number}/merge"))
        .json(&json!({ "merge_method": method, "sha": head }));
    send(req).await?;
    let source_deleted = match source {
        None => !delete_source,
        Some(branch) => {
            let name: Vec<String> = branch.split('/').map(segment).collect();
            let path = format!("/repos/{project}/git/refs/heads/{}", name.join("/"));
            match send(api(f, Method::DELETE, &path)).await {
                Ok(_) => true,
                // Projects can delete merged branches by themselves; then it is gone already.
                Err(e) => e.kind == Kind::NotFound || e.message.contains("Reference does not exist"),
            }
        }
    };
    Ok(Merged { source_deleted })
}

pub async fn set_pull_open(f: &Forge, project: &str, number: u64, open: bool) -> Result<()> {
    let state = if open { "open" } else { "closed" };
    let req =
        api(f, Method::PATCH, &format!("/repos/{project}/pulls/{number}")).json(&json!({ "state": state }));
    send(req).await?;
    Ok(())
}

#[derive(Deserialize)]
struct Runs {
    #[serde(alias = "workflow_runs")]
    check_runs: Vec<RawRun>,
}

/// A check run or a workflow run; what is needed of them looks the same.
#[derive(Deserialize)]
struct RawRun {
    name: Option<String>,
    status: Option<String>,
    conclusion: Option<String>,
    html_url: Option<String>,
    #[serde(default)]
    head_sha: String,
    #[serde(default)]
    workflow_id: u64,
    /// One workflow can run for a push and for a request.
    #[serde(default)]
    event: String,
}

impl RawRun {
    fn state(&self) -> CheckState {
        match (self.status.as_deref(), self.conclusion.as_deref()) {
            (Some("completed") | None, Some(end)) => match end {
                "success" => CheckState::Success,
                "neutral" | "skipped" | "stale" => CheckState::Skipped,
                _ => CheckState::Failure,
            },
            _ => CheckState::Pending,
        }
    }
}

#[derive(Deserialize)]
struct Combined {
    statuses: Vec<RawStatus>,
}

#[derive(Deserialize)]
struct RawStatus {
    context: String,
    state: String,
    target_url: Option<String>,
}

pub async fn checks(f: &Forge, project: &str, sha: &str) -> Result<Vec<Check>> {
    async fn pages<T: DeserializeOwned, I>(
        f: &Forge,
        path: String,
        items: impl Fn(T) -> Vec<I> + Copy,
    ) -> Result<Vec<I>> {
        let path = &path;
        all(|page| async move {
            let req = api(f, Method::GET, path).query(&[("per_page", FULL_PAGE), ("page", page)]);
            let res = send(req).await?;
            let next = next_page(&res);
            Ok(Page {
                items: items(res.json().await?),
                next,
            })
        })
        .await
    }
    let project = format!("/repos/{project}");

    // Fine-grained tokens cannot read check runs, only the workflow runs of GitHub Actions.
    let mut runs = pages(f, format!("{project}/commits/{sha}/check-runs"), |r: Runs| {
        r.check_runs
    })
    .await;
    if matches!(&runs, Err(e) if matches!(e.kind, Kind::Forbidden | Kind::NotFound)) {
        runs = pages(f, format!("{project}/actions/runs?head_sha={sha}"), |r: Runs| {
            r.check_runs
        })
        .await;
    }
    // Other CI services report through the older status interface.
    let statuses = pages(f, format!("{project}/commits/{sha}/status"), |c: Combined| {
        c.statuses
    })
    .await;
    // Seeing neither is different from there being none.
    if let (Err(e), Err(_)) = (&runs, &statuses) {
        return Err(e.clone());
    }
    let mut found = Vec::new();
    let mut seen = Vec::new();
    for run in runs.unwrap_or_default() {
        // Latest first; an older run of the same workflow no longer counts.
        if run.workflow_id != 0 {
            let key = (run.workflow_id, run.event.clone());
            if seen.contains(&key) {
                continue;
            }
            seen.push(key);
        }
        found.push(Check {
            state: run.state(),
            name: run.name.unwrap_or_default(),
            url: run.html_url,
        });
    }
    found.extend(statuses.unwrap_or_default().into_iter().map(|s| Check {
        name: s.context,
        state: match s.state.as_str() {
            "success" => CheckState::Success,
            "pending" => CheckState::Pending,
            _ => CheckState::Failure,
        },
        url: s.target_url,
    }));
    Ok(found)
}

pub async fn recent_checks(f: &Forge, project: &str) -> Result<HashMap<String, CheckState>> {
    let req =
        api(f, Method::GET, &format!("/repos/{project}/actions/runs")).query(&[("per_page", FULL_PAGE)]);
    let runs: Runs = send(req).await?.json().await?;
    let mut seen = Vec::new();
    let mut states: HashMap<String, CheckState> = HashMap::new();
    for run in runs.check_runs {
        let key = (run.head_sha.clone(), run.workflow_id, run.event.clone());
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let state = run.state();
        states
            .entry(run.head_sha)
            .and_modify(|s| *s = state.max(*s))
            .or_insert(state);
    }
    Ok(states)
}
