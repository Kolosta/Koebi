//! The text form of the workspace: its areas, the editors of each area, each editor's kind, by
//! stable names, and what its Outliner keeps.
//!
//! ```text
//! # Koebi workspace 1
//! area 0 0 0 47185 52428
//! stack 0 0 0 4
//! editor 0 gallery
//! outliner 4 layers ogp selected 1 - cloud a
//! ```
//!
//! - `area <id> <x0> <y0> <x1> <y1>` places an area on the grid.
//! - `stack <area> <shown> <editor>...` lists its editors in tab order with the position of the
//!   one shown.
//! - `editor <id> <kind>` gives an editor's kind.
//! - `outliner <id> <mode> <kinds> <state> <invert> <sync> <search>` gives what its Outliner
//!   keeps when it is not the default: its mode (`collections`, `layers`; lines saved before
//!   modes have none and mean `collections`), the kinds of rows kept by their first letters
//!   (`o` objects, `g` groups, `p` pages, `c` collections, `-` for none), the state of the
//!   objects kept, `1` to keep those out of it, the viewport it is synced with (`-` for none),
//!   then the search, to the end of the line.
//!
//! Unknown lines and kinds are skipped, so that files survive code changes; a layout that does
//! not tile the grid is refused.

use std::fmt::Write as _;

use koebi_workspace::{EditorId, GridRect, Layout, Workspace};

use super::outliner::Saved;
use super::outliner::filter::{Filter, Kinds, State};
use super::outliner::mode::Mode;
use super::{EditorKind, Editors};

/// The first line of a saved workspace.
pub(crate) const HEADER: &str = "# Koebi workspace 1";

impl EditorKind {
    /// The kind's stable name in saved files.
    fn key(self) -> &'static str {
        match self {
            Self::Gallery => "gallery",
            Self::Viewport => "viewport",
            Self::Outliner => "outliner",
            Self::Info => "info",
            Self::Timeline => "timeline",
            Self::Properties => "properties",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.key() == key)
    }
}

/// The kinds of rows an Outliner keeps, by their letters in saved files.
const KIND_LETTERS: [(Kinds, char); 4] = [
    (Kinds::OBJECTS, 'o'),
    (Kinds::GROUPS, 'g'),
    (Kinds::PAGES, 'p'),
    (Kinds::COLLECTIONS, 'c'),
];

/// The stable name of an objects' state in saved files.
fn state_key(state: State) -> &'static str {
    match state {
        State::All => "all",
        State::Visible => "visible",
        State::Selected => "selected",
        State::Active => "active",
        State::Selectable => "selectable",
    }
}

/// Writes the `outliner` line of `editor` when its Outliner keeps something besides the
/// default.
fn encode_outliner(text: &mut String, editor: EditorId, editors: &Editors) {
    let Some(saved) = editors.get(editor).map(|entry| entry.outliner.saved()) else {
        return;
    };
    // As the search matches, and as the line reads back.
    let saved = Saved {
        search: saved.search.trim(),
        ..saved
    };
    if saved == Saved::default() {
        return;
    }
    let Saved {
        mode,
        filter,
        search,
        sync,
    } = saved;
    let _infallible = write!(text, "outliner {} {} ", editor.get(), mode.key());
    let letters = KIND_LETTERS
        .iter()
        .filter(|(kind, _)| filter.kinds.contains(*kind));
    let before = text.len();
    text.extend(letters.map(|(_, letter)| letter));
    if text.len() == before {
        text.push('-');
    }
    let invert = u8::from(filter.invert);
    let _infallible = write!(text, " {} {invert} ", state_key(filter.state));
    match sync {
        Some(viewport) => {
            let _infallible = write!(text, "{}", viewport.get());
        }
        None => text.push('-'),
    }
    let _infallible = writeln!(text, " {search}");
}

/// What an `outliner` line keeps: the editor, its mode, its filter, its sync and its search.
type Outliner<'a> = (u32, Mode, Filter, Option<u32>, &'a str);

/// The `outliner` line `line`, after its keyword; `None` when it is not one.
fn decode_outliner(line: &str) -> Option<Outliner<'_>> {
    let mut rest = line;
    let mut word = || {
        let (word, after) = rest.split_once(char::is_whitespace).unwrap_or((rest, ""));
        rest = after.trim_start();
        Some(word).filter(|word| !word.is_empty())
    };
    let editor = word()?.parse().ok()?;
    // No kind's letters make a mode's name.
    let mut letters = word()?;
    let mode = match Mode::from_key(letters) {
        Some(mode) => {
            letters = word()?;
            mode
        }
        None => Mode::Collections,
    };
    let mut kinds = Kinds::NONE;
    for letter in letters.chars().filter(|letter| *letter != '-') {
        let (kind, _) = KIND_LETTERS.iter().find(|(_, known)| *known == letter)?;
        kinds = kinds.with(*kind, true);
    }
    let state = word()?;
    let state = State::ALL
        .into_iter()
        .find(|known| state_key(*known) == state)?;
    let invert = match word()? {
        "0" => false,
        "1" => true,
        _ => return None,
    };
    let sync = match word()? {
        "-" => None,
        id => Some(id.parse().ok()?),
    };
    let filter = Filter {
        kinds,
        state,
        invert,
    };
    Some((editor, mode, filter, sync, rest))
}

