//! Everything the interface can ask for. Tokens never travel back to it.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use serde::{Deserialize, Serialize};
use tauri::{async_runtime::spawn_blocking, AppHandle, Manager, State};

use crate::{
    aside::{self, Discarded},
    branches::{self, Branch, Deleted},
    config::{self, Account, Config, ConfigLock},
    conflict::{self, Conflict, Solution},
    effort::{self, Effort},
    error::{AppError, Kind, Result},
    file,
    forge::{
        self, Check, CheckState, Choices, Comment, Edit, Edited, FileDiff, Forge, ForgeKind, InboxView,
        Issue, Item, MergeMethod, Merged, NewPull, Note, Page, Place, Pull, PullDetail, StateFilter, Verdict,
    },
    git::{self, SearchIn},
    history::{self, Outcome, Progress},
    notes::{self, Board, Ideas, NoteText, Project, Removal, Removed},
    rebase::{self, OwnCommit, Plan},
    remote::{self, Remote},
    request, secrets,
    stash::{self, Stash},
    undo, update,
    work::{self, Area},
};

fn config_path(app: &AppHandle) -> Result<PathBuf> {
    app.path()
        .app_config_dir()
        .map(|d| d.join("config.json"))
        .map_err(|e| AppError::new(Kind::Other, e.to_string()))
}

fn edit_config(app: &AppHandle, lock: &ConfigLock, edit: impl FnOnce(&mut Config)) -> Result<Config> {
    let _guard = lock.0.lock().unwrap_or_else(|e| e.into_inner());
    let path = config_path(app)?;
    let mut config = config::load(&path)?;
    edit(&mut config);
    config::save(&path, &config)?;
    Ok(config)
}

/// Git and keychain calls can be slow, so they stay off the async threads.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> Result<T> + Send + 'static) -> Result<T> {
    spawn_blocking(work)
        .await
        .map_err(|e| AppError::new(Kind::Other, e.to_string()))?
}

#[tauri::command]
pub fn get_config(app: AppHandle) -> Result<Config> {
    config::load(&config_path(&app)?)
}

/// Returns `None` if the user closes the dialog without choosing.
async fn ask_for_folder(app: &AppHandle) -> Result<Option<String>> {
    let other = |e: String| AppError::new(Kind::Other, e);
    let (send, receive) = std::sync::mpsc::channel();
    // macOS and GTK only allow dialogs to be created on the main thread.
    app.run_on_main_thread(move || {
        let dialog = rfd::AsyncFileDialog::new().pick_folder();
        tauri::async_runtime::spawn(async move {
            let _ = send.send(dialog.await);
        });
    })
    .map_err(|e| other(e.to_string()))?;
    let chosen = blocking(move || receive.recv().map_err(|e| other(e.to_string()))).await?;
    Ok(chosen.map(|f| f.path().to_string_lossy().into_owned()))
}

#[tauri::command]
pub async fn pick_folder(app: AppHandle, lock: State<'_, ConfigLock>) -> Result<Option<Config>> {
    let Some(path) = ask_for_folder(&app).await? else {
        return Ok(None);
    };
    edit_config(&app, &lock, |c| {
        if !c.folders.contains(&path) {
            c.folders.push(path);
        }
    })
    .map(Some)
}

#[tauri::command]
pub fn remove_folder(app: AppHandle, lock: State<ConfigLock>, path: String) -> Result<Config> {
    edit_config(&app, &lock, |c| c.folders.retain(|f| *f != path))
}

#[tauri::command]
pub fn set_language(app: AppHandle, lock: State<ConfigLock>, language: String) -> Result<Config> {
    edit_config(&app, &lock, |c| c.language = Some(language))
}

