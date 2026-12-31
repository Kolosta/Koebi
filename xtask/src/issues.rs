//! Who works on which issue: `cargo xtask issues` and `cargo xtask claim`.
//!
//! An assignment says who holds an issue, not that they work on it. The commands put it beside
//! what shows work (pull requests, branches, commits, comments), so that people and AI agents take
//! issues without stepping on one another. GitHub is read through `gh`, whose `--jq` turns its
//! JSON into the tab-separated lines parsed here.

use std::collections::BTreeSet;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

use crate::chats::Chats;
use crate::util::{Result, output, workspace_root};

/// Days without a sign of work after which an issue held by someone is shown as quiet.
const QUIET_DAYS: u64 = 14;

const DAY: u64 = 24 * 60 * 60;

/// Labels that keep an issue from being started.
const NOT_READY: [&str; 3] = [
    "status: blocked",
    "status: needs-adr",
    "status: needs-triage",
];

const ISSUES_QUERY: &str = "\
query($owner: String!, $name: String!, $endCursor: String) {
  repository(owner: $owner, name: $name) {
    issues(states: OPEN, first: 100, after: $endCursor) {
      pageInfo { hasNextPage endCursor }
      nodes {
        number title body createdAt
        milestone { title }
        labels(first: 20) { nodes { name } }
        assignees(first: 10) { nodes { login } }
        timelineItems(
          last: 100, itemTypes: [ASSIGNED_EVENT, ISSUE_COMMENT, CROSS_REFERENCED_EVENT]
        ) {
          nodes {
            ... on AssignedEvent { createdAt assignee { ... on User { login } } }
            ... on IssueComment { createdAt author { login } }
            ... on CrossReferencedEvent { source { ... on PullRequest { number mergedAt } } }
          }
        }
      }
    }
  }
}";

