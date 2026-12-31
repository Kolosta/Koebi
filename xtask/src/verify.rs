//! `cargo xtask verify`: the checks a change needs, and no others.
//!
//! The changed files (since the branch left its base, committed or not) say which crates changed;
//! Cargo's dependency graph says which others they reach. What cannot be placed is checked as if
//! everything had changed. The complete gate stays `cargo xtask ci`, and GitHub's CI.

use std::fmt::Write as _;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use crate::util::{self, Result};
use crate::workspace::{Crates, Workspace};

/// Files outside a crate that its build script or its tests read: Cargo does not know them. A
/// folder ends with `/`.
const READ_BY: [(&str, &str); 2] = [
    // The page of every node kind, compared with the code (`koebi-doc/src/file/reference.rs`).
    ("docs/development/node-kinds.md", "koebi-doc"),
    // Icons of the application and its documents (`apps/koebi/build.rs`, `src/app_icon.rs`).
    ("platform/", "koebi"),
];

/// What no build or test reads: folders (ending with `/`) and files.
const READ_BY_NONE: [&str; 13] = [
    ".claude/",
    ".github/",
    ".githooks/",
    ".vscode/",
    "docs/",
    "scripts/",
    ".editorconfig",
    ".gitattributes",
    ".gitignore",
    "_typos.toml",
    "cliff.toml",
    "deny.toml",
    "rustfmt.toml",
];

/// Crates whose integration tests each need a process of their own: they open the application's
/// windows, or make GPU devices whose state must not leak from one test to the next. All other
/// tests run together in one process per binary: starting a process per test costs a second on
/// some Windows machines, for tests of a few milliseconds.
const ISOLATED: [&str; 4] = ["koebi", "koebi-canvas", "koebi-gpu", "koebi-render"];

/// Lines of a failed check's output shown; the rest is in its log.
const SHOWN_LINES: usize = 60;

/// Options of `cargo xtask verify`.
#[derive(Debug, Default)]
pub(crate) struct Options<'a> {
    /// What the changes are compared with, instead of the branch's gitflow base.
    pub(crate) base: Option<&'a str>,
    /// Print the plan and stop.
    pub(crate) dry_run: bool,
}

/// What the changed files mean for the checks.
#[derive(Debug, Default, PartialEq, Eq)]
struct Impact {
    /// Crates with a changed file.
    changed: Crates,
    /// Why every crate counts as changed, when the change cannot be placed.
    everything: Option<String>,
    format: bool,
    shaders: bool,
    dependencies: bool,
}

impl Impact {
    fn of(files: &[String], workspace: &Workspace) -> Self {
        let mut impact = Self::default();
        for file in files {
            let name = file.rsplit('/').next().unwrap_or(file);
            let extension = Path::new(name).extension().and_then(|e| e.to_str());
            impact.format |=
                extension == Some("rs") || matches!(name, "rustfmt.toml" | "rust-toolchain.toml");
            impact.shaders |= matches!(extension, Some("vert" | "frag" | "comp" | "glsl" | "spv"))
                || matches!(
                    file.as_str(),
                    ".github/vulkan-sdk-version" | "xtask/src/shaders.rs"
                );
            impact.dependencies |= matches!(name, "Cargo.toml" | "Cargo.lock" | "deny.toml");

            let covers = |pattern: &str| {
                file == pattern || (pattern.ends_with('/') && file.starts_with(pattern))
            };
            if let Some(owner) = workspace.owner(file) {
                impact.changed.insert(owner.to_owned());
            } else if let Some((_, reader)) = READ_BY.iter().find(|(pattern, _)| covers(pattern)) {
                impact.changed.insert((*reader).to_owned());
            } else if !READ_BY_NONE.iter().any(|pattern| covers(pattern))
                && (file.contains('/') || extension != Some("md"))
            {
                impact
                    .everything
                    .get_or_insert_with(|| format!("{file} may reach any crate"));
            }
        }
        if impact.everything.is_some() {
            impact.changed = workspace.all();
        }
        impact
    }
}

