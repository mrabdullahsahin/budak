//! GitLab.com and self-managed GitLab servers (REST v4).

use std::collections::HashMap;

use reqwest::Method;
use serde::{de::DeserializeOwned, Deserialize};
use serde_json::{json, Map};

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
    username: String,
}

impl From<User> for Person {
    fn from(u: User) -> Self {
        Self {
            id: u.id,
            login: u.username,
        }
    }
}

fn labels(raw: Vec<RawLabel>) -> Vec<Label> {
    raw.into_iter()
        .map(|l| match l {
            RawLabel::Full(label) => label,
            RawLabel::Name(name) => Label {
                name,
                color: "#888888".into(),
            },
        })
        .collect()
}

fn people(raw: Vec<User>) -> Vec<Person> {
    raw.into_iter().map(Person::from).collect()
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
    assignees: Vec<User>,
    milestone: Option<Milestone>,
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
            labels: labels(i.labels),
            assignees: people(i.assignees),
            milestone: i.milestone,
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
    #[serde(default)]
    sha: Option<String>,
    updated_at: String,
    web_url: String,
}

impl From<RawMergeRequest> for Pull {
    fn from(m: RawMergeRequest) -> Self {
        Self {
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
            head_sha: m.sha.unwrap_or_default(),
            updated_at: m.updated_at,
            url: m.web_url,
        }
    }
}

/// `group/sub/project` has to be sent as one path segment.
fn project_path(project: &str) -> String {
    format!("/projects/{}", segment(project))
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
    let states: &[&str] = match state {
        StateFilter::Open => &["opened"],
        StateFilter::Closed => &["merged", "closed"],
    };
    let mut items: Vec<Pull> = Vec::new();
    let mut next = None;
    for state in states {
        let req = f
            .get(&format!("{}/merge_requests", project_path(project)))
            .query(&[
                ("state", *state),
                ("order_by", "updated_at"),
                ("per_page", &PAGE_SIZE.to_string()),
                ("page", &page.to_string()),
            ]);
        let found: Page<RawMergeRequest> = page_of(req).await?;
        items.extend(found.items.into_iter().map(Pull::from));
        next = next.max(found.next);
    }
    // All times are in UTC and in the same format.
    items.sort_by(|a, b| b.updated_at.cmp(&a.updated_at));
    Ok(Page { items, next })
}

pub async fn default_branch(f: &Forge, project: &str) -> Result<Option<String>> {
    let project: RawProject = send(f.get(&project_path(project))).await?.json().await?;
    Ok(project.default_branch)
}

pub async fn create_pull(f: &Forge, project: &str, new: &NewPull) -> Result<Pull> {
    // The id also works if the project was moved: only reading follows the old path. And naming
    // the target makes sure that a fork opens no request in the original.
    let RawProject { id, .. } = send(f.get(&project_path(project))).await?.json().await?;
    let is_marked = ["draft:", "[draft]", "(draft)"]
        .iter()
        .any(|mark| new.title.to_lowercase().starts_with(mark));
    // There is no field for drafts; the title makes it one.
    let title = if new.draft && !is_marked {
        format!("Draft: {}", new.title)
    } else {
        new.title.clone()
    };
    let req = f
        .request(Method::POST, &format!("/projects/{id}/merge_requests"))
        .json(&json!({
            "source_branch": new.source, "target_branch": new.target, "target_project_id": id,
            "title": title, "description": new.body,
        }));
    Ok(send(req).await?.json::<RawMergeRequest>().await?.into())
}

/// All pages of a list.
async fn full<T: DeserializeOwned>(f: &Forge, path: &str, query: &[(&str, &str)]) -> Result<Vec<T>> {
    all(|page| {
        page_of(
            f.get(path)
                .query(query)
                .query(&[("per_page", FULL_PAGE), ("page", page)]),
        )
    })
    .await
}

pub async fn issue(f: &Forge, project: &str, number: u64) -> Result<Issue> {
    let path = format!("{}/issues/{number}", project_path(project));
    let mut raw: RawIssue = send(f.get(&path)).await?.json().await?;
    colour(f, project, &mut raw.labels).await;
    Ok(raw.into())
}

