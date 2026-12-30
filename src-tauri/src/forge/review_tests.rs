//! Reviewing, merging, the inbox and CI, against a small server that answers like the real ones.

use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    sync::{Arc, Mutex},
};

use serde_json::{json, Value};
use tauri::async_runtime::block_on;

use super::*;

const SHA: &str = "1111111111111111111111111111111111111111";

type Log = Arc<Mutex<Vec<(String, Value)>>>;

struct Server {
    url: String,
    log: Log,
}

impl Server {
    /// Each route is the beginning of a request line; the first that fits answers. Anything else
    /// is a 404, as it is for a missing permission on GitHub.
    fn new(routes: Vec<(&'static str, u16, Value)>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let log = Log::default();
        let seen = log.clone();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let line = line.trim().trim_end_matches(" HTTP/1.1").to_owned();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    let Some((name, value)) = header.trim().split_once(": ") else {
                        break;
                    };
                    if name.eq_ignore_ascii_case("content-length") {
                        length = value.parse().unwrap();
                    }
                }
                let mut sent = vec![0; length];
                reader.read_exact(&mut sent).unwrap();
                let body = serde_json::from_slice(&sent).unwrap_or_default();
                seen.lock().unwrap().push((line.clone(), body));
                let (status, answer) = routes
                    .iter()
                    .find(|(route, ..)| line.starts_with(route))
                    .map_or((404, json!({"message": "Not Found"})), |(_, s, v)| {
                        (*s, v.clone())
                    });
                let answer = answer.to_string();
                let text = format!(
                    "HTTP/1.1 {status} X\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{answer}",
                    answer.len()
                );
                let _ = reader.get_mut().write_all(text.as_bytes());
            }
        });
        Self { url, log }
    }

    /// Answers `path` page by page and everything else with 404.
    fn paged(path: &'static str, pages: Vec<Value>) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut reader = BufReader::new(stream.unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let mut header = String::new();
                while reader.read_line(&mut header).unwrap() > 2 {
                    header.clear();
                }
                let page = line
                    .split("page=")
                    .last()
                    .and_then(|p| p.split(' ').next()?.parse::<usize>().ok());
                let found = page
                    .filter(|_| line.contains(path))
                    .and_then(|p| Some((p, pages.get(p - 1)?)));
                let text = match found {
                    Some((p, body)) => {
                        let body = body.to_string();
                        let link = if p < pages.len() {
                            format!("link: <http://x/?page={}>; rel=\"next\"\r\n", p + 1)
                        } else {
                            String::new()
                        };
                        format!(
                            "HTTP/1.1 200 OK\r\n{link}content-length: {}\r\nconnection: close\r\n\r\n{body}",
                            body.len()
                        )
                    }
                    None => "HTTP/1.1 404 X\r\ncontent-length: 2\r\nconnection: close\r\n\r\n{}".to_owned(),
                };
                let _ = reader.get_mut().write_all(text.as_bytes());
            }
        });
        Self {
            url,
            log: Log::default(),
        }
    }

    fn github(&self) -> Forge {
        Forge::new(ForgeKind::Github, &self.url, "tok".into())
    }

    fn gitlab(&self) -> Forge {
        Forge::new(ForgeKind::Gitlab, &self.url, "tok".into())
    }

    fn lines(&self) -> Vec<String> {
        self.log.lock().unwrap().iter().map(|l| l.0.clone()).collect()
    }

    /// The body of the first request that starts with `route`.
    fn sent(&self, route: &str) -> Value {
        let log = self.log.lock().unwrap();
        let found = log.iter().find(|l| l.0.starts_with(route));
        found.unwrap_or_else(|| panic!("no {route} in {log:?}")).1.clone()
    }
}

fn kind<T: std::fmt::Debug>(r: Result<T>) -> Kind {
    r.unwrap_err().kind
}

fn gh_pull() -> Value {
    json!({
        "number": 5, "title": "T", "body": "text", "state": "open", "draft": false, "merged_at": null,
        "user": {"id": 1, "login": "ayse"},
        "head": {"ref": "özellik/a#1", "sha": SHA, "repo": {"full_name": "Ekip/Proje", "default_branch": "main"}},
        "base": {"ref": "main", "sha": "b", "repo": {"full_name": "Ekip/Proje", "default_branch": "main"}},
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-02T00:00:00Z", "html_url": "u",
        "labels": [{"name": "bug", "color": "ff0000"}], "assignees": [{"id": 2, "login": "veli"}],
        "milestone": {"number": 3, "title": "Ocak"},
        "requested_reviewers": [{"id": 4, "login": "deniz"}], "requested_teams": [{"name": "Çekirdek"}],
        "mergeable": true, "mergeable_state": "clean"
    })
}

fn gh_repo() -> Value {
    json!({"allow_merge_commit": true, "allow_squash_merge": true, "allow_rebase_merge": false})
}

fn gh_review(id: u64, login: &str, state: &str, body: &str) -> Value {
    json!({"id": id, "user": {"login": login}, "body": body, "state": state, "submitted_at": format!("2026-01-0{id}T00:00:00Z")})
}

#[test]
fn github_pull_with_reviews() {
    let s = Server::new(vec![
        (
            "GET /api/v3/repos/ekip/proje/pulls/5/reviews",
            200,
            json!([
                gh_review(1, "can", "APPROVED", ""),
                gh_review(2, "can", "COMMENTED", "bir soru"),
                gh_review(3, "ece", "APPROVED", ""),
                gh_review(4, "ece", "CHANGES_REQUESTED", "şurası"),
                gh_review(5, "fatma", "APPROVED", ""),
                gh_review(6, "fatma", "DISMISSED", ""),
                gh_review(7, "deniz", "APPROVED", ""),
                gh_review(8, "ayse", "COMMENTED", "kendi yanıtı"),
                {"id": 9, "user": {"login": "x"}, "body": "", "state": "PENDING"}
            ]),
        ),
        ("GET /api/v3/repos/ekip/proje/pulls/5", 200, gh_pull()),
        ("GET /api/v3/repos/ekip/proje", 200, gh_repo()),
    ]);
    let p = block_on(s.github().pull("ekip/proje", 5)).unwrap();
    let who: Vec<_> = p.reviewers.iter().map(|r| (r.login.as_str(), r.state)).collect();
    assert_eq!(
        who,
        [
            ("can", ReviewState::Approved),
            ("ece", ReviewState::Changes),
            ("fatma", ReviewState::Commented),
            // Asked again after an approval: the old one no longer says anything.
            ("deniz", ReviewState::Requested),
            ("Çekirdek", ReviewState::Requested),
        ]
    );
    assert_eq!(p.methods, [MergeMethod::Merge, MergeMethod::Squash]);
    assert_eq!((p.merge, p.can_delete_source), (MergeState::Ready, true));
    assert_eq!(p.milestone.unwrap().id, 3);
    assert_eq!(p.refs.head, SHA);
    // What the interface gets has the fields of the list at the top.
    let p = block_on(s.github().pull("ekip/proje", 5)).unwrap();
    assert_eq!(serde_json::to_value(p).unwrap()["headSha"], SHA);
}