/// `workspace` and the kinds of its editors as text.
pub(crate) fn encode(workspace: &Workspace, editors: &Editors) -> String {
    let mut text = String::from(HEADER);
    text.push('\n');
    // Writing into a `String` cannot fail.
    for (area, rect) in workspace.layout().areas() {
        let _infallible = writeln!(
            text,
            "area {} {} {} {} {}",
            area.get(),
            rect.x0,
            rect.y0,
            rect.x1,
            rect.y1
        );
    }
    for (area, _) in workspace.layout().areas() {
        if let Some(stack) = workspace.stack(area) {
            let _infallible = write!(text, "stack {} {}", area.get(), stack.active_index());
            for editor in stack.editors() {
                let _infallible = write!(text, " {}", editor.get());
            }
            text.push('\n');
        }
    }
    for editor in workspace.editors() {
        let _infallible = writeln!(
            text,
            "editor {} {}",
            editor.get(),
            editors.kind(editor).key()
        );
    }
    for editor in workspace.editors() {
        encode_outliner(&mut text, editor, editors);
    }
    text
}

/// The workspace and editors of `text`, and the lines skipped.
///
/// # Errors
///
/// When `text` is not a saved workspace, or its areas and stacks do not make one.
pub(crate) fn decode(text: &str) -> Result<(Workspace, Editors, Vec<String>), String> {
    let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
    if lines.next() != Some(HEADER) {
        return Err(format!(
            "not a saved workspace: the first line must be {HEADER:?}"
        ));
    }
    let mut skipped = Vec::new();
    let mut areas = Vec::new();
    let mut stacks = Vec::new();
    let mut kinds = Vec::new();
    let mut outliners = Vec::new();
    for line in lines {
        if line.starts_with('#') {
            continue;
        }
        let mut words = line.split_whitespace();
        let keyword = words.next().unwrap_or_default();
        let numbers: Option<Vec<u32>> = match keyword {
            "outliner" => {
                let rest = line["outliner".len()..].trim_start();
                match decode_outliner(rest) {
                    Some(outliner) => outliners.push(outliner),
                    None => skipped.push(format!("unknown outliner line: {line}")),
                }
                continue;
            }
            "area" | "stack" => words.map(|word| word.parse().ok()).collect(),
            "editor" => {
                let id = words.next().and_then(|word| word.parse::<u32>().ok());
                match (id, words.next().and_then(EditorKind::from_key)) {
                    (Some(id), Some(kind)) => kinds.push((id, kind)),
                    _ => skipped.push(format!("unknown editor line: {line}")),
                }
                continue;
            }
            _ => {
                skipped.push(format!("unknown line: {line}"));
                continue;
            }
        };
        match (keyword, numbers.as_deref()) {
            ("area", Some(&[id, x0, y0, x1, y1])) => {
                areas.push((id, GridRect { x0, y0, x1, y1 }));
            }
            ("stack", Some([area, shown, editors @ ..])) if !editors.is_empty() => {
                let shown = usize::try_from(*shown).unwrap_or(usize::MAX);
                stacks.push((*area, editors.to_vec(), shown));
            }
            _ => return Err(format!("invalid line: {line}")),
        }
    }
    let layout = Layout::from_areas(&areas).map_err(|error| error.to_string())?;
    let workspace = Workspace::from_saved(layout, &stacks).map_err(|error| error.to_string())?;
    let mut editors = Editors::default();
    for editor in workspace.editors() {
        let kind = kinds
            .iter()
            .find(|(id, _)| *id == editor.get())
            .map_or(EditorKind::Viewport, |(_, kind)| *kind);
        editors.set(editor, kind);
    }
    let known = |id: u32| workspace.editors().find(|editor| editor.get() == id);
    for (id, mode, filter, sync, search) in outliners {
        let Some(editor) = known(id) else {
            skipped.push(format!("outliner line of no editor: {id}"));
            continue;
        };
        // A sync with an editor gone, or one showing something else, ends.
        let sync = sync
            .and_then(known)
            .filter(|viewport| editors.kind(*viewport) == EditorKind::Viewport);
        editors.entry(editor).outliner.restore(Saved {
            mode,
            filter,
            search,
            sync,
        });
    }
    Ok((workspace, editors, skipped))
}

/// Whether `editors` gives the editors of `workspace` what `saved` gives them: their kinds,
/// and what their Outliners keep. Allocates nothing.
pub(crate) fn same_editors(workspace: &Workspace, editors: &Editors, saved: &Editors) -> bool {
    fn outliner(editors: &Editors, editor: EditorId) -> Saved<'_> {
        editors
            .get(editor)
            .map(|entry| entry.outliner.saved())
            .unwrap_or_default()
    }
    workspace.editors().all(|editor: EditorId| {
        editors.kind(editor) == saved.kind(editor)
            && outliner(editors, editor) == outliner(saved, editor)
    })
}

