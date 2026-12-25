//! The text form of the workspace: its areas, the editors of each area, each editor's kind, by
//! stable names, what its Outliner keeps, its folds among them, and what its Properties editor
//! keeps.
//!
//! ```text
//! # Koebi workspace 1
//! area 0 0 0 47185 52428
//! stack 0 0 0 4
//! editor 0 gallery
//! outliner 4 layers ogp selected 1 - cloud a
//! folds 4 layers 1766534400 +5f1c03e9a2b4d871 -0c7d22aa91e04f3b
//! properties 2 paint -transform +order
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
//! - `folds <id> <list> <created> <key>...` gives the folds of one list of its Outliner
//!   (`collections`, `objects` without collections, `layers`) on the document made at
//!   `created` ([`super::outliner::folds`]): `+` and the key of a row folded that starts open,
//!   `-` and the key of an object's row open (one holding others starts folded), in
//!   hexadecimal.
//! - `properties <id> <tab> <panel>...` gives what its Properties editor keeps when it is not
//!   the default: its tab (`object`, `paint`), then `+` and the name of each panel open that
//!   starts folded, `-` and the name of each folded that starts open ([`Panel::key`]).
//!
//! Unknown lines and kinds are skipped, so that files survive code changes; a layout that does
//! not tile the grid is refused.

use std::fmt::Write as _;

use koebi_workspace::{EditorId, GridRect, Layout, Workspace};

use super::outliner::Saved;
use super::outliner::filter::{Filter, Kinds, State};
use super::outliner::folds::Folds;
use super::outliner::mode::Mode;
use super::outliner::rows::Layout as Rows;
use super::properties::{self, Panel, Tab};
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
            Self::Fill => "fill",
            Self::Stroke => "stroke",
            Self::StrokesAndFills => "strokes_and_fills",
            Self::NodeGraph => "node_graph",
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

/// Writes the `folds` lines of `editor`'s Outliner: one for each list keeping folds the list
/// does not start with.
fn encode_folds(text: &mut String, editor: EditorId, editors: &Editors) {
    let Some(entry) = editors.get(editor) else {
        return;
    };
    for layout in Rows::ALL {
        let Some(folds) = entry
            .outliner
            .folds(layout)
            .filter(|folds| !folds.is_empty())
        else {
            continue;
        };
        let _infallible = write!(
            text,
            "folds {} {} {}",
            editor.get(),
            layout.key(),
            folds.created
        );
        for key in &folds.folded {
            let _infallible = write!(text, " +{key:016x}");
        }
        for key in &folds.open {
            let _infallible = write!(text, " -{key:016x}");
        }
        text.push('\n');
    }
}

/// The `folds` line `line`, after its keyword: the editor, the list and its folds; `None` when
/// it is not one.
fn decode_folds(line: &str) -> Option<(u32, Rows, Folds)> {
    let mut words = line.split_whitespace();
    let editor = words.next()?.parse().ok()?;
    let layout = Rows::from_key(words.next()?)?;
    let created = words.next()?.parse().ok()?;
    let mut folds = Folds {
        created,
        ..Folds::default()
    };
    for word in words {
        let (sign, digits) = word.split_at_checked(1)?;
        let key = u64::from_str_radix(digits, 16).ok()?;
        match sign {
            "+" => folds.folded.push(key),
            "-" => folds.open.push(key),
            _ => return None,
        }
    }
    folds.folded.sort_unstable();
    folds.open.sort_unstable();
    Some((editor, layout, folds))
}

/// Writes the `properties` line of `editor` when its Properties editor keeps something besides
/// the default.
fn encode_properties(text: &mut String, editor: EditorId, editors: &Editors) {
    let Some(saved) = editors.get(editor).map(|entry| entry.properties.saved()) else {
        return;
    };
    if saved == properties::Saved::default() {
        return;
    }
    let _infallible = write!(text, "properties {} {}", editor.get(), saved.tab.key());
    for (panel, open) in Panel::ALL.into_iter().zip(saved.open) {
        if open != panel.starts_open() {
            let sign = if open { '+' } else { '-' };
            let _infallible = write!(text, " {sign}{}", panel.key());
        }
    }
    text.push('\n');
}

/// The `properties` line `line`, after its keyword: the editor and what it keeps; `None` when
/// it is not one. A tab or a panel of no known name, a later version's, is passed over: the
/// Object tab shows.
fn decode_properties(line: &str) -> Option<(u32, properties::Saved)> {
    let mut words = line.split_whitespace();
    let editor = words.next()?.parse().ok()?;
    let tab = Tab::from_key(words.next()?).unwrap_or_default();
    let mut saved = properties::Saved {
        tab,
        ..properties::Saved::default()
    };
    for word in words {
        let (sign, key) = word.split_at_checked(1)?;
        let open = match sign {
            "+" => true,
            "-" => false,
            _ => return None,
        };
        if let Some(panel) = Panel::from_key(key) {
            saved.open[panel.index()] = open;
        }
    }
    Some((editor, saved))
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
        encode_folds(&mut text, editor, editors);
        encode_properties(&mut text, editor, editors);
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
    let mut folds = Vec::new();
    let mut properties = Vec::new();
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
            "folds" => {
                match decode_folds(&line["folds".len()..]) {
                    Some(kept) => folds.push(kept),
                    None => skipped.push(format!("unknown folds line: {line}")),
                }
                continue;
            }
            "properties" => {
                match decode_properties(&line["properties".len()..]) {
                    Some(kept) => properties.push(kept),
                    None => skipped.push(format!("unknown properties line: {line}")),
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
    for (id, layout, kept) in folds {
        let Some(editor) = known(id) else {
            skipped.push(format!("folds line of no editor: {id}"));
            continue;
        };
        editors.entry(editor).outliner.restore_folds(layout, kept);
    }
    for (id, kept) in properties {
        let Some(editor) = known(id) else {
            skipped.push(format!("properties line of no editor: {id}"));
            continue;
        };
        editors.entry(editor).properties.restore(kept);
    }
    Ok((workspace, editors, skipped))
}

/// Whether `editors` gives the editors of `workspace` what `saved` gives them: their kinds,
/// what their Outliners keep, their folds' revisions for their folds, and what their
/// Properties editors keep. Allocates nothing.
pub(crate) fn same_editors(workspace: &Workspace, editors: &Editors, saved: &Editors) -> bool {
    fn outliner(editors: &Editors, editor: EditorId) -> (Saved<'_>, [u64; 9]) {
        editors
            .get(editor)
            .map(|entry| (entry.outliner.saved(), entry.outliner.fold_state()))
            .unwrap_or_default()
    }
    fn properties(editors: &Editors, editor: EditorId) -> properties::Saved {
        (editors.get(editor))
            .map(|entry| entry.properties.saved())
            .unwrap_or_default()
    }
    workspace.editors().all(|editor: EditorId| {
        editors.kind(editor) == saved.kind(editor)
            && outliner(editors, editor) == outliner(saved, editor)
            && properties(editors, editor) == properties(saved, editor)
    })
}

#[cfg(test)]
mod tests;