#[test]
fn github_merge_states() {
    let state = |mergeable: Value, name: &str, fork: bool| {
        let mut pull = gh_pull();
        pull["mergeable"] = mergeable;
        pull["mergeable_state"] = json!(name);
        if fork {
            pull["head"]["repo"] = Value::Null;
        }
        let s = Server::new(vec![
            ("GET /api/v3/repos/a/b/pulls/5/reviews", 200, json!([])),
            ("GET /api/v3/repos/a/b/pulls/5", 200, pull),
            // Without permission to merge, the settings are missing.
            ("GET /api/v3/repos/a/b", 200, json!({"name": "b"})),
        ]);
        let p = block_on(s.github().pull("a/b", 5)).unwrap();
        assert!(p.methods.is_empty());
        assert!(!p.can_delete_source, "another project's branch");
        p.merge
    };
    assert_eq!(state(json!(true), "clean", false), MergeState::Ready);
    assert_eq!(state(json!(true), "unstable", true), MergeState::Ready);
    assert_eq!(state(json!(null), "unknown", false), MergeState::Checking);
    assert_eq!(state(json!(false), "dirty", false), MergeState::Conflicts);
    assert_eq!(state(json!(true), "blocked", false), MergeState::Blocked);
    assert_eq!(state(json!(true), "behind", false), MergeState::Behind);
    assert_eq!(state(json!(true), "draft", false), MergeState::Draft);
}

#[test]
fn github_merges_the_version_that_was_seen() {
    let routes_with = |merge: u16, delete: u16, why: &str| {
        Server::new(vec![
            ("GET /api/v3/repos/ekip/proje/pulls/5/reviews", 200, json!([])),
            ("GET /api/v3/repos/ekip/proje/pulls/5", 200, gh_pull()),
            ("GET /api/v3/repos/ekip/proje", 200, gh_repo()),
            (
                "PUT /api/v3/repos/ekip/proje/pulls/5/merge",
                merge,
                json!({"message": "why"}),
            ),
            (
                "DELETE /api/v3/repos/ekip/proje/git/refs/heads/%C3%B6zellik/a%231",
                delete,
                json!({"message": why}),
            ),
        ])
    };
    let routes = |merge, delete| routes_with(merge, delete, "Cannot delete this branch");
    let merge = |s: &Server, delete| {
        block_on(
            s.github()
                .merge("ekip/proje", 5, MergeMethod::Squash, SHA, delete),
        )
    };
    let s = routes(200, 200);
    assert!(merge(&s, true).unwrap().source_deleted);
    assert_eq!(s.sent("PUT"), json!({"merge_method": "squash", "sha": SHA}));
    assert!(s.lines().iter().any(|l| l.starts_with("DELETE")));

    let s = routes(200, 200);
    merge(&s, false).unwrap();
    assert!(!s.lines().iter().any(|l| l.starts_with("DELETE")));

    // The merge itself worked, so this is not an error.
    assert!(!merge(&routes(200, 403), true).unwrap().source_deleted);
    // The project deletes merged branches by itself.
    let gone = routes_with(200, 422, "Reference does not exist");
    assert!(merge(&gone, true).unwrap().source_deleted);
    // A rule protects the branch, so it is still there.
    assert!(!merge(&routes(200, 422), true).unwrap().source_deleted);

    for (status, expected) in [
        (409, Kind::HeadMoved),
        (405, Kind::Refused),
        (403, Kind::Forbidden),
    ] {
        let s = routes(status, 200);
        let e = merge(&s, true).unwrap_err();
        assert_eq!(e.kind, expected);
        assert!(e.message.ends_with("why"));
        assert!(!s.lines().iter().any(|l| l.starts_with("DELETE")), "{status}");
    }
}

#[test]
fn github_never_deletes_the_main_branch() {
    let mut pull = gh_pull();
    pull["head"]["ref"] = json!("main");
    let s = Server::new(vec![
        ("GET /api/v3/repos/ekip/proje/pulls/5/reviews", 200, json!([])),
        ("GET /api/v3/repos/ekip/proje/pulls/5", 200, pull),
        ("GET /api/v3/repos/ekip/proje", 200, gh_repo()),
        ("PUT ", 200, json!({})),
        ("DELETE ", 200, json!({})),
    ]);
    let merged = block_on(s.github().merge("ekip/proje", 5, MergeMethod::Merge, SHA, true)).unwrap();
    assert!(!merged.source_deleted);
    assert!(!s.lines().iter().any(|l| l.starts_with("DELETE")));
}

#[test]
fn github_reviews_and_comments_on_lines() {
    let s = Server::new(vec![
        ("POST ", 200, json!({})),
        ("GET /api/v3/repos/a/b/pulls/5", 200, gh_pull()),
    ]);
    let f = s.github();
    block_on(f.review("a/b", 5, Verdict::Changes, "lütfen", SHA)).unwrap();
    assert_eq!(
        s.sent("POST /api/v3/repos/a/b/pulls/5/reviews"),
        json!({"event": "REQUEST_CHANGES", "body": "lütfen", "commit_id": SHA})
    );
    assert_eq!(
        kind(block_on(f.review("a/b", 5, Verdict::Withdraw, "", SHA))),
        Kind::Invalid
    );
    let place = |old_line, new_line| Place {
        refs: DiffRefs {
            base: "b".into(),
            start: "b".into(),
            head: SHA.into(),
        },
        path: "a.txt".into(),
        old_path: None,
        old_line,
        new_line,
    };
    for (old, new, line, side) in [
        (Some(4), None, 4, "LEFT"),
        (None, Some(6), 6, "RIGHT"),
        (Some(4), Some(6), 6, "RIGHT"),
    ] {
        s.log.lock().unwrap().clear();
        block_on(f.add_note("a/b", 5, "x", Some(&place(old, new)))).unwrap();
        assert_eq!(
            s.sent("POST /api/v3/repos/a/b/pulls/5/comments"),
            json!({"body": "x", "commit_id": SHA, "path": "a.txt", "line": line, "side": side})
        );
    }
    block_on(f.add_note("a/b", 5, "genel", None)).unwrap();
    assert_eq!(
        s.sent("POST /api/v3/repos/a/b/issues/5/comments"),
        json!({"body": "genel"})
    );
}

