//! End-to-end tests: launch the real `koebi` binary.
//!
//! Desktop only: on Android and iOS the binary is packaged (APK, app bundle) and exercised by
//! the smoke tests of the CI mobile jobs instead.
#![cfg(not(any(target_os = "android", target_os = "ios")))]
//!
//! The main test opens a real window, presents frames through the swapchain and checks the
//! exit code, which is non-zero if anything failed, including Vulkan validation errors.
//! Without a display or a Vulkan driver the binary exits with `UNSUPPORTED`; the test then
//! skips, unless `KOEBI_REQUIRE_GPU=1` (CI) makes it fail.

use std::io::Read as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use koebi::exit_code;

struct Run {
    code: Option<i32>,
    stdout: String,
    stderr: String,
}

/// Windows opening maximized or in fullscreen present frames like others, on every platform.
#[test]
fn windows_open_maximized_and_in_fullscreen() {
    for state in ["--maximized", "--fullscreen"] {
        let data = std::env::temp_dir().join(format!("koebi-e2e{state}-{}", std::process::id()));
        let data_dir = data.to_string_lossy().into_owned();
        let run = run_koebi(
            &[state, "--frames", "30", "--data-dir", &data_dir],
            Duration::from_secs(120),
        );
        drop(std::fs::remove_dir_all(&data));
        if run.code == Some(exit_code::UNSUPPORTED)
            && std::env::var_os("KOEBI_REQUIRE_GPU").is_none()
        {
            return;
        }
        assert_eq!(
            run.code,
            Some(exit_code::SUCCESS),
            "{state}: {}",
            run.stderr
        );
    }
}

/// Two windows present frames together, on the same device, without a validation error.
#[test]
fn other_windows_present_frames_beside_the_main_one() {
    for window in ["floating", "settings"] {
        let data = std::env::temp_dir().join(format!("koebi-e2e-{window}-{}", std::process::id()));
        let data_dir = data.to_string_lossy().into_owned();
        let run = run_koebi(
            &[
                "--open-window",
                window,
                "--frames",
                "30",
                "--data-dir",
                &data_dir,
            ],
            Duration::from_secs(120),
        );
        drop(std::fs::remove_dir_all(&data));
        if run.code == Some(exit_code::UNSUPPORTED)
            && std::env::var_os("KOEBI_REQUIRE_GPU").is_none()
        {
            return;
        }
        assert_eq!(
            run.code,
            Some(exit_code::SUCCESS),
            "{window}: {}",
            run.stderr
        );
    }
}

fn run_koebi(args: &[&str], timeout: Duration) -> Run {
    run_koebi_with(args, &[], timeout)
}