#[tauri::command]
pub async fn add_account(
    app: AppHandle,
    lock: State<'_, ConfigLock>,
    kind: ForgeKind,
    base_url: String,
    token: String,
) -> Result<Config> {
    let base_url = forge::normalize_base_url(&base_url)?;
    let token = token.trim().to_owned();
    // Fails here if the token or address is wrong, before anything is stored.
    let login = Forge::new(kind, &base_url, token.clone()).login().await?;
    let id = format!("{login}@{base_url}");
    let key = id.clone();
    blocking(move || secrets::save(&key, &token)).await?;
    edit_config(&app, &lock, |c| {
        c.accounts.retain(|a| a.id != id);
        c.accounts.push(Account {
            id,
            kind,
            base_url,
            login,
        });
    })
}

#[tauri::command]
pub async fn remove_account(app: AppHandle, lock: State<'_, ConfigLock>, id: String) -> Result<Config> {
    let key = id.clone();
    blocking(move || secrets::delete(&key)).await?;
    edit_config(&app, &lock, |c| c.accounts.retain(|a| a.id != id))
}

#[tauri::command]
pub async fn scan_repos(app: AppHandle) -> Result<Vec<git::Repo>> {
    let folders = get_config(app)?.folders;
    blocking(move || Ok(git::scan(&folders))).await
}

/// Which account and project the forge commands should use for a repository.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Link {
    pub account_id: String,
    pub kind: ForgeKind,
    pub project: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RepoSummary {
    #[serde(flatten)]
    git: git::Summary,
    remote: Option<Remote>,
    /// The project's page on the server.
    web_url: Option<String>,
    link: Option<Link>,
}

#[tauri::command]
pub async fn repo_summary(app: AppHandle, path: String) -> Result<RepoSummary> {
    let accounts = get_config(app)?.accounts;
    blocking(move || {
        let mut git = git::summary(Path::new(&path))?;
        // Remote URLs sometimes contain a password; only the parsed form is passed on.
        let remote = git.remote_url.take().and_then(|u| remote::parse(&u));
        let found = remote.as_ref().and_then(|r| {
            accounts
                .iter()
                .find_map(|a| Some((a, remote::project_for(r, a)?)))
        });
        let web_url = match (&found, &remote) {
            (Some((account, project)), _) => Some(format!("{}/{project}", account.base_url)),
            (None, Some(r)) => Some(format!("https://{}/{}", r.host, r.path)),
            (None, None) => None,
        };
        let link = found.map(|(account, project)| Link {
            account_id: account.id.clone(),
            kind: account.kind,
            project,
        });
        Ok(RepoSummary {
            git,
            remote,
            web_url,
            link,
        })
    })
    .await
}

#[tauri::command]
pub async fn repo_log(path: String, skip: u32, limit: u32) -> Result<Vec<git::Commit>> {
    blocking(move || git::log(Path::new(&path), skip, limit)).await
}

#[tauri::command]
pub async fn search_log(
    path: String,
    text: String,
    within: SearchIn,
    skip: usize,
    limit: usize,
) -> Result<Vec<git::Commit>> {
    blocking(move || git::search(Path::new(&path), &text, within, skip, limit)).await
}

#[tauri::command]
pub async fn commit_files(path: String, sha: String) -> Result<Vec<git::FileChange>> {
    blocking(move || git::commit_files(Path::new(&path), &sha)).await
}

#[tauri::command]
pub async fn commit_diff(
    path: String,
    sha: String,
    file: String,
    old_file: Option<String>,
) -> Result<git::Diff> {
    blocking(move || git::commit_diff(Path::new(&path), &sha, &file, old_file.as_deref())).await
}

#[tauri::command]
pub async fn fetch_repo(path: String) -> Result<()> {
    blocking(move || git::fetch(Path::new(&path))).await
}

#[tauri::command]
pub async fn repo_changes(path: String) -> Result<work::Changes> {
    blocking(move || work::changes(Path::new(&path))).await
}

#[tauri::command]
pub async fn change_diff(
    path: String,
    area: Area,
    file: String,
    old_file: Option<String>,
) -> Result<work::ChangeDiff> {
    blocking(move || work::diff(Path::new(&path), area, &file, old_file.as_deref())).await
}

#[tauri::command]
pub async fn stage(path: String, files: Vec<String>) -> Result<()> {
    blocking(move || work::stage(Path::new(&path), &files)).await
}