#[test]
fn github_own_pull_cannot_be_approved() {
    let s = Server::new(vec![
        (
            "POST ",
            422,
            json!({"message": "Unprocessable Entity", "errors": ["Can not approve your own pull request"]}),
        ),
        ("GET /api/v3/repos/a/b/pulls/5", 200, gh_pull()),
    ]);
    let e = block_on(s.github().review("a/b", 5, Verdict::Approve, "", SHA)).unwrap_err();
    assert_eq!(e.kind, Kind::Refused);
    assert!(e.message.contains("approve your own"), "{}", e.message);
    // The author pushed after the page was opened. GitHub would take the approval anyway.
    s.log.lock().unwrap().clear();
    let old = "2222222222222222222222222222222222222222";
    let e = block_on(s.github().review("a/b", 5, Verdict::Approve, "", old)).unwrap_err();
    assert_eq!(e.kind, Kind::HeadMoved);
    assert!(!s.lines().iter().any(|l| l.starts_with("POST")));
}

#[test]
fn github_conversation_in_order() {
    let user = json!({"login": "ayse"});
    let s = Server::new(vec![
        (
            "GET /api/v3/repos/a/b/issues/5/comments",
            200,
            json!([{"id": 1, "body": "ikinci", "user": user, "created_at": "2026-01-02T00:00:00Z"}]),
        ),
        (
            "GET /api/v3/repos/a/b/pulls/5/reviews",
            200,
            json!([
                gh_review(1, "can", "COMMENTED", ""),
                gh_review(4, "can", "APPROVED", ""),
                {"id": 7, "user": null, "body": "taslak", "state": "PENDING"}
            ]),
        ),
        (
            "GET /api/v3/repos/a/b/pulls/5/comments",
            200,
            // The line is gone in a newer version, and its old number would point at something else.
            json!([{"id": 1, "body": "satır", "user": null, "created_at": "2026-01-03T00:00:00Z", "path": "x.rs", "line": null, "original_line": 9, "side": "LEFT"}]),
        ),
    ]);
    let notes = block_on(s.github().notes("a/b", 5)).unwrap();
    let short: Vec<_> = notes
        .iter()
        .map(|n| (n.id.as_str(), n.author.as_str(), n.review, n.line))
        .collect();
    assert_eq!(
        short,
        [
            ("comment-1", "ayse", None, None),
            ("line-1", "ghost", None, None),
            ("review-4", "can", Some(ReviewState::Approved), None),
        ]
    );
}

fn gh_item(number: u64, pull: bool, project: &str) -> Value {
    let mut item = json!({
        "number": number, "title": "T", "body": null, "state": "open", "user": {"login": "a"}, "labels": [],
        "comments": 0, "created_at": "c", "updated_at": "u", "html_url": "h", "draft": pull,
        "repository_url": format!("https://api.github.com/repos/{project}")
    });
    if pull {
        item["pull_request"] = json!({});
    }
    item
}

#[test]
fn github_inbox_joins_assigned_and_reviews() {
    let s = Server::new(vec![
        (
            "GET /api/v3/issues?filter=assigned&state=open",
            200,
            json!([gh_item(1, false, "a/b"), gh_item(2, true, "a/b")]),
        ),
        (
            "GET /api/v3/issues?filter=created",
            200,
            json!([gh_item(9, false, "x/y")]),
        ),
        (
            "GET /api/v3/search/issues?q=is%3Aopen+is%3Apr+review-requested%3A%40me",
            200,
            json!({"items": [gh_item(2, true, "a/b"), gh_item(2, true, "c/d")]}),
        ),
    ]);
    let items = block_on(s.github().inbox("ben", InboxView::ForMe)).unwrap();
    let short: Vec<_> = items
        .iter()
        .map(|i| (i.project.as_str(), i.number, i.pull, i.review))
        .collect();
    assert_eq!(
        short,
        [
            ("a/b", 1, false, false),
            ("a/b", 2, true, true),
            ("c/d", 2, true, true)
        ]
    );
    let created = block_on(s.github().inbox("ben", InboxView::Created)).unwrap();
    assert_eq!((created.len(), created[0].project.as_str()), (1, "x/y"));
}

#[test]
fn github_edits_labels_people_and_milestone() {
    let mut answer = gh_item(7, false, "a/b");
    answer["labels"] = json!([{"name": "bug", "color": "00ff00"}]);
    // Someone has added "acil" since the page was opened.
    let mut now = answer.clone();
    now["labels"] = json!([{"name": "acil", "color": null}, {"name": "eski", "color": null}]);
    now["assignees"] = json!([{"id": 9, "login": "ali"}]);
    let s = Server::new(vec![
        ("PATCH /api/v3/repos/a/b/issues/7", 200, answer),
        ("GET /api/v3/repos/a/b/issues/7", 200, now),
    ]);
    let edit = |edit: Edit| {
        s.log.lock().unwrap().clear();
        let edited = block_on(s.github().edit("a/b", 7, true, &edit)).unwrap();
        (edited, s.sent("PATCH"))
    };
    let (edited, sent) = edit(Edit {
        labels: Some(Difference {
            add: vec!["bug".into(), "iki kelime".into()],
            remove: vec!["eski".into()],
        }),
        ..Edit::default()
    });
    assert_eq!(sent, json!({"labels": ["acil", "bug", "iki kelime"]}));
    // The answer counts, not what was asked for.
    assert_eq!(
        (edited.labels.len(), edited.labels[0].color.as_str()),
        (1, "#00ff00")
    );
    let person = Person {
        id: 3,
        login: "ece".into(),
    };
    let (_, sent) = edit(Edit {
        assignees: Some(Difference {
            add: vec![person],
            remove: vec![],
        }),
        milestone: Some(0),
        ..Edit::default()
    });
    assert_eq!(sent, json!({"assignees": ["ali", "ece"], "milestone": null}));
}

