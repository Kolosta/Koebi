# A whole epic or milestone

One context cannot hold tens of issues: it would be compacted again and again, and read again at
each request. This session therefore **conducts**, and each batch is implemented by a new agent
that starts with an empty context. Here, and only here, delegating is the default.

## Prepare

1. List the issues once: `cargo xtask issues <epic>` or `cargo xtask issues --milestone <v0.6.0>`
   (without a version, the first of the roadmap's order with open issues, `gh issue view 571`).
2. Group those that are *free* or *yours* into batches, and order them, by the rules of
   `batch.md` (what is under way first, then priority; same files together; a large or high-risk
   issue alone). Read the texts of the first batch only: the others may change meanwhile.
3. Tell the user the batches in order, and **first of all what waits for them** (ADRs, open
   questions, quiet issues), so that they can answer during the run. Then start.

## For each batch, one at a time

1. Claim its issues, branch with `/feature` and enter the worktree: the agent starts in the folder
   of this session, and the rules load from there.
2. Launch one `general-purpose` agent, on `sonnet`, or `opus` for a high risk. Tell it:
   - the issues, the worktree, the branch, and what earlier batches decided that matters here;
   - to follow steps 1 to 4 of `.claude/skills/implement/SKILL.md` without claiming, branching,
     launching agents or opening a pull request, and to commit each issue;
   - to stop and say so when an issue needs a decision, instead of taking it;
   - to answer in 200 words at most: what changed, decisions, checks run with their results, what
     it doubts, follow-ups.
3. Check its account against `git log` and `git diff --stat`: a check it does not report was not
   run. Do not read the whole diff: the review does.
4. Launch the review that step 4 of the skill asks for, and give what is real back to the same
   agent (`SendMessage`), which fixes it and runs `/check` again.
5. `/pr`, merge if the user allows it, and wait for the merge before the next batch: it starts from
   `origin/develop`. A red check goes back to the same agent.
6. Say in two lines what is done and what comes next. List the issues again only every few batches.

A batch that fails twice, or needs a decision, is set aside with its reason, its work pushed on a
draft pull request. Go on with those that do not depend on it.

## Stop

Only when nothing is ready any more: the epic or the milestone is finished, or all that is left
waits for the user or is held by someone else. A compaction does not stop this run: what counts is
on GitHub, and `cargo xtask issues` tells where it stands. For the same reason, an interrupted run
starts again with the same command.

Close an epic only when each of its acceptance criteria holds; never close a milestone, nor
release: say that it is ready. End as `batch.md` says.