#[tauri::command]
pub async fn unstage(path: String, files: Vec<String>) -> Result<()> {
    blocking(move || work::unstage(Path::new(&path), &files)).await
}

#[tauri::command]
pub async fn stage_lines(
    path: String,
    area: Area,
    file: String,
    id: String,
    lines: Vec<usize>,
) -> Result<()> {
    blocking(move || work::stage_lines(Path::new(&path), area, &file, &id, &lines)).await
}

#[tauri::command]
pub async fn last_message(path: String) -> Result<String> {
    blocking(move || work::last_message(Path::new(&path))).await
}

#[tauri::command]
pub async fn commit(path: String, message: String, amend: bool) -> Result<()> {
    blocking(move || work::commit(Path::new(&path), &message, amend)).await
}

#[tauri::command]
pub async fn pull(path: String, mode: work::PullMode) -> Result<Outcome> {
    blocking(move || work::pull(Path::new(&path), mode)).await
}

#[tauri::command]
pub async fn push(path: String) -> Result<()> {
    blocking(move || work::push(Path::new(&path))).await
}

/// Before a request is made: only the branch it was meant for is pushed.
#[tauri::command]
pub async fn push_branch(path: String, branch: String) -> Result<()> {
    on_branch(path, branch, request::publish).await
}

#[tauri::command]
pub async fn discard(path: String, files: Vec<String>) -> Result<Discarded> {
    blocking(move || aside::discard(Path::new(&path), &files)).await
}

#[tauri::command]
pub async fn discard_lines(path: String, file: String, id: String, lines: Vec<usize>) -> Result<Discarded> {
    blocking(move || aside::discard_lines(Path::new(&path), &file, &id, &lines)).await
}

#[tauri::command]
pub async fn list_discarded(path: String) -> Result<Vec<Discarded>> {
    blocking(move || aside::list(Path::new(&path))).await
}

#[tauri::command]
pub async fn put_back(path: String, sha: String) -> Result<()> {
    blocking(move || aside::put_back(Path::new(&path), &sha)).await
}

#[tauri::command]
pub async fn forget_discarded(path: String, sha: String) -> Result<()> {
    blocking(move || aside::forget(Path::new(&path), &sha)).await
}

/// Runs something that moves a branch, but only if it is still the one the user saw. Another
/// program can switch at any time.
async fn on_branch<T: Send + 'static>(
    path: String,
    branch: String,
    run: impl FnOnce(&Path) -> Result<T> + Send + 'static,
) -> Result<T> {
    blocking(move || {
        let repo = Path::new(&path);
        if git::summary(repo)?.branch.as_ref() != Some(&branch) {
            return Err(AppError::new(Kind::Outdated, ""));
        }
        run(repo)
    })
    .await
}

#[tauri::command]
pub async fn undo_steps(path: String) -> Result<undo::Steps> {
    blocking(move || undo::steps(Path::new(&path))).await
}

#[tauri::command]
pub async fn undo(path: String, step: undo::Step) -> Result<Option<String>> {
    blocking(move || undo::undo(Path::new(&path), &step)).await
}

#[tauri::command]
pub async fn redo(path: String, step: undo::Step) -> Result<()> {
    blocking(move || undo::redo(Path::new(&path), &step)).await
}

#[tauri::command]
pub async fn progress(path: String) -> Result<Option<Progress>> {
    blocking(move || history::progress(Path::new(&path))).await
}

#[tauri::command]
pub async fn merge_branch(path: String, branch: String, name: String, remote: bool) -> Result<Outcome> {
    on_branch(path, branch, move |repo| history::merge(repo, &name, remote)).await
}

#[tauri::command]
pub async fn rebase_onto(path: String, branch: String, name: String, remote: bool) -> Result<Outcome> {
    on_branch(path, branch, move |repo| rebase::onto(repo, &name, remote)).await
}

#[tauri::command]
pub async fn cherry_pick(path: String, branch: String, sha: String) -> Result<Outcome> {
    on_branch(path, branch, move |repo| history::cherry_pick(repo, &sha)).await
}