#[test]
fn github_checks_with_either_kind_of_token() {
    let run = |name: &str, status: &str, end: Value| json!({"name": name, "status": status, "conclusion": end, "html_url": "u"});
    let statuses = json!({"statuses": [{"context": "jenkins", "state": "error", "target_url": null}]});
    let s = Server::new(vec![
        (
            "GET /api/v3/repos/a/b/commits/1111111111111111111111111111111111111111/check-runs",
            200,
            json!({"check_runs": [
                run("test", "completed", json!("success")), run("lint", "in_progress", json!(null)),
                run("isteğe bağlı", "completed", json!("neutral")), run("süre", "completed", json!("timed_out"))
            ]}),
        ),
        (
            "GET /api/v3/repos/a/b/commits/1111111111111111111111111111111111111111/status",
            200,
            statuses,
        ),
    ]);
    let checks = block_on(s.github().checks("a/b", SHA)).unwrap();
    let states: Vec<_> = checks.iter().map(|c| c.state).collect();
    use CheckState::*;
    assert_eq!(states, [Success, Pending, Skipped, Failure, Failure]);
    assert_eq!(checks[4].name, "jenkins");

    // A fine-grained token may not read check runs.
    let flow = |id: u64, end: &str| json!({"name": format!("akış {id}"), "status": "completed", "conclusion": end, "workflow_id": id, "head_sha": SHA});
    let runs = json!({"workflow_runs": [flow(1, "success"), flow(1, "failure"), flow(2, "success")]});
    let s = Server::new(vec![(
        "GET /api/v3/repos/a/b/actions/runs?head_sha=1111111111111111111111111111111111111111&per_page=100",
        200,
        runs,
    )]);
    let checks = block_on(s.github().checks("a/b", SHA)).unwrap();
    let states: Vec<_> = checks.iter().map(|c| c.state).collect();
    assert_eq!(states, [Success, Success], "a re-run replaces the failure");

    // One workflow for a push and for the request: both count.
    let flow = |event: &str, end: &str| json!({"name": "CI", "status": "completed", "conclusion": end, "workflow_id": 1, "head_sha": SHA, "event": event});
    let runs = json!({"workflow_runs": [flow("push", "success"), flow("pull_request", "failure")]});
    let s = Server::new(vec![("GET /api/v3/repos/a/b/actions/runs", 200, runs)]);
    let checks = block_on(s.github().checks("a/b", SHA)).unwrap();
    assert_eq!(checks.len(), 2);
    let recent = block_on(s.github().recent_checks("a/b")).unwrap();
    assert_eq!(recent[SHA], Failure);

    // Not allowed to see anything is an error, not "no checks".
    assert_eq!(
        kind(block_on(Server::new(vec![]).github().checks("a/b", SHA))),
        Kind::NotFound
    );
    assert_eq!(
        kind(block_on(s.github().checks("a/b", "../../user"))),
        Kind::Invalid
    );
}

#[test]
fn github_recent_checks_take_the_worst_of_each_commit() {
    let flow = |sha: &str, id: u64, end: &str| json!({"name": "x", "status": "completed", "conclusion": end, "workflow_id": id, "head_sha": sha});
    let s = Server::new(vec![(
        "GET /api/v3/repos/a/b/actions/runs",
        200,
        json!({"workflow_runs": [
            flow("a", 1, "success"), flow("a", 2, "failure"), flow("b", 1, "success"), flow("b", 1, "failure"),
            flow("c", 1, "skipped")
        ]}),
    )]);
    let found = block_on(s.github().recent_checks("a/b")).unwrap();
    assert_eq!(found["a"], CheckState::Failure);
    assert_eq!(found["b"], CheckState::Success);
    assert_eq!(found["c"], CheckState::Skipped);
}

fn gl_request() -> Value {
    json!({
        "iid": 5, "title": "T", "description": null, "state": "opened", "draft": false,
        "author": {"id": 1, "username": "ayse"}, "source_branch": "a", "target_branch": "main", "sha": SHA,
        "created_at": "2026-01-01T00:00:00Z", "updated_at": "2026-01-01T00:00:00Z", "web_url": "u",
        "labels": ["bug", "yok"], "assignees": [], "reviewers": [{"id": 2, "username": "can"}, {"id": 3, "username": "ece"}],
        "milestone": {"id": 77, "iid": 1, "title": "Ocak"}, "source_project_id": 9, "target_project_id": 9,
        "detailed_merge_status": "mergeable", "merge_status": "can_be_merged", "user": {"can_merge": true},
        "head_pipeline": {"project_id": 89, "sha": "fork", "status": "failed", "web_url": "u"},
        "diff_refs": {"base_sha": "b", "start_sha": "s", "head_sha": SHA}
    })
}

#[test]
fn gitlab_merge_request() {
    let s = Server::new(vec![
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/5/approvals",
            200,
            json!({"approved_by": [{"user": {"id": 2, "username": "can"}}]}),
        ),
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/5/reviewers",
            200,
            json!([
                {"user": {"id": 2, "username": "can"}, "state": "approved"},
                {"user": {"id": 3, "username": "ece"}, "state": "unreviewed"},
                {"user": {"id": 4, "username": "ali"}, "state": "requested_changes"}
            ]),
        ),
        ("GET /api/v4/projects/g%2Fp/merge_requests/5", 200, gl_request()),
        (
            "GET /api/v4/projects/g%2Fp/labels",
            200,
            json!([{"name": "bug", "color": "#ff0000"}]),
        ),
        (
            "GET /api/v4/projects/g%2Fp",
            200,
            json!({"default_branch": "main", "squash_option": "default_on"}),
        ),
    ]);
    let p = block_on(s.gitlab().pull("g/p", 5)).unwrap();
    let who: Vec<_> = p.reviewers.iter().map(|r| (r.login.as_str(), r.state)).collect();
    assert_eq!(
        who,
        [
            ("can", ReviewState::Approved),
            ("ece", ReviewState::Requested),
            ("ali", ReviewState::Changes)
        ]
    );
    let colours: Vec<_> = p.labels.iter().map(|l| l.color.as_str()).collect();
    assert_eq!(colours, ["#ff0000", "#888888"]);
    assert_eq!(p.methods, [MergeMethod::Squash, MergeMethod::Merge]);
    assert_eq!((p.merge, p.can_delete_source), (MergeState::Ready, true));
    assert_eq!((p.refs.start.as_str(), p.milestone.unwrap().id), ("s", 77));
    // The fork ran the pipeline.
    assert_eq!((p.ci.project.as_str(), p.ci.sha.as_str()), ("89", "fork"));
    assert_eq!(p.ci.result.unwrap().state, CheckState::Failure);
}

