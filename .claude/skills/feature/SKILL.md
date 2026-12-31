---
name: feature
description: Start a gitflow feature or bugfix branch from an up-to-date develop, in a worktree of its own. Use when beginning any new piece of work, before editing files.
argument-hint: "<issue-number> <short-slug> [--bugfix]"
allowed-tools: Bash(git *) PowerShell(git *)
---

Start a gitflow branch for: $ARGUMENTS

Current state:
- branch: !`git branch --show-current`
- uncommitted changes: !`git status --short`
- worktrees: !`git worktree list`

The main checkout (the first worktree listed) stays on `develop`: the maintainer builds and runs
it at any time. Never switch its branch, edit its files or build in it.

Steps:

1. Build the name: `feature/<issue>-<slug>` (or `bugfix/<issue>-<slug>` with `--bugfix` or when
   the work fixes a bug). The slug is lowercase, words separated by `-`, at most ~5 words, e.g.
   `feature/42-rounded-rect-borders`. Without an issue number, use only the slug.
2. `git fetch origin`, then choose the worktree:
   - **Reuse** another worktree that is free: `git -C <path> status --short` prints nothing, its
     branch is on the remote or merged, and no other session works in it. Its build cache makes
     the first build short. `git -C <path> switch --no-track -c <branch> origin/develop`.
   - **Otherwise create one** beside the main checkout:
     `git worktree add --no-track -b <branch> ../koebi-<slug> origin/develop`.
   - Never discard, stash or move uncommitted work found in a worktree: ask the user.
   - `git switch develop` fails in a worktree, since the main checkout holds that branch: always
     branch from `origin/develop`.
3. **Enter it** with the `EnterWorktree` tool (`path`). Working in it from elsewhere by absolute
   paths leaves the path-scoped rules of `.claude/rules/` unloaded.
4. Validate the name: `cargo xtask gitflow-check --head <branch>`.
5. Each worktree builds in its own `target/`. Never point `CARGO_TARGET_DIR` at another
   worktree's: cargo takes one tree's crates for the other's, silently.
6. Confirm the branch and the worktree's path.

When a branch is merged, its worktree becomes free for the next one. Keep two at most beside the
main checkout (each `target/` takes 10 to 20 GB): remove an extra one with
`git worktree remove <path>`, which refuses while it holds uncommitted work.