#[tauri::command]
pub async fn revert(path: String, branch: String, sha: String) -> Result<Outcome> {
    on_branch(path, branch, move |repo| history::revert(repo, &sha)).await
}

#[tauri::command]
pub async fn reset(path: String, branch: String, sha: String, keep: bool) -> Result<()> {
    on_branch(path, branch, move |repo| history::reset(repo, &sha, keep)).await
}

#[tauri::command]
pub async fn abort(path: String) -> Result<()> {
    blocking(move || history::abort(Path::new(&path))).await
}

#[tauri::command]
pub async fn resume(path: String) -> Result<Outcome> {
    blocking(move || history::resume(Path::new(&path))).await
}

#[tauri::command]
pub async fn read_conflict(path: String, file: String) -> Result<Conflict> {
    blocking(move || conflict::read(Path::new(&path), &file)).await
}

#[tauri::command]
pub async fn solve_conflict(path: String, file: String, id: String, solution: Solution) -> Result<()> {
    blocking(move || conflict::solve(Path::new(&path), &file, &id, &solution)).await
}

#[tauri::command]
pub async fn own_commits(path: String) -> Result<Vec<OwnCommit>> {
    blocking(move || rebase::own_commits(Path::new(&path))).await
}

#[tauri::command]
pub async fn rewrite(path: String, plan: Vec<Plan>) -> Result<Outcome> {
    blocking(move || rebase::rewrite(Path::new(&path), &plan)).await
}

#[tauri::command]
pub async fn file_versions(path: String, file: String, skip: u32, limit: u32) -> Result<Vec<file::Version>> {
    blocking(move || file::versions(Path::new(&path), &file, skip, limit)).await
}

#[tauri::command]
pub async fn blame(path: String, file: String) -> Result<file::Blame> {
    blocking(move || file::blame(Path::new(&path), &file)).await
}

#[tauri::command]
pub async fn list_branches(path: String) -> Result<Vec<Branch>> {
    blocking(move || branches::list(Path::new(&path))).await
}

#[tauri::command]
pub async fn create_branch(path: String, name: String, start: Option<String>, stash: bool) -> Result<()> {
    blocking(move || {
        let repo = Path::new(&path);
        let go = || branches::create(repo, &name, start.as_deref(), true);
        if stash {
            branches::after_stashing(repo, go)
        } else {
            go()
        }
    })
    .await
}

#[tauri::command]
pub async fn switch_branch(path: String, name: String, remote: bool, stash: bool) -> Result<()> {
    blocking(move || {
        let repo = Path::new(&path);
        let go = || branches::switch(repo, &name, remote);
        if stash {
            branches::after_stashing(repo, go)
        } else {
            go()
        }
    })
    .await
}

#[tauri::command]
pub async fn rename_branch(path: String, name: String, new_name: String) -> Result<()> {
    blocking(move || branches::rename(Path::new(&path), &name, &new_name)).await
}

#[tauri::command]
pub async fn delete_branch(path: String, name: String, force: bool) -> Result<Deleted> {
    blocking(move || branches::delete(Path::new(&path), &name, force)).await
}

#[tauri::command]
pub async fn restore_branch(path: String, deleted: Deleted) -> Result<()> {
    blocking(move || branches::restore(Path::new(&path), &deleted)).await
}

#[tauri::command]
pub async fn list_stashes(path: String) -> Result<Vec<Stash>> {
    blocking(move || stash::list(Path::new(&path))).await
}

#[tauri::command]
pub async fn save_stash(path: String, note: String) -> Result<()> {
    blocking(move || stash::save(Path::new(&path), &note).map(drop)).await
}

#[tauri::command]
pub async fn apply_stash(path: String, sha: String, remove: bool) -> Result<()> {
    blocking(move || stash::apply(Path::new(&path), &sha, remove)).await
}

#[tauri::command]
pub async fn drop_stash(path: String, sha: String) -> Result<Stash> {
    blocking(move || stash::drop(Path::new(&path), &sha)).await
}

