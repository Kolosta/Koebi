//! Local CI gate, mirroring `.github/workflows/ci.yml`.

use std::process::Command;
use std::time::SystemTime;

use crate::util::{self, Result};
use crate::workspace::{Crates, Workspace};

enum Outcome {
    Passed,
    Skipped(&'static str),
    Failed(String),
}

fn outcome(result: Result<()>) -> Outcome {
    match result {
        Ok(()) => Outcome::Passed,
        Err(error) => Outcome::Failed(error.to_string()),
    }
}

/// `cargo xtask ci`: runs every check and reports all failures at the end.
pub(crate) fn run(fast: bool) -> Result<()> {
    let mut results: Vec<(&str, Outcome)> = Vec::new();

    util::step("format");
    results.push((
        "fmt",
        outcome(util::run(util::cargo().args(["fmt", "--all", "--check"]))),
    ));

    util::step("clippy");
    let clippy = util::cargo()
        .args([
            "clippy",
            "--workspace",
            "--all-targets",
            "--locked",
            "--",
            "-D",
            "warnings",
        ])
        .status();
    results.push((
        "clippy",
        match clippy {
            Ok(status) if status.success() => Outcome::Passed,
            Ok(status) => Outcome::Failed(format!("clippy exited with {status}")),
            Err(error) => Outcome::Failed(error.to_string()),
        },
    ));

    util::step("tests");
    let tests = if util::has_cargo_subcommand("nextest") {
        util::run(util::cargo().args(["nextest", "run", "--workspace", "--locked"]))
    } else {
        util::run(util::cargo().args(["test", "--workspace", "--all-targets", "--locked"]))
    };
    results.push(("tests", outcome(tests)));
    let doctests = util::run(util::cargo().args(["test", "--workspace", "--doc", "--locked"]));
    results.push(("doctests", outcome(doctests)));

    util::step("translations");
    results.push((
        "translations",
        outcome(crate::i18n::run(&["check".to_owned()])),
    ));

    if !fast {
        util::step("docs");
        let docs = util::run(
            util::cargo()
                .args(["doc", "--workspace", "--no-deps", "--locked"])
                .env("RUSTDOCFLAGS", "-D warnings"),
        );
        results.push(("docs", outcome(docs)));

        util::step("shaders");
        results.push((
            "shaders",
            if util::find_tool("glslc").is_some() {
                outcome(crate::shaders::run(true))
            } else {
                Outcome::Skipped("glslc not found (install the Vulkan SDK)")
            },
        ));

        util::step("dependencies");
        results.push((
            "cargo-deny",
            if util::has_cargo_subcommand("deny") {
                outcome(util::run(util::cargo().args(["deny", "check"])))
            } else {
                Outcome::Skipped("cargo install cargo-deny --locked")
            },
        ));

        util::step("spelling");
        results.push((
            "typos",
            if util::find_tool("typos").is_some() {
                let mut typos = Command::new("typos");
                typos.current_dir(util::workspace_root());
                outcome(util::run(&mut typos))
            } else {
                Outcome::Skipped("cargo install typos-cli --locked")
            },
        ));
    }

    println!("\n==> summary");
    let mut failed = 0;
    for (name, outcome) in &results {
        match outcome {
            Outcome::Passed => println!("  PASS  {name}"),
            Outcome::Skipped(reason) => println!("  SKIP  {name} ({reason})"),
            Outcome::Failed(error) => {
                failed += 1;
                println!("  FAIL  {name}: {error}");
            }
        }
    }
    if failed == 0 {
        Ok(())
    } else {
        Err(format!("{failed} check(s) failed").into())
    }
}

/// Crates whose tests write references that are not golden images: `koebi-doc` its page of node
/// kinds and its sample files, `koebi-tokens` its palettes.
const OTHER_REFERENCES: [&str; 2] = ["koebi-doc", "koebi-tokens"];

/// The crates whose tests compare with a reference they can write again.
fn crates_with_references(workspace: &Workspace) -> Crates {
    let mut crates = workspace.all();
    crates.retain(|name| {
        OTHER_REFERENCES.contains(&name.as_str()) || workspace.has(name, "tests/golden")
    });
    crates
}

/// `cargo xtask bless`: regenerates the golden images and generated references of the tests that
/// have some, or only of the crates (`-p`) and tests (a part of their name) given.
pub(crate) fn bless(args: &[String]) -> Result<()> {
    let workspace = Workspace::load()?;
    let mut crates = Crates::new();
    let mut filter = None;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "-p" => {
                crates.insert(rest.next().ok_or("-p needs a crate's name")?.clone());
            }
            flag if flag.starts_with('-') => return Err(format!("unknown option {flag}").into()),
            name if filter.is_none() => filter = Some(name),
            _ => return Err("bless takes one test name".into()),
        }
    }
    if crates.is_empty() {
        crates = crates_with_references(&workspace);
    }
    let mut command = util::cargo();
    command.args(["test", "--locked", "--tests"]);
    for name in &crates {
        command.args(["-p", name]);
    }
    if let Some(filter) = filter {
        command.args(["--", filter]);
    }
    let started = SystemTime::now();
    util::run(
        command
            .env("KOEBI_BLESS", "1")
            .env("KOEBI_REQUIRE_GPU", "1"),
    )?;

    // Written by this run, and different from the last commit: work in progress is not listed.
    let root = util::workspace_root();
    let mut references = util::changed_since("HEAD")?;
    references.retain(|file| {
        let written = root.join(file).metadata().and_then(|data| data.modified());
        written.is_ok_and(|time| time >= started)
    });
    if references.is_empty() {
        println!("no reference changed");
    } else {
        println!(
            "{} reference(s) changed: look at each, and restore those that should not have:\n  {}",
            references.len(),
            references.join("\n  ")
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every crate whose sources read `KOEBI_BLESS`, or use the golden images of the testkit.
    #[test]
    fn every_crate_that_writes_references_is_blessed() {
        let crates = crates_with_references(&Workspace::load().unwrap());
        let expected = [
            "koebi",
            "koebi-canvas",
            "koebi-doc",
            "koebi-render",
            "koebi-tokens",
            "koebi-ui",
        ];
        assert!(crates.iter().eq(expected), "{crates:?}");
    }
}