#[test]
fn gitlab_works_with_old_servers_and_few_rights() {
    let mut request = gl_request();
    let fields = request.as_object_mut().unwrap();
    fields.remove("detailed_merge_status");
    fields.remove("head_pipeline");
    fields["merge_status"] = json!("cannot_be_merged");
    fields["user"] = json!({"can_merge": false});
    fields["source_project_id"] = json!(8);
    fields["labels"] = json!([]);
    let change = |diff: &str, extra: Value| {
        let mut c = json!({"old_path": "a", "new_path": "b", "diff": diff, "renamed_file": false});
        c.as_object_mut()
            .unwrap()
            .extend(extra.as_object().unwrap().clone());
        c
    };
    let s = Server::new(vec![
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/5/approvals",
            403,
            json!({}),
        ),
        // No /diffs here.
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/5/diffs",
            404,
            json!({}),
        ),
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/5/changes",
            200,
            json!({"changes": [
                change("@@ -1 +1,2 @@\n-x\n+y\n+z\n", json!({"renamed_file": true})),
                change("", json!({"too_large": true})),
                change("Binary files differ\n", json!({}))
            ]}),
        ),
        ("GET /api/v4/projects/g%2Fp/merge_requests/5", 200, request),
        ("GET /api/v4/projects/g%2Fp", 200, json!({"default_branch": null})),
    ]);
    let p = block_on(s.gitlab().pull("g/p", 5)).unwrap();
    assert_eq!(
        (p.merge, p.methods.len(), p.can_delete_source),
        (MergeState::Conflicts, 0, false)
    );
    let files = block_on(s.gitlab().pull_files("g/p", 5)).unwrap();
    assert_eq!((files[0].added, files[0].removed), (2, 1));
    assert_eq!(files[0].old_path.as_deref(), Some("a"));
    assert!(files[1].patch.is_none() && files[2].patch.is_none());
    assert!(files[1].too_large && !files[2].too_large);
    assert_eq!((p.ci.project.as_str(), p.ci.sha.as_str()), ("g/p", SHA));
    assert_eq!(files[2].old_path, None);
}

#[test]
fn gitlab_merges_and_approves() {
    let s = Server::new(vec![("PUT ", 200, json!({})), ("POST ", 200, json!({}))]);
    let f = s.gitlab();
    block_on(f.merge("g/p", 5, MergeMethod::Squash, SHA, true)).unwrap();
    assert_eq!(
        s.sent("PUT /api/v4/projects/g%2Fp/merge_requests/5/merge"),
        json!({"sha": SHA, "squash": true, "should_remove_source_branch": true})
    );
    block_on(f.review("g/p", 5, Verdict::Approve, "güzel", SHA)).unwrap();
    assert_eq!(
        s.sent("POST /api/v4/projects/g%2Fp/merge_requests/5/approve"),
        json!({"sha": SHA})
    );
    assert_eq!(
        s.sent("POST /api/v4/projects/g%2Fp/merge_requests/5/notes"),
        json!({"body": "güzel"})
    );
    let place = Place {
        refs: DiffRefs {
            base: "b".into(),
            start: "s".into(),
            head: "h".into(),
        },
        path: "yeni".into(),
        old_path: Some("eski".into()),
        old_line: Some(3),
        new_line: None,
    };
    block_on(f.add_note("g/p", 5, "x", Some(&place))).unwrap();
    assert_eq!(
        s.sent("POST /api/v4/projects/g%2Fp/merge_requests/5/discussions"),
        json!({"body": "x", "position": {
            "position_type": "text", "base_sha": "b", "start_sha": "s", "head_sha": "h",
            "new_path": "yeni", "old_path": "eski", "old_line": 3
        }})
    );
    // 401 here means "you may not merge", and the token must not be blamed.
    for (status, expected) in [
        (401, Kind::Forbidden),
        (406, Kind::Refused),
        (409, Kind::HeadMoved),
    ] {
        let s = Server::new(vec![("PUT ", status, json!({"message": "x"}))]);
        let e = block_on(s.gitlab().merge("g/p", 5, MergeMethod::Merge, SHA, false));
        assert_eq!(kind(e), expected);
    }
}

#[test]
fn gitlab_edits() {
    let s = Server::new(vec![
        ("GET /api/v4/projects/g%2Fp/labels", 500, json!({})),
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/7",
            200,
            json!({"assignees": [{"id": 3, "username": "ece"}]}),
        ),
        (
            "PUT ",
            200,
            json!({"labels": ["a"], "assignees": [{"id": 3, "username": "ece"}], "milestone": null}),
        ),
    ]);
    let edit = |pull, edit: Edit| block_on(s.gitlab().edit("g/p", 7, pull, &edit)).unwrap();
    let edited = edit(
        true,
        Edit {
            labels: Some(Difference {
                add: vec!["a".into(), "b".into()],
                remove: vec!["c".into()],
            }),
            assignees: Some(Difference {
                add: vec![],
                remove: vec![Person {
                    id: 3,
                    login: "ece".into(),
                }],
            }),
            milestone: Some(0),
        },
    );
    assert_eq!(edited.labels[0].color, "#888888", "colours are a nicety");
    assert_eq!(
        s.sent("PUT /api/v4/projects/g%2Fp/merge_requests/7"),
        json!({"add_labels": "a,b", "remove_labels": "c", "assignee_ids": [0], "milestone_id": 0})
    );
    edit(false, Edit::default());
    assert_eq!(s.sent("PUT /api/v4/projects/g%2Fp/issues/7"), json!({}));
}

