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
| `src-tauri/src/git.rs` | Local repositories, through the installed `git` |
| `src-tauri/src/forge/` | GitHub and GitLab, behind one interface |
| `src-tauri/src/secrets.rs` | Tokens in the system password store |
| `src-tauri/src/commands.rs` | What the interface may call |

Two rules keep users safe: tokens never reach the interface or a file, and values passed to `git` must not be readable as options.

## Checks

```sh
npm run build && npm test
cd src-tauri
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
```

## Releasing

1. On `develop`, set the version in `package.json` and `src-tauri/Cargo.toml`, and update `CHANGELOG.md`. If dependencies changed, run `npm run notices`.
2. Merge `develop` into `main`.
3. Tag and push: `git tag -a v0.2.0 -m "v0.2.0" && git push origin v0.2.0`.
4. The *Release* workflow builds the installers into a draft release. Try them, then publish the draft on GitHub.

## License of contributions

By sending a contribution you confirm that you wrote it or may submit it, you license it under the project's [license](LICENSE.md), and you allow Abdullah Sahin to also release it under other terms as part of Budak.
