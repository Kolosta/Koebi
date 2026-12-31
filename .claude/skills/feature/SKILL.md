---
name: feature
description: Start a gitflow feature or bugfix branch from an up-to-date develop. Use when beginning any new piece of work, before editing files.
argument-hint: "<issue-number> <short-slug> [--bugfix]"
allowed-tools: Bash(git *) PowerShell(git *)
---

Start a gitflow branch for: $ARGUMENTS

Current state:
- branch: !`git branch --show-current`
- uncommitted changes: !`git status --short`

Steps:

1. Build the name: `feature/<issue>-<slug>` (or `bugfix/<issue>-<slug>` with `--bugfix` or when
   the work fixes a bug). The slug is lowercase, words separated by `-`, at most ~5 words, e.g.
   `feature/42-rounded-rect-borders`. Without an issue number, use only the slug.
2. Work in the current folder, unless the user's own instructions name another place. Unless it
   was just done, run `cargo xtask claim [<issue>]` there: it refuses when another chat works in it.
3. Uncommitted changes: never discard, stash or move them. Ask the user.
4. `git fetch origin`, then `git switch --no-track -c <branch> origin/develop`.
5. Validate the name: `cargo xtask gitflow-check --head <branch>`.
6. Confirm the branch and its folder.