/// A check to run.
struct Check {
    name: &'static str,
    about: String,
    command: Command,
}

/// The checks of a change.
#[derive(Default)]
struct Plan {
    /// Checks that do not wait for Cargo's build lock: they run together, beside the others.
    light: Vec<Check>,
    /// Checks that build, one after another.
    heavy: Vec<Check>,
    /// What does not run, and why.
    skipped: Vec<(&'static str, String)>,
}

/// Optional tools that are not installed.
#[derive(Debug, Default)]
struct Missing(Vec<&'static str>);

impl Missing {
    fn find() -> Self {
        let mut missing = Vec::new();
        for tool in ["glslc", "typos"] {
            if util::find_tool(tool).is_none() {
                missing.push(tool);
            }
        }
        for tool in ["deny", "nextest"] {
            if !util::has_cargo_subcommand(tool) {
                missing.push(tool);
            }
        }
        Self(missing)
    }

    fn has(&self, tool: &str) -> bool {
        !self.0.contains(&tool)
    }
}

impl Plan {
    fn new(impact: &Impact, workspace: &Workspace, tools: &Missing) -> Self {
        let mut plan = Self::default();
        plan.add_light(impact, tools);
        plan.add_heavy(impact, workspace, tools);
        plan
    }

    fn skip(&mut self, name: &'static str, reason: impl Into<String>) {
        self.skipped.push((name, reason.into()));
    }

    fn add_light(&mut self, impact: &Impact, tools: &Missing) {
        let mut light = |name, about: &str, command| {
            self.light.push(Check {
                name,
                about: about.to_owned(),
                command,
            });
        };
        if impact.format {
            light("fmt", "workspace", cargo(&["fmt", "--all", "--check"]));
        }
        if impact.shaders && tools.has("glslc") {
            light(
                "shaders",
                "SPIR-V is current",
                xtask(&["shaders", "--check"]),
            );
        }
        if !impact.changed.is_empty() {
            light(
                "translations",
                "catalogs are current",
                xtask(&["i18n", "check"]),
            );
        }
        if impact.dependencies && tools.has("deny") {
            light("cargo-deny", "dependencies", cargo(&["deny", "check"]));
        }
        if tools.has("typos") {
            let mut typos = Command::new("typos");
            typos.current_dir(util::workspace_root());
            light("typos", "repository", typos);
        }

        if !impact.format {
            self.skip("fmt", "no Rust file changed");
        }
        if !impact.shaders {
            self.skip("shaders", "no shader changed");
        } else if !tools.has("glslc") {
            self.skip(
                "shaders",
                "NOT CHECKED: glslc not found (install the Vulkan SDK)",
            );
        }
        if !impact.dependencies {
            self.skip("cargo-deny", "no manifest changed");
        } else if !tools.has("deny") {
            self.skip(
                "cargo-deny",
                "NOT CHECKED: cargo install cargo-deny --locked",
            );
        }
        if !tools.has("typos") {
            self.skip("typos", "NOT CHECKED: cargo install typos-cli --locked");
        }
    }

    fn add_heavy(&mut self, impact: &Impact, workspace: &Workspace, tools: &Missing) {
        let affected = workspace.with_dependents(&impact.changed);
        if affected.is_empty() {
            self.skip("build and tests", "no crate reads what changed");
            return;
        }
        let rest = workspace.all().len() - affected.len();
        if rest > 0 {
            self.skip(
                "other crates",
                format!("{rest} do not depend on what changed"),
            );
        }
        let subset = |keep: &dyn Fn(&str) -> bool| -> Crates {
            affected.iter().filter(|name| keep(name)).cloned().collect()
        };
        let mut heavy = |name, crates: &Crates, before: &[&str], after: &[&str]| {
            if crates.is_empty() {
                return;
            }
            let mut command = cargo(before);
            for package in crates {
                command.args(["-p", package]);
            }
            command.arg("--locked").args(after);
            self.heavy.push(Check {
                name,
                about: count(crates.len(), "crate"),
                command,
            });
        };

        let isolated = subset(&|name| ISOLATED.contains(&name));
        let together = subset(&|name| !ISOLATED.contains(&name));
        let libraries = subset(&|name| workspace.has(name, "src/lib.rs"));
        heavy(
            "clippy",
            &affected,
            &["clippy", "--all-targets"],
            &["--", "-D", "warnings"],
        );
        // `--tests` takes the unit tests of libraries and binaries, and the integration tests.
        heavy(
            "tests",
            &together,
            &["test", "--no-fail-fast", "--tests"],
            &[],
        );
        heavy(
            "unit tests",
            &isolated,
            &["test", "--no-fail-fast", "--lib", "--bins"],
            &[],
        );
        if tools.has("nextest") {
            heavy(
                "isolated tests",
                &isolated,
                &["nextest", "run", "--no-fail-fast", "-E", "kind(test)"],
                &[],
            );
        } else {
            heavy(
                "isolated tests",
                &isolated,
                &["test", "--no-fail-fast", "--test", "*"],
                &[],
            );
        }
        heavy("doctests", &libraries, &["test", "--doc"], &[]);
        heavy("docs", &impact.changed, &["doc", "--no-deps"], &[]);
        if let Some(docs) = self.heavy.last_mut() {
            docs.command.env("RUSTDOCFLAGS", "-D warnings");
        }
        if affected != impact.changed {
            self.skip(
                "docs of dependent crates",
                "links into what changed are left to CI",
            );
        }
    }
}

/// `cargo xtask verify`: plans, runs and reports the checks of the current change.
pub(crate) fn run(options: &Options<'_>) -> Result<()> {
    let workspace = Workspace::load()?;
    let base = match options.base {
        Some(base) => base.to_owned(),
        None => default_base(&git(&["branch", "--show-current"])?).to_owned(),
    };
    let impact = match changed_files(&base) {
        Ok(files) if files.is_empty() => {
            println!("nothing changed since {base}");
            return Ok(());
        }
        Ok(files) => {
            println!("{} changed since {base}", count(files.len(), "file"));
            Impact::of(&files, &workspace)
        }
        Err(error) => Impact {
            changed: workspace.all(),
            everything: Some(format!("cannot compare with {base}: {error}")),
            format: true,
            shaders: true,
            dependencies: true,
        },
    };
    let affected = workspace.with_dependents(&impact.changed);
    println!("changed crates:  {}", list(&impact.changed));
    println!("affected crates: {}", list(&affected));
    if let Some(reason) = &impact.everything {
        println!("everything is checked: {reason}");
    }

    let plan = Plan::new(&impact, &workspace, &Missing::find());
    if options.dry_run {
        for check in plan.light.iter().chain(&plan.heavy) {
            println!("  RUN   {} ({})", check.name, check.about);
            println!("        {}", util::describe(&check.command));
        }
        print_skipped(&plan.skipped);
        return Ok(());
    }
    execute(plan)
}

/// The branch a branch is merged into, by gitflow.
fn default_base(branch: &str) -> &'static str {
    if branch.starts_with("release/") || branch.starts_with("hotfix/") {
        "origin/main"
    } else {
        "origin/develop"
    }
}

/// Files changed since the branch left `base`: committed, staged, modified, new and deleted, and
/// both names of a renamed one.
fn changed_files(base: &str) -> Result<Vec<String>> {
    let fork = git(&["merge-base", base, "HEAD"])?;
    let changed = git(&["diff", "--name-only", "--no-renames", &fork])?;
    let new = git(&["ls-files", "--others", "--exclude-standard"])?;
    let mut files: Vec<String> = changed
        .lines()
        .chain(new.lines())
        .map(str::to_owned)
        .collect();
    files.sort();
    files.dedup();
    Ok(files)
}

fn git(args: &[&str]) -> Result<String> {
    let output = util::output(
        Command::new("git")
            .current_dir(util::workspace_root())
            .args(["-c", "core.quotepath=off"])
            .args(args),
    )?;
    Ok(output.trim().to_owned())
}

fn cargo(args: &[&str]) -> Command {
    let mut command = util::cargo();
    command.args(args);
    command
}

/// This program, for the checks it has itself.
fn xtask(args: &[&str]) -> Command {
    let program = std::env::current_exe().unwrap_or_else(|_| "xtask".into());
    let mut command = Command::new(program);
    command.current_dir(util::workspace_root()).args(args);
    command
}

/// How a check ended.
struct Report {
    name: &'static str,
    about: String,
    time: Duration,
    /// What to show of it when it failed.
    failure: Option<String>,
}

fn execute(plan: Plan) -> Result<()> {
    let logs = util::target_dir().join("verify");
    fs::create_dir_all(&logs)?;
    let started = Instant::now();
    let mut reports = Vec::new();
    std::thread::scope(|scope| {
        let light: Vec<_> = plan
            .light
            .into_iter()
            .map(|check| scope.spawn(|| run_check(check, &logs)))
            .collect();
        for check in plan.heavy {
            let report = run_check(check, &logs);
            print_report(&report);
            reports.push(report);
        }
        for thread in light {
            let report = thread.join().expect("a check reports its errors");
            print_report(&report);
            reports.push(report);
        }
    });

    let failed: Vec<_> = reports.iter().filter(|r| r.failure.is_some()).collect();
    for report in &failed {
        println!("\n==> {} failed", report.name);
        println!("{}", report.failure.as_deref().unwrap_or_default());
    }
    println!();
    print_skipped(&plan.skipped);
    println!(
        "{} run in {:.0} s, logs in {}",
        count(reports.len(), "check"),
        started.elapsed().as_secs_f32(),
        logs.display()
    );
    if failed.is_empty() {
        println!("the complete gate is `cargo xtask ci`, and CI runs it on the pull request");
        Ok(())
    } else {
        Err(format!("{} failed", count(failed.len(), "check")).into())
    }
}

/// Runs a check with its output in a log.
fn run_check(mut check: Check, logs: &Path) -> Report {
    let started = Instant::now();
    let log = logs.join(format!("{}.log", check.name.replace(' ', "-")));
    let result = run_logged(&mut check.command, &log);
    let failure = match result {
        Ok(true) => None,
        Ok(false) => Some(end_of(&log)),
        Err(error) => Some(format!("cannot run it: {error}")),
    };
    Report {
        name: check.name,
        about: check.about,
        time: started.elapsed(),
        failure,
    }
}

fn run_logged(command: &mut Command, log: &PathBuf) -> std::io::Result<bool> {
    let output = File::create(log)?;
    let errors = output.try_clone()?;
    let status = command
        .stdin(Stdio::null())
        .stdout(output)
        .stderr(errors)
        .status()?;
    Ok(status.success())
}

/// The end of a log, where Cargo and the tests say what failed.
fn end_of(log: &Path) -> String {
    let text = fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    let hidden = lines.len().saturating_sub(SHOWN_LINES);
    let mut shown = String::new();
    if hidden > 0 {
        let _ = writeln!(shown, "({hidden} lines before, in {})", log.display());
    }
    shown.push_str(&lines[hidden..].join("\n"));
    shown
}

fn print_report(report: &Report) {
    println!(
        "  {}  {} ({}), {:.1} s",
        if report.failure.is_some() {
            "FAIL"
        } else {
            "PASS"
        },
        report.name,
        report.about,
        report.time.as_secs_f32()
    );
}

fn print_skipped(skipped: &[(&str, String)]) {
    for (name, reason) in skipped {
        println!("  SKIP  {name}: {reason}");
    }
}

fn list(crates: &Crates) -> String {
    if crates.is_empty() {
        "none".to_owned()
    } else {
        let names: Vec<&str> = crates.iter().map(String::as_str).collect();
        names.join(", ")
    }
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn impact(files: &[&str]) -> Impact {
        let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();
        Impact::of(&files, &Workspace::load().unwrap())
    }

    fn plan(files: &[&str]) -> Plan {
        let workspace = Workspace::load().unwrap();
        Plan::new(&impact(files), &workspace, &Missing::default())
    }

    fn names(plan: &Plan) -> Vec<&'static str> {
        let checks = plan.light.iter().chain(&plan.heavy);
        checks.map(|check| check.name).collect()
    }

