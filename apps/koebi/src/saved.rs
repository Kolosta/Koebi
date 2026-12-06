//! Files written atomically with a backup: the workspace, the shortcut overrides and the other
//! texts of the data directory, and documents ([`write_atomically`]).
//!
//! A save writes a temporary file, flushes it to the disk, keeps the previous file as a backup
//! and renames the new file into place, so that a crash never leaves a half-written file. A
//! load reads the file, or its backup when the file is missing (a crash between the two
//! renames) or unreadable.

use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// One saved text file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SavedFile {
    dir: PathBuf,
    name: &'static str,
}

impl SavedFile {
    /// The file `name` in `dir`.
    pub(crate) fn new(dir: impl Into<PathBuf>, name: &'static str) -> Self {
        Self {
            dir: dir.into(),
            name,
        }
    }

    /// The file's path.
    pub(crate) fn path(&self) -> PathBuf {
        self.dir.join(self.name)
    }

    fn backup(&self) -> PathBuf {
        self.dir.join(format!("{}.bak", self.name))
    }

    /// The file's text, then its backup's, as far as they exist: try the first, and the second
    /// when the first cannot be used.
    pub(crate) fn read(&self) -> io::Result<Vec<String>> {
        let mut texts = Vec::new();
        for path in [self.path(), self.backup()] {
            match fs::read_to_string(&path) {
                Ok(text) => texts.push(text),
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
        }
        Ok(texts)
    }

    /// Writes `text`, keeping the previous file as the backup.
    pub(crate) fn write(&self, text: &str) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        write_atomically(&self.path(), text.as_bytes(), Some(&self.backup()))
    }
}

/// `path` with `suffix` added to its file name: `plan.koebi` with `.tmp` is `plan.koebi.tmp`.
pub(crate) fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

/// Writes `bytes` to `path` so that a crash never leaves a half-written file: into a temporary
/// file beside it, flushed to the disk, then renamed into place. The previous file, if any,
/// becomes `backup` when one is given.
pub(crate) fn write_atomically(path: &Path, bytes: &[u8], backup: Option<&Path>) -> io::Result<()> {
    let temporary = with_suffix(path, ".tmp");
    let mut file = fs::File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    drop(file);
    if let Some(backup) = backup
        && path.exists()
    {
        fs::rename(path, backup)?;
    }
    fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("koebi-saved-{name}-{}", std::process::id()));
        fs::remove_dir_all(&dir).ok();
        dir
    }

    #[test]
    fn atomic_writes_replace_the_file_with_or_without_a_backup() {
        let dir = directory("atomic");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("plan.koebi");
        let backup = with_suffix(&path, ".bak");
        assert_eq!(backup, dir.join("plan.koebi.bak"));
        write_atomically(&path, b"one", None).unwrap();
        write_atomically(&path, b"two", None).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"two");
        assert!(!backup.exists());
        write_atomically(&path, b"three", Some(&backup)).unwrap();
        write_atomically(&path, b"four", Some(&backup)).unwrap();
        assert_eq!(fs::read(&path).unwrap(), b"four");
        assert_eq!(fs::read(&backup).unwrap(), b"three");
        assert!(!with_suffix(&path, ".tmp").exists());
        fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn saves_keep_the_previous_file_as_a_backup() {
        let dir = directory("backup");
        let file = SavedFile::new(&dir, "state.txt");
        assert_eq!(file.read().unwrap(), Vec::<String>::new());
        file.write("one").unwrap();
        file.write("two").unwrap();
        assert_eq!(file.read().unwrap(), ["two", "one"]);
        // Without the main file (a crash between the renames), the backup remains.
        fs::remove_file(file.path()).unwrap();
        assert_eq!(file.read().unwrap(), ["one"]);
        fs::remove_dir_all(&dir).ok();
    }
}
