---
name: pr
description: Push the current gitflow branch and open its pull request, with the correct base, a Conventional Commits title and the project template. Use once the work is complete, checked and reviewed.
argument-hint: "[draft]"
allowed-tools: Bash(git *) Bash(gh *) Bash(cargo xtask *)
---

Open a pull request for the current branch. Options: $ARGUMENTS

Context:
- branch: !`git branch --show-current`
- status: !`git status --short`

Steps:

1. Determine the base with gitflow: `feature/*`, `bugfix/*` → `develop`;
   `release/*`, `hotfix/*` → `main`. Verify with
   `cargo xtask gitflow-check --head <branch> --base <base>`. Refuse `main`/`develop` as head.
2. Make sure the work is complete: no uncommitted changes, and `/check` passed since the last
   change. Do not run it again when nothing changed.
3. Summarize the commits since the base: `git log --oneline origin/<base>..HEAD` and
   `git diff --stat origin/<base>...HEAD`.
4. Title: one Conventional Commits line (it becomes the squash commit on develop), e.g.
   `feat(render): add rounded rectangle borders`. Lowercase subject, no trailing period.
5. Body: fill `.github/PULL_REQUEST_TEMPLATE.md` (summary, `Closes #N`, type, how it was
   tested, checklist). Mention golden images or SPIR-V that changed.
6. Push and create:
   ```sh
   git push -u origin HEAD
   gh pr create --base <base> --title "<title>" --body-file <file> [--draft]
   ```
7. Report the PR URL, then follow its two required checks (`CI result`, `PR policy result`;
   about 8 minutes) with one `gh pr checks <n> --watch --required` in the background: never poll.
   They are all there is to wait for: never `gh run watch`, which waits for every job. Leave
   the jobs of the **Apple** workflow (macOS, iOS) pending or cancelled, and never run them again:
   GitHub lacks macOS runners (#367).