/// Single items name their labels without a colour. Grey dots are no reason to fail.
async fn colour(f: &Forge, project: &str, labels: &mut [RawLabel]) {
    if labels.is_empty() {
        return;
    }
    let path = format!("{}/labels", project_path(project));
    let known: Vec<Label> = full(f, &path, &[]).await.unwrap_or_default();
    for label in labels {
        if let RawLabel::Name(name) = label {
            if let Some(found) = known.iter().find(|l| l.name == *name) {
                *label = RawLabel::Full(found.clone());
            }
        }
    }
}

pub async fn choices(f: &Forge, project: &str) -> Result<Choices> {
    let path = project_path(project);
    // Members of the groups above can be assigned too, and their milestones used.
    let mut members: Vec<User> = full(f, &format!("{path}/members/all"), &[]).await?;
    members.sort_by(|a, b| a.username.cmp(&b.username));
    members.dedup_by_key(|m| m.id);
    let above = [
        ("state", "active"),
        ("include_ancestors", "true"),
        ("include_parent_milestones", "true"),
    ];
    Ok(Choices {
        labels: full(f, &format!("{path}/labels"), &[]).await?,
        people: people(members),
        milestones: full(f, &format!("{path}/milestones"), &above).await?,
    })
}

#[derive(Deserialize)]
struct RawEdited {
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    assignees: Vec<User>,
    milestone: Option<Milestone>,
}

pub async fn edit(f: &Forge, project: &str, number: u64, pull: bool, edit: &Edit) -> Result<Edited> {
    let what = if pull { "merge_requests" } else { "issues" };
    let path = format!("{}/{what}/{number}", project_path(project));
    let mut body = Map::new();
    if let Some(names) = &edit.labels {
        for (key, names) in [("add_labels", &names.add), ("remove_labels", &names.remove)] {
            if !names.is_empty() {
                body.insert(key.into(), json!(names.join(",")));
            }
        }
    }
    if let Some(change) = &edit.assignees {
        // These can only be replaced as a whole, so the list is built from how it is right now.
        let now: RawEdited = send(f.get(&path)).await?.json().await?;
        let ids: Vec<u64> = change
            .apply(&people(now.assignees))
            .iter()
            .map(|p| p.id)
            .collect();
        // An empty list is ignored; 0 stands for nobody.
        body.insert(
            "assignee_ids".into(),
            if ids.is_empty() { json!([0]) } else { json!(ids) },
        );
    }
    if let Some(id) = edit.milestone {
        body.insert("milestone_id".into(), json!(id));
    }
    let req = f.request(Method::PUT, &path).json(&body);
    let mut raw: RawEdited = send(req).await?.json().await?;
    colour(f, project, &mut raw.labels).await;
    Ok(Edited {
        labels: labels(raw.labels),
        assignees: people(raw.assignees),
        milestone: raw.milestone,
    })
}

/// An issue or merge request in a list.
#[derive(Deserialize)]
struct RawItem {
    iid: u64,
    title: String,
    author: User,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    user_notes_count: u32,
    updated_at: String,
    web_url: String,
    references: References,
}

#[derive(Deserialize)]
struct References {
    /// `group/project#7` or `group/project!7`
    full: String,
}

async fn items(f: &Forge, path: &str, query: &[(&str, &str)], pull: bool, review: bool) -> Result<Vec<Item>> {
    let query = [
        query,
        &[
            ("state", "opened"),
            ("order_by", "updated_at"),
            ("with_labels_details", "true"),
        ],
    ]
    .concat();
    let raw: Vec<RawItem> = send(f.get(path).query(&query).query(&[("per_page", FULL_PAGE)]))
        .await?
        .json()
        .await?;
    Ok(raw
        .into_iter()
        .map(|i| Item {
            project: i
                .references
                .full
                .rsplit_once(['#', '!'])
                .map_or_else(String::new, |(p, _)| p.to_owned()),
            number: i.iid,
            title: i.title,
            pull,
            draft: i.draft,
            review,
            author: i.author.username,
            labels: labels(i.labels),
            comments: i.user_notes_count,
            updated_at: i.updated_at,
            url: i.web_url,
        })
        .collect())
}

pub async fn inbox(f: &Forge, login: &str, view: InboxView) -> Result<Vec<Item>> {
    let scope = match view {
        InboxView::ForMe => ("scope", "assigned_to_me"),
        InboxView::Created => ("scope", "created_by_me"),
    };
    let mut found = items(f, "/issues", &[scope], false, false).await?;
    found.extend(items(f, "/merge_requests", &[scope], true, false).await?);
    if view == InboxView::ForMe {
        // Older servers do not know the scope "reviews_for_me".
        let asked = [("scope", "all"), ("reviewer_username", login)];
        for item in items(f, "/merge_requests", &asked, true, true).await? {
            match (found.iter_mut()).find(|i| i.pull && i.project == item.project && i.number == item.number)
            {
                Some(known) => known.review = true,
                None => found.push(item),
            }
        }
    }
    Ok(found)
}