#[tauri::command]
pub async fn restore_stash(path: String, sha: String, message: String) -> Result<()> {
    blocking(move || stash::restore(Path::new(&path), &sha, &message)).await
}

#[tauri::command]
pub fn set_check_updates(app: AppHandle, lock: State<ConfigLock>, enabled: bool) -> Result<Config> {
    edit_config(&app, &lock, |c| c.check_updates = enabled)
}

#[tauri::command]
pub async fn newer_version() -> Result<Option<String>> {
    update::newer().await
}

fn account_of(app: AppHandle, id: &str) -> Result<Account> {
    let accounts = get_config(app)?.accounts;
    (accounts.into_iter().find(|a| a.id == id)).ok_or_else(|| AppError::new(Kind::Invalid, "unknown account"))
}

async fn open_forge(app: AppHandle, account_id: String) -> Result<(Forge, Account)> {
    let account = account_of(app, &account_id)?;
    let token = blocking(move || secrets::load(&account_id)).await?;
    Ok((Forge::new(account.kind, &account.base_url, token), account))
}

/// A project on a server, as named by a `Link`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Target {
    account_id: String,
    project: String,
}

impl Target {
    async fn open(&self, app: AppHandle) -> Result<Forge> {
        Ok(open_forge(app, self.account_id.clone()).await?.0)
    }
}

#[derive(Serialize)]
pub struct RequestStart {
    #[serde(flatten)]
    local: request::Start,
    /// Where requests usually go.
    target: Option<String>,
}

#[tauri::command]
pub async fn request_start(app: AppHandle, path: String, link: Target) -> Result<RequestStart> {
    let account = account_of(app.clone(), &link.account_id)?;
    let target = link.open(app).await?.default_branch(&link.project).await?;
    let local = blocking(move || {
        let repo = Path::new(&path);
        request::start(repo, &request::remote_of(repo, &account, &link.project)?)
    })
    .await?;
    Ok(RequestStart { local, target })
}

#[tauri::command]
pub async fn request_content(
    app: AppHandle,
    path: String,
    link: Target,
    source: String,
    target: String,
) -> Result<request::Content> {
    let account = account_of(app, &link.account_id)?;
    blocking(move || {
        let repo = Path::new(&path);
        let remote = request::remote_of(repo, &account, &link.project)?;
        request::content(repo, &remote, &source, &target)
    })
    .await
}

/// Returns the name of the local branch.
#[tauri::command]
pub async fn take_pull(
    app: AppHandle,
    path: String,
    link: Target,
    wanted: request::Wanted,
    stash: bool,
) -> Result<String> {
    let account = account_of(app, &link.account_id)?;
    blocking(move || {
        let repo = Path::new(&path);
        let remote = request::remote_of(repo, &account, &link.project)?;
        let go = || request::take(repo, &remote, account.kind, &wanted);
        if stash {
            branches::after_stashing(repo, go)
        } else {
            go()
        }
    })
    .await
}

#[tauri::command]
pub async fn create_pull(app: AppHandle, link: Target, new: NewPull) -> Result<Pull> {
    link.open(app).await?.create_pull(&link.project, &new).await
}

#[tauri::command]
pub async fn get_inbox(app: AppHandle, account_id: String, view: InboxView) -> Result<Vec<Item>> {
    let (forge, account) = open_forge(app, account_id).await?;
    forge.inbox(&account.login, view).await
}

#[tauri::command]
pub async fn list_issues(app: AppHandle, link: Target, state: StateFilter, page: u32) -> Result<Page<Issue>> {
    link.open(app).await?.issues(&link.project, state, page).await
}

#[tauri::command]
pub async fn get_issue(app: AppHandle, link: Target, number: u64) -> Result<Issue> {
    link.open(app).await?.issue(&link.project, number).await
}

#[tauri::command]
pub async fn create_issue(app: AppHandle, link: Target, title: String, body: String) -> Result<Issue> {
    link.open(app)
        .await?
        .create_issue(&link.project, &title, &body)
        .await
}

