# Several issues in one session

For `/implement next` and `/implement 459 460 461`. Issues that change the same code are cheaper
together: it is read, checked and reviewed once. Unrelated ones are cheaper apart: each request
reads the whole conversation again.

## Choose the issues (`next` only)

1. **Under way first**: `gh pr list --author @me`. A pull request with red checks, or one that
   says it does part of an issue, comes before new work. When it is green and only waits for its
   merge, merge it if the user allows that (see Merging) and go on with the rest of its issue;
   otherwise leave both. Leave it too when another chat works on it (`cargo xtask issues <n>`).
   Pull requests of others that wait for a review: name them in a line (`/review-pr <n>`), no more.
2. **Milestone**: the first of the roadmap's order (`gh issue view 571`) with open issues.
3. **Candidates**: `cargo xtask issues --milestone <v0.6.0>` lists its issues by who holds them,
   with their labels and the files they name. Trust it over the checkboxes of an epic, which lag
   behind. Take from **free** and **yours** only:
   - *taken* or *shared*: someone else works on it. Leave it, and prefer issues that change other files than its;
   - *quiet*: someone holds it without a sign of work. Leave it, and name it at the end: the user
     asks them, or decides;
   - *not ready*: an epic, or a `status:` label.
4. **Leave out** what waits for an open issue. Leave `good first issue` and `help wanted` to
   contributors, unless the batch changes the same code.
5. **Start** from the highest priority, a bug before a feature when equal, then the one with the
   most related issues ready, then the oldest. Gather the issues that change the same files or
   component. Read their texts now, to confirm the link and the order; the code of each only when
   its turn comes.
   An issue of high risk or large size is a batch of its own.

Claim in one command, once: `cargo xtask claim <n> <n>...`. Take together the issues that change
the same code or build on one another, since someone starting one of them would get in the way.
Claim an issue that anyone could do apart only when its turn comes. When someone was faster,
choose again.

Say in a few lines which issues, why together, in which order, and what was left out for a
decision of the user. Then start: do not wait for an answer.

With a list of issues, claim and take exactly those, in the order their dependencies ask for. Leave
out one that someone else holds, and say so. When some have nothing in common, say it once and go
on.

## Work through them

- Steps 1 to 5 of the skill hold for each issue: its criteria, its risk, its tests, its own commit.
- **One branch and one pull request** for issues that change the same code, as long as it can be
  reviewed in one go: one `/check` and one review for all, at the highest risk among them, and
  `Closes #a, closes #b`. Otherwise one pull request each.
- **Do not wait for checks**: follow them in the background and start the next issue from
  `origin/develop`. A red one comes first: commit what is under way, fix, come back.
- **Merging** is the user's decision. When they gave it, for this run or as a standing instruction,
  use `gh pr merge <n> --squash --auto` once the review is settled. Never merge the pull request of
  someone else.
- An issue that builds on an unmerged pull request waits for its merge: take an independent one of
  the batch meanwhile.
- An issue that turns out blocked, or needs a decision, is set aside with the reason; the others go
  on. Do not decide in the user's place to keep the run alive.

## Go on, or stop

After each pull request, `next` goes on with the issues related to what this session did: same
files, same component, or a follow-up of its work. It chooses from the list it has already read
(`cargo xtask issues <n>...` says whether they are still free), and does not ask between two
issues. **Stop** only when:

- what you announced or claimed is done, and no related issue is ready: what comes next is about
  other code;
- or everything left waits for the user: a merge, an ADR, a decision.

A list of issues stops when it is done. Neither the size of an issue, nor its risk, nor a
compaction is a reason to stop: a large one is split into parts (step 2 of the skill), and goes on
to its last part.

**After a compaction**, go on where the work was: read this file and the skill's steps again when
they are no longer in the conversation, then `git status`, `git log origin/develop..` and
`cargo xtask issues <n>...` for the issues of the run. Read again only the code you change next.

Before stopping, leave nothing only in the conversation: work pushed, decisions in the pull
requests, follow-ups as issues. Give back the issues you took and could not start
(`gh issue edit <n> --remove-assignee @me`). End with the report of step 5 for the whole run, why
it stops here, what waits for the user, and how to go on:

- after an answer of the user, on the same subject: `/implement next` in this conversation;
- otherwise `/clear`, then the command with its issues, such as `/implement 469 470 471`.