pub async fn open_items(f: &Forge, project: &str) -> Result<Vec<Item>> {
    let path = project_path(project);
    let requests = items(f, &format!("{path}/merge_requests"), &[], true, false).await;
    let issues = items(f, &format!("{path}/issues"), &[], false, false).await;
    let hidden = |e: &AppError| matches!(e.kind, Kind::Forbidden | Kind::NotFound);
    // Projects can have either of them turned off.
    match (requests, issues) {
        (Ok(mut a), Ok(b)) => {
            a.extend(b);
            Ok(a)
        }
        (Ok(one), Err(e)) | (Err(e), Ok(one)) if hidden(&e) => Ok(one),
        (Err(e), _) | (_, Err(e)) => Err(e),
    }
}

#[derive(Deserialize)]
struct RawDetail {
    #[serde(flatten)]
    request: RawMergeRequest,
    description: Option<String>,
    created_at: String,
    #[serde(default)]
    labels: Vec<RawLabel>,
    #[serde(default)]
    assignees: Vec<User>,
    #[serde(default)]
    reviewers: Vec<User>,
    milestone: Option<Milestone>,
    source_project_id: Option<u64>,
    target_project_id: u64,
    detailed_merge_status: Option<String>,
    #[serde(default)]
    merge_status: String,
    diff_refs: Option<RawRefs>,
    user: Option<Rights>,
    head_pipeline: Option<HeadPipeline>,
}

#[derive(Deserialize)]
struct HeadPipeline {
    project_id: u64,
    sha: String,
    status: String,
    web_url: Option<String>,
}

#[derive(Deserialize)]
struct RawRefs {
    base_sha: Option<String>,
    start_sha: Option<String>,
    head_sha: Option<String>,
}

#[derive(Deserialize)]
struct Rights {
    #[serde(default)]
    can_merge: bool,
}

#[derive(Deserialize)]
struct RawProject {
    #[serde(default)]
    id: u64,
    default_branch: Option<String>,
    #[serde(default)]
    squash_option: String,
}

#[derive(Deserialize)]
struct Approvals {
    #[serde(default)]
    approved_by: Vec<ApprovedBy>,
}

#[derive(Deserialize)]
struct ApprovedBy {
    user: User,
}

#[derive(Deserialize)]
struct Asked {
    user: User,
    #[serde(default)]
    state: String,
}

fn merge_state(detailed: Option<&str>, simple: &str) -> MergeState {
    match detailed.unwrap_or(simple) {
        "mergeable" | "can_be_merged" => MergeState::Ready,
        "conflict" | "broken_status" | "cannot_be_merged" => MergeState::Conflicts,
        "need_rebase" => MergeState::Behind,
        "draft_status" => MergeState::Draft,
        "checking" | "unchecked" | "preparing" | "approvals_syncing" | "cannot_be_merged_recheck" => {
            MergeState::Checking
        }
        _ => MergeState::Blocked,
    }
}

