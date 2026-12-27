//! The splash screen's recent documents: each as it shows, read from its file when the splash
//! screen opens or its list changes, never per frame. Its name, its folder and when it was last
//! saved, in the system's local time and the way its locale writes dates; its tooltip, the
//! whole path or that its file was not found.

use std::path::PathBuf;
use std::time::SystemTime;

use koebi_i18n::{fill, tr, trc};
use koebi_platform::{DateOrder, DateStyle, LocalTime, local_time};

use crate::files::Recent;

/// A recent document, as the splash screen shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct RecentFile {
    /// Its file.
    pub(crate) path: PathBuf,
    /// Its name: the file's without the extension.
    pub(crate) name: String,
    /// The folder holding it.
    pub(crate) folder: String,
    /// When it was last saved, written; empty when unknown.
    pub(crate) saved: String,
    /// When it was last saved, as its file tells: its preview is read again when it changes.
    pub(crate) modified: Option<SystemTime>,
    /// What its tooltip says: its whole path, or that its file was not found.
    pub(crate) tip: String,
    /// It stays first.
    pub(crate) is_pinned: bool,
    /// Its file was not found.
    pub(crate) is_missing: bool,
}

impl RecentFile {
    /// `entry` as the splash screen shows it: its file `is_missing`, or `saved` at that moment
    /// if known.
    pub(crate) fn new(
        entry: &Recent,
        is_missing: bool,
        saved: Option<LocalTime>,
        style: DateStyle,
    ) -> Self {
        Self {
            path: entry.path.clone(),
            name: entry.name.clone(),
            folder: entry
                .path
                .parent()
                .map(|folder| folder.display().to_string())
                .unwrap_or_default(),
            saved: saved.map(|time| written(style, time)).unwrap_or_default(),
            modified: None,
            tip: if is_missing {
                fill(
                    tr("\u{201c}{file}\u{201d} was not found. Choose it to locate it."),
                    &[("file", &entry.path.display())],
                )
            } else {
                entry.path.display().to_string()
            },
            is_pinned: entry.is_pinned,
            is_missing,
        }
    }
}

/// The recent documents `entries` as the splash screen shows them, each file looked at once,
/// now: whether it is there, and when it was saved, written as the system prefers.
pub(crate) fn read(entries: &[Recent]) -> Vec<RecentFile> {
    let style = DateStyle::system();
    entries
        .iter()
        .map(|entry| {
            let found = std::fs::metadata(&entry.path)
                .ok()
                .filter(std::fs::Metadata::is_file);
            let modified = found.as_ref().and_then(|metadata| metadata.modified().ok());
            RecentFile {
                modified,
                ..RecentFile::new(entry, found.is_none(), modified.and_then(local_time), style)
            }
        })
        .collect()
}

/// `time` written in `style`: its date, its parts in the order the system prefers, then its
/// hour and minute on the system's clock.
pub(crate) fn written(style: DateStyle, time: LocalTime) -> String {
    let LocalTime {
        year,
        month,
        day,
        hour,
        minute,
    } = time;
    let date = match style.order {
        DateOrder::YearMonthDay => format!("{year:04}-{month:02}-{day:02}"),
        DateOrder::DayMonthYear => format!("{day:02}/{month:02}/{year:04}"),
        DateOrder::MonthDayYear => format!("{month:02}/{day:02}/{year:04}"),
    };
    let minute = format!("{minute:02}");
    let time = if style.is_12_hours {
        let shown = match hour % 12 {
            0 => 12,
            other => other,
        };
        let text = if hour < 12 {
            trc("clock", "{hour}:{minute} AM")
        } else {
            trc("clock", "{hour}:{minute} PM")
        };
        fill(text, &[("hour", &shown), ("minute", &minute)])
    } else {
        format!("{hour:02}:{minute}")
    };
    format!("{date} {time}")
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;
    use crate::files::recent::RecentDocuments;

    const MOMENT: LocalTime = LocalTime {
        year: 2026,
        month: 12,
        day: 7,
        hour: 0,
        minute: 5,
    };

    #[test]
    fn dates_are_written_in_the_order_and_clock_the_system_prefers() {
        let style = |order, is_12_hours| DateStyle { order, is_12_hours };
        assert_eq!(
            written(style(DateOrder::YearMonthDay, false), MOMENT),
            "2026-12-07 00:05"
        );
        assert_eq!(
            written(style(DateOrder::DayMonthYear, false), MOMENT),
            "07/12/2026 00:05"
        );
        assert_eq!(
            written(style(DateOrder::MonthDayYear, true), MOMENT),
            "12/07/2026 12:05 AM"
        );
        let afternoon = LocalTime { hour: 13, ..MOMENT };
        assert_eq!(
            written(style(DateOrder::MonthDayYear, true), afternoon),
            "12/07/2026 1:05 PM"
        );
    }

    #[test]
    fn a_document_shows_its_name_its_folder_and_when_it_was_saved() {
        let mut documents = RecentDocuments::default();
        let path = Path::new("maps").join("Forest.koebi");
        documents.used(&path);
        let entry = &documents.entries()[0];
        let shown = RecentFile::new(entry, false, Some(MOMENT), DateStyle::default());
        assert_eq!(shown.name, "Forest");
        assert_eq!(shown.folder, "maps");
        assert_eq!(shown.saved, "2026-12-07 00:05");
        assert_eq!(shown.tip, path.display().to_string());
        // A file not there shows no date, and missing.
        let missing = read(documents.entries());
        assert!(missing[0].is_missing && missing[0].saved.is_empty());
        assert!(missing[0].tip.contains("Forest.koebi"));
    }
}
