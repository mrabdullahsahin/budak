# Notes for coding agents

Budak is a Tauri 2 desktop app: Rust in `src-tauri/`, React and TypeScript in `src/`. Read [CONTRIBUTING.md](CONTRIBUTING.md) for the code layout, branches, checks and release steps. This file adds only what is easy to get wrong.

## Must hold

- Tokens stay in `secrets.rs`. Never return them to the interface, log them, or write them to a file.
- Every `git` call goes through `execute` in `git.rs`, which disables prompts and `core.fsmonitor`. Validate commit ids with `check_sha`, and put `--` before paths, so values cannot be read as options.
- Diffs use `--no-ext-diff --no-textconv`: viewing a repository must not start programs named in its config.
- `open_url` accepts only http and https. Addresses come from servers, so keep that check.
- Text from issues, commits and comments is untrusted. Render it as text, never as raw HTML.
- Work for both GitHub and GitLab, including GitLab under a sub-path and nested groups. A new forge function needs both versions and a test in `forge/mod.rs`.
- What changes a repository lives in the modules listed in CONTRIBUTING.md and goes through `git::write`. It must not lose uncommitted work, overwrite files or force a push, and it needs a test on a temporary repository. Add it to the random actions in `safety.rs` too.
- Git replaces ignored files such as `.env` without asking. Pass `--no-overwrite-ignore` where it works (`switch`), and call `protect_local_files` where it does not (`merge`, `stash apply`).
- A merge, pick or rebase writes files it changes, not only files it adds, even where the branch does not have them. Call `protect_untracked_files` or `protect_files_of`, and start only from `check_clean`.
- Never rewrite a commit that a remote branch contains (`own_commits`, `is_shared`), and refuse merges where they would be flattened.
- A commit can vanish while it is replayed. Whatever changes "the last commit" afterwards (`fixup`, `exec git commit --amend`) would then hit one that is pushed; see `go_on` in `rebase.rs`.
- Settings of the user can change what a Git command does. What matters is fixed in `start` in `git.rs` or on the command line. Add unusual setups to `hard_cases.rs`.
- `git switch --create` changes files before it can fail to create the branch. Use `create_and_switch` in `branches.rs`.
- A branch can follow one with another name, such as `origin/develop`. Before a request is made, `publish` in `request.rs` pushes it under its own name.
- What is about to be thrown away goes to `aside.rs` first. Undo reads the branch's reflog, so an action must move the branch once, through Git, and not by editing refs.
- A service needs every function in `forge/github.rs` and `forge/gitlab.rs`, with a test in `forge/review_tests.rs` for its answers, including refusals. Merging and approving always send the commit that was looked at.
- Name stash entries by commit id, never by `stash@{n}`, which changes when another program adds one.
- Line numbers from the interface are valid only for the diff they were read from. `stage_lines` checks this with the diff's id; keep that check.
- A file in the notes folder can be the only copy. In `notes.rs`, change single lines and never rebuild the front matter, write only over the version that was read, and take paths only through `resolve`. What is typed must survive a failed save, leaving the page and closing the app; see `note.ts`.

## Conventions

- Every text shown to the user goes in `src/i18n.ts`, in English and Turkish. The compiler reports a missing translation.
- Buttons inside a form that do not submit it need `type="button"`.
- Code, comments and commit messages are in English. Commits follow Conventional Commits, without AI attribution or session lines.
- Every dependency makes the build slower. Prefer a few lines of code, turn off default features, and compare `cargo tree` before and after.
- After changing shipped dependencies, run `npm run notices` and commit the result.
- The website has an English and a Turkish version of every page. Change both, and keep facts equal to the README. Its demo runs the real interface, so a new command needs an answer in `site/demo/main.ts`.
- Work on `develop` or a branch from it, not on `main`. Do not push or tag unless asked.
