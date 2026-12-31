# Koebi — project memory for Claude Code

<!-- Keep this file under ~150 lines: it is loaded into every session. Put area-specific
     guidance in .claude/rules/ (loaded only for matching files) and procedures in
     .claude/skills/ (loaded on demand). Block HTML comments like this one cost no tokens. -->

Koebi is a cross-platform (Windows, Linux, macOS, Android, iOS) Rust application that draws
its entire UI with its own Vulkan renderer. SDL3 only provides windows, input, lifecycle and the
Vulkan surface. Performance, precise color control and a clean architecture are the priorities.

## Non-negotiable rules

1. **Dependencies**: runtime crates are `ash` and `sdl3-sys`, nothing else. Never run `cargo add`
   or edit `[workspace.dependencies]` on your own: a new crate needs an ADR (`/adr`) and the
   maintainer's approval, then an entry in `deny.toml` (CI rejects any unlisted crate).
2. **Git**: never commit on `main`/`develop`, never push to `main`, never force-push. Work on a
   gitflow branch, in a worktree (see Git workflow), and open a pull request. Commits and PR titles follow
   Conventional Commits. Humans author every commit: no `Co-Authored-By` trailer, no
   "Generated with" line or session link in commits, PRs, issues or release notes.
3. **Done means verified**: run `/check` (`cargo xtask verify`) before saying a task is finished,
   and never report a check that did not run. New behaviour ships with tests at the right level
   (see Testing); a bug fix starts with a failing regression test.
   Aim for the smallest complete, correct and maintainable solution, not the shortest code.
4. **Unsafe**: allowed only in `koebi-gpu`, `koebi-platform`, FFI glue (such as the COM server of
   `koebi-thumbnails`) and the test-only counting allocator of `koebi-testkit` (ADR 0026). Every
   `unsafe` block has a `// SAFETY:` comment stating why its invariants hold. Safe public APIs
   must make undefined behaviour impossible.
5. **Errors, not panics**: library code returns `Result` with its crate's `Error` type.
   `unwrap()` only in tests; `expect("why this cannot fail")` only for real invariants.
6. **Hot paths**: no allocation per frame (reuse buffers, `Scene::clear`), no hidden GPU waits
   (`wait_idle`, `submit_and_wait`) outside init, resize and teardown. Tests count the
   allocations of steady frames (`koebi_testkit::allocations`): a new screen gets one.
7. **Language**: answer the user in the language they write in; write code, comments, docs,
   commits and PRs in English.

## Repository map

```text
apps/koebi/               the application (composition root); e2e tests in tests/
crates/koebi-core/        geometry, color science, input vocabulary, logging, id hashing; no deps
crates/koebi-design/      design token engine; koebi-tokens/ holds Koebi's tokens and themes
crates/koebi-geom/        document geometry in f64: paths, strokes, booleans, curves for the GPU
crates/koebi-doc/         the document as a typed node graph: edits, history, operations,
                          evaluation into per-page programs, `.koebi` files
crates/koebi-canvas/      canvas renderer: evaluated programs drawn from their curves into views
crates/koebi-ui/          components drawn from typed token styles, immediate-mode interaction
crates/koebi-input/       actions and shortcuts: keymap, contexts, gestures, conflicts
crates/koebi-workspace/   workspace model: tiled areas, joins, editor stacks
crates/koebi-i18n/        translations: gettext catalogs (locales/) compiled in; no deps
crates/koebi-text/        fonts, shaping, line breaking, paragraphs
crates/koebi-svg/         icon compiler; koebi-icons/ holds the icons, checked by build.rs
crates/koebi-image/       PNG codec
crates/koebi-gpu/         Vulkan RHI: device, memory, resources, pipelines, presenter
crates/koebi-render/      2D renderer: Scene -> instanced draws; GLSL in shaders/, SPIR-V committed
crates/koebi-platform/    SDL3 layer: App trait, windows, events, Vulkan surface, document types
crates/koebi-thumbnails/  Explorer's thumbnails of .koebi files: a COM in-process DLL (raw FFI)
crates/koebi-testkit/     dev-only: headless GPU, offscreen readback, golden images, allocations
xtask/                    automation, std-only (`cargo xtask help`)
platform/                 Android Gradle project, iOS/macOS Info.plist templates
docs/                     architecture, ADRs, development guides, AI workflow
```

Layering (enforced by Cargo): `app -> ui -> render -> gpu -> core`, `render -> text -> core`,
`app -> platform -> core`, `ui -> tokens -> design -> core` and `ui -> icons -> svg`,
`render -> svg` (`svg` depends on nothing), `geom -> core`, `doc -> geom`,
`canvas -> gpu, geom, doc`, `image -> core`, `thumbnails -> doc, image` (the app reads its class
id on Windows), `app, ui, tokens -> i18n` (`i18n` depends on nothing).
`render`, `gpu` and `ui` never see SDL; `platform` never sees the renderer; `core` depends on
nothing.

## Where to look

Read the part a task needs, found by its headings: the longest pages are about 15,000 tokens.
Each crate's `src/lib.rs` documents its model; `docs/adr/README.md` lists the decisions.