#[cfg(test)]
mod tests {
    use super::super::default_workspace;
    use super::*;

    #[test]
    fn workspaces_read_back_as_they_were_written() {
        let (workspace, editors) = default_workspace();
        let text = encode(&workspace, &editors);
        assert!(text.starts_with(HEADER));
        let (restored, kinds, skipped) = decode(&text).unwrap();
        assert_eq!(restored, workspace);
        assert!(same_editors(&workspace, &kinds, &editors));
        assert_eq!(skipped, Vec::<String>::new());
    }

    #[test]
    fn unknown_lines_and_kinds_are_skipped_and_broken_layouts_refused() {
        let text =
            format!("{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 sculpt\npanel x\n");
        let (workspace, editors, skipped) = decode(&text).unwrap();
        assert_eq!(workspace.layout().len(), 1);
        assert_eq!(editors.kind(EditorId::from_saved(3)), EditorKind::Viewport);
        assert_eq!(skipped.len(), 2);
        assert!(decode("area 0 0 0 1 1").is_err());
        assert!(decode(&format!("{HEADER}\narea 0 0 0 100 100\nstack 0 0 1\n")).is_err());
        assert!(decode(&format!("{HEADER}\narea 0 0 0 65536 65536\nstack 0 4 1\n")).is_err());
    }

    #[test]
    fn what_an_outliner_keeps_reads_back_and_its_changes_count() {
        let (workspace, mut editors) = default_workspace();
        let of = |kind| {
            workspace
                .editors()
                .find(|editor| editors.kind(*editor) == kind)
                .expect("such an editor")
        };
        let (outliner, viewport) = (of(EditorKind::Outliner), of(EditorKind::Gallery));
        editors.set(viewport, EditorKind::Viewport);
        // Nothing but the defaults: no line.
        assert!(!encode(&workspace, &editors).contains("\noutliner "));
        let filter = Filter {
            kinds: Kinds::ALL.with(Kinds::PAGES, false),
            state: State::Selected,
            invert: true,
        };
        let kept = Saved {
            mode: Mode::Layers,
            filter,
            search: "cloud  a",
            sync: Some(viewport),
        };
        editors.entry(outliner).outliner.restore(kept);
        let text = encode(&workspace, &editors);
        let line = format!(
            "outliner {} layers ogc selected 1 {} cloud  a\n",
            outliner.get(),
            viewport.get()
        );
        assert!(text.contains(&line), "{text}");
        let (_, restored, skipped) = decode(&text).unwrap();
        assert_eq!(skipped, Vec::<String>::new());
        assert!(same_editors(&workspace, &restored, &editors));
        let saved = restored.get(outliner).map(|entry| entry.outliner.saved());
        assert_eq!(saved, Some(kept));
        // A search typed differs from the one saved, and so does a mode.
        editors.entry(outliner).outliner.search.push('x');
        assert!(!same_editors(&workspace, &restored, &editors));
        editors.entry(outliner).outliner.restore(kept);
        editors.entry(outliner).outliner.mode = Mode::Collections;
        assert!(!same_editors(&workspace, &restored, &editors));
    }

    #[test]
    fn outliner_lines_saved_before_modes_read_in_collections_mode() {
        let text = format!(
            "{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 outliner\n\
             outliner 3 ogp selected 1 - cloud\n"
        );
        let (_, editors, skipped) = decode(&text).unwrap();
        assert_eq!(skipped, Vec::<String>::new());
        let saved = editors
            .get(EditorId::from_saved(3))
            .map(|entry| entry.outliner.saved());
        let filter = Filter {
            kinds: Kinds::ALL.with(Kinds::COLLECTIONS, false),
            state: State::Selected,
            invert: true,
        };
        let expected = Saved {
            filter,
            search: "cloud",
            ..Saved::default()
        };
        assert_eq!(saved, Some(expected));
    }

    #[test]
    fn broken_outliner_lines_are_skipped_and_a_sync_with_no_viewport_ends() {
        let text = format!(
            "{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 outliner\n\
             outliner 3 - all 0 3 \noutliner 9 o all 0 - x\noutliner 3 oz all 0 - x\n\
             outliner 3 o none 0 -\noutliner 3 layers\n"
        );
        let (_, editors, skipped) = decode(&text).unwrap();
        assert_eq!(skipped.len(), 4, "{skipped:?}");
        let saved = editors
            .get(EditorId::from_saved(3))
            .map(|entry| entry.outliner.saved());
        let kinds = Filter {
            kinds: Kinds::NONE,
            ..Filter::default()
        };
        let expected = Saved {
            filter: kinds,
            ..Saved::default()
        };
        assert_eq!(saved, Some(expected));
    }
}
