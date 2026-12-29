# Budak

[Try it in your browser](https://mrabdullahsahin.github.io/budak/) · [Comparison with other clients](https://mrabdullahsahin.github.io/budak/compare/) · [Türkçe](README.tr.md)

A free, source-available desktop client for all your repositories: commit graph, issues and pull requests in one place. Works with **GitHub**, **GitHub Enterprise**, **GitLab.com** and **GitLab on your own server**, on Windows, macOS and Linux.

*Budak* is Turkish for the point on a tree where a branch begins. Say boo-DAHK, or [listen to it](https://mrabdullahsahin.github.io/budak/#name).

![Budak showing the commit graph of a repository](docs/screenshot.png)

> **Early version.** Budak covers daily work with Git, from staging to rebasing, and reviews requests. It has not been used by many people yet, so keep important work pushed. See the [roadmap](ROADMAP.md) for what comes next.

## What it does today

- Finds every repository inside the folders you choose and shows branch, last commit, uncommitted changes, and commits ahead or behind
- Draws the commit graph across all branches and tags, with the files and diff of each commit
- Stages files, parts of a file or single lines, and commits them
- Creates, switches, renames and deletes branches, and stashes unfinished work
- Merges, rebases, cherry-picks and reverts, and solves conflicts part by part
- Reorders, joins, drops and rewords commits that are only on your computer
- Undoes and redoes all of that, and keeps discarded changes for about a month
- Shows the history of a file and who last changed each line
- Searches commits by message, author, id or changed file
- Pulls and pushes with your existing Git credentials, and never forces
- Collects the issues and requests of all accounts in one inbox
- Opens, closes, labels, assigns and comments on issues
- Opens pull and merge requests, pushing your branch first if needed
- Switches to the branch of a request so you can try it, also from a fork
- Reviews pull and merge requests: changes, comments on lines, approval and merging
- Shows CI results on commits and requests
- Keeps your projects on a board, with next step, notes and estimated working time, in Markdown files that stay yours
- Interface in English and Turkish, light and dark

## Install

Get Budak from the [download page](https://mrabdullahsahin.github.io/budak/download/), or take the file for your system from [Releases](https://github.com/mrabdullahsahin/budak/releases). [Git](https://git-scm.com/downloads) 2.26 or later must be installed.

| System | File |
| --- | --- |
| Windows 10 and 11 | `Budak-Windows.exe` |
| macOS 11 or later (Intel and Apple silicon) | `Budak-macOS.dmg` |
| Linux | `Budak-Linux`, as `.AppImage`, `.deb` or `.rpm` |

The builds are not signed with a paid certificate yet, so the system warns you the first time:

- **Windows:** choose *More info*, then *Run anyway*.
- **macOS:** try to open it once, then go to *System Settings → Privacy & Security* and choose *Open Anyway*.

## Connect an account

The commit graph works without an account. For issues and requests, open *Settings* and add a token:

| Service | Token |
| --- | --- |
| GitHub | Fine-grained token with write access to *Issues*, *Pull requests* and *Contents* (for merging), and read access to *Actions* and *Commit statuses*. *Create a token* in Budak selects these |
| GitLab | Personal access token with the `api` scope |

For a company server, replace the server address with your own, such as `https://gitlab.example.com`. Certificates trusted by your system are accepted, including internal ones.

Tokens are stored in the system's password store (Keychain, Credential Manager or Secret Service), never in a file, and are sent only to the server they belong to. Budak has no server of its own and collects no data. Once a day it asks GitHub whether a new version is out; you can turn this off in *Settings*.

## Build from source

You need [Node.js](https://nodejs.org) 22 or later, [Rust](https://rustup.rs), and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system.

```sh
npm install
npm run tauri dev     # run with live reload
npm run tauri build   # create an installer
```

Or, with `make`: `make dev` and `make build`.

See [CONTRIBUTING.md](CONTRIBUTING.md) for the code layout, tests and branches.

## License

[PolyForm Shield 1.0.0](LICENSE.md). In short: use Budak anywhere, including at work, and change and share it freely, but do not offer it, or a product built from it, in competition with Budak. The license text is what counts, not this summary.

This is not an open source license as defined by the OSI, because it limits competing products.

The name and logo are covered by [TRADEMARKS.md](TRADEMARKS.md). Licenses of the included libraries are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).
