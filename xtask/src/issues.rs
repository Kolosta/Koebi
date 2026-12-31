//! Who works on which issue: `cargo xtask issues` and `cargo xtask claim`.
//!
//! An assignment says who holds an issue, not that they work on it. The commands put it beside
//! what shows work (pull requests, branches, commits, comments), so that people and AI agents take
//! issues without stepping on one another. GitHub is read through `gh`, whose `--jq` turns its
//! JSON into the tab-separated lines parsed here.

use std::collections::BTreeSet;
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};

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
        timelineItems(last: 50, itemTypes: [ASSIGNED_EVENT, ISSUE_COMMENT]) {
          nodes {
            ... on AssignedEvent { createdAt assignee { ... on User { login } } }
            ... on IssueComment { createdAt author { login } }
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
  ([.body // "" | scan("[a-z0-9_/-]+\\.rs")] | unique | join(" "))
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
    pulls: Vec<Pull>,
    branches: Vec<Branch>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Nobody holds it.
    Free,
    /// The user holds it.
    Yours,
    /// Someone else holds it and works on it.
    Taken,
    /// Someone else holds it, without a sign of work for [`QUIET_DAYS`].
    Quiet,
    /// Nobody holds it, but it cannot start: an epic, or a status label.
    NotReady,
}

impl State {
    const ALL: [Self; 5] = [
        Self::Yours,
        Self::Free,
        Self::Taken,
        Self::Quiet,
        Self::NotReady,
    ];

    fn title(self) -> String {
        match self {
            Self::Free => "free".into(),
            Self::Yours => "yours".into(),
            Self::Taken => "taken: someone works on it".into(),
            Self::Quiet => {
                format!("quiet: held by someone, no sign of work for {QUIET_DAYS} days, ask them")
            }
            Self::NotReady => "not ready: an epic, blocked, or waiting for an ADR or triage".into(),
        }
    }
}

impl Issue {
    /// Who holds the issue: the first person assigned, unless only someone else has a pull request
    /// for it. Without an assignment, who has a pull request, or commits on a branch since `limit`.
    fn holder(&self, limit: u64) -> Option<&str> {
        let is_assigned = |login: &str| self.assigned.iter().any(|sign| sign.login == login);
        let pull = self.pulls.first().map(|pull| pull.commit.login.as_str());
        let assigned = self.assigned.first().map(|sign| sign.login.as_str());
        if assigned.is_some()
            && (self.pulls.is_empty() || self.pulls.iter().any(|p| is_assigned(&p.commit.login)))
        {
            return assigned;
        }
        pull.or_else(|| {
            let recent = self.branches.iter().find(|b| b.commit.at >= limit);
            recent.map(|branch| branch.commit.login.as_str())
        })
    }

    fn state(&self, me: &str, now: u64) -> State {
        let limit = now.saturating_sub(QUIET_DAYS * DAY);
        let Some(holder) = self.holder(limit) else {
            let waits = self.labels.iter().any(|l| NOT_READY.contains(&l.as_str()));
            return if waits || self.title.starts_with("Epic:") {
                State::NotReady
            } else {
                State::Free
            };
        };
        if holder == me {
            return State::Yours;
        }
        // A pull request that waits for its review is not abandoned, however old its commits.
        let in_review = self.pulls.iter().any(|pull| !pull.draft);
        let commits =
            (self.pulls.iter().map(|p| &p.commit)).chain(self.branches.iter().map(|b| &b.commit));
        let worked = (self.assigned.iter())
            .chain(&self.comments)
            .chain(commits)
            .any(|sign| sign.login == holder && sign.at >= limit);
        if in_review || worked {
            State::Taken
        } else {
            State::Quiet
        }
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
                let mut numbers: BTreeSet<u32> = list(linked)
                    .map(str::parse)
                    .collect::<std::result::Result<_, _>>()?;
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

/// `cargo xtask issues [<issue>...] [--milestone <start of its title>]`.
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
        (numbers.iter())
            .map(|number| find(&issues, *number))
            .collect::<Result<_>>()?
    };
    if shown.is_empty() {
        return Err(format!("no open issue in a milestone named {milestone:?}...").into());
    }
    for state in State::ALL {
        let group: Vec<_> = (shown.iter())
            .filter(|issue| issue.state(&me, now) == state)
            .collect();
        if !group.is_empty() {
            println!("{} ({})", state.title(), group.len());
            for issue in group {
                println!("{}", issue.line(now));
            }
        }
    }
    Ok(())
}

/// `cargo xtask claim <issue>...`: assigns the user to issues that nobody else holds.
pub(crate) fn claim(args: &[String]) -> Result<()> {
    let numbers = parse_numbers(args)?;
    if numbers.is_empty() {
        return Err("usage: cargo xtask claim <issue>...".into());
    }
    let (me, issues) = read()?;
    let now = now()?;
    for number in &numbers {
        let issue = find(&issues, *number)?;
        if matches!(issue.state(&me, now), State::Taken | State::Quiet) {
            let line = issue.line(now);
            return Err(format!("someone holds this issue, nothing was claimed:\n{line}").into());
        }
    }
    for number in &numbers {
        if !find(&issues, *number)?
            .assigned
            .iter()
            .any(|s| s.login == me)
        {
            gh(&[
                "issue",
                "edit",
                &number.to_string(),
                "--add-assignee",
                "@me",
            ])
            .map_err(|e| {
                format!(
                    "{e}\nWithout write access to the repository, comment on the issue instead: a \
                     maintainer assigns you."
                )
            })?;
        }
    }
    // Someone may have claimed one of them at the same moment: the first one keeps it.
    let (_, issues) = read()?;
    let mut lost = Vec::new();
    for number in &numbers {
        let issue = find(&issues, *number)?;
        match issue.state(&me, now) {
            State::Yours => println!("yours: #{number} {}", issue.title),
            State::Taken | State::Quiet => {
                let number = number.to_string();
                gh(&["issue", "edit", &number, "--remove-assignee", "@me"])?;
                lost.push(issue.line(now));
            }
            State::Free | State::NotReady => {
                return Err(format!("GitHub did not assign you to #{number}").into());
            }
        }
    }
    if lost.is_empty() {
        Ok(())
    } else {
        Err(format!("someone claimed these first:\n{}", lost.join("\n")).into())
    }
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
            "42\tA title\tv0.6.0 Canvas\ttype: bug,area: app\t{}\t{}\t{}\t{}\tsnap.rs",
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
        // An assignment to someone who left the work to another says less than their pull request.
        let bobs = pull("bob", 2, true, "42");
        assert_eq!(state("me=30", "", &bobs), State::Taken);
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
    fn the_first_person_assigned_holds_the_issue() {
        assert_eq!(state("me=1,bob=2", "", ""), State::Taken);
        assert_eq!(state("bob=1,me=2", "", ""), State::Yours);
    }

    #[test]
    fn epics_and_status_labels_are_not_ready() {
        for (title, labels, expected) in [
            ("Epic: x", "", State::NotReady),
            ("x", "area: app,status: needs-adr", State::NotReady),
            ("x", "status: blocked", State::NotReady),
            ("x", "priority: high", State::Free),
        ] {
            let issue = parse_issue(&format!("1\t{title}\t\t{labels}\t0\t\t\t\t")).unwrap();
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
