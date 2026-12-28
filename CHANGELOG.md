# Changelog

This project follows [Semantic Versioning](https://semver.org).

## 0.2.0

- Changes view: stage and unstage files, parts of a file or single lines
- Commit, and change the last commit as long as it is not on the server
- Pull and push. If both sides have new commits, Budak asks before merging, and undoes a merge that conflicts
- A pull never replaces files that exist only on your computer, not even ignored ones such as `.env`
- Notice when a new version is out. It asks GitHub once a day and can be turned off in Settings
- Hooks, Git LFS and commit signing work when Budak is opened from the macOS Dock

## 0.1.0

First version.

- Repository list with branch, uncommitted changes, ahead and behind, sorted by latest work, changes or name
- Commit graph with files and diffs
- Issues: list, create, close, reopen and comment
- Pull request and merge request lists
- GitHub, GitHub Enterprise, GitLab.com and self-managed GitLab
- English and Turkish