/// [`run_koebi`] with more environment variables.
fn run_koebi_with(args: &[&str], env: &[(&str, &str)], timeout: Duration) -> Run {
    let mut child = Command::new(env!("CARGO_BIN_EXE_koebi"))
        .args(args)
        .envs(env.iter().copied())
        .env("KOEBI_LOG", "info")
        .env(
            "KOEBI_VALIDATION",
            std::env::var("KOEBI_VALIDATION").unwrap_or_else(|_| "1".into()),
        )
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("failed to launch koebi");
    // Drain both pipes concurrently: a child blocked on a full pipe would never exit.
    let mut out_pipe = child.stdout.take().expect("stdout is piped");
    let mut err_pipe = child.stderr.take().expect("stderr is piped");
    let out_reader = std::thread::spawn(move || {
        let mut text = String::new();
        out_pipe.read_to_string(&mut text).map(|_| text)
    });
    let err_reader = std::thread::spawn(move || {
        let mut text = String::new();
        err_pipe.read_to_string(&mut text).map(|_| text)
    });

    let started = Instant::now();
    let status = loop {
        if let Some(status) = child.try_wait().expect("cannot poll koebi") {
            break Some(status);
        }
        if started.elapsed() > timeout {
            // An error means the process exited in the meantime, which is fine.
            drop(child.kill());
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let stdout = out_reader
        .join()
        .expect("stdout reader")
        .expect("read stdout");
    let stderr = err_reader
        .join()
        .expect("stderr reader")
        .expect("read stderr");
    assert!(
        status.is_some(),
        "koebi did not exit within {timeout:?}\nstderr:\n{stderr}"
    );
    Run {
        code: status.and_then(|s| s.code()),
        stdout,
        stderr,
    }
}

#[test]
fn renders_frames_in_a_window_and_exits_cleanly() {
    let run = run_koebi(&["--frames", "60"], Duration::from_secs(120));
    if run.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!("SKIPPED: no display or Vulkan driver\n{}", run.stderr);
        return;
    }
    assert_eq!(
        run.code,
        Some(exit_code::SUCCESS),
        "koebi failed:\n{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("presented 60 frames"),
        "unexpected log:\n{}",
        run.stderr
    );
    assert!(
        run.stderr.contains("validation: 0 errors"),
        "validation errors:\n{}",
        run.stderr
    );
}

#[test]
fn help_prints_usage_and_succeeds() {
    let run = run_koebi(&["--help"], Duration::from_secs(60));
    // Read before SDL video starts: no display needed (#85).
    assert_eq!(run.code, Some(exit_code::SUCCESS), "{}", run.stderr);
    assert!(
        run.stdout.contains("--frames"),
        "usage missing:\n{}",
        run.stdout
    );
}

#[test]
fn invalid_arguments_exit_with_usage_code() {
    let run = run_koebi(&["--frames", "zero"], Duration::from_secs(60));
    // Read before SDL video starts: no display needed (#85).
    assert_eq!(run.code, Some(exit_code::USAGE), "{}", run.stderr);
    assert!(run.stderr.contains("invalid value"), "{}", run.stderr);
}

#[test]
fn the_command_line_is_read_without_a_display() {
    // Regression test for #85: a video driver that does not exist, as on a machine without a
    // display. Mistyped options and `--help` are answered all the same.
    let headless = [
        ("SDL_VIDEO_DRIVER", "koebi-no-display"),
        ("SDL_VIDEODRIVER", "koebi-no-display"),
    ];
    let run = run_koebi_with(&["--frames", "zero"], &headless, Duration::from_secs(60));
    assert_eq!(run.code, Some(exit_code::USAGE), "{}", run.stderr);
    assert!(run.stderr.contains("invalid value"), "{}", run.stderr);
    let run = run_koebi_with(&["--help"], &headless, Duration::from_secs(60));
    assert_eq!(run.code, Some(exit_code::SUCCESS), "{}", run.stderr);
    assert!(run.stdout.contains("--frames"), "{}", run.stdout);
    // What needs a window still says so.
    let run = run_koebi_with(&["--frames", "1"], &headless, Duration::from_secs(60));
    assert_eq!(run.code, Some(exit_code::UNSUPPORTED), "{}", run.stderr);
}

/// An empty directory for the design state of one test.
fn data_dir(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(name);
    // Left over by a previous run, or absent: either way the test starts empty.
    std::fs::remove_dir_all(&dir).ok();
    dir
}

#[test]
fn design_changes_survive_a_restart() {
    let dir = data_dir("e2e-design-state");
    let dir_arg = dir.to_str().expect("the target directory has a UTF-8 path");
    let first = run_koebi(
        &[
            "--frames",
            "3",
            "--data-dir",
            dir_arg,
            "--theme",
            "snow",
            "--override",
            "semantic.radius.control=7",
            "--override",
            "component.button.background.color.default=#ff8800",
            "--color-vision",
            "simulate-deutan",
        ],
        Duration::from_secs(120),
    );
    if first.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!(
            "SKIPPED: no display or Vulkan driver
{}",
            first.stderr
        );
        return;
    }
    assert_eq!(first.code, Some(exit_code::SUCCESS), "{}", first.stderr);
    assert!(first.stderr.contains("design saved to"), "{}", first.stderr);
    assert!(dir.join("design.kds").is_file());

    // A plain restart restores everything, and has nothing new to save.
    let second = run_koebi(
        &["--frames", "3", "--data-dir", dir_arg],
        Duration::from_secs(120),
    );
    assert_eq!(second.code, Some(exit_code::SUCCESS), "{}", second.stderr);
    let expected = concat!(
        "design: theme snow, 2 global override(s), 0 theme override(s), ",
        "color vision simulate-deutan"
    );
    assert!(
        second.stderr.contains("design restored from"),
        "{}",
        second.stderr
    );
    assert!(second.stderr.contains(expected), "{}", second.stderr);
    assert!(
        !second.stderr.contains("design saved to"),
        "{}",
        second.stderr
    );
}