| Work on | Read | Tests |
|---|---|---|
| document, nodes, files | `docs/architecture/document-and-canvas.md`, `docs/development/koebi-file.md` | `crates/koebi-doc/tests/` |
| canvas, geometry | ADR 0029 | `crates/koebi-canvas/tests/`, `koebi-geom` units |
| editors, tools, shortcuts | `docs/development/{editors,actions-and-shortcuts}.md` | `apps/koebi/src/**/tests` |
| components, tokens, themes | `docs/design-system/{components,README,color}.md` | `crates/koebi-ui/tests/`, `koebi-tokens` |
| renderer, shaders | `docs/architecture/{overview,pixel-grid}.md` | `crates/koebi-render/tests/` |
| Vulkan | `docs/architecture/gpu-abstraction.md` | `crates/koebi-gpu/tests/` |
| windows, mobile | `docs/architecture/windows.md`, `docs/development/platforms.md` | `apps/koebi/tests/` |

## Commands

```sh
cargo run -p koebi                  # run (add `-- --frames 120` to exit after 120 frames)
cargo xtask verify                  # the checks this change needs: its crates and their dependents
cargo xtask ci                      # the complete gate, as CI: releases, or when in doubt
cargo test -p koebi-doc --lib ops   # some tests of a crate, while iterating
cargo xtask shaders                 # GLSL -> SPIR-V (Vulkan SDK glslc); commit the .spv files
cargo xtask bless [-p <crate>] [<test>]  # regenerate golden images after an intended change
cargo xtask i18n update             # after changing interface messages: template and catalogs
cargo xtask bench [--save]          # performance in release; --save writes docs/performance/baseline.md
cargo xtask android | ios --run     # mobile builds (docs/development/platforms.md)
```

Useful environment: `KOEBI_LOG=debug`, `KOEBI_VALIDATION=1|required`, `KOEBI_ADAPTER=<name>`,
`KOEBI_REQUIRE_GPU=1` (GPU tests fail instead of skipping, as in CI), `KOEBI_PROFILE=1` (time of
each `profile_scope!`, logged at exit).

## Git workflow (gitflow)

- `main`: released code only, tagged `vX.Y.Z`. `develop`: integration, the default branch.
- `feature/<issue>-<slug>`, `bugfix/<issue>-<slug>`: from develop, PR to develop, squash merge.
- `release/X.Y.Z`: from develop (`cargo xtask version X.Y.Z`), PR to main, merge commit.
  `hotfix/X.Y.Z`: from main, PR to main. CD then tags, publishes and opens the main -> develop
  back-merge PR automatically.
- **Worktrees**: the main checkout stays on `develop`, for the maintainer to build and run at any
  time. Never edit, switch or build there: work in a sibling worktree with its own `target/`, and
  enter it with `EnterWorktree`, or the rules of `.claude/rules/` do not load (`/feature`).
- **Several people work here**: `cargo xtask claim <n>` before starting an issue, never one that
  someone else holds (`cargo xtask issues` tells).
- Skills: `/implement` (an issue, several, or `next`), `/feature`, `/pr`, `/release`, `/hotfix`.

## Testing (docs/development/testing.md)

The cheapest level that proves the behaviour, once: **unit** (`mod tests` beside the code) >
**integration** (`crates/<crate>/tests/`, public API, headless GPU through `gpu_or_skip`) >
**functional** (exact pixels) > **golden** images (`assert_golden!`, `cargo xtask bless` only
after an intended change, every PNG looked at) > **end-to-end** (`apps/koebi/tests/e2e.rs`).

## Conventions (details in .claude/rules/ and docs/development/coding-standards.md)

- Rust 2024, toolchain pinned by `rust-toolchain.toml`; clippy `pedantic` with `-D warnings`;
  `#[allow(lint, reason = "...")]` always carries a reason. A hook formats edited files.
- RAII everywhere: GPU objects are destroyed by `Drop`, through the device's deferred-deletion
  queue when the GPU may still use them. Never call `vkDestroy*` by hand outside `koebi-gpu`.
- Every public item has a doc comment; every module starts with `//!` explaining its role.
- Log with `koebi_core::{error,warn,info,debug,trace}!`, never `println!` in libraries.
- Every text the interface shows goes through `koebi_i18n` (`tr`, `trc`, `n_!`, `fill`): whole
  sentences with placeholders; logs, ids and token docs stay English (docs/development/translation.md).
- Colors are `koebi_core::Color` (gamma-encoded sRGB, straight alpha). UI values come from design
  tokens (`koebi-design`, ADR 0008): components read component tokens, never raw literals.

## Working efficiently (tokens and context)

- **One subject per session**: an issue, or a few that change the same code. Every request reads
  the whole context again: a long session is the main cost. Then name what a new one should do.
- Effort in proportion to risk (scale in `/implement`); no check repeated when nothing changed.
- Work directly by default. Delegate a search over many files to `Explore`, a finished change of
  medium or high risk to `rust-reviewer`, GPU lifetimes and synchronization to `vulkan-auditor`.
- Use the LSP tool for definitions and references. Send long output to a file, then read the
  lines that matter; `/check` and `/ci-debug` return only a summary.

# Compact instructions

When compacting, keep: the task goal and acceptance criteria, decisions and their reasons,
files changed, failing test names with their key error lines, and open TODOs. Drop: full build
logs, file listings and file contents that can be re-read.
