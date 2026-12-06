//! Koebi's place in Linux desktops: its launcher, the type of its documents, their thumbnailer
//! and the icons of both (`platform/linux/`).
//!
//! `cargo xtask install-desktop [--release]` builds Koebi and installs these files for the
//! current user, under `$XDG_DATA_HOME` (`~/.local/share` by default), their commands pointing at
//! the binary just built: file managers then open `.koebi` files with Koebi, show its document
//! icon and draw their previews. `cargo xtask package` puts the same files under `share/` in the
//! Linux archive, their commands naming `koebi` on `PATH`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::util::{self, Result};

/// Where each file of `platform/linux/` goes, relative to a `share` directory.
const FILES: [(&str, &str); 3] = [
    ("koebi.desktop", "applications/koebi.desktop"),
    ("koebi.xml", "mime/packages/koebi.xml"),
    ("koebi.thumbnailer", "thumbnailers/koebi.thumbnailer"),
];

/// Builds Koebi and installs its desktop files for the current user.
pub(crate) fn install(release: bool) -> Result<()> {
    if !cfg!(target_os = "linux") {
        return Err("install-desktop is only available on Linux".into());
    }
    let profile = if release { "release" } else { "debug" };
    util::step(&format!("{profile} build"));
    let mut build = util::cargo();
    build.args(["build", "--locked", "--package", "koebi", "--bin", "koebi"]);
    if release {
        build.arg("--release");
    }
    util::run(&mut build)?;
    let binary = util::workspace_root()
        .join("target")
        .join(profile)
        .join("koebi");

    let share = data_home()?;
    util::step(&format!("desktop files in {}", share.display()));
    stage(&share, Some(&binary))?;

    // The caches these tools rebuild are what desktops read; without them, the files are found
    // at the next login instead.
    let caches = [
        ("update-mime-database", vec![share.join("mime")]),
        ("update-desktop-database", vec![share.join("applications")]),
        (
            "gtk-update-icon-cache",
            vec![
                PathBuf::from("--force"),
                PathBuf::from("--ignore-theme-index"),
                share.join("icons").join("hicolor"),
            ],
        ),
    ];
    for (tool, args) in caches {
        match util::find_tool(tool) {
            Some(path) => util::run(Command::new(path).args(args))?,
            None => println!("{tool} not found: its cache is rebuilt at the next login"),
        }
    }
    println!("Koebi opens .koebi files, launched as {}", binary.display());
    Ok(())
}

/// Copies the desktop files into `share`. With a `binary`, their commands run it by its path;
/// without, they run `koebi` from `PATH`.
pub(crate) fn stage(share: &Path, binary: Option<&Path>) -> Result<()> {
    let source = util::workspace_root().join("platform").join("linux");
    for (file, target) in FILES {
        let text = fs::read_to_string(source.join(file))?;
        let text = match binary {
            Some(binary) => with_binary(&text, binary),
            None => text,
        };
        let target = share.join(target);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(target, text)?;
    }
    util::copy_dir(&source.join("icons"), &share.join("icons"))
}

/// `$XDG_DATA_HOME`, or `~/.local/share` when it is unset or not absolute (as the XDG base
/// directory specification asks).
fn data_home() -> Result<PathBuf> {
    if let Some(dir) = env::var_os("XDG_DATA_HOME").map(PathBuf::from)
        && dir.is_absolute()
    {
        return Ok(dir);
    }
    let home = env::var_os("HOME").ok_or("HOME is not set")?;
    Ok(PathBuf::from(home).join(".local").join("share"))
}

/// `text` (a desktop entry) with the `koebi` its `Exec` and `TryExec` keys run replaced by
/// `binary`.
fn with_binary(text: &str, binary: &Path) -> String {
    let path = binary.to_string_lossy();
    let mut out = String::with_capacity(text.len() + 2 * path.len());
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("TryExec=koebi") {
            // A plain string: the path as it is.
            out.push_str("TryExec=");
            out.push_str(&path);
            out.push_str(rest);
        } else if let Some(rest) = line.strip_prefix("Exec=koebi") {
            out.push_str("Exec=");
            out.push_str(&exec_argument(&path));
            out.push_str(rest);
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    out
}

/// `argument` as an argument of a desktop entry's `Exec` key: quoted when it holds a reserved
/// character, with `"`, `` ` ``, `$` and `\` escaped inside the quotes.
fn exec_argument(argument: &str) -> String {
    const RESERVED: &[char] = &[
        ' ', '\t', '\n', '"', '\'', '\\', '>', '<', '~', '|', '&', ';', '$', '*', '?', '#', '(',
        ')', '`',
    ];
    if !argument.contains(RESERVED) {
        return argument.to_owned();
    }
    let mut quoted = String::with_capacity(argument.len() + 2);
    quoted.push('"');
    for c in argument.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            quoted.push('\\');
        }
        quoted.push(c);
    }
    quoted.push('"');
    quoted
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn commands_run_the_binary_they_are_given() {
        let entry = "[Desktop Entry]\nExec=koebi %f\nTryExec=koebi\nIcon=koebi\n";
        let text = with_binary(entry, Path::new("/home/ana/koebi/target/debug/koebi"));
        assert_eq!(
            text,
            "[Desktop Entry]\nExec=/home/ana/koebi/target/debug/koebi %f\n\
             TryExec=/home/ana/koebi/target/debug/koebi\nIcon=koebi\n"
        );
    }

    #[test]
    fn a_thumbnailer_keeps_its_arguments() {
        let entry = "[Thumbnailer Entry]\nTryExec=koebi\nExec=koebi --thumbnail %i %o %s\n";
        let text = with_binary(entry, Path::new("/opt/koebi/koebi"));
        assert!(text.contains("\nExec=/opt/koebi/koebi --thumbnail %i %o %s\n"));
        assert!(text.contains("\nTryExec=/opt/koebi/koebi\n"));
    }

    #[test]
    fn paths_with_reserved_characters_are_quoted() {
        assert_eq!(exec_argument("/usr/bin/koebi"), "/usr/bin/koebi");
        assert_eq!(
            exec_argument("/home/ana/My Projects/koebi"),
            "\"/home/ana/My Projects/koebi\""
        );
        assert_eq!(exec_argument("/a/$b\"c`d\\e"), "\"/a/\\$b\\\"c\\`d\\\\e\"");
    }

    #[test]
    fn every_file_of_the_platform_directory_is_installed() {
        let source = util::workspace_root().join("platform").join("linux");
        for (file, _) in FILES {
            assert!(source.join(file).is_file(), "{file} is missing");
        }
        let desktop = fs::read_to_string(source.join("koebi.desktop")).unwrap();
        let thumbnailer = fs::read_to_string(source.join("koebi.thumbnailer")).unwrap();
        for text in [&desktop, &thumbnailer] {
            assert!(text.lines().any(|line| line.starts_with("Exec=koebi ")));
            assert!(text.lines().any(|line| line == "TryExec=koebi"));
            assert!(text.contains("MimeType=application/x-koebi;"));
        }
    }
}
