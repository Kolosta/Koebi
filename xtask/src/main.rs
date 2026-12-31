//! Koebi development automation: `cargo xtask <command>`.
//!
//! Every repetitive task (local CI, shaders, golden images, releases, mobile packaging) is a
//! Rust function here instead of a shell script, so it behaves the same on Windows, Linux and
//! macOS, for humans, CI and AI agents. Standard library only.

#![allow(
    clippy::print_stdout,
    clippy::print_stderr,
    reason = "xtask is a command-line tool"
)]

mod android;
mod bench;
mod chats;
mod ci;
mod commits;
mod desktop;
mod gitflow;
mod i18n;
mod impact;
mod ios;
mod issues;
mod package;
mod release;
mod shaders;
mod util;
mod verify;
mod version;
mod workspace;

use std::process::ExitCode;

use util::Result;

const HELP: &str = "\
Usage: cargo xtask <command> [options]

Quality
  verify [--base <ref>] [--dry-run]
                                  Run the checks the current change needs: its crates and those
                                  that depend on them (--dry-run: print them only)
  ci [--fast]                     Run the local CI gate (fmt, clippy, tests, docs, shaders, deny, typos)
  shaders [--check]               Compile GLSL to SPIR-V (--check: fail if committed SPIR-V is stale)
  bless [-p <crate>]... [<test>]  Regenerate golden images and generated references after an
                                  intended change, of the tests whose name holds <test>
  bench [--save]                  Measure performance in release: scenes, text, offscreen frames,
                                  start-up (--save: write docs/performance/baseline.md)

Translations (docs/development/translation.md)
  i18n extract                    Write the template koebi.pot from the messages of the sources
  i18n update                     Extract, then merge the template into every catalog
  i18n stats [--markdown]         Print how much of the template each catalog translates
  i18n check                      Fail on an outdated template or catalog, or a catalog error
  i18n new <code> --name <native> --english <name> --plural <Plural-Forms>
                                  Start the catalog of a language

Issues (needs gh)
  issues [<issue>...] [--milestone <title>]
                                  Show who holds the open issues and whether they work on them (an
                                  epic stands for its issues)
  claim [--force] <issue>...      Take issues that nobody else holds: assigns you (--force: even if
                                  someone does, beside them), and this folder for this chat
  claim --done                    Say that this chat no longer works here

Git workflow
  install-hooks                   Use the versioned git hooks in .githooks/
  gitflow-check --head <b> [--base <b>]
                                  Validate a branch name, and a pull request target with --base
  commit-msg <file>               Validate a Conventional Commits message (commit-msg hook)
  version --next                  Print the next SemVer version, from the commits since the last tag
  version <X.Y.Z>                 Set the workspace version (release and hotfix branches)
  release-check --head <branch>   Check a release/hotfix branch: version, tag, changelog, bump

Packaging
  package [--target <triple>] [--universal]
                                  Build a release archive for desktop (target/dist/)
  install-desktop [--release]     Linux: build Koebi and make it open .koebi files, with their
                                  icon and previews, for the current user (~/.local/share)
  android [--release] [--abi <abi,...>] [--no-gradle]
                                  Build libkoebi.so with cargo-ndk and the APK with Gradle
  ios [--release] [--device] [--run]
                                  Build Koebi.app for the iOS simulator (or a device), optionally run it";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match dispatch(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\nxtask error: {error}");
            ExitCode::FAILURE
        }
    }
}

fn dispatch(args: &[String]) -> Result<()> {
    let (command, rest) = args
        .split_first()
        .map_or(("help", &[][..]), |(c, r)| (c.as_str(), r));
    let has = |flag: &str| rest.iter().any(|arg| arg == flag);
    let value = |flag: &str| {
        rest.iter()
            .position(|arg| arg == flag)
            .and_then(|i| rest.get(i + 1))
            .map(String::as_str)
    };
    match command {
        "ci" => ci::run(has("--fast")),
        "verify" => verify::run(&verify::Options::parse(rest)?),
        "shaders" => shaders::run(has("--check")),
        "bless" => ci::bless(rest),
        "bench" => bench::run(has("--save")),
        "i18n" => i18n::run(rest),
        "issues" => issues::show(rest),
        "claim" => issues::claim(rest),
        "install-hooks" => util::install_hooks(),
        "gitflow-check" => {
            let head = value("--head").ok_or("--head <branch> is required")?;
            match value("--base") {
                Some(base) => gitflow::check_pull_request(head, base)?,
                None => {
                    gitflow::classify(head)?;
                }
            }
            println!("gitflow: OK");
            Ok(())
        }
        "commit-msg" => {
            let file = rest.first().ok_or("usage: cargo xtask commit-msg <file>")?;
            commits::check_message_file(file.as_ref())
        }
        "version" => match rest.first().map(String::as_str) {
            Some("--next") => release::print_next(),
            Some(version) => version::set(version),
            None => Err("usage: cargo xtask version <X.Y.Z | --next>".into()),
        },
        "release-check" => release::check(value("--head").ok_or("--head <branch> is required")?),
        "package" => package::run(value("--target"), has("--universal")),
        "install-desktop" => desktop::install(has("--release")),
        "android" => android::run(&android::Options {
            release: has("--release"),
            abis: value("--abi").map_or_else(android::default_abis, |list| {
                list.split(',').map(str::to_owned).collect()
            }),
            gradle: !has("--no-gradle"),
        }),
        "ios" => ios::run(&ios::Options {
            release: has("--release"),
            device: has("--device"),
            run: has("--run"),
        }),
        "help" | "--help" | "-h" => {
            println!("{HELP}");
            Ok(())
        }
        other => Err(format!("unknown command {other:?}\n\n{HELP}").into()),
    }
}