#[tauri::command]
pub async fn set_issue_state(app: AppHandle, link: Target, number: u64, open: bool) -> Result<Issue> {
    link.open(app)
        .await?
        .set_issue_open(&link.project, number, open)
        .await
}

#[tauri::command]
pub async fn list_comments(app: AppHandle, link: Target, number: u64, page: u32) -> Result<Page<Comment>> {
    link.open(app).await?.comments(&link.project, number, page).await
}

#[tauri::command]
pub async fn add_comment(app: AppHandle, link: Target, number: u64, body: String) -> Result<Comment> {
    link.open(app)
        .await?
        .add_comment(&link.project, number, &body)
        .await
}

#[tauri::command]
pub async fn get_choices(app: AppHandle, link: Target) -> Result<Choices> {
    link.open(app).await?.choices(&link.project).await
}

#[tauri::command]
pub async fn edit_item(app: AppHandle, link: Target, number: u64, pull: bool, edit: Edit) -> Result<Edited> {
    link.open(app)
        .await?
        .edit(&link.project, number, pull, &edit)
        .await
}

#[tauri::command]
pub async fn list_pulls(app: AppHandle, link: Target, state: StateFilter, page: u32) -> Result<Page<Pull>> {
    link.open(app).await?.pulls(&link.project, state, page).await
}

#[tauri::command]
pub async fn get_pull(app: AppHandle, link: Target, number: u64) -> Result<PullDetail> {
    link.open(app).await?.pull(&link.project, number).await
}

#[tauri::command]
pub async fn list_notes(app: AppHandle, link: Target, number: u64) -> Result<Vec<Note>> {
    link.open(app).await?.notes(&link.project, number).await
}

#[tauri::command]
pub async fn add_note(
    app: AppHandle,
    link: Target,
    number: u64,
    body: String,
    place: Option<Place>,
) -> Result<()> {
    link.open(app)
        .await?
        .add_note(&link.project, number, &body, place.as_ref())
        .await
}

#[tauri::command]
pub async fn pull_files(app: AppHandle, link: Target, number: u64) -> Result<Vec<FileDiff>> {
    link.open(app).await?.pull_files(&link.project, number).await
}

#[tauri::command]
pub async fn review_pull(
    app: AppHandle,
    link: Target,
    number: u64,
    verdict: Verdict,
    body: String,
    head: String,
) -> Result<()> {
    link.open(app)
        .await?
        .review(&link.project, number, verdict, &body, &head)
        .await
}

#[tauri::command]
pub async fn merge_pull(
    app: AppHandle,
    link: Target,
    number: u64,
    method: MergeMethod,
    head: String,
    delete_source: bool,
) -> Result<Merged> {
    link.open(app)
        .await?
        .merge(&link.project, number, method, &head, delete_source)
        .await
}

#[tauri::command]
pub async fn set_pull_state(app: AppHandle, link: Target, number: u64, open: bool) -> Result<()> {
    link.open(app)
        .await?
        .set_pull_open(&link.project, number, open)
        .await
}

#[tauri::command]
pub async fn list_checks(app: AppHandle, link: Target, sha: String) -> Result<Vec<Check>> {
    link.open(app).await?.checks(&link.project, &sha).await
}

#[tauri::command]
pub async fn recent_checks(app: AppHandle, link: Target) -> Result<HashMap<String, CheckState>> {
    link.open(app).await?.recent_checks(&link.project).await
}

#[tauri::command]
pub async fn open_items(app: AppHandle, link: Target) -> Result<Vec<Item>> {
    link.open(app).await?.open_items(&link.project).await
}

#[tauri::command]
pub fn open_url(url: String) -> Result<()> {
    // The address comes from a server, so it must not be able to name a file or a program.
    let url = url::Url::parse(&url).map_err(|e| AppError::new(Kind::Invalid, e.to_string()))?;
    if !matches!(url.scheme(), "http" | "https") {
        return Err(AppError::new(Kind::Invalid, "not a web address"));
    }
    Ok(open::that_detached(url.as_str())?)
}

