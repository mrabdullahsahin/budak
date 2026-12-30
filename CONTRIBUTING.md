# Contributing

Bug reports, ideas, translations and code are welcome. For anything larger than a small fix, open an issue first so we can agree on the approach.

## Branches

| Branch | Purpose |
| --- | --- |
| `main` | Released code. Every version tag points here. |
| `develop` | The next version. Pull requests go here. |
| `feature/…`, `fix/…` | One change each, branched from `develop`. |

Commit messages use [Conventional Commits](https://www.conventionalcommits.org), in English: `feat: add stash list`.

## Code layout

| Path | Contents |
| --- | --- |
| `src/` | Interface (React, TypeScript) |
| `src/graph.ts` | Commit graph layout |
| `src/i18n.ts` | English and Turkish texts |
| `src-tauri/src/git.rs` | Reading local repositories, through the installed `git` |
| `src-tauri/src/work.rs` | Changing them: staging, committing, pulling, pushing |
| `src-tauri/src/branches.rs`, `stash.rs` | Branches and the stash |
| `src-tauri/src/history.rs`, `rebase.rs`, `conflict.rs` | Merging, picking, reverting, rewriting, and what stops at a conflict |
| `src-tauri/src/undo.rs`, `aside.rs` | Undo through the reflog, and discarded changes |
| `src-tauri/src/request.rs` | What a new request contains, and switching to the branch of one |
| `src-tauri/src/file.rs` | History of a file, and who changed each line |
| `src/conflicts.ts`, `plan.ts` | The logic behind the conflict view and the commit editor |
| `src-tauri/src/safety.rs`, `hard_cases.rs` | Tests that random sequences of actions, and unusual repositories, never lose work |
| `src-tauri/src/notes.rs` | The notes folder: projects and ideas in Markdown files |
| `src-tauri/src/effort.rs` | Working time, estimated from commits |
| `src/note.ts` | Saving a note while it is written, and changes from elsewhere |
| `src-tauri/src/forge/` | GitHub and GitLab, behind one interface |
| `src/Markdown.tsx` | Text from issues and comments. It comes from strangers, so it never becomes HTML |
| `src-tauri/src/secrets.rs` | Tokens in the system password store |
| `src-tauri/src/commands.rs` | What the interface may call |
| `site/` | Website, in English and Turkish |

Two rules keep users safe: tokens never reach the interface or a file, and values passed to `git` must not be readable as options.

## Checks

```sh
make check
```

`make` lists the other commands. Without `make`, for example on Windows, run the steps directly:

```sh
npm run build && npm test
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

`src/app.test.tsx` runs the interface against the sample data of the website's demo. After changing how repositories are written to, also search longer for lost work: `BUDAK_SEEDS=25 cargo test safety`, about 20 minutes. `BUDAK_FROM=26` starts at another seed, so several can run side by side.

## Releasing

1. On `develop`, run `make version V=0.2.1` and update `CHANGELOG.md` and the changelog page in `site/pages/en` and `site/pages/tr`. If dependencies changed, run `make notices`.
2. Merge `develop` into `main`.
3. Push `main`, wait for CI to pass, then run `make release` on it. This tags the version and pushes the tag.
4. The *Release* workflow builds the installers into a draft release. Try them, then publish the draft on GitHub. The website then offers the new files by itself.

## License of contributions

By sending a contribution you confirm that you wrote it or may submit it, you license it under the project's [license](LICENSE.md), and you allow Abdullah Sahin to also release it under other terms as part of Budak.
