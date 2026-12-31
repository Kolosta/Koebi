# Working with Claude Code

Koebi is set up so that Claude Code follows the same rules as human contributors, with as
little context as possible loaded at any time. This page lists what is configured, the options
Claude Code offers, and how to keep token usage under control.

## What is configured

| File | Loaded | Purpose |
|---|---|---|
| `CLAUDE.md` | every session | project memory: rules, map, commands, gitflow, testing (under 150 lines) |
| `.claude/rules/*.md` | when Claude reads matching files (`paths:` frontmatter) | area rules: Rust, unsafe/FFI, GPU, render/shaders, platform, tests, CI, docs |
| `.claude/skills/*/SKILL.md` | descriptions always; body on use | procedures, invoked as `/name` or by Claude |
| `.claude/agents/*.md` | on delegation | specialised subagents with their own context |
| `.claude/settings.json` | every session | shared permissions, hooks, plugins, compaction window |
| `.claude/settings.local.json` | every session, not committed | personal overrides |
| `.github/workflows/claude*.yml` | on GitHub | `@claude` mentions and automated reviews (opt-in) |

Personal preferences belong in `~/.claude/CLAUDE.md` and `~/.claude/settings.json`, never in
the repository.

### Skills

| Skill | Invoked by | Does |
|---|---|---|
| `/implement <issue or text>` | you or Claude | the whole path of a change: issue, risk, plan, code, checks, review, pull request |
| `/implement <issue> <issue>...` | you or Claude | the same for a few related issues, in one session |
| `/implement next` | you or Claude | chooses the next issues of the roadmap and chains the related ones until what comes next is about other code |
| `/implement <epic>`, `/implement milestone [<version>]` | you or Claude | goes on to the end of an epic or a milestone, each batch of issues in a fresh context |
| `/feature <issue or text>` | you or Claude | creates a `feature/*` or `bugfix/*` branch from an up-to-date develop |
| `/review-pr <number>` | you or Claude | reviews someone's pull request and prepares the decision; publishes, corrects, merges or closes only what you confirm after reading the message |
| `/pr` | you or Claude | runs the checks, pushes, opens a pull request with the template |
| `/release <X.Y.Z>` | you | release branch, version bump, changelog, pull request into main |
| `/hotfix <X.Y.Z>` | you | hotfix branch from main with a regression test first |
| `/check` | you or Claude | `cargo xtask verify`, the checks the change needs, in a forked context; `--full` for the complete gate |
| `/ci-debug` | you or Claude | reads failed GitHub Actions logs in a forked context; diagnosis and fix |
| `/adr <title>` | you or Claude | writes an architecture decision record from the template |
| `/add-dependency` | you or Claude | evaluates a crate against the dependency policy, prepares the ADR |
| `/gpu-resource` | you or Claude | adds a Vulkan object type following RHI conventions |
| `/render-primitive` | you or Claude | adds a 2D primitive: instance struct, shaders, pipeline, tests |

`/release` and `/hotfix` set `disable-model-invocation: true`: only a human can start them. Claude
may open a pull request into develop with `/pr`; merging one asks for confirmation.

### Subagents

| Agent | Model | Use for |
|---|---|---|
| `Explore` | Haiku | a search over many files when only the conclusion matters (replaces the built-in one, which runs on Opus) |
| `rust-reviewer` | Sonnet, Opus for high risk | review a finished diff of medium or high risk: soundness, layering, performance, tests |
| `vulkan-auditor` | Opus | synchronization, lifetimes, valid usage, portability of GPU code |
| `test-engineer` | Sonnet | a test strategy that is work in itself; ordinary tests come with the change |

The first three never edit files. The session's own model does the rest: it understands the issue,
decides, implements and integrates. Their transcripts stay out of the main context.

### Hooks