#[tauri::command]
pub async fn pick_notes_folder(app: AppHandle, lock: State<'_, ConfigLock>) -> Result<Option<Config>> {
    let Some(path) = ask_for_folder(&app).await? else {
        return Ok(None);
    };
    edit_config(&app, &lock, |c| c.notes_folder = Some(path)).map(Some)
}

/// The files stay where they are.
#[tauri::command]
pub fn forget_notes_folder(app: AppHandle, lock: State<ConfigLock>) -> Result<Config> {
    edit_config(&app, &lock, |c| c.notes_folder = None)
}

#[tauri::command]
pub fn set_show_projects(app: AppHandle, lock: State<ConfigLock>, enabled: bool) -> Result<Config> {
    edit_config(&app, &lock, |c| c.show_projects = enabled)
}

/// Runs something in the notes folder.
async fn in_notes<T: Send + 'static>(
    app: AppHandle,
    run: impl FnOnce(&Path) -> Result<T> + Send + 'static,
) -> Result<T> {
    let folder = get_config(app)?.notes_folder;
    let folder = folder.ok_or_else(|| AppError::new(Kind::Invalid, "no notes folder"))?;
    blocking(move || run(Path::new(&folder))).await
}

#[tauri::command]
pub async fn read_board(app: AppHandle) -> Result<Board> {
    in_notes(app, notes::board).await
}

#[tauri::command]
pub async fn create_project(
    app: AppHandle,
    name: String,
    repo: Option<String>,
    status: notes::Status,
) -> Result<Project> {
    in_notes(app, move |root| {
        notes::create_project(root, &name, repo.as_deref(), status)
    })
    .await
}

#[tauri::command]
pub async fn set_project_field(
    app: AppHandle,
    id: String,
    version: String,
    field: notes::Field,
    value: String,
) -> Result<Project> {
    in_notes(app, move |root| {
        notes::set_project_field(root, &id, &version, field, &value)
    })
    .await
}

#[tauri::command]
pub async fn read_note(app: AppHandle, id: String) -> Result<NoteText> {
    in_notes(app, move |root| notes::read_note(root, &id)).await
}

/// Returns the new version.
#[tauri::command]
pub async fn save_note(app: AppHandle, id: String, version: String, text: String) -> Result<String> {
    in_notes(app, move |root| notes::save_note(root, &id, &version, &text)).await
}

/// Not async, so that drafts arrive in the order they were typed.
#[tauri::command]
pub fn hold_note(app: AppHandle, id: String, draft: Option<notes::Draft>) -> Result<()> {
    if let Some(folder) = get_config(app)?.notes_folder {
        notes::hold(Path::new(&folder), id, draft);
    }
    Ok(())
}

#[tauri::command]
pub async fn read_ideas(app: AppHandle) -> Result<Ideas> {
    in_notes(app, notes::ideas).await
}

#[tauri::command]
pub async fn add_idea(app: AppHandle, text: String, today: String) -> Result<Ideas> {
    in_notes(app, move |root| notes::add_idea(root, &text, &today)).await
}

#[tauri::command]
pub async fn remove_idea(app: AppHandle, version: String, line: usize) -> Result<Removal> {
    in_notes(app, move |root| notes::remove_idea(root, &version, line)).await
}

#[tauri::command]
pub async fn put_back_idea(app: AppHandle, version: String, removed: Removed) -> Result<Ideas> {
    in_notes(app, move |root| notes::put_back_idea(root, &version, &removed)).await
}

#[tauri::command]
pub async fn idea_to_project(app: AppHandle, version: String, line: usize, name: String) -> Result<Project> {
    in_notes(app, move |root| {
        notes::idea_to_project(root, &version, line, &name)
    })
    .await
}

#[tauri::command]
pub async fn repo_effort(app: AppHandle, path: String) -> Result<Effort> {
    let logins: Vec<String> = get_config(app)?.accounts.into_iter().map(|a| a.login).collect();
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    blocking(move || effort::effort(Path::new(&path), &logins, now.as_secs() as i64)).await
}