    fn command(plan: &Plan, name: &str) -> String {
        let check = plan.heavy.iter().find(|check| check.name == name).unwrap();
        util::describe(&check.command)
    }

    #[test]
    fn documentation_alone_runs_the_spelling_only() {
        let plan = plan(&["docs/README.md", "CONTRIBUTING.md", ".claude/rules/gpu.md"]);
        assert_eq!(names(&plan), ["typos"]);
    }

    #[test]
    fn a_page_a_test_reads_counts_as_its_crate() {
        let changed = impact(&["docs/development/node-kinds.md"]).changed;
        assert!(changed.contains("koebi-doc"));
        let changed = impact(&["platform/windows/koebi.ico"]).changed;
        assert!(changed.contains("koebi"));
    }

    #[test]
    fn a_change_is_tested_with_the_crates_that_depend_on_it() {
        let plan = plan(&["crates/koebi-doc/src/ops.rs"]);
        let clippy = command(&plan, "clippy");
        for name in ["koebi-doc", "koebi-canvas", "koebi-thumbnails", "koebi"] {
            assert!(clippy.contains(&format!("-p {name} ")), "{clippy}");
        }
        assert!(!clippy.contains("koebi-geom"), "{clippy}");
        assert!(command(&plan, "tests").contains("-p koebi-doc "));
        let isolated = command(&plan, "isolated tests");
        assert!(isolated.contains("-p koebi-canvas "), "{isolated}");
        assert!(!isolated.contains("koebi-doc"), "{isolated}");
        assert!(!names(&plan).contains(&"shaders"));
        assert!(!names(&plan).contains(&"cargo-deny"));
    }