fn gl_item(iid: u64, reference: &str) -> Value {
    json!({"iid": iid, "title": "T", "author": {"username": "a"}, "labels": [], "updated_at": "u", "web_url": "w", "references": {"full": reference}})
}

#[test]
fn gitlab_inbox_and_project_items() {
    let s = Server::new(vec![
        (
            "GET /api/v4/issues?scope=assigned_to_me&state=opened",
            200,
            json!([gl_item(1, "g/alt/p#1")]),
        ),
        (
            "GET /api/v4/merge_requests?scope=assigned_to_me",
            200,
            json!([gl_item(1, "g/alt/p!1")]),
        ),
        (
            "GET /api/v4/merge_requests?scope=all&reviewer_username=ben",
            200,
            json!([gl_item(1, "g/alt/p!1"), gl_item(2, "x/y!2")]),
        ),
        (
            "GET /api/v4/projects/g%2Fp/merge_requests",
            200,
            json!([gl_item(4, "g/p!4")]),
        ),
        ("GET /api/v4/projects/g%2Fp/issues", 403, json!({})),
    ]);
    let items = block_on(s.gitlab().inbox("ben", InboxView::ForMe)).unwrap();
    let short: Vec<_> = items
        .iter()
        .map(|i| (i.project.as_str(), i.number, i.pull, i.review))
        .collect();
    assert_eq!(
        short,
        [
            ("g/alt/p", 1, false, false),
            ("g/alt/p", 1, true, true),
            ("x/y", 2, true, true)
        ]
    );
    // Issues are turned off in this project.
    assert_eq!(block_on(s.gitlab().open_items("g/p")).unwrap().len(), 1);
    assert_eq!(kind(block_on(s.gitlab().open_items("yok/yok"))), Kind::NotFound);
}

#[test]
fn gitlab_notes_and_checks() {
    let note = |id: u64, system: bool, body: &str| json!({"id": id, "body": body, "system": system, "author": {"username": "a"}, "created_at": format!("2026-01-0{id}")});
    let mut line = note(3, false, "satır");
    line["position"] = json!({"new_path": "x", "new_line": null, "old_line": 8});
    let s = Server::new(vec![
        (
            "GET /api/v4/projects/g%2Fp/merge_requests/5/notes",
            200,
            json!([
                line,
                note(1, true, "added 1 commit"),
                note(2, true, "approved this merge request")
            ]),
        ),
        (
            "GET /api/v4/projects/g%2Fp/repository/commits/1111111111111111111111111111111111111111/statuses",
            200,
            json!([
                {"name": "test", "status": "success"}, {"name": "lint", "status": "failed", "allow_failure": true},
                {"name": "derle", "status": "running", "target_url": "u"}
            ]),
        ),
        (
            "GET /api/v4/projects/g%2Fp/pipelines",
            200,
            json!([{"sha": "a", "status": "success"}, {"sha": "a", "status": "failed"}, {"sha": "b", "status": "canceled"}]),
        ),
    ]);
    let notes = block_on(s.gitlab().notes("g/p", 5)).unwrap();
    let short: Vec<_> = notes
        .iter()
        .map(|n| (n.review, n.body.as_str(), n.line))
        .collect();
    assert_eq!(
        short,
        [(Some(ReviewState::Approved), "", None), (None, "satır", Some(8))]
    );
    let checks = block_on(s.gitlab().checks("g/p", SHA)).unwrap();
    let states: Vec<_> = checks.iter().map(|c| c.state).collect();
    assert_eq!(
        states,
        [CheckState::Success, CheckState::Skipped, CheckState::Pending]
    );
    let recent = block_on(s.gitlab().recent_checks("g/p")).unwrap();
    assert_eq!(
        (recent["a"], recent["b"]),
        (CheckState::Success, CheckState::Failure)
    );
}

#[test]
fn gitlab_shows_merged_and_closed_together() {
    let request = |iid: u64, state: &str, day: u32| {
        let mut m = gl_request();
        m["iid"] = json!(iid);
        m["state"] = json!(state);
        m["updated_at"] = json!(format!("2026-01-0{day}T00:00:00Z"));
        m
    };
    let s = Server::new(vec![
        (
            "GET /api/v4/projects/g%2Fp/merge_requests?state=merged",
            200,
            json!([request(1, "merged", 3), request(2, "merged", 1)]),
        ),
        (
            "GET /api/v4/projects/g%2Fp/merge_requests?state=closed",
            200,
            json!([request(3, "closed", 2)]),
        ),
    ]);
    let page = block_on(s.gitlab().pulls("g/p", StateFilter::Closed, 1)).unwrap();
    let short: Vec<_> = page.items.iter().map(|p| (p.number, &p.state)).collect();
    assert_eq!(
        short,
        [
            (1, &PullState::Merged),
            (3, &PullState::Closed),
            (2, &PullState::Merged)
        ]
    );
}

#[test]
fn github_reads_all_pages_of_checks() {
    // The answer names a next page until page 2 was asked for.
    let run = |name: &str, end: &str| json!({"name": name, "status": "completed", "conclusion": end});
    let s = Server::paged(
        "/check-runs",
        vec![
            json!({"check_runs": [run("ilk", "success")]}),
            json!({"check_runs": [run("son", "failure")]}),
        ],
    );
    let checks = block_on(s.github().checks("a/b", SHA)).unwrap();
    let names: Vec<_> = checks.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["ilk", "son"]);
    assert_eq!(checks[1].state, CheckState::Failure);
}

fn new_pull(title: &str, draft: bool) -> NewPull {
    NewPull {
        source: "özellik/a#1".into(),
        target: "main".into(),
        title: title.into(),
        body: "## Özet 🌳\n\n- [ ] \"tırnak\" & <b>x</b>\n\n```rs\nlet a = 1;\n```\n".into(),
        draft,
    }
}

/// A server under a sub-path, as some companies run it.
fn gitlab_below(s: &Server) -> Forge {
    Forge::new(ForgeKind::Gitlab, &format!("{}/gitlab", s.url), "tok".into())
}

