//! What changed files mean for the checks: the crates they belong to or are read by.

use std::path::Path;

use crate::workspace::{Crates, Workspace};

/// Files that a crate reads outside its folder, from its code, its build script or its tests:
/// Cargo does not know them. A folder ends with `/`.
const READ_BY: [(&str, &str); 4] = [
    // The page of every node kind, compared with the code (`koebi-doc/src/file/reference.rs`).
    ("docs/development/node-kinds.md", "koebi-doc"),
    // Icons of the application and its documents (`apps/koebi/build.rs`, `src/app_icon.rs`).
    ("platform/", "koebi"),
    // The files `cargo xtask install-desktop` installs (`xtask/src/desktop.rs`).
    ("platform/linux/", "xtask"),
    // The reading of catalogs, compiled into xtask too (`xtask/src/i18n.rs`).
    ("crates/koebi-i18n/src/", "xtask"),
];

/// What no build or test reads, unless `READ_BY` names it: folders (ending with `/`) and files.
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

/// What the changed files mean for the checks.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Impact {
    /// Crates with a changed file, or reading one.
    pub(crate) changed: Crates,
    /// Why every crate counts as changed, when a file cannot be placed.
    pub(crate) everything: Option<String>,
    pub(crate) format: bool,
    pub(crate) shaders: bool,
    pub(crate) dependencies: bool,
}

impl Impact {
    /// The impact of `files`, paths from the workspace's root.
    pub(crate) fn of(files: &[String], workspace: &Workspace) -> Self {
        let mut impact = Self::default();
        for file in files {
            impact.add(file, workspace);
        }
        if impact.everything.is_some() {
            impact.changed = workspace.all();
        }
        impact
    }

    fn add(&mut self, file: &str, workspace: &Workspace) {
        let name = file.rsplit('/').next().unwrap_or(file);
        let extension = Path::new(name).extension().and_then(|e| e.to_str());
        self.format |=
            extension == Some("rs") || matches!(name, "rustfmt.toml" | "rust-toolchain.toml");
        self.shaders |= matches!(extension, Some("vert" | "frag" | "comp" | "glsl" | "spv"))
            || matches!(file, ".github/vulkan-sdk-version" | "xtask/src/shaders.rs");
        self.dependencies |= matches!(name, "Cargo.toml" | "Cargo.lock" | "deny.toml");

        let covers = |pattern: &str| {
            file == pattern || (pattern.ends_with('/') && file.starts_with(pattern))
        };
        let readers = READ_BY
            .iter()
            .filter(|(pattern, _)| covers(pattern))
            .map(|&(_, reader)| reader);
        let crates: Vec<&str> = workspace.owner(file).into_iter().chain(readers).collect();
        let is_page = extension == Some("md") && !file.contains('/');
        if crates.is_empty() && !is_page && !READ_BY_NONE.iter().any(|pattern| covers(pattern)) {
            self.everything
                .get_or_insert_with(|| format!("{file} may reach any crate"));
        }
        self.changed.extend(crates.into_iter().map(str::to_owned));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::util;

    fn impact(files: &[&str]) -> Impact {
        let files: Vec<String> = files.iter().map(|&file| file.to_owned()).collect();
        Impact::of(&files, &Workspace::load().unwrap())
    }

    #[test]
    fn a_page_a_test_reads_counts_as_its_crate() {
        let changed = impact(&["docs/development/node-kinds.md"]).changed;
        assert!(changed.contains("koebi-doc"));
        let changed = impact(&["platform/windows/koebi.ico"]).changed;
        assert!(changed.contains("koebi"));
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
    fn files_named_by_the_tables_exist() {
        let root = util::workspace_root();
        for path in READ_BY.iter().map(|(path, _)| path).chain(&READ_BY_NONE) {
            assert!(root.join(path).exists() || *path == ".vscode/", "{path}");
        }
        let all = Workspace::load().unwrap().all();
        for (_, name) in READ_BY {
            assert!(all.contains(name), "{name}");
        }
    }

    #[test]
    fn sources_compiled_into_two_crates_count_for_both() {
        let changed = impact(&["crates/koebi-i18n/src/po.rs"]).changed;
        assert!(changed.contains("koebi-i18n") && changed.contains("xtask"));
        let changed = impact(&["platform/linux/koebi.desktop"]).changed;
        assert!(changed.contains("koebi") && changed.contains("xtask"));
    }
}
