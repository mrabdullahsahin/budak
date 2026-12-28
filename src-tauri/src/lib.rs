mod commands;
mod config;
mod error;
mod forge;
mod git;
mod remote;
mod secrets;

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .manage(config::ConfigLock::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::add_folder,
            commands::remove_folder,
            commands::set_language,
            commands::add_account,
            commands::remove_account,
            commands::scan_repos,
            commands::repo_summary,
            commands::repo_log,
            commands::commit_files,
            commands::commit_diff,
            commands::fetch_repo,
            commands::list_issues,
            commands::create_issue,
            commands::set_issue_state,
            commands::list_comments,
            commands::add_comment,
            commands::list_pulls,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Budak");
}