#[test]
fn github_opens_a_pull_request() {
    // The title is sent as it is, because there is a field for drafts.
    for (title, draft) in [("Çığ düzeltmesi", false), ("Çığ", true), ("Draft: Çığ", true)] {
        let mut answer = gh_pull();
        answer["draft"] = json!(draft);
        answer["body"] = Value::Null;
        let s = Server::new(vec![("POST /api/v3/repos/ekip/proje/pulls", 201, answer)]);
        let new = new_pull(title, draft);
        let pull = block_on(s.github().create_pull("ekip/proje", &new)).unwrap();
        assert_eq!(s.lines(), ["POST /api/v3/repos/ekip/proje/pulls"]);
        assert_eq!(
            s.sent("POST"),
            json!({"head": "özellik/a#1", "base": "main", "title": title, "body": new.body, "draft": draft})
        );
        assert_eq!((pull.number, pull.draft), (5, draft));
        assert_eq!((pull.head_sha.as_str(), pull.state), (SHA, PullState::Open));
    }
}

#[test]
fn github_says_why_a_pull_request_was_not_opened() {
    let custom = |why: &str| json!({"message": "Validation Failed", "errors": [{"resource": "PullRequest", "code": "custom", "message": why}], "documentation_url": "d"});
    let cases = [
        (
            422,
            custom("A pull request already exists for ekip:a."),
            Kind::Refused,
            "422 Unprocessable Entity Validation Failed\nA pull request already exists for ekip:a.",
        ),
        (
            422,
            custom("No commits between main and a"),
            Kind::Refused,
            "422 Unprocessable Entity Validation Failed\nNo commits between main and a",
        ),
        (
            422,
            json!({"message": "Draft pull requests are not supported in this repository.", "documentation_url": "d"}),
            Kind::Refused,
            "422 Unprocessable Entity Draft pull requests are not supported in this repository.",
        ),
        (
            401,
            json!({"message": "Bad credentials"}),
            Kind::Unauthorized,
            "401 Unauthorized Bad credentials",
        ),
        (
            403,
            json!({"message": "Resource not accessible by personal access token"}),
            Kind::Forbidden,
            "403 Forbidden Resource not accessible by personal access token",
        ),
        (
            404,
            json!({"message": "Not Found"}),
            Kind::NotFound,
            "404 Not Found Not Found",
        ),
    ];
    for (status, answer, kind, message) in cases {
        let s = Server::new(vec![("POST /api/v3/repos/a/b/pulls", status, answer)]);
        let e = block_on(s.github().create_pull("a/b", &new_pull("T", true))).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (kind, message));
        assert_eq!(s.lines().len(), 1, "a refusal is not tried again");
    }
}

#[test]
fn github_names_a_missing_branch_readably() {
    let answer = json!({"message": "Validation Failed", "errors": [{"resource": "PullRequest", "field": "head", "code": "invalid"}]});
    let s = Server::new(vec![("POST ", 422, answer)]);
    let e = block_on(s.github().create_pull("a/b", &new_pull("T", false))).unwrap_err();
    assert_eq!(e.kind, Kind::Refused);
    assert!(e.message.contains("head") && e.message.contains("invalid"));
    assert!(!e.message.contains(['{', '[']), "{}", e.message);
}

#[test]
fn gitlab_opens_a_merge_request() {
    for (title, draft, sent) in [
        ("Çığ düzeltmesi", false, "Çığ düzeltmesi"),
        ("Çığ düzeltmesi", true, "Draft: Çığ düzeltmesi"),
        ("Draft: Çığ", true, "Draft: Çığ"),
        ("dRAFT: Çığ", true, "dRAFT: Çığ"),
        // GitLab makes this a draft all the same.
        ("Draft: Çığ", false, "Draft: Çığ"),
        // Only the beginning counts.
        ("Drafts: Çığ", true, "Draft: Drafts: Çığ"),
        ("Çığ draft: x", true, "Draft: Çığ draft: x"),
    ] {
        let mut answer = gl_request();
        answer["title"] = json!(sent);
        answer["draft"] = json!(sent.to_lowercase().starts_with("draft:"));
        // The server works these out after it has answered.
        answer["sha"] = Value::Null;
        answer["diff_refs"] = Value::Null;
        let s = Server::new(vec![
            ("POST /gitlab/api/v4/projects/42/merge_requests", 201, answer),
            (
                "GET /gitlab/api/v4/projects/ekip%2Falt%2Fproje",
                200,
                // A fork: the request must not go to the project it was made from.
                json!({"id": 42, "default_branch": "main", "forked_from_project": {"id": 7}}),
            ),
        ]);
        let new = new_pull(title, draft);
        let pull = block_on(gitlab_below(&s).create_pull("ekip/alt/proje", &new)).unwrap();
        assert_eq!(
            s.lines(),
            [
                "GET /gitlab/api/v4/projects/ekip%2Falt%2Fproje",
                "POST /gitlab/api/v4/projects/42/merge_requests"
            ]
        );
        assert_eq!(
            s.sent("POST"),
            json!({
                "source_branch": "özellik/a#1", "target_branch": "main", "target_project_id": 42,
                "title": sent, "description": new.body
            })
        );
        assert_eq!((pull.number, pull.title.as_str()), (5, sent));
        assert_eq!(pull.draft, sent != "Çığ düzeltmesi");
        assert_eq!(pull.head_sha, "");
    }
}

#[test]
fn gitlab_says_why_a_merge_request_was_not_opened() {
    let cases = [
        (
            409,
            json!({"message": ["Another open merge request already exists for this source branch: !5"]}),
            Kind::Refused,
            "409 Conflict Another open merge request already exists for this source branch: !5",
        ),
        (
            422,
            json!({"message": ["You can't use same project/branch for source and target"]}),
            Kind::Refused,
            "422 Unprocessable Entity You can't use same project/branch for source and target",
        ),
        (
            422,
            json!({"message": ["bir", "iki"]}),
            Kind::Refused,
            "422 Unprocessable Entity bir\niki",
        ),
        (
            400,
            json!({"error": "title is missing"}),
            Kind::Refused,
            "400 Bad Request title is missing",
        ),
        (
            401,
            json!({"message": "401 Unauthorized"}),
            Kind::Unauthorized,
            "401 Unauthorized 401 Unauthorized",
        ),
        (
            403,
            json!({"message": "403 Forbidden"}),
            Kind::Forbidden,
            "403 Forbidden 403 Forbidden",
        ),
        (
            404,
            json!({"message": "404 Project Not Found"}),
            Kind::NotFound,
            "404 Not Found 404 Project Not Found",
        ),
    ];
    for (status, answer, kind, message) in cases {
        let s = Server::new(vec![
            ("POST /api/v4/projects/42/merge_requests", status, answer),
            ("GET /api/v4/projects/g%2Fp", 200, json!({"id": 42})),
        ]);
        let e = block_on(s.gitlab().create_pull("g/p", &new_pull("T", true))).unwrap_err();
        assert_eq!((e.kind, e.message.as_str()), (kind, message));
        assert_eq!(s.lines().len(), 2, "a refusal is not tried again");
    }
}

