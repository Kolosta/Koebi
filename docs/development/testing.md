# Testing

Five levels, from cheapest to most expensive ([ADR 0006](../adr/0006-testing-strategy.md)).
Pick the cheapest level that proves the behaviour.

| Level | Where | Proves |
|---|---|---|
| Unit | `#[cfg(test)] mod tests` beside the code | pure logic: math, color, parsing, policies |
| Integration | `crates/<crate>/tests/*.rs` | public APIs, including a headless Vulkan device |
| Functional | `crates/koebi-render/tests/functional.rs` | rendered pixels match analytic expectations |
| Regression | `crates/koebi-render/tests/regression.rs` + `tests/golden/*.png` | complex renders match reviewed images |
| End-to-end | `apps/koebi/tests/e2e.rs` | the real binary opens a window, renders, exits cleanly |

## What a change needs

| Change | Tests |
|---|---|
| Documentation, comments, names, formatting | none |
| Refactoring without a change of behaviour | the existing ones; a new one only for behaviour found untested |
| Bug fix | one that fails for the reported reason, before the fix |
| New behaviour, public API | what callers rely on: results, edge cases, errors |
| Geometry, evaluation | invariants and degenerate cases, with an explicit tolerance |
| Renderer, Vulkan | functional pixels where they can be computed, validation silent |
| A component or a screen | its interaction, its allocations; a golden image if its look matters |
| A path through the whole application | end-to-end, for the few that nothing cheaper proves |

A test earns its place by catching a regression no other test catches. Proving one property at
several levels costs time at every run and says nothing more.

Beside tests, CI checks formatting, clippy, rustdoc, dependencies, spelling and SPIR-V
freshness.

## Running tests

```sh
cargo xtask verify                   # what the current change needs
cargo nextest run --workspace        # or: cargo test --workspace
cargo test --workspace --doc         # doctests (nextest does not run them)
cargo nextest run -p koebi-render    # one crate
KOEBI_REQUIRE_GPU=1 KOEBI_VALIDATION=required cargo nextest run --workspace   # as CI does
```

`cargo xtask ci` runs everything CI runs.

### Only what a change needs

`cargo xtask verify` compares the working tree with the commit the branch left `develop` at
(`main` for `release/*` and `hotfix/*`, `--base <ref>` for another), finds the crates that changed
and, from Cargo's dependency graph, those that depend on them. It lints and tests these, checks
SPIR-V, translations and dependencies when what they depend on changed, and lists what it skipped
and why. `--dry-run` prints the plan.

- A file it cannot place (`Cargo.lock`, `clippy.toml`, a new folder) checks everything.
- Files outside a crate that a test or a build script reads are declared in `READ_BY`
  (`xtask/src/impact.rs`).
- Unit tests, and the integration tests that need no process of their own, run together in one
  process per test binary. nextest, which CI and `cargo xtask ci` use, starts one process per
  test: on some Windows machines that costs a second each. The integration tests of the
  application, the canvas, the renderer and the RHI keep a process each.
- So a test never changes what others in its process see: `koebi_i18n::with_language`, not
  `set_language`; no environment variable, no current folder.

## GPU tests

GPU tests use `koebi-testkit`:

```rust
#[test]
fn clear_color_fills_the_target() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("clear_color_fills_the_target") else {
        return;
    };
    let image = gpu
        .render_offscreen(extent, TextureFormat::Rgba8Unorm, |encoder, target| {
            // record commands into `encoder`, drawing into `target`
        })
        .unwrap();
    assert_eq!(image.pixel(0, 0), [17, 19, 24, 255]);
    gpu.assert_no_validation_errors();
}
```

- Without a Vulkan driver the test prints a skip notice and passes, except when
  `KOEBI_REQUIRE_GPU=1` (CI), where it fails.