pub async fn pull(f: &Forge, project: &str, number: u64) -> Result<PullDetail> {
    let path = project_path(project);
    let mut raw: RawDetail = send(f.get(&format!("{path}/merge_requests/{number}")))
        .await?
        .json()
        .await?;
    let settings: RawProject = send(f.get(&path)).await?.json().await?;
    let approved = match send(f.get(&format!("{path}/merge_requests/{number}/approvals"))).await {
        Ok(res) => res.json::<Approvals>().await?.approved_by,
        // Not every server has approvals.
        Err(e) if matches!(e.kind, Kind::Forbidden | Kind::NotFound) => Vec::new(),
        Err(e) => return Err(e),
    };
    colour(f, project, &mut raw.labels).await;

    let mut reviewers: Vec<Reviewer> = approved
        .into_iter()
        .map(|a| Reviewer {
            login: a.user.username,
            state: ReviewState::Approved,
        })
        .collect();
    // The request itself only names the reviewers; older servers know no more than that.
    let detailed = match send(f.get(&format!("{path}/merge_requests/{number}/reviewers"))).await {
        Ok(res) => res.json::<Vec<Asked>>().await.ok(),
        Err(_) => None,
    };
    let asked = detailed.unwrap_or_else(|| {
        let plain = raw.reviewers.into_iter();
        plain
            .map(|user| Asked {
                user,
                state: String::new(),
            })
            .collect()
    });
    for Asked { user, state } in asked {
        if !reviewers.iter().any(|r| r.login == user.username) {
            reviewers.push(Reviewer {
                login: user.username,
                state: match state.as_str() {
                    "requested_changes" => ReviewState::Changes,
                    "reviewed" => ReviewState::Commented,
                    _ => ReviewState::Requested,
                },
            });
        }
    }
    let methods = if raw.user.is_some_and(|u| !u.can_merge) {
        Vec::new()
    } else {
        match settings.squash_option.as_str() {
            "never" => vec![MergeMethod::Merge],
            "always" => vec![MergeMethod::Squash],
            "default_on" => vec![MergeMethod::Squash, MergeMethod::Merge],
            _ => vec![MergeMethod::Merge, MergeMethod::Squash],
        }
    };
    let pull = Pull::from(raw.request);
    let refs = raw.diff_refs.map_or(
        DiffRefs {
            base: String::new(),
            start: String::new(),
            head: pull.head_sha.clone(),
        },
        |r| DiffRefs {
            base: r.base_sha.unwrap_or_default(),
            start: r.start_sha.unwrap_or_default(),
            head: r.head_sha.unwrap_or_default(),
        },
    );
    Ok(PullDetail {
        body: raw.description.unwrap_or_default(),
        created_at: raw.created_at,
        labels: labels(raw.labels),
        assignees: people(raw.assignees),
        milestone: raw.milestone,
        reviewers,
        merge: merge_state(raw.detailed_merge_status.as_deref(), &raw.merge_status),
        methods,
        can_delete_source: raw.source_project_id == Some(raw.target_project_id)
            && settings.default_branch.as_deref() != Some(&pull.source),
        from_fork: raw.source_project_id != Some(raw.target_project_id),
        refs,
        ci: raw.head_pipeline.map_or_else(
            || CiPlace {
                project: project.to_owned(),
                sha: pull.head_sha.clone(),
                result: None,
            },
            |p| CiPlace {
                project: p.project_id.to_string(),
                sha: p.sha,
                result: Some(Check {
                    name: "Pipeline".into(),
                    state: check_state(&p.status),
                    url: p.web_url,
                }),
            },
        ),
        pull,
    })
}

#[derive(Deserialize)]
struct RawMergeNote {
    #[serde(flatten)]
    note: RawNote,
    position: Option<Position>,
}

#[derive(Deserialize)]
struct Position {
    new_path: Option<String>,
    new_line: Option<u32>,
    old_line: Option<u32>,
}

pub async fn notes(f: &Forge, project: &str, number: u64) -> Result<Vec<Note>> {
    let path = format!("{}/merge_requests/{number}/notes", project_path(project));
    let raw: Vec<RawMergeNote> = full(f, &path, &[("sort", "asc"), ("order_by", "created_at")]).await?;
    Ok(raw
        .into_iter()
        .filter_map(|n| {
            // Approvals only exist as an event.
            let approved = n.note.system && n.note.body == "approved this merge request";
            if n.note.system && !approved {
                return None;
            }
            let (path, line, old_side) = n.position.map_or((None, None, false), |p| {
                (p.new_path, p.new_line.or(p.old_line), p.new_line.is_none())
            });
            Some(Note {
                id: n.note.id.to_string(),
                author: n.note.author.username,
                body: if approved { String::new() } else { n.note.body },
                created_at: n.note.created_at,
                review: approved.then_some(ReviewState::Approved),
                path,
                line,
                old_side,
            })
        })
        .collect())
}

#[derive(Deserialize)]
struct RawDiff {
    old_path: String,
    new_path: String,
    #[serde(default)]
    diff: String,
    #[serde(default)]
    renamed_file: bool,
    #[serde(default)]
    too_large: bool,
    #[serde(default)]
    collapsed: bool,
}

#[derive(Deserialize)]
struct RawChanges {
    changes: Vec<RawDiff>,
}

