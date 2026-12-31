//! The workspace's crates and how they depend on one another, as Cargo resolves them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use crate::util::{self, Result};

/// A set of crate names.
pub(crate) type Crates = BTreeSet<String>;

/// The workspace's crates.
#[derive(Debug, Default)]
pub(crate) struct Workspace {
    crates: BTreeMap<String, Member>,
}

/// A crate of the workspace.
#[derive(Debug, Default)]
struct Member {
    /// Its folder from the workspace's root, with `/` between names.
    dir: String,
    /// The workspace's crates it depends on, for its code, its build script or its tests, on any
    /// platform.
    dependencies: Crates,
}

impl Workspace {
    /// Reads the workspace from `cargo tree`.
    pub(crate) fn load() -> Result<Self> {
        let tree = util::output(util::cargo().args([
            "tree",
            "--workspace",
            "--locked",
            "--depth=1",
            "--edges=normal,build,dev",
            "--target=all",
            "--prefix=depth",
            "--no-dedupe",
            "--format={p}",
        ]))?;
        Self::parse(&tree, &util::workspace_root())
    }

    /// Reads what `cargo tree` prints: `0name v0.1.0 (path)` for a crate of the workspace, then a
    /// line starting with `1` for each of its dependencies.
    fn parse(tree: &str, root: &Path) -> Result<Self> {
        let mut workspace = Self::default();
        let mut current = String::new();
        for line in tree.lines().filter(|line| !line.is_empty()) {
            let (depth, package) = line.split_at(1);
            let name = package.split(' ').next().unwrap_or_default().to_owned();
            match depth {
                "0" => {
                    let dir = member_dir(package, root)
                        .ok_or_else(|| format!("cannot read the folder of {package:?}"))?;
                    workspace.crates.entry(name.clone()).or_default().dir = dir;
                    current = name;
                }
                "1" if member_dir(package, root).is_some() => {
                    let member = workspace.crates.entry(current.clone()).or_default();
                    member.dependencies.insert(name);
                }
                "1" => {}
                _ => return Err(format!("unexpected line of `cargo tree`: {line:?}").into()),
            }
        }
        if workspace.crates.is_empty() {
            return Err("`cargo tree` lists no crate".into());
        }
        Ok(workspace)
    }

    /// Every crate.
    pub(crate) fn all(&self) -> Crates {
        self.crates.keys().cloned().collect()
    }

    /// The crate whose folder holds `file`, a path from the workspace's root.
    pub(crate) fn owner(&self, file: &str) -> Option<&str> {
        self.crates
            .iter()
            .filter(|(_, member)| {
                file.strip_prefix(member.dir.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
            })
            .max_by_key(|(_, member)| member.dir.len())
            .map(|(name, _)| name.as_str())
    }

    /// `crates` and every crate that depends on one of them, however far.
    pub(crate) fn with_dependents(&self, crates: &Crates) -> Crates {
        let mut reached = crates.clone();
        loop {
            let before = reached.len();
            for (name, member) in &self.crates {
                if !member.dependencies.is_disjoint(&reached) {
                    reached.insert(name.clone());
                }
            }
            if reached.len() == before {
                return reached;
            }
        }
    }

    /// Whether `path` exists in the folder of the crate `name`.
    pub(crate) fn has(&self, name: &str, path: &str) -> bool {
        self.crates
            .get(name)
            .is_some_and(|member| util::workspace_root().join(&member.dir).join(path).exists())
    }
}

/// The folder of a workspace crate from the root, or `None` for a crate from elsewhere.
fn member_dir(package: &str, root: &Path) -> Option<String> {
    let package = package.replacen(" (proc-macro)", "", 1);
    let (_, path) = package.split_once(" (")?;
    let path = path.strip_suffix(')')?;
    let dir = Path::new(path).strip_prefix(root).ok()?;
    let names: Vec<_> = dir.iter().map(|name| name.to_string_lossy()).collect();
    Some(names.join("/"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn crates(names: &[&str]) -> Crates {
        names.iter().map(|&name| name.to_owned()).collect()
    }

    /// `app -> ui -> core`, `doc -> core`, and `doc` tested with `kit`.
    fn sample() -> Workspace {
        let tree = "\
0app v0.1.0 (/w/apps/app)
1ui v0.1.0 (/w/crates/ui)
1ash v0.38.0

0core v0.1.0 (/w/crates/core)

0doc v0.1.0 (/w/crates/doc)
1core v0.1.0 (/w/crates/core)
1kit v0.1.0 (/w/crates/kit)

0kit v0.1.0 (/w/crates/kit)

0ui v0.1.0 (/w/crates/ui)
1core v0.1.0 (/w/crates/core)
";
        Workspace::parse(tree, Path::new("/w")).unwrap()
    }

    #[test]
    fn dependents_are_followed_to_the_end() {
        let workspace = sample();
        let reached = workspace.with_dependents(&crates(&["core"]));
        assert_eq!(reached, crates(&["app", "core", "doc", "ui"]));
        assert_eq!(
            workspace.with_dependents(&crates(&["kit"])),
            crates(&["doc", "kit"])
        );
        assert_eq!(
            workspace.with_dependents(&crates(&["app"])),
            crates(&["app"])
        );
    }

    #[test]
    fn owner_is_the_crate_whose_folder_holds_the_file() {
        let workspace = sample();
        assert_eq!(workspace.owner("crates/ui/src/lib.rs"), Some("ui"));
        assert_eq!(workspace.owner("crates/ui-more/src/lib.rs"), None);
        assert_eq!(workspace.owner("docs/README.md"), None);
    }

    #[test]
    fn parentheses_and_procedural_macros_do_not_hide_a_folder() {
        let root = Path::new("/w/Koebi (copy)");
        let tree = "0app v0.1.0 (/w/Koebi (copy)/app)\n\
                    1mac v0.1.0 (proc-macro) (/w/Koebi (copy)/mac)\n\
                    0mac v0.1.0 (proc-macro) (/w/Koebi (copy)/mac)\n";
        let workspace = Workspace::parse(tree, root).unwrap();
        assert_eq!(workspace.owner("mac/src/lib.rs"), Some("mac"));
        assert_eq!(
            workspace.with_dependents(&crates(&["mac"])),
            crates(&["app", "mac"])
        );
    }

    #[test]
    fn a_tree_that_cannot_be_read_is_an_error() {
        assert!(Workspace::parse("", Path::new("/w")).is_err());
        assert!(Workspace::parse("0app v0.1.0", Path::new("/w")).is_err());
        assert!(Workspace::parse("nonsense", Path::new("/w")).is_err());
    }

    #[test]
    fn this_workspace_loads_with_its_layers() {
        let workspace = Workspace::load().unwrap();
        let reached = workspace.with_dependents(&crates(&["koebi-doc"]));
        for dependent in ["koebi", "koebi-canvas", "koebi-thumbnails"] {
            assert!(reached.contains(dependent), "{dependent} uses koebi-doc");
        }
        assert!(!reached.contains("koebi-geom"));
        assert_eq!(workspace.owner("xtask/src/main.rs"), Some("xtask"));
    }
}
