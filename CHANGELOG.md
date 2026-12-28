# Changelog

This project follows [Semantic Versioning](https://semver.org).

## 0.3.0

- Inbox: issues and requests of all accounts in one list, with what is assigned to you or waits for your review first
- Pull and merge requests: read the description and conversation, see the changes, comment on single lines, approve, ask for changes, merge and close
- A merge asks first, and is refused if new commits arrived since you looked
- Change labels, assigned people and milestone of issues and requests
- Formatted Markdown. Images appear as links, so that reading a comment tells nobody about it
- CI results on commits and requests
- GitHub tokens now need write access to Pull requests, and to Contents for merging. *Create a token* selects the right permissions

## 0.2.1

- Branches: create, switch, rename and delete, also from an older commit or a branch on the server. A deleted branch can be restored right away
- Stash: put all changes aside with a note, look into them, and bring them back
- If unfinished work is in the way of a switch, Budak offers to stash it. It never overwrites files, not even ignored ones
- Search commits by message, author, commit id or changed file, on all branches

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