pub async fn pull_files(f: &Forge, project: &str, number: u64) -> Result<Vec<FileDiff>> {
    let path = format!("{}/merge_requests/{number}", project_path(project));
    let raw: Vec<RawDiff> = match full(f, &format!("{path}/diffs"), &[]).await {
        // Servers before GitLab 15.7
        Err(e) if e.kind == Kind::NotFound => {
            send(f.get(&format!("{path}/changes")))
                .await?
                .json::<RawChanges>()
                .await?
                .changes
        }
        other => other?,
    };
    Ok(raw
        .into_iter()
        .map(|d| {
            let count = |sign: char| d.diff.lines().filter(|l| l.starts_with(sign)).count() as u32;
            FileDiff {
                added: count('+'),
                removed: count('-'),
                old_path: d.renamed_file.then_some(d.old_path),
                path: d.new_path,
                too_large: d.too_large || d.collapsed,
                patch: (d.diff.starts_with("@@") && !d.too_large && !d.collapsed).then_some(d.diff),
            }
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
    let path = format!("{}/merge_requests/{number}", project_path(project));
    let req = match place {
        None => f
            .request(Method::POST, &format!("{path}/notes"))
            .json(&json!({ "body": body })),
        Some(p) => {
            let mut position = json!({
                "position_type": "text",
                "base_sha": p.refs.base, "start_sha": p.refs.start, "head_sha": p.refs.head,
                "new_path": p.path, "old_path": p.old_path.as_ref().unwrap_or(&p.path),
            });
            if let Some(line) = p.old_line {
                position["old_line"] = json!(line);
            }
            if let Some(line) = p.new_line {
                position["new_line"] = json!(line);
            }
            f.request(Method::POST, &format!("{path}/discussions"))
                .json(&json!({ "body": body, "position": position }))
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
    let path = format!("{}/merge_requests/{number}", project_path(project));
    match verdict {
        Verdict::Approve => {
            let req = f
                .request(Method::POST, &format!("{path}/approve"))
                .json(&json!({ "sha": head }));
            send(req).await?;
        }
        Verdict::Withdraw => {
            send(f.request(Method::POST, &format!("{path}/unapprove"))).await?;
        }
        Verdict::Changes => return Err(AppError::new(Kind::Invalid, "not on GitLab")),
    }
    if !body.is_empty() {
        add_note(f, project, number, body, None).await?;
    }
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
    let path = format!("{}/merge_requests/{number}/merge", project_path(project));
    let req = f.request(Method::PUT, &path).json(&json!({
        "sha": head,
        "squash": method == MergeMethod::Squash,
        "should_remove_source_branch": delete_source,
    }));
    send(req).await?;
    // The server deletes the branch by itself a little later.
    Ok(Merged { source_deleted: true })
}

pub async fn set_pull_open(f: &Forge, project: &str, number: u64, open: bool) -> Result<()> {
    let event = if open { "reopen" } else { "close" };
    let path = format!("{}/merge_requests/{number}", project_path(project));
    send(
        f.request(Method::PUT, &path)
            .json(&json!({ "state_event": event })),
    )
    .await?;
    Ok(())
}

fn check_state(status: &str) -> CheckState {
    match status {
        "success" => CheckState::Success,
        "failed" | "canceled" | "canceling" => CheckState::Failure,
        "skipped" | "manual" => CheckState::Skipped,
        _ => CheckState::Pending,
    }
}

#[derive(Deserialize)]
struct RawStatus {
    name: String,
    status: String,
    target_url: Option<String>,
    #[serde(default)]
    allow_failure: bool,
}

pub async fn checks(f: &Forge, project: &str, sha: &str) -> Result<Vec<Check>> {
    let path = format!("{}/repository/commits/{sha}/statuses", project_path(project));
    let raw: Vec<RawStatus> = full(f, &path, &[]).await?;
    Ok(raw
        .into_iter()
        .map(|s| Check {
            state: match check_state(&s.status) {
                CheckState::Failure if s.allow_failure => CheckState::Skipped,
                state => state,
            },
            name: s.name,
            url: s.target_url,
        })
        .collect())
}

#[derive(Deserialize)]
struct RawPipeline {
    sha: String,
    status: String,
}

pub async fn recent_checks(f: &Forge, project: &str) -> Result<HashMap<String, CheckState>> {
    let req = f
        .get(&format!("{}/pipelines", project_path(project)))
        .query(&[("per_page", FULL_PAGE)]);
    let raw: Vec<RawPipeline> = send(req).await?.json().await?;
    let mut states = HashMap::new();
    for p in raw {
        // Latest first
        states.entry(p.sha).or_insert_with(|| check_state(&p.status));
    }
    Ok(states)
}