    #[test]
    fn what_cannot_be_placed_checks_everything() {
        let all = Workspace::load().unwrap().all();
        for file in [
            "Cargo.lock",
            ".cargo/config.toml",
            "clippy.toml",
            "new/file",
        ] {
            let impact = impact(&[file]);
            assert_eq!(impact.changed, all, "{file}");
            assert!(impact.everything.is_some(), "{file}");
        }
        assert!(impact(&["Cargo.lock"]).dependencies);
    }

    #[test]
    fn shaders_are_checked_when_their_sources_or_compiler_change() {
        assert!(impact(&["crates/koebi-render/shaders/rect.frag"]).shaders);
        assert!(impact(&["crates/koebi-render/shaders/spirv/rect.frag.spv"]).shaders);
        assert!(impact(&[".github/vulkan-sdk-version"]).shaders);
    }

    #[test]
    fn a_missing_tool_is_said_not_checked() {
        let workspace = Workspace::load().unwrap();
        let tools = Missing(vec!["glslc"]);
        let impact = impact(&["crates/koebi-render/shaders/rect.frag"]);
        let plan = Plan::new(&impact, &workspace, &tools);
        let (_, reason) = plan.skipped.iter().find(|(n, _)| *n == "shaders").unwrap();
        assert!(reason.starts_with("NOT CHECKED"));
    }

    #[test]
    fn files_named_by_the_tables_exist() {
        let root = util::workspace_root();
        for path in READ_BY.iter().map(|(path, _)| path).chain(&READ_BY_NONE) {
            assert!(root.join(path).exists() || *path == ".vscode/", "{path}");
        }
        let all = Workspace::load().unwrap().all();
        for name in ISOLATED.iter().chain(READ_BY.iter().map(|(_, name)| name)) {
            assert!(all.contains(*name), "{name}");
        }
    }

    #[test]
    fn releases_and_hotfixes_compare_with_main() {
        assert_eq!(default_base("release/0.2.0"), "origin/main");
        assert_eq!(default_base("hotfix/0.2.1"), "origin/main");
        assert_eq!(default_base("feature/12-text"), "origin/develop");
        assert_eq!(default_base(""), "origin/develop");
    }
}