#[test]
fn refused_design_options_exit_with_usage_code_and_save_nothing() {
    let dir = data_dir("e2e-design-refused");
    let dir_arg = dir.to_str().expect("the target directory has a UTF-8 path");
    let run = run_koebi(
        &[
            "--frames",
            "1",
            "--data-dir",
            dir_arg,
            "--override",
            "semantic.radius.control=wide",
        ],
        Duration::from_secs(60),
    );
    if run.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!(
            "SKIPPED: SDL video unavailable
{}",
            run.stderr
        );
        return;
    }
    assert_eq!(run.code, Some(exit_code::USAGE), "{}", run.stderr);
    assert!(
        run.stderr
            .contains("--override semantic.radius.control=wide"),
        "{}",
        run.stderr
    );
    assert!(!dir.join("design.kds").exists());
}

/// A theme in the Design Tokens format, with a sunset accent.
const SUNSET: &str = r##"{
  "$extensions": { "io.github.kolosta.koebi": { "theme": { "key": "sunset", "name": "Sunset" } } },
  "semantic": { "accent": { "color": { "700": { "$type": "color", "$value": "#ff7a3d" } } } }
}"##;

#[test]
fn imported_themes_are_saved() {
    let dir = data_dir("e2e-design-import");
    std::fs::create_dir_all(&dir).expect("writable target directory");
    let theme = dir.join("sunset.tokens.json");
    std::fs::write(&theme, SUNSET).expect("writable target directory");
    let path = |path: &std::path::Path| path.to_str().expect("UTF-8 path").to_owned();
    let dir_arg = path(&dir);
    let first = run_koebi(
        &[
            "--frames",
            "3",
            "--data-dir",
            &dir_arg,
            "--import",
            &path(&theme),
        ],
        Duration::from_secs(120),
    );
    if first.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!(
            "SKIPPED: no display or Vulkan driver
{}",
            first.stderr
        );
        return;
    }
    assert_eq!(first.code, Some(exit_code::SUCCESS), "{}", first.stderr);
    assert!(
        first.stderr.contains("imported theme sunset (Sunset)"),
        "{}",
        first.stderr
    );
    let second = run_koebi(
        &["--frames", "3", "--data-dir", &dir_arg],
        Duration::from_secs(120),
    );
    assert_eq!(second.code, Some(exit_code::SUCCESS), "{}", second.stderr);
    assert!(
        second.stderr.contains("design: theme sunset,"),
        "{}",
        second.stderr
    );
}

#[test]
fn exports_are_written_without_a_window_and_save_nothing() {
    // #85: an export is a command, as `--help` is. A video driver that does not exist, as on a
    // build machine without a display: the files are written all the same.
    let headless = [
        ("SDL_VIDEO_DRIVER", "koebi-no-display"),
        ("SDL_VIDEODRIVER", "koebi-no-display"),
    ];
    let dir = data_dir("e2e-design-export");
    std::fs::create_dir_all(&dir).expect("writable target directory");
    let theme = dir.join("sunset.tokens.json");
    std::fs::write(&theme, SUNSET).expect("writable target directory");
    let (export, schema) = (
        dir.join("export.tokens.json"),
        dir.join("schema.tokens.json"),
    );
    let path = |path: &std::path::Path| path.to_str().expect("UTF-8 path").to_owned();
    let dir_arg = path(&dir);
    let run = run_koebi_with(
        &[
            "--data-dir",
            &dir_arg,
            "--import",
            &path(&theme),
            "--export",
            &path(&export),
            "--export-schema",
            &path(&schema),
        ],
        &headless,
        Duration::from_secs(60),
    );
    assert_eq!(run.code, Some(exit_code::SUCCESS), "{}", run.stderr);
    let exported = std::fs::read_to_string(&export).expect("the active theme was exported");
    assert!(exported.contains("\"#ff7a3d\""), "{exported}");
    let tokens = std::fs::read_to_string(&schema).expect("every token was exported");
    assert!(tokens.contains("\"$type\": \"typography\""));
    // The import shaped the export, and was not kept.
    assert!(!dir.join("design.kds").exists(), "{}", run.stderr);
    // A change the design refuses is a usage error, and nothing is written.
    std::fs::remove_file(&export).expect("written above");
    let run = run_koebi_with(
        &[
            "--data-dir",
            &dir_arg,
            "--override",
            "semantic.radius.control=wide",
            "--export",
            &path(&export),
        ],
        &headless,
        Duration::from_secs(60),
    );
    assert_eq!(run.code, Some(exit_code::USAGE), "{}", run.stderr);
    assert!(!export.exists());
    // A file that cannot be written fails, naming its option.
    let nowhere = dir.join("missing").join("theme.tokens.json");
    let run = run_koebi_with(
        &["--data-dir", &dir_arg, "--export", &path(&nowhere)],
        &headless,
        Duration::from_secs(60),
    );
    assert_eq!(run.code, Some(exit_code::FAILURE), "{}", run.stderr);
    assert!(run.stderr.contains("--export"), "{}", run.stderr);
}

