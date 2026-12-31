---
name: implement
description: Implement a GitHub issue, several related ones, the next ones of the roadmap, or a whole epic or milestone, from start to pull request, with planning, tests, validation and review in proportion to the risk. The normal entry point for any change to the code, and for a request to go on with the project.
argument-hint: "<issue> [<issue>...] [--force] | next | <epic> | milestone [<version>] | <description>"
---

Implement: $ARGUMENTS

- **One issue** (`520`) or a description: the steps below, once.
- **Several issues** (`459 460 461`), or **`next`** (also "go on with the project"): read
  [batch.md](batch.md) first. It says which issues to take, how to chain them and when to stop.
- **An epic** (the number of an issue titled "Epic: ...") or **`milestone`** (`milestone v0.7.0`
  for one that is not the current one): read [batch.md](batch.md), then
  [long-run.md](long-run.md). It goes on to the end, each batch in a fresh context.

If this session already did unrelated work, tell the user that a new session would cost less, then
go on if they want to.

## 1. Understand

- Read the issue (`gh issue view <n> --comments`) and extract: objective, acceptance criteria,
  subsystem, constraints (ADRs it cites), expected tests, and the issues it depends on.
- Stop and say so when a dependency is still open, when it is labelled `status: needs-adr` (the
  ADR comes first, `/adr`), or when the criteria contradict the code. Do not take another issue
  instead.
- Find the crates and tests with the "Where to look" table of CLAUDE.md, then read only those
  sections. Search a long document (`grep -n '^#'`) and read the part that matters.
- Look for what already exists before designing something new.
- **Take the issue** when you start it, not before: `cargo xtask claim <n>`. It refuses when
  someone else holds it: stop, say who and what shows their work, and let the user decide.
  `--force`, or the user asking for it, takes it all the same (`cargo xtask claim --force <n>`):
  look at the other work first (`gh pr view`), name your branch differently, and say in the pull
  request how the two relate. Never unassign anyone, nor push to their branch.
- `claim` also shows what is there already. **Merged pull requests** that mention the issue: read what
  they did (`gh pr view`), and do only what is left; when nothing is, propose to close the issue. A
  **branch or pull request of the user** that this conversation did not make: ask whether to go on
  from it, since a chat on another computer may be at work.
- It refuses a folder where another chat works. Do not take it over by yourself: tell the user, who
  can close that chat or open another folder.
- Branch with `/feature`. Push early, and open a draft pull request
  (`/pr draft`) when the work will last more than a day: the others see it.

## 2. Classify the risk, and plan in proportion

| Risk | Such as | Plan |
|---|---|---|
| Low | docs, comments, renames, a local fix or refactoring | none |
| Medium | behaviour, public API, several modules or crates | a few lines: approach, files, tests |
| High | `unsafe`, Vulkan, synchronization, core geometry, file format, architecture | what it changes in the architecture, invariants at stake, alternatives; an ADR if the decision lasts |

The highest line that applies wins; say which in one sentence. An issue too large for one
reviewable pull request is split into parts, each complete and tested.

## 3. Implement

- The smallest complete, correct and maintainable solution: reuse what exists, respect the
  layers, touch nothing unrelated. Each new abstraction needs a use today.
- Tests as `.claude/rules/testing.md` says: what the change can break, once, at the cheapest
  level. No test for a rename, a comment or a refactoring that existing tests cover.
- While iterating, run the crate at hand only (`cargo clippy -p <crate> --all-targets`, its
  tests by name). Do not repeat a check when nothing it covers changed.

## 4. Validate and review

- `/check` once the change is complete, before the review; again after fixes that changed code.
- Then one review, chosen by risk:

| Change | Review |
|---|---|
| Low risk | read your own diff, no agent |
| Medium risk | `rust-reviewer` |
| High risk | `rust-reviewer` with `model: opus` |
| `koebi-gpu`, synchronization or GPU lifetimes | `vulkan-auditor`, with `rust-reviewer` only if much else changed |

- Give the reviewer the folder's path, the base, the intent in two sentences and what you
  doubt. Fix what is real, and test it. A second review only when the fixes changed the design
  or touched `unsafe`; otherwise check them yourself.

## 5. Finish

- `/pr`, then follow its two required checks; a red one goes to `/ci-debug`.
- Once merged, the issue is done. Do not wait for `develop`'s own run. Before the next pull
  request, look once at the last one that ended (`gh run list --workflow ci.yml --branch develop
  --status completed --limit 1`): when a commit of yours turned it red, fix that first.
- When the session has no more to do, `cargo xtask claim --done` frees the folder for another chat.
- Report: what changed and why, decisions, checks run with their results, checks skipped and
  why, golden images changed, remaining risks, the pull request. Never report a check as passed
  if it did not run.

## Delegation and parallel work

- Work directly by default. `Explore` for a search across many files whose details you do not
  need; a specialist when its line above applies.
- Parallel implementation only for issues that do not depend on one another and do not touch
  the same modules: one chat, folder, branch and target directory each. The app crate, `koebi-doc`
  and the translation catalogs change in most issues, so check the files first. Two at most:
  builds share the processor. You keep the integration.