A `PostToolUse` hook (`.claude/hooks/format-rust.sh`) runs `rustfmt` on the `.rs` file Claude just
edited or wrote. Files changed by shell commands are not covered: the pre-commit hook rejects them
until `cargo fmt --all` ran. A `PreToolUse` hook (`.claude/hooks/guard-folder.sh`) refuses an edit
in a folder where [another chat](#several-chats-at-once) works. No hook builds or tests. Review hook
changes carefully in pull requests: hooks run shell commands with your permissions.

### Permissions

| Level | Commands |
|---|---|
| Allowed | builds, tests, clippy, fmt, docs, `cargo xtask`, `cargo deny`, typos, read-only git and `gh`, `git add`/`commit`/`switch`, documentation sites |
| Ask | `cargo add`, `cargo update`, `gh pr review`, `gh pr close`, `gh pr merge --admin`, `gh release`, `git rebase`, `git reset --hard`, `git tag` |
| Denied | force pushes, pushes to `main`, `cargo publish`, reading `.env`, keystores and certificates |

`git push` to feature branches follows the permission mode of the session. Server-side rulesets protect
`main` and `develop` regardless of local settings.

### Attribution

Commits and pull requests are authored by humans: `attribution` in `.claude/settings.json`
removes Claude Code's `Co-Authored-By` trailer, "Generated with" line and session link, and
`CLAUDE.md` states the rule for every agent. Mention AI assistance in the pull request
template's dedicated section if you want to, never in commit trailers.

### Plugins

`rust-analyzer-lsp@claude-plugins-official` is enabled for the project. It gives Claude
go-to-definition, references and diagnostics through rust-analyzer (installed by
`rust-toolchain.toml`), which is more precise and cheaper than grepping and reading files.
If it is not installed yet, install it with `/plugin` from the `claude-plugins-official`
marketplace.

## Options worth knowing

### Built-in commands

| Command | Use |
|---|---|
| `/clear` | start a fresh context for an unrelated task |
| `/compact [focus]` | summarise the conversation, keeping what the focus names |
| `/context` | see what fills the context window |
| `/cost`, `/usage` | session cost and plan usage |
| `/model` | switch model for the session |
| `/memory` | edit CLAUDE.md files and auto memory |
| `/rewind` | restore code and conversation to a checkpoint |
| `/resume` | continue an earlier session |
| `/agents`, `/hooks`, `/permissions`, `/plugin`, `/mcp`, `/config` | manage the configuration |
| `/code-review`, `/security-review`, `/simplify` | built-in review passes on the current diff |
| `/install-github-app` | set up the GitHub App and secrets for the workflows |

### Permission modes

Shift+Tab cycles through modes. **Plan mode** reads and proposes without editing: use it for
architecture changes, new GPU objects and anything touching `unsafe`. **Accept edits** suits
routine feature work, since the deny list still applies. Never use the bypass mode on this
repository.

### Models and effort

| Work | Model | Effort |
|---|---|---|
| architecture, Vulkan, `unsafe`, core geometry, a change over many crates, a hard bug | Opus | high; xhigh when high was not enough |
| a well-defined issue, a local fix, tests, documentation | Sonnet | medium or high |
| lookups | Haiku (`Explore`) | default |

Choose with `/model` and `/effort` at the start of a session. The repository pins no session model:
the choice depends on the issue. The agents pin theirs by alias, so that they follow new versions.

### Several chats at once

Each chat needs **a folder of its own**: two of them in one would switch each other's branch and
mix their changes. `/implement` works in the folder it is opened in. For a second chat, open a
second one, a worktree of the same clone (separate clones do not see each other's chats):

```sh
git worktree add --detach ../koebi-2 origin/develop
```

- **Automatic**: `cargo xtask claim`, which `/implement` runs before starting, notes the issues and
  the folder of the chat in the `.git` directory. It refuses an issue or a folder that another
  open chat has, and a hook stops an edit there. The folder is free again when nothing is left to
  commit in it, and that chat or its issues are closed. `cargo xtask claim --force`, without an
  issue, takes it over.
- **Not covered**: changes made by shell commands, and chats on other computers with the same GitHub
  account. For those, push early: the branch and the pull request show the work.
- Each folder builds in its own `target/` (10 to 20 GB). Never share one with `CARGO_TARGET_DIR`:
  cargo names the crates of both folders the same and takes one for the other.
- Give chats distant subjects, such as two epics, and two at most: builds share the processor.

### MCP servers

MCP servers add tools (GitHub, issue trackers, documentation search). None is configured: the
`gh` CLI is already allowed for GitHub, and documentation domains are allowed for web fetches.
Every server adds tool descriptions to the context, so add one only for a recurring need, in
`.mcp.json` for the team or with `claude mcp add` for yourself.

### Other plugins

The official marketplaces (`/plugin`) offer LSP plugins for other languages and workflow
plugins such as code review, commit helpers, PR review toolkits, security guidance and hook
authoring. Koebi's skills already cover the git workflow; enable a plugin only if it adds
something, because its skills and agents add descriptions to every session.

### GitHub Actions

- `claude.yml`: mention `@claude` in an issue or pull request comment to ask a question or
  request an implementation. Claude pushes its work to a `claude/*` branch and links a pull
  request into develop, which goes through the normal checks.
- `claude-code-review.yml`: reviews every non-draft pull request from this repository with the
  official code-review plugin, as inline comments.

Both are disabled until you run `/install-github-app` and set the repository variable:

```sh
gh variable set CLAUDE_CODE_ENABLED --body true
```

### Headless mode

`claude -p "<prompt>"` runs non-interactively, for scripts and scheduled tasks. It honours the
same settings and permissions.

## Managing context and tokens

Measured from October to December 2026: one session was kept for two months, and two thirds of its
cost was reading its own context again, 268,000 tokens at the median for each request. Subagents
were an eighth of it, and `CLAUDE.md` a hundredth. So, in order of effect:

1. **One subject per session**: an issue, or a few that change the same code. Start the next one
   with `/clear` or a new session. What must survive is in the issue, the pull request, `docs/` or
   a short memory, not in the conversation.
2. **Early compaction**: `autoCompactWindow` in `.claude/settings.json` is 300,000 tokens: it
   compacts some 33,000 before. At 200,000, a session that starts with 41,000 was compacted while
   it still read the code of its first issue, then read most of those files again. A compaction
   does not end the work: `# Compact instructions` in `CLAUDE.md` says what to keep.
3. **Little output**: send logs to a file and read the lines that matter; read a document's
   section, not the document. `/check` and `/ci-debug` return a summary only.
4. **Agents when they pay**: a review costs about ten minutes. One, chosen by risk.
5. **Loading on demand**: rules load by path, skills when used, rationale stays in `docs/`.

Put durable learnings in the right place: project rules in `CLAUDE.md` or `.claude/rules/` through
a pull request, personal facts in your own memory. A memory holds a fact, not a progress log: the
issue does that.

## Recommended workflows

**Issue**: a new session, `/implement 42`. It reads the issue, creates its branch, plans in
proportion to the risk, implements with tests, runs `/check`, asks for one review if the risk
deserves it, then `/pr`.

**Going on with the project**: a new session, `/implement next`. It takes the first milestone of
the roadmap (#571) with open issues, chooses the most urgent one that is ready with those that
change the same code, and goes from one to the next without asking. It finishes what it
announced, however large, and through compactions. It stops when the next issue is about other
code or when all that is left waits for you, and gives the command for the next session. To choose
yourself, name them: `/implement 459 460 461`. The rules are in `.claude/skills/implement/batch.md`.

**A long run**: `/implement 446` for a whole epic, `/implement milestone` for the current
milestone. The session only conducts: each batch of related issues goes to a new agent, is
reviewed, then merged before the next one. It stops when all is done or when all that is left waits
for you, and the same command starts an interrupted run again. It uses much of a plan's limits, so
prefer an epic to a milestone. The rules are in `.claude/skills/implement/long-run.md`.

**The same conversation, or a new one?** Go on in the same one while the next issue is about the
code it has read. Otherwise `/clear`: the whole context is read again at each request, whether it
still serves or not, however much room is left. `/context` shows its size.

**The pull request of someone else**: `/review-pr 599`. Claude reads it before running anything of it,
and recommends to accept, to ask for changes or to refuse. It shows the whole message, then waits:
nothing is published, corrected, merged or closed before you confirm, even when you gave your decision
with the command. `/implement next` names those that wait, and leaves them to you.

**Several developers**: everyone can run `/implement next` at the same time. Claude takes its
issues with `cargo xtask claim` before starting, so the next person's session sees them as taken
and chooses others, in other files when it can. It never starts an issue that someone else holds:
it says who and what shows their work, and you decide. `/implement 459 --force` takes it all the
same, beside them: another approach, or a holder who stopped. The rules, the same without Claude, are in
[CONTRIBUTING.md](../../CONTRIBUTING.md#taking-an-issue).

**Large or uncertain change**: plan mode first, to agree on the design, and an ADR if it lasts.

**Red CI**: `/ci-debug` → fix on the branch → push.

**Release**: `/release 0.2.0` → merge the pull request → merge the automatic back-merge.

**New dependency**: `/add-dependency <crate>` → ADR → maintainer decision.

## Accountability

Authors are responsible for every line they submit, generated or not. The pull request
template has an "AI assistance" section; reviewers apply the same standards to all code.