#[test]
fn the_workspace_and_shortcuts_survive_a_restart() {
    let dir = data_dir("e2e-workspace");
    let dir_arg = dir.to_str().expect("the target directory has a UTF-8 path");
    let first = run_koebi(
        &["--frames", "3", "--data-dir", dir_arg],
        Duration::from_secs(120),
    );
    if first.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!("SKIPPED: no display or Vulkan driver\n{}", first.stderr);
        return;
    }
    assert_eq!(first.code, Some(exit_code::SUCCESS), "{}", first.stderr);
    let workspace = dir.join("workspace.txt");
    let saved = std::fs::read_to_string(&workspace).expect("the workspace is saved on exit");
    assert!(saved.contains("editor 0 gallery"), "{saved}");

    // The user's changes, as a later session would have saved them.
    std::fs::write(
        &workspace,
        saved.replace("editor 0 gallery", "editor 0 timeline"),
    )
    .expect("write the workspace");
    std::fs::write(
        dir.join("shortcuts.txt"),
        format!("{}\nviewport.fit-document = F\n", koebi_input::HEADER),
    )
    .expect("write the shortcuts");
    let second = run_koebi(
        &["--frames", "3", "--data-dir", dir_arg],
        Duration::from_secs(120),
    );
    assert_eq!(second.code, Some(exit_code::SUCCESS), "{}", second.stderr);
    assert!(
        second.stderr.contains("workspace restored from") && second.stderr.contains("(5 areas)"),
        "{}",
        second.stderr
    );
    assert!(
        second.stderr.contains("shortcuts restored from"),
        "{}",
        second.stderr
    );
    // Nothing changed during the session: nothing is written again.
    assert!(
        !second.stderr.contains("workspace saved to"),
        "{}",
        second.stderr
    );
    assert!(
        !second.stderr.contains("shortcuts saved to"),
        "{}",
        second.stderr
    );
    let kept = std::fs::read_to_string(&workspace).expect("read the workspace");
    assert!(kept.contains("editor 0 timeline"), "{kept}");
}

#[test]
fn an_untitled_instance_shares_the_design_state_but_keeps_its_own_workspace() {
    let dir = data_dir("e2e-untitled");
    let dir_arg = dir.to_str().expect("the target directory has a UTF-8 path");
    let first = run_koebi(
        &["--frames", "3", "--data-dir", dir_arg],
        Duration::from_secs(120),
    );
    if first.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!(
            "SKIPPED: no display or Vulkan driver
{}",
            first.stderr
        );
        return;
    }
    assert_eq!(first.code, Some(exit_code::SUCCESS), "{}", first.stderr);
    let workspace = dir.join("workspace.txt");
    let saved = std::fs::read_to_string(&workspace).expect("the workspace is saved on exit");
    // The first instance's layout, as a session would have changed it.
    let changed = saved.replace("editor 0 gallery", "editor 0 timeline");
    std::fs::write(&workspace, &changed).expect("write the workspace");
    // Another instance: the theme it activates is kept for every instance, the workspace is
    // neither read nor written.
    let second = run_koebi(
        &[
            "--untitled",
            "--frames",
            "3",
            "--data-dir",
            dir_arg,
            "--theme",
            "snow",
        ],
        Duration::from_secs(120),
    );
    assert_eq!(second.code, Some(exit_code::SUCCESS), "{}", second.stderr);
    assert!(
        !second.stderr.contains("workspace restored from")
            && !second.stderr.contains("workspace saved to"),
        "{}",
        second.stderr
    );
    let kept = std::fs::read_to_string(&workspace).expect("read the workspace");
    assert_eq!(kept, changed);
    let third = run_koebi(
        &["--frames", "3", "--data-dir", dir_arg],
        Duration::from_secs(120),
    );
    assert_eq!(third.code, Some(exit_code::SUCCESS), "{}", third.stderr);
    assert!(
        third.stderr.contains("design: theme snow"),
        "{}",
        third.stderr
    );
}