#[test]
fn gitlab_names_a_missing_branch_readably() {
    let s = Server::new(vec![
        (
            "POST ",
            400,
            json!({"message": {"source_branch": ["does not exist"], "target_branch": ["does not exist"]}}),
        ),
        ("GET /api/v4/projects/g%2Fp", 200, json!({"id": 42})),
    ]);
    let e = block_on(s.gitlab().create_pull("g/p", &new_pull("T", false))).unwrap_err();
    assert_eq!(e.kind, Kind::Refused);
    assert!(e.message.contains("source_branch") && e.message.contains("does not exist"));
    assert!(!e.message.contains(['{', '[']), "{}", e.message);
}

#[test]
fn gitlab_posts_nothing_without_the_project() {
    for (status, expected) in [
        (401, Kind::Unauthorized),
        (403, Kind::Forbidden),
        (404, Kind::NotFound),
        (500, Kind::Other),
    ] {
        let s = Server::new(vec![
            ("POST ", 201, gl_request()),
            ("GET /api/v4/projects/g%2Fp", status, json!({"message": "x"})),
        ]);
        let result = block_on(s.gitlab().create_pull("g/p", &new_pull("T", false)));
        assert_eq!(kind(result), expected);
        assert_eq!(s.lines(), ["GET /api/v4/projects/g%2Fp"]);
    }
}

#[test]
fn gitlab_opens_a_merge_request_in_a_moved_project() {
    // Reading follows the redirect of the server, so the lookup works.
    let s = Server::new(vec![
        ("POST /api/v4/projects/42/merge_requests", 201, gl_request()),
        (
            "POST /api/v4/projects/eski%2Fp/merge_requests",
            405,
            json!({"message": "Non GET methods are not allowed for moved projects"}),
        ),
        ("GET /api/v4/projects/eski%2Fp", 200, json!({"id": 42})),
    ]);
    let pull = block_on(s.gitlab().create_pull("eski/p", &new_pull("T", false))).unwrap();
    assert_eq!(pull.number, 5);
}

#[test]
fn default_branches() {
    for (answer, expected) in [
        (
            json!({"id": 1, "default_branch": "geliştirme/ana"}),
            Some("geliştirme/ana"),
        ),
        (json!({"id": 1, "default_branch": null}), None),
        // GitLab leaves it out for those who may not read the code.
        (json!({"id": 1}), None),
    ] {
        let s = Server::new(vec![
            ("GET /api/v3/repos/ekip/proje", 200, answer.clone()),
            ("GET /gitlab/api/v4/projects/ekip%2Falt%2Fproje", 200, answer),
        ]);
        let github = block_on(s.github().default_branch("ekip/proje")).unwrap();
        let gitlab = block_on(gitlab_below(&s).default_branch("ekip/alt/proje")).unwrap();
        assert_eq!((github.as_deref(), gitlab.as_deref()), (expected, expected));
        assert_eq!(
            s.lines(),
            [
                "GET /api/v3/repos/ekip/proje",
                "GET /gitlab/api/v4/projects/ekip%2Falt%2Fproje"
            ]
        );
    }
    for (status, expected) in [
        (401, Kind::Unauthorized),
        (403, Kind::Forbidden),
        (404, Kind::NotFound),
    ] {
        let s = Server::new(vec![("GET ", status, json!({"message": "x"}))]);
        assert_eq!(kind(block_on(s.github().default_branch("a/b"))), expected);
        assert_eq!(kind(block_on(s.gitlab().default_branch("g/p"))), expected);
    }
}

#[test]
fn github_tells_forks_apart() {
    let repo = |name: &str| json!({"full_name": name, "default_branch": "main"});
    for (head, base, expected) in [
        (repo("Ekip/Proje"), repo("Ekip/Proje"), false),
        (repo("ayse/Proje"), repo("Ekip/Proje"), true),
        // The fork was deleted.
        (Value::Null, repo("Ekip/Proje"), true),
        // The project was renamed, and is still asked for by its old name.
        (repo("Ekip/Yeni"), repo("Ekip/Yeni"), false),
        (repo("ayse/Proje"), repo("Ekip/Yeni"), true),
    ] {
        let mut pull = gh_pull();
        pull["head"]["repo"] = head.clone();
        pull["base"]["repo"] = base;
        let s = Server::new(vec![
            ("GET /api/v3/repos/ekip/proje/pulls/5/reviews", 200, json!([])),
            ("GET /api/v3/repos/ekip/proje/pulls/5", 200, pull),
            ("GET /api/v3/repos/ekip/proje", 200, gh_repo()),
        ]);
        let p = block_on(s.github().pull("ekip/proje", 5)).unwrap();
        assert_eq!(p.from_fork, expected, "{head}");
        assert_eq!(serde_json::to_value(p).unwrap()["fromFork"], expected);
    }
}

#[test]
fn gitlab_tells_forks_apart() {
    // Ids stay the same when a project is renamed.
    for (source, expected) in [(json!(9), false), (json!(8), true), (Value::Null, true)] {
        let mut request = gl_request();
        request["source_project_id"] = source.clone();
        let s = Server::new(vec![
            ("GET /api/v4/projects/eski%2Fad/merge_requests/5", 200, request),
            ("GET /api/v4/projects/eski%2Fad", 200, json!({"id": 9})),
        ]);
        let p = block_on(s.gitlab().pull("eski/ad", 5)).unwrap();
        assert_eq!(p.from_fork, expected, "{source}");
    }
}