- Validation layers are enabled when available; `KOEBI_VALIDATION=required` makes their absence
  an error. Any validation error fails `assert_no_validation_errors`. A message of type general
  alone (the loader's, for example, about a layer registered whose manifest is gone) is logged as
  a warning and fails nothing.
- On Android and iOS, GPU tests skip unless `KOEBI_REQUIRE_GPU=1` is forwarded.
- Use `KOEBI_ADAPTER=llvmpipe` (or another name) to force a specific GPU.

## Functional tests

Assert pixels whose value can be computed by hand: solid fills, edges on whole pixels, known
blend results. Allow at most 1/255 difference per channel so tests hold on every driver
(lavapipe, MoltenVK, NVIDIA, AMD, Intel).

## Golden images

A golden image is a reviewed reference render, committed as a PNG. A regression test renders
the same scene offscreen, reads the pixels back and compares them with the reference. Unit and
functional tests check what can be computed by hand; golden tests catch everything else that
can change silently: anti-aliasing, blending, color conversion, scaling, draw order.

```rust
koebi_testkit::assert_golden!(image, "showcase", Tolerance::new(3, 8));
```

The renderer has two references today, described in
[`crates/koebi-render/tests/golden/README.md`](../../crates/koebi-render/tests/golden/README.md):
the same "showcase" scene at scale 1 (`showcase.png`) and at scale 2 (`showcase_2x.png`).

Golden tests render scenes written for the test, not the application's screen: changing what
the application shows does not break them, and they do not check its look. They break only
when the renderer draws the same scene differently.

- References live in `tests/golden/` of the crate; keep images small (at most 320x240).
- `Tolerance::new(max_channel_delta, max_differing_pixels)` absorbs anti-aliasing differences
  between rasterizers: channel differences up to `max_channel_delta` are ignored, and at most
  `max_differing_pixels` pixels may exceed it. Keep it tight.
- On failure, the actual, expected and difference images are written to
  `target/tmp/golden-failures/`; CI uploads them as an artifact.
- After an intended visual change, regenerate and review:

```sh
cargo xtask bless -p koebi settings_theme   # the tests whose name holds `settings_theme`
cargo xtask bless                           # every reference, after a change to all of them
```

It lists the references that differ from the last commit. Look at each, and restore those that
should not have changed. Comparing, regenerating and approving are three steps: a failure is a bug
until the change is known to be intended, and regenerating never approves.

Never edit reference images by hand. Reviewers compare the PNGs in the pull request.

## End-to-end tests

`apps/koebi/tests/e2e.rs` launches the built binary with `--frames N` and checks the exit code
and log output. Exit codes: 0 success, 1 failure, 2 unsupported environment, 3 validation
errors, 64 invalid command line. On Linux CI the window opens on Xvfb.

## Mobile

- Android: CI builds every test binary for `x86_64-linux-android`, runs them on an emulator
  through `adb`, then installs the APK and checks that it renders 120 frames
  (`.github/scripts/android-emulator.sh`).
- iOS: CI runs `cargo test --target aarch64-apple-ios-sim` inside a booted simulator
  (`.github/scripts/ios-simulator-runner.sh`), then launches `Koebi.app` with
  `cargo xtask ios --run`.

## Writing good tests

- Name tests `<subject>_<behaviour>`: `rect_contains_is_min_inclusive_max_exclusive`.
- A bug fix starts with a test that fails for the reported reason.
- Deterministic only: no sleeps, no network, no order dependence, no shared mutable state.
- Shared helpers: `tests/common/mod.rs` inside a crate, `koebi-testkit` across crates.

## Allocations per frame

A steady frame allocates nothing ([ADR 0026](../adr/0026-counting-allocations-in-tests.md)).
The test binaries of `koebi` and `koebi-ui` install `koebi_testkit::CountingAllocator` as their
global allocator. `koebi_testkit::allocations(f)` then counts what `f` allocates on the
calling thread:

```rust
for _ in 0..10 {
    harness.frame_into(&mut scene); // warm-up: caches fill, buffers grow
}
let (count, ()) = koebi_testkit::allocations(|| harness.frame_into(&mut scene));
assert_eq!(count, 0);
```

Every settings page, the gallery, a main window with an editor of each kind, paragraphs and
shaping are checked this way, still and with the pointer over them. A new screen, or a widget
that keeps state, gets such a test. When one fails, the usual causes are:
- a path or a label formatted each frame;
- a `Vec` collected to iterate it twice;
- a `String` cloned for the borrow checker.

Find the data once and keep it (`PaletteTokens`), write into kept buffers (`fill_into`), or
keep a menu's items in `koebi_ui::MenuItems`. A frame that changes something (an edit of the
design, a menu opening) may allocate.

## Performance

`cargo xtask bench` measures the application in release, on the machine that runs it:
- the scenes of real screens built on the CPU (the settings pages, the gallery);
- paragraphs laid out in Latin and in Japanese;
- frames rendered offscreen;
- the start-up of the binary to its first frame.

The benchmark is an ignored test, `apps/koebi/src/bench.rs`. The report goes to
`target/bench/latest.md`; `--save` writes it to
[`docs/performance/baseline.md`](../performance/baseline.md), the baseline to compare a change
with on the same machine. Timings vary between machines and CI runners: the benchmark is not
a CI check. Two of its rows edit the design every frame (a token, then a theme's accent), as a
drag on a field or a color does.

To see where a frame's time goes in the running application, start it with `KOEBI_PROFILE=1`
(`KOEBI_PROFILE=1 cargo run -p koebi -- --frames 600`): at exit it logs the time of each scope,
per frame and per call, with the worst frame. Scopes are opened with
`koebi_core::profile_scope!("name")` (`koebi_core::profile`); while profiling is off, a scope
costs one atomic load. A debug build is lightly optimized (`opt-level = 1` in the workspace `Cargo.toml`) so
that its frames stay representative; the validation layers it enables add about 0.7 ms.