/// A document given on the command line opens, joins the recent documents, and a file that is
/// not a document is refused without stopping the application.
#[test]
fn a_document_on_the_command_line_opens() {
    let dir = data_dir("document-argument");
    std::fs::create_dir_all(&dir).expect("the test directory");
    let (document, _) = koebi_doc::ops::new_document().expect("a document");
    let path = dir.join("Plan.koebi");
    let file = koebi_doc::file::DocumentFile {
        document,
        ..koebi_doc::file::DocumentFile::default()
    };
    std::fs::write(&path, koebi_doc::file::write(&file)).expect("the document written");
    let data = dir.join("data");
    let (data_arg, path_arg) = (data.to_str().unwrap(), path.to_str().unwrap());
    let run = run_koebi(
        &["--frames", "3", "--data-dir", data_arg, path_arg],
        Duration::from_secs(120),
    );
    if run.code == Some(exit_code::UNSUPPORTED) && !koebi_testkit::require_gpu() {
        eprintln!("SKIPPED: no display or Vulkan driver\n{}", run.stderr);
        return;
    }
    assert_eq!(run.code, Some(exit_code::SUCCESS), "{}", run.stderr);
    assert!(run.stderr.contains("opened"), "{}", run.stderr);
    let recent = std::fs::read_to_string(data.join("files.txt")).expect("the recent documents");
    assert!(recent.contains("Plan.koebi"), "{recent}");
    // Not a document: reported, and the application goes on with a new one.
    let other = dir.join("notes.koebi");
    std::fs::write(&other, b"plain text").expect("a file");
    let run = run_koebi(
        &[
            "--frames",
            "3",
            "--data-dir",
            data_arg,
            other.to_str().unwrap(),
        ],
        Duration::from_secs(120),
    );
    assert_eq!(run.code, Some(exit_code::SUCCESS), "{}", run.stderr);
    assert!(run.stderr.contains("cannot open"), "{}", run.stderr);
}

/// `--thumbnail` writes the preview of a document, shrunk, without a window or a display; a
/// document without a preview fails.
#[test]
fn thumbnails_are_written_without_a_window() {
    let dir = data_dir("thumbnail");
    std::fs::create_dir_all(&dir).expect("the test directory");
    let (document, _) = koebi_doc::ops::new_document().expect("a document");
    let red = [255_u8, 0, 0, 255];
    let file = koebi_doc::file::DocumentFile {
        document,
        preview: Some(koebi_image::encode_png(8, 4, &red.repeat(32)).expect("a PNG")),
        ..koebi_doc::file::DocumentFile::default()
    };
    let input = dir.join("Plan.koebi");
    std::fs::write(&input, koebi_doc::file::write(&file)).expect("the document written");
    let output = dir.join("plan.png");
    let run = run_koebi(
        &[
            "--thumbnail",
            input.to_str().unwrap(),
            output.to_str().unwrap(),
            "4",
        ],
        Duration::from_secs(60),
    );
    assert_eq!(run.code, Some(exit_code::SUCCESS), "{}", run.stderr);
    let png = std::fs::read(&output).expect("the thumbnail");
    let (width, height, rgba) = koebi_image::decode_png(&png).expect("a PNG");
    assert_eq!((width, height), (4, 2));
    assert_eq!(&rgba[..4], &red);
    // Without a preview.
    let bare = koebi_doc::file::DocumentFile {
        preview: None,
        ..file
    };
    std::fs::write(&input, koebi_doc::file::write(&bare)).expect("the document written");
    let run = run_koebi(
        &[
            "--thumbnail",
            input.to_str().unwrap(),
            output.to_str().unwrap(),
            "4",
        ],
        Duration::from_secs(60),
    );
    assert_eq!(run.code, Some(exit_code::FAILURE), "{}", run.stderr);
    assert!(run.stderr.contains("no preview"), "{}", run.stderr);
}
