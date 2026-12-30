// Prevents an extra console window on Windows in release builds.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod aside;
mod branches;
mod commands;
mod config;
mod conflict;
mod effort;
mod error;
mod file;
mod forge;
mod git;
#[cfg(test)]
mod hard_cases;
mod history;
mod notes;
mod rebase;
mod remote;
mod request;
#[cfg(test)]
mod safety;
mod secrets;
mod stash;
mod undo;
mod update;
mod work;

fn main() {
    tauri::Builder::default()
        .manage(config::ConfigLock::default())
        .invoke_handler(tauri::generate_handler![
            commands::get_config,
            commands::pick_folder,
            commands::remove_folder,
            commands::set_language,
            commands::add_account,
            commands::remove_account,
            commands::scan_repos,
            commands::repo_summary,
            commands::repo_log,
            commands::search_log,
            commands::commit_files,
            commands::commit_diff,
            commands::fetch_repo,
            commands::repo_changes,
            commands::change_diff,
            commands::stage,
            commands::unstage,
            commands::stage_lines,
            commands::last_message,
            commands::commit,
            commands::pull,
            commands::push,
            commands::push_branch,
            commands::discard,
            commands::discard_lines,
            commands::list_discarded,
            commands::put_back,
            commands::forget_discarded,
            commands::undo_steps,
            commands::undo,
            commands::redo,
            commands::progress,
            commands::merge_branch,
            commands::rebase_onto,
            commands::cherry_pick,
            commands::revert,
            commands::reset,
            commands::abort,
            commands::resume,
            commands::read_conflict,
            commands::solve_conflict,
            commands::own_commits,
            commands::rewrite,
            commands::file_versions,
            commands::blame,
            commands::list_branches,
            commands::create_branch,
            commands::switch_branch,
            commands::rename_branch,
            commands::delete_branch,
            commands::restore_branch,
            commands::list_stashes,
            commands::save_stash,
            commands::apply_stash,
            commands::drop_stash,
            commands::restore_stash,
            commands::set_check_updates,
            commands::newer_version,
            commands::request_start,
            commands::request_content,
            commands::take_pull,
            commands::create_pull,
            commands::get_inbox,
            commands::list_issues,
            commands::get_issue,
            commands::create_issue,
            commands::set_issue_state,
            commands::list_comments,
            commands::add_comment,
            commands::get_choices,
            commands::edit_item,
            commands::list_pulls,
            commands::get_pull,
            commands::list_notes,
            commands::add_note,
            commands::pull_files,
            commands::review_pull,
            commands::merge_pull,
            commands::set_pull_state,
            commands::list_checks,
            commands::recent_checks,
            commands::open_items,
            commands::open_url,
            commands::pick_notes_folder,
            commands::forget_notes_folder,
            commands::set_show_projects,
            commands::read_board,
            commands::create_project,
            commands::set_project_field,
            commands::read_note,
            commands::save_note,
            commands::hold_note,
            commands::read_ideas,
            commands::add_idea,
            commands::remove_idea,
            commands::put_back_idea,
            commands::idea_to_project,
            commands::repo_effort,
        ])
        .build(tauri::generate_context!())
        .expect("error while running Budak")
        .run(|_, event| {
            // Also when the app is quit from the macOS menu, which does not ask the windows.
            if let tauri::RunEvent::Exit = event {
                notes::save_drafts();
            }
        });
}
