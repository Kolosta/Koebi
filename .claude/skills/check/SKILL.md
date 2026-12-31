---
name: check
description: Run the checks the current change needs (its crates and those that depend on them, tests, lints, docs, shaders, spelling) and report only the failures. Use once a change is complete, before its review or pull request.
argument-hint: "[--full | --base <ref>]"
context: fork
agent: general-purpose
model: haiku
background: false
allowed-tools: Bash(cargo *) PowerShell(cargo *) Read Grep Glob
---

Run the checks from the repository root and report the outcome. Arguments: "$ARGUMENTS".

- With `--full`: `cargo xtask ci`, the complete gate (about 15 minutes). For a release, a hotfix,
  or when asked.
- Otherwise `cargo xtask verify`, with `--base <ref>` if one is given (a branch stacked on
  another).

Run it in the background with a long timeout and wait for it to end: never cut it short, and never
report a check that did not finish. Its logs are in `target/verify/`.

- If everything passes, answer with the checks that ran, then every `SKIP` line with its reason,
  word for word. A line that says `NOT CHECKED` comes first: a tool is missing.
- If something fails, return for each failing check: its name, the exact error lines (file:line,
  lint name, test name and assertion message), and the most likely cause. Quote at most 30 lines
  per failure; never paste full logs.
- For GPU test failures, include any `[vulkan]` validation messages verbatim. For a golden image,
  name the files of `target/tmp/golden-failures/`.
- Do not modify any file, and never run `cargo xtask bless`: this skill only diagnoses.
