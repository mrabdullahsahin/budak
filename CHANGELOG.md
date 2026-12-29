# Changelog

This project follows [Semantic Versioning](https://semver.org).

## 0.6.0

- Projects: a board that shows whether each project is active, waiting, in maintenance or done, and what comes next. Drag a card or use its menu to move it
- A page for each project with its next step and notes, next to the branch, unfinished work, CI result, and open issues and requests of its repository
- An estimate of the time you spent on a project, from your commits. It is a lower limit; add `extra_hours` in the file for work Git does not see
- Projects are Markdown files in a folder you choose, so other programs can edit them too. Budak changes only the lines you change, and asks if a file changed while you were writing
- If you use Budak only for Git, hide *Projects* in the settings

## 0.5.0

- Open pull and merge requests, also as a draft. With a single commit, its message becomes the title and description
- If your branch is not on the server yet, or has new commits, it is pushed first
- *Try on this computer* switches to the branch of a request, also if it comes from a fork. A branch you have already is only moved forward, and never if it has other commits
- Fixed: a branch that could not be created, such as `a/b` next to `a`, left the files of the other commit behind
- Fixed: with `merge.autoStash` or `--squash` in the Git settings, a pull could mix your changes with new ones or stop halfway

## 0.4.0

- Undo and redo for commits, merges, reverts, rebases and moved branches, as many steps back as Git remembers. Also for what was done in a terminal
- Discard a file, a part of it or single lines. What you discard stays in a list for about a month and can be put back
- Merge and rebase branches, cherry-pick and revert commits, and move a branch to another commit
- Solve conflicts in Budak: choose a side for each conflict, take both, or edit the result. *Give up* leads back to where you were
- Edit commits that are only on your computer: drag them into another order, join or drop them, change their messages
- History of a single file, and who last changed each line
- A pull that conflicts is no longer taken back by itself. You can solve it, give up, or put your commits on top instead
- *Change the last commit* is also refused if the commit is on the server through another branch
- Cherry-picking, reverting and rebasing refuse to start if they would replace a file Git does not manage, such as an ignored `.env`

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
