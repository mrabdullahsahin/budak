//! Everything the interface can ask for. Tokens never travel back to it.

use std::path::{Path, PathBuf};

use serde::Serialize;
use tauri::{async_runtime::spawn_blocking, AppHandle, Manager, State};

use crate::{
    branches::{self, Branch, Deleted},
    config::{self, Account, Config, ConfigLock},
    error::{AppError, Kind, Result},
    forge::{self, Comment, Forge, ForgeKind, Issue, Page, Pull, StateFilter},
    git::{self, SearchIn},
    remote::{self, Remote},
    secrets,
    stash::{self, Stash},
    update,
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
#[tauri::command]
pub async fn pick_folder(app: AppHandle, lock: State<'_, ConfigLock>) -> Result<Option<Config>> {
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
    let Some(folder) = chosen else {
        return Ok(None);
    };
    let path = folder.path().to_string_lossy().into_owned();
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
pub async fn pull(path: String, merge: bool) -> Result<()> {
    blocking(move || work::pull(Path::new(&path), merge)).await
}

#[tauri::command]
pub async fn push(path: String) -> Result<()> {
    blocking(move || work::push(Path::new(&path))).await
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

async fn open_forge(app: AppHandle, account_id: String) -> Result<Forge> {
    let account = get_config(app)?
        .accounts
        .into_iter()
        .find(|a| a.id == account_id)
        .ok_or_else(|| AppError::new(Kind::Invalid, "unknown account"))?;
    let token = blocking(move || secrets::load(&account_id)).await?;
    Ok(Forge::new(account.kind, &account.base_url, token))
}

#[tauri::command]
pub async fn list_issues(
    app: AppHandle,
    account_id: String,
    project: String,
    state: StateFilter,
    page: u32,
) -> Result<Page<Issue>> {
    open_forge(app, account_id)
        .await?
        .issues(&project, state, page)
        .await
}

#[tauri::command]
pub async fn create_issue(
    app: AppHandle,
    account_id: String,
    project: String,
    title: String,
    body: String,
) -> Result<Issue> {
    open_forge(app, account_id)
        .await?
        .create_issue(&project, &title, &body)
        .await
}

#[tauri::command]
pub async fn set_issue_state(
    app: AppHandle,
    account_id: String,
    project: String,
    number: u64,
    open: bool,
) -> Result<Issue> {
    open_forge(app, account_id)
        .await?
        .set_issue_open(&project, number, open)
        .await
}

#[tauri::command]
pub async fn list_comments(
    app: AppHandle,
    account_id: String,
    project: String,
    number: u64,
    page: u32,
) -> Result<Page<Comment>> {
    open_forge(app, account_id)
        .await?
        .comments(&project, number, page)
        .await
}

#[tauri::command]
pub async fn add_comment(
    app: AppHandle,
    account_id: String,
    project: String,
    number: u64,
    body: String,
) -> Result<Comment> {
    open_forge(app, account_id)
        .await?
        .add_comment(&project, number, &body)
        .await
}

#[tauri::command]
pub async fn list_pulls(
    app: AppHandle,
    account_id: String,
    project: String,
    state: StateFilter,
    page: u32,
) -> Result<Page<Pull>> {
    open_forge(app, account_id)
        .await?
        .pulls(&project, state, page)
        .await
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