const ISSUES_JQ: &str = r#"
.data.repository.issues.nodes[] | [
  (.number | tostring), .title, (.milestone.title // ""),
  ([.labels.nodes[].name] | join(",")),
  (.createdAt | fromdateiso8601 | tostring),
  ([.assignees.nodes[].login] | join(",")),
  ([.timelineItems.nodes[] | select(.assignee.login)
    | "\(.assignee.login)=\(.createdAt | fromdateiso8601)"] | join(",")),
  ([.timelineItems.nodes[] | select(.author.login)
    | "\(.author.login)=\(.createdAt | fromdateiso8601)"] | join(",")),
  ([.body // "" | scan("[a-z0-9_/-]+\\.rs")] | unique | join(" ")),
  (.title as $title | [.body // ""
    | scan(if $title | startswith("Epic:") then "(?m)^- \\[[ x]\\] #([0-9]+)"
      else "(?i)part of #([0-9]+)" end) | .[0]] | join(",")),
  ([.timelineItems.nodes[] | select(.source.mergedAt) | .source.number] | unique
    | map(tostring) | join(","))
] | @tsv"#;

const WORK_QUERY: &str = r#"
query($owner: String!, $name: String!) {
  viewer { login }
  repository(owner: $owner, name: $name) {
    pullRequests(states: OPEN, first: 100) {
      nodes {
        number isDraft body headRefName
        author { login }
        closingIssuesReferences(first: 20) { nodes { number } }
        commits(last: 1) { nodes { commit { committedDate } } }
      }
    }
    refs(refPrefix: "refs/heads/", first: 100) {
      nodes {
        name
        associatedPullRequests(first: 1) { totalCount }
        target { ... on Commit { committedDate author { name user { login } } } }
      }
    }
  }
}"#;

// A branch that has or had a pull request says nothing more than it.
const WORK_JQ: &str = r#"
(["user", .data.viewer.login] | @tsv),
(.data.repository.pullRequests.nodes[] | [
  "pull", (.number | tostring), (.author.login // "?"), .headRefName,
  ((.commits.nodes[0].commit.committedDate // "1970-01-01T00:00:00Z") | fromdateiso8601 | tostring),
  (.isDraft | tostring),
  ([.closingIssuesReferences.nodes[].number, (.body // "" | scan("(?i)part of #([0-9]+)") | .[0])]
    | map(tostring) | join(","))
] | @tsv),
(.data.repository.refs.nodes[] | select(.associatedPullRequests.totalCount == 0) | [
  "branch", .name, (.target.author.user.login // .target.author.name // "?"),
  ((.target.committedDate // "1970-01-01T00:00:00Z") | fromdateiso8601 | tostring)
] | @tsv)"#;

/// Something someone did, in seconds since 1970.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Sign {
    login: String,
    at: u64,
}

#[derive(Debug, Clone)]
struct Pull {
    number: u32,
    commit: Sign,
    draft: bool,
}

#[derive(Debug, Clone)]
struct Branch {
    name: String,
    commit: Sign,
}

#[derive(Debug, Default)]
struct Issue {
    number: u32,
    title: String,
    milestone: String,
    labels: Vec<String>,
    /// The people assigned, the first one first.
    assigned: Vec<Sign>,
    comments: Vec<Sign>,
    /// The source files that its text names.
    files: String,
    /// The issues an epic lists, or the epics another issue says it is part of.
    links: Vec<u32>,
    /// The merged pull requests that mention it: some of it may be done.
    merged: Vec<u32>,
    pulls: Vec<Pull>,
    branches: Vec<Branch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Nobody holds it.
    Free,
    /// The user holds it.
    Yours,
    /// The user holds it, and someone else too.
    Shared,
    /// Someone else holds it and works on it.
    Taken,
    /// Someone else holds it, without a sign of work for [`QUIET_DAYS`].
    Quiet,
    /// Nobody holds it, but it cannot start: an epic, or a status label.
    NotReady,
}

impl State {
    const ALL: [Self; 6] = [
        Self::Yours,
        Self::Shared,
        Self::Free,
        Self::Taken,
        Self::Quiet,
        Self::NotReady,
    ];

    fn title(self) -> String {
        match self {
            Self::Free => "free".into(),
            Self::Yours => "yours".into(),
            Self::Shared => "shared: you hold it, and someone else too".into(),
            Self::Taken => "taken: someone works on it".into(),
            Self::Quiet => {
                format!("quiet: held by someone, no sign of work for {QUIET_DAYS} days, ask them")
            }
            Self::NotReady => "not ready: an epic, blocked, or waiting for an ADR or triage".into(),
        }
    }
}

impl Issue {
    fn is_epic(&self) -> bool {
        self.title.starts_with("Epic:")
    }

    /// Commits of `login` for the issue: a pull request, or a branch since `limit`.
    fn works(&self, login: &str, limit: u64) -> bool {
        self.workers(limit).any(|worker| worker == login)
    }

    fn workers(&self, limit: u64) -> impl Iterator<Item = &str> {
        let branches = self.branches.iter().filter(move |b| b.commit.at >= limit);
        (self.pulls.iter().map(|pull| &pull.commit))
            .chain(branches.map(|branch| &branch.commit))
            .map(|commit| commit.login.as_str())
    }

    /// The people assigned, the first one first, then those who work on it without being so.
    fn holders(&self, limit: u64) -> impl Iterator<Item = &str> {
        let assigned = self.assigned.iter().map(|sign| sign.login.as_str());
        assigned.chain(self.workers(limit))
    }

    fn state(&self, me: &str, now: u64) -> State {
        let limit = quiet_limit(now);
        let mut others = self.holders(limit).filter(|login| *login != me).peekable();
        if self.holders(limit).any(|login| login == me) {
            return if others.peek().is_some() {
                State::Shared
            } else {
                State::Yours
            };
        }
        if others.peek().is_none() {
            let waits = self.labels.iter().any(|l| NOT_READY.contains(&l.as_str()));
            return if waits || self.is_epic() {
                State::NotReady
            } else {
                State::Free
            };
        }
        // A pull request that waits for its review is not abandoned, however old its commits.
        let in_review = self.pulls.iter().any(|pull| !pull.draft);
        let signs: Vec<&Sign> = (self.assigned.iter().chain(&self.comments))
            .chain(self.pulls.iter().map(|pull| &pull.commit))
            .chain(self.branches.iter().map(|branch| &branch.commit))
            .filter(|sign| sign.at >= limit)
            .collect();
        let recent = |login: &str| signs.iter().any(|sign| sign.login == login);
        if in_review || others.any(recent) {
            State::Taken
        } else {
            State::Quiet
        }
    }

    /// Whether starting the issue would step on someone: they work on it and `me` does not yet, or
    /// they took it first.
    fn is_held_from(&self, me: &str, now: u64) -> bool {
        let limit = quiet_limit(now);
        if self.works(me, limit) {
            return false;
        }
        self.workers(limit).next().is_some()
            || self.assigned.first().is_some_and(|first| first.login != me)
    }

    /// Who holds the issue and what shows their work, in words.
    fn evidence(&self, now: u64) -> String {
        let mut parts = Vec::new();
        for sign in &self.assigned {
            parts.push(format!("{} assigned {}", sign.login, ago(sign.at, now)));
        }
        for pull in &self.pulls {
            let kind = if pull.draft { "draft PR" } else { "PR" };
            let Pull { number, commit, .. } = pull;
            let when = ago(commit.at, now);
            parts.push(format!(
                "{kind} #{number} by {}, commit {when}",
                commit.login
            ));
        }
        for Branch { name, commit } in &self.branches {
            let when = ago(commit.at, now);
            parts.push(format!("branch {name} by {}, commit {when}", commit.login));
        }
        if !self.assigned.is_empty() && self.pulls.is_empty() && self.branches.is_empty() {
            parts.push("no branch or PR".into());
        }
        parts.join("; ")
    }

    /// What was already merged about it, in words; empty when nothing was.
    fn history(&self) -> String {
        let pulls: Vec<_> = self.merged.iter().map(|n| format!("#{n}")).collect();
        if pulls.is_empty() {
            String::new()
        } else {
            format!("\n    mentioned by merged PRs: {}", pulls.join(", "))
        }
    }

    fn line(&self, now: u64) -> String {
        let labels: Vec<_> = (self.labels.iter())
            .filter(|label| !label.starts_with("area: "))
            .map(|label| label.rsplit(": ").next().unwrap_or(label))
            .collect();
        let mut line = format!("  #{} {}", self.number, self.title);
        for part in [labels.join(", "), self.evidence(now), self.files.clone()] {
            if !part.is_empty() {
                line.push_str(" | ");
                line.push_str(&part);
            }
        }
        line
    }
}

/// The oldest time that still counts as recent.
fn quiet_limit(now: u64) -> u64 {
    now.saturating_sub(QUIET_DAYS * DAY)
}

fn ago(at: u64, now: u64) -> String {
    match now.saturating_sub(at) / DAY {
        0 => "less than a day ago".into(),
        1 => "1 day ago".into(),
        days => format!("{days} days ago"),
    }
}

/// The issue a gitflow branch is named after: `feature/520-paint-to-geometry` is 520.
fn issue_of_branch(name: &str) -> Option<u32> {
    let slug = name
        .strip_prefix("feature/")
        .or_else(|| name.strip_prefix("bugfix/"))?;
    slug.split_once('-')?.0.parse().ok()
}

/// Reads `login=seconds,login=seconds`.
fn parse_signs(text: &str) -> Vec<Sign> {
    let signs = text.split(',').filter_map(|sign| {
        let (login, at) = sign.split_once('=')?;
        let login = login.to_owned();
        Some(Sign {
            login,
            at: at.parse().ok()?,
        })
    });
    signs.collect()
}

fn parse_linked(text: &str) -> Result<Vec<u32>> {
    let numbers = list(text).map(str::parse);
    Ok(numbers.collect::<std::result::Result<_, _>>()?)
}

fn list(text: &str) -> impl Iterator<Item = &str> {
    text.split(',').filter(|item| !item.is_empty())
}

fn parse_issue(line: &str) -> Result<Issue> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [
        number,
        title,
        milestone,
        labels,
        created,
        assignees,
        assigned,
        comments,
        files,
        links,
        merged,
    ] = fields[..]
    else {
        return Err(format!("unexpected answer from gh: {line:?}").into());
    };
    let created = created.parse()?;
    let events = parse_signs(assigned);
    // The latest event of each person: they may have left the issue and come back. An assignment
    // made when the issue was opened has no event.
    let mut assigned: Vec<Sign> = list(assignees)
        .map(|login| Sign {
            login: login.to_owned(),
            at: (events.iter().rev())
                .find(|event| event.login == login)
                .map_or(created, |event| event.at),
        })
        .collect();
    assigned.sort_by_key(|sign| sign.at);
    Ok(Issue {
        number: number.parse()?,
        title: title.to_owned(),
        milestone: milestone.to_owned(),
        labels: list(labels).map(str::to_owned).collect(),
        assigned,
        comments: parse_signs(comments),
        files: files.to_owned(),
        links: parse_linked(links)?,
        merged: parse_linked(merged)?,
        ..Issue::default()
    })
}

/// Reads the answers of both queries: the user's login and the open issues, in order.
fn parse(issues: &str, work: &str) -> Result<(String, Vec<Issue>)> {
    let mut me = String::new();
    let mut issues = issues
        .lines()
        .map(parse_issue)
        .collect::<Result<Vec<_>>>()?;
    issues.sort_by_key(|issue| issue.number);
    for line in work.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        match fields[..] {
            ["user", login] => login.clone_into(&mut me),
            ["pull", number, login, branch, at, draft, linked] => {
                let mut numbers = BTreeSet::from_iter(parse_linked(linked)?);
                numbers.extend(issue_of_branch(branch));
                let pull = Pull {
                    number: number.parse()?,
                    commit: Sign {
                        login: login.to_owned(),
                        at: at.parse()?,
                    },
                    draft: draft == "true",
                };
                for issue in (issues.iter_mut()).filter(|i| numbers.contains(&i.number)) {
                    issue.pulls.push(pull.clone());
                }
            }
            ["branch", name, login, at] => {
                let number = issue_of_branch(name);
                if let Some(issue) = issues.iter_mut().find(|i| Some(i.number) == number) {
                    issue.branches.push(Branch {
                        name: name.to_owned(),
                        commit: Sign {
                            login: login.to_owned(),
                            at: at.parse()?,
                        },
                    });
                }
            }
            _ => return Err(format!("unexpected answer from gh: {line:?}").into()),
        }
    }
    if me.is_empty() {
        return Err("gh did not say who you are: `gh auth status`".into());
    }
    Ok((me, issues))
}

fn gh(args: &[&str]) -> Result<String> {
    output(Command::new("gh").current_dir(workspace_root()).args(args))
}

fn query(query: &str, jq: &str, options: &[&str]) -> Result<String> {
    let query = format!("query={query}");
    let mut args = vec!["api", "graphql", "-F", "owner={owner}", "-F", "name={repo}"];
    args.extend(["-f", &query, "--jq", jq]);
    args.extend(options);
    gh(&args)
}

fn read() -> Result<(String, Vec<Issue>)> {
    let (issues, work) = std::thread::scope(|scope| {
        let work = scope.spawn(|| query(WORK_QUERY, WORK_JQ, &[]).map_err(|e| e.to_string()));
        let issues = query(ISSUES_QUERY, ISSUES_JQ, &["--paginate"]);
        (issues, work.join())
    });
    let work = work.map_err(|_| "the thread that asks for pull requests panicked")??;
    parse(&issues?, &work)
}

fn now() -> Result<u64> {
    Ok(SystemTime::now().duration_since(UNIX_EPOCH)?.as_secs())
}

fn parse_numbers(args: &[String]) -> Result<Vec<u32>> {
    let numbers = args.iter().map(|arg| {
        let number = arg.trim_start_matches('#').parse();
        number.map_err(|_| format!("{arg:?} is not an issue number").into())
    });
    numbers.collect()
}

fn find(issues: &[Issue], number: u32) -> Result<&Issue> {
    let found = issues.iter().find(|issue| issue.number == number);
    found.ok_or_else(|| format!("#{number} is not an open issue").into())
}

/// The issues asked for by number; an epic stands for its open issues, those it lists and those
/// that say they are part of it.
fn select<'a>(issues: &'a [Issue], numbers: &[u32]) -> Result<Vec<&'a Issue>> {
    let mut selected: Vec<&Issue> = Vec::new();
    for number in numbers {
        let asked = find(issues, *number)?;
        if asked.is_epic() {
            let is_part = |issue: &&Issue| {
                let says_so = !issue.is_epic() && issue.links.contains(number);
                says_so || asked.links.contains(&issue.number)
            };
            selected.extend(issues.iter().filter(is_part));
        } else {
            selected.push(asked);
        }
    }
    selected.sort_by_key(|issue| issue.number);
    selected.dedup_by_key(|issue| issue.number);
    Ok(selected)
}

/// `cargo xtask issues [<issue or epic>...] [--milestone <start of its title>]`.
pub(crate) fn show(args: &[String]) -> Result<()> {
    let (milestone, numbers) = match args {
        [flag, milestone] if flag == "--milestone" => (milestone.as_str(), Vec::new()),
        _ => ("", parse_numbers(args)?),
    };
    let (me, issues) = read()?;
    let now = now()?;
    let shown: Vec<&Issue> = if numbers.is_empty() {
        (issues.iter())
            .filter(|issue| issue.milestone.starts_with(milestone))
            .collect()
    } else {
        select(&issues, &numbers)?
    };
    if shown.is_empty() {
        return Err("no open issue there".into());
    }
    let chats = Chats::read()?;
    let state_here = |issue: &Issue| match chats.on_issue(issue.number) {
        Some(_) => State::Taken,
        None => issue.state(&me, now),
    };
    for state in State::ALL {
        let group: Vec<_> = (shown.iter())
            .filter(|issue| state_here(issue) == state)
            .collect();
        if !group.is_empty() {
            println!("{} ({})", state.title(), group.len());
            for issue in group {
                let chat = chats.on_issue(issue.number).map_or(String::new(), |chat| {
                    format!(
                        " | another chat of this computer works on it, in {}",
                        chat.folder
                    )
                });
                let history = if numbers.is_empty() {
                    String::new()
                } else {
                    issue.history()
                };
                println!("{}{chat}{history}", issue.line(now));
            }
        }
    }
    Ok(())
}

/// `cargo xtask claim [--force] [<issue>...]`: assigns the user to issues that nobody else holds,
/// or with `--force` beside those who do. It never unassigns anyone else. In a chat, it also notes
/// that the chat works on them, in this folder; `--done` says that it no longer does.
pub(crate) fn claim(args: &[String]) -> Result<()> {
    let (flags, numbers): (Vec<_>, Vec<_>) =
        args.iter().cloned().partition(|arg| arg.starts_with("--"));
    let numbers = parse_numbers(&numbers)?;
    let force = match flags.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        [] => false,
        ["--force"] => true,
        ["--done"] if numbers.is_empty() => return Chats::read()?.leave(),
        _ => return Err("usage: cargo xtask claim [--force] [<issue>...] | --done".into()),
    };
    let (me, issues) = read()?;
    let now = now()?;
    let mut to_assign = Vec::new();
    let lock = Chats::lock()?;
    let mut chats = Chats::read()?;
    for number in &numbers {
        let issue = find(&issues, *number)?;
        let held = if let Some(chat) = chats.on_issue(*number) {
            Some(format!("another chat works on it in {}", chat.folder))
        } else {
            (issue.is_held_from(&me, now)).then(|| "someone else holds it".into())
        };
        if let Some(why) = held.filter(|_| !force) {
            return Err(format!(
                "{why}, nothing was claimed:\n{}\n\
                 To work on it all the same: cargo xtask claim --force {number}",
                issue.line(now)
            )
            .into());
        }
        if !issue.assigned.iter().any(|sign| sign.login == me) {
            to_assign.push(*number);
        }
    }
    let is_open = |number| issues.iter().any(|issue| issue.number == number);
    // With issues, `--force` is about them: it does not send another chat out of its folder.
    let added = chats.enter(&numbers, force && numbers.is_empty(), is_open)?;
    drop(lock);
    match assign(&me, &numbers, &to_assign, force, now) {
        Ok(lost) if lost.is_empty() => Ok(()),
        Ok(lost) => {
            chats.drop_issues(&lost)?;
            let lost: Vec<_> = lost.iter().map(|number| format!("#{number}")).collect();
            Err(format!("someone claimed these first: {}", lost.join(", ")).into())
        }
        Err(error) => {
            chats.drop_issues(&added)?;
            Err(error)
        }
    }
}

/// Assigns the user to `to_assign`, then checks that they hold all of `numbers`. Returns those
/// that someone else took first.
fn assign(me: &str, numbers: &[u32], to_assign: &[u32], force: bool, now: u64) -> Result<Vec<u32>> {
    if numbers.is_empty() {
        println!("this folder is yours");
        return Ok(Vec::new());
    }
    for number in to_assign {
        edit_assignee(*number, "--add-assignee").map_err(|e| {
            format!(
                "{e}\nWithout write access to the repository, comment on the issue instead: a \
                 maintainer assigns you."
            )
        })?;
    }
    // Someone may have claimed one of them at the same moment: the first one keeps it.
    let (_, issues) = read()?;
    let mut lost = Vec::new();
    for number in numbers {
        let issue = find(&issues, *number)?;
        if !issue.assigned.iter().any(|sign| sign.login == me) {
            return Err(format!("GitHub did not assign you to #{number}").into());
        }
        if !force && issue.is_held_from(me, now) {
            if to_assign.contains(number) {
                edit_assignee(*number, "--remove-assignee")?;
            }
            lost.push(*number);
        } else {
            println!("yours:\n{}{}", issue.line(now), issue.history());
        }
    }
    Ok(lost)
}

/// Adds the user to the issue's assignees, or removes them.
fn edit_assignee(number: u32, option: &str) -> Result<String> {
    gh(&["issue", "edit", &number.to_string(), option, "@me"])
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_000 * DAY;

    /// An issue as gh gives it: `assigned` and `comments` are `login=days ago`.
    fn issues(assigned: &str, comments: &str, work: &str) -> Vec<Issue> {
        let seconds = |signs: &str| {
            let signs = list(signs).map(|sign| {
                let (login, days) = sign.split_once('=').unwrap();
                format!("{login}={}", NOW - days.parse::<u64>().unwrap() * DAY)
            });
            signs.collect::<Vec<_>>().join(",")
        };
        let logins: Vec<_> = list(assigned)
            .map(|sign| sign.split('=').next().unwrap())
            .collect();
        let issue = format!(
            "42\tA title\tv0.6.0 Canvas\ttype: bug,area: app\t{}\t{}\t{}\t{}\tsnap.rs\t\t",
            NOW - 100 * DAY,
            logins.join(","),
            seconds(assigned),
            seconds(comments),
        );
        let (me, issues) = parse(&issue, &format!("user\tme\n{work}")).unwrap();
        assert_eq!(me, "me");
        issues
    }

    fn state(assigned: &str, comments: &str, work: &str) -> State {
        issues(assigned, comments, work)[0].state("me", NOW)
    }

    fn pull(login: &str, days: u64, draft: bool, linked: &str) -> String {
        let at = NOW - days * DAY;
        format!("pull\t7\t{login}\tfeature/some-slug\t{at}\t{draft}\t{linked}")
    }

    fn branch(login: &str, days: u64) -> String {
        let at = NOW - days * DAY;
        format!("branch\tbugfix/42-some-slug\t{login}\t{at}")
    }

    #[test]
    fn an_issue_is_free_until_someone_holds_it() {
        assert_eq!(state("", "", ""), State::Free);
        // A comment is not a claim, and neither is an old branch nobody opened a pull request for.
        assert_eq!(state("", "bob=1", ""), State::Free);
        assert_eq!(state("", "", &branch("bob", 30)), State::Free);
        assert_eq!(state("me=300", "", ""), State::Yours);
    }

    #[test]
    fn work_without_an_assignment_holds_an_issue() {
        assert_eq!(state("", "", &branch("bob", 2)), State::Taken);
        assert_eq!(state("", "", &pull("bob", 2, true, "41,42")), State::Taken);
        assert_eq!(state("", "", &pull("bob", 2, true, "41")), State::Free);
        assert_eq!(state("", "", &pull("me", 2, true, "42")), State::Yours);
    }

    #[test]
    fn a_held_issue_is_quiet_without_a_recent_sign_of_its_holder() {
        assert_eq!(state("bob=3", "", ""), State::Taken);
        assert_eq!(state("bob=30", "", ""), State::Quiet);
        assert_eq!(state("bob=30", "bob=5", ""), State::Taken);
        assert_eq!(state("bob=30", "eve=5", ""), State::Quiet);
        assert_eq!(state("bob=30", "", &branch("bob", 14)), State::Taken);
        assert_eq!(state("bob=30", "", &branch("bob", 15)), State::Quiet);
        let draft = |draft| pull("bob", 20, draft, "42");
        assert_eq!(state("bob=30", "", &draft(true)), State::Quiet);
        // It waits for a review, not for its author.
        assert_eq!(state("bob=30", "", &draft(false)), State::Taken);
    }

    #[test]
    fn an_issue_held_with_someone_is_shared() {
        assert_eq!(state("me=1,bob=2", "", ""), State::Shared);
        let bobs = pull("bob", 2, true, "42");
        assert_eq!(state("me=30", "", &bobs), State::Shared);
        // One of two holders at work is enough for the others.
        assert_eq!(state("bob=40,eve=1", "", ""), State::Taken);
        assert_eq!(state("bob=40,eve=30", "", ""), State::Quiet);
    }

    #[test]
    fn claiming_steps_on_nobody() {
        let held =
            |assigned: &str, work: &str| issues(assigned, "", work)[0].is_held_from("me", NOW);
        let of = |login: &str| pull(login, 2, true, "42");
        assert!(!held("", "") && !held("me=1", "") && !held("", &branch("bob", 30)));
        // Quiet or not, the issue of someone else takes a decision.
        assert!(held("bob=1", "") && held("bob=90", "") && held("", &branch("bob", 2)));
        // Of two claims at the same moment, the first one holds.
        assert!(held("me=1,bob=2", "") && !held("bob=1,me=2", ""));
        // An old assignment does not hold against the work of someone else.
        assert!(held("me=30", &of("bob")));
        // Once the user has work of their own, forced or not, it goes on.
        assert!(!held("bob=30,me=1", &of("me")));
        assert!(!held(
            "bob=30,me=1",
            &format!("{}\n{}", of("bob"), of("me"))
        ));
    }

    #[test]
    fn epics_and_status_labels_are_not_ready() {
        for (title, labels, expected) in [
            ("Epic: x", "", State::NotReady),
            ("x", "area: app,status: needs-adr", State::NotReady),
            ("x", "status: blocked", State::NotReady),
            ("x", "priority: high", State::Free),
        ] {
            let issue = parse_issue(&format!("1\t{title}\t\t{labels}\t0\t\t\t\t\t\t")).unwrap();
            assert_eq!(issue.state("me", NOW), expected, "{title:?} {labels:?}");
        }
    }

    #[test]
    fn a_line_says_who_holds_the_issue_and_what_shows_it() {
        let line = issues("bob=3", "", &pull("bob", 1, true, "42"))[0].line(NOW);
        assert_eq!(
            line,
            "  #42 A title | bug | bob assigned 3 days ago; draft PR #7 by bob, commit 1 day ago \
             | snap.rs"
        );
        let line = issues("bob=0", "", "")[0].line(NOW);
        assert!(
            line.contains("bob assigned less than a day ago; no branch or PR"),
            "{line}"
        );
    }

    #[test]
    fn an_epic_stands_for_its_issues() {
        let line = |number: u32, title: &str, links: &str| {
            format!("{number}\t{title}\t\t\t0\t\t\t\t\t{links}\t")
        };
        let lines = [
            line(1, "Epic: x", "2,3,99"),
            line(2, "listed", ""),
            line(3, "listed, and part of it", "1"),
            line(4, "part of it", "1"),
            line(5, "of another", "6"),
            line(7, "Epic: of epics", "1,5"),
        ];
        let (_, issues) = parse(&lines.join("\n"), "user\tme").unwrap();
        let numbers = |asked: &[u32]| -> Vec<u32> {
            let selected = select(&issues, asked).unwrap();
            selected.iter().map(|issue| issue.number).collect()
        };
        assert_eq!(numbers(&[1]), [2, 3, 4]);
        assert_eq!(numbers(&[5, 1, 3]), [2, 3, 4, 5]);
        assert_eq!(numbers(&[7]), [1, 5]);
        assert!(select(&issues, &[99]).is_err());
    }

    #[test]
    fn branches_name_their_issue() {
        assert_eq!(issue_of_branch("feature/520-paint-to-geometry"), Some(520));
        assert_eq!(issue_of_branch("bugfix/7-x"), Some(7));
        assert_eq!(issue_of_branch("feature/ci-lighter-debug-info"), None);
        assert_eq!(issue_of_branch("release/0.2.0"), None);
    }

    #[test]
    fn answers_of_another_shape_are_errors() {
        assert!(parse("1\ttitle", "user\tme").is_err());
        assert!(parse("", "").is_err());
        assert!(parse("", "user\tme\nother\tline").is_err());
        assert!(parse_numbers(&["#12".into(), "13".into()]).is_ok());
        assert!(parse_numbers(&["--mine".into()]).is_err());
    }
}
