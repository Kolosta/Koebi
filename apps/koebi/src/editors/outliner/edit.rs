//! What the Outliner's rows do to the session and to the list: the selection both ways,
//! renaming (a collection a menu added at once), showing the active object's row, folding
//! every row, and the objects folded when first met ([`Met`]).

use std::collections::HashSet;

use koebi_doc::{CollectionId, Document, Selection, Session, ops};
use koebi_i18n::n_;
use koebi_ui::ListState;
use koebi_workspace::EditorId;

use super::filter::{Listed, Listing};
use super::rows::{Row, Rows, Target};
use super::{View, owner};

/// Selects in `list` the rows of what `selection` holds: every row of a selected object,
/// collection or mark, listed or not. The active row stays when it is listed and shows what is
/// active; else the active object's first row `listing` lists, or its first row.
pub(super) fn follow(list: &mut ListState, rows: &Rows, listing: &Listing, selection: &Selection) {
    let active = list.active();
    list.clear_selection();
    for row in rows.rows() {
        let selected = match row.target {
            Target::Object(object) => selection.contains(object),
            Target::Collection(collection) => selection.contains_collection(collection),
            Target::Mark { mark, .. } => selection.contains_mark(mark),
            Target::Project
            | Target::Page(_)
            | Target::Paint { .. }
            | Target::Linked { .. }
            | Target::Layer(_) => false,
        };
        if selected {
            list.set_selected(row.key, true);
        }
    }
    let shows = |row: &Row| match row.target {
        Target::Object(object) => selection.active() == Some(object),
        Target::Collection(collection) => {
            selection.active().is_none() && selection.contains_collection(collection)
        }
        // A mark's row clicked last stays active while its object is.
        Target::Mark { object, mark } => {
            selection.active() == Some(object) && selection.contains_mark(mark)
        }
        Target::Project
        | Target::Page(_)
        | Target::Paint { .. }
        | Target::Linked { .. }
        | Target::Layer(_) => false,
    };
    let listed = || {
        listing
            .listed()
            .iter()
            .filter_map(|listed| rows.at(listed.row))
    };
    let active = active
        .filter(|&key| listed().any(|row| row.key == key && shows(row)))
        .or_else(|| {
            let object = Target::Object(selection.active()?);
            listed()
                .find(|row| row.target == object)
                .or_else(|| rows.rows().iter().find(|row| row.target == object))
                .map(|row| row.key)
        });
    if active.is_some() {
        list.set_active(active);
    }
}

/// Makes the session's selection what the list's rows say: their objects, collections and
/// marks, the active row's object active. The rows of what an object holds stand for it, and a
/// mark's for its mark too. A page's row makes it the active page. A row `clicked` left
/// deselected deselects what it shows, with its other rows (an object in two collections) and,
/// an object's, the rows of what it holds.
pub(super) fn select(
    view: &mut View,
    session: &mut Session,
    editor: EditorId,
    clicked: Option<u64>,
) {
    // Whatever happens, the rows show the session's selection from the next frame: an object's
    // rows together, a row the session does not take (a page, the project) not selected.
    view.synced = None;
    let previous = session.document().selection().clone();
    let mut selection = previous.clone();
    selection.clear();
    let list = view.current();
    let dropped = clicked
        .filter(|&key| !list.is_selected(key))
        .and_then(|key| view.rows.of(key))
        .map(|row| row.target);
    let dropped_object = match dropped {
        Some(Target::Object(object)) => Some(object),
        _ => None,
    };
    let mut objects = Vec::new();
    for row in view.rows.rows() {
        let gone = Some(row.target) == dropped
            || dropped_object.is_some_and(|object| row.target.part() == Some(object));
        if !list.is_selected(row.key) || gone {
            continue;
        }
        match row.target {
            Target::Object(object) | Target::Paint { object, .. } => objects.push(object),
            Target::Linked { instance, .. } => objects.push(instance),
            Target::Mark { object, mark } => {
                objects.push(object);
                selection.select_mark(mark);
            }
            Target::Collection(collection) => selection.select_collection(collection),
            Target::Project | Target::Page(_) | Target::Layer(_) => {}
        }
    }
    // The objects selected before keep their order; new ones follow in the rows' order.
    let mut sorted = objects.clone();
    sorted.sort_unstable();
    selection.extend(
        previous
            .objects()
            .iter()
            .copied()
            .filter(|object| sorted.binary_search(object).is_ok()),
    );
    selection.extend(objects);
    let active = list.active().and_then(|key| view.rows.of(key));
    // The active object stays while its rows stay selected.
    let kept = previous
        .active()
        .filter(|&object| selection.contains(object));
    match active.map(|row| (row.target, row.target.object())) {
        Some((_, Some(object))) => {
            let shown = Some(object).filter(|&object| selection.contains(object));
            selection.set_active(shown.or(kept));
        }
        Some((Target::Page(page), _)) => {
            selection.set_page(Some(page));
            selection.set_active(kept);
        }
        Some(_) | None => selection.set_active(kept),
    }
    if previous != selection {
        // Refused while another editor's gesture holds the session: the rows show its
        // selection again.
        let _ = session.select(owner(editor), selection);
    }
}

/// The name the list kept for row `key`, given to what it shows, in one undo step. An empty
/// name, or the same, changes nothing.
pub(super) fn rename(view: &View, session: &mut Session, key: u64) {
    let Some(row) = view.rows.of(key) else {
        return;
    };
    let name = view.current().rename_text().trim();
    if name.is_empty() || name == view.rows.name(row) {
        return;
    }
    let renamed = match row.target {
        Target::Object(node) | Target::Page(node) | Target::Layer(node) => {
            session.run(n_!("Rename"), |document| ops::rename(document, node, name))
        }
        Target::Collection(collection) => session.run(n_!("Rename Collection"), |document| {
            ops::rename_collection(document, collection, name)
        }),
        Target::Project | Target::Paint { .. } | Target::Mark { .. } | Target::Linked { .. } => {
            return;
        }
    };
    if let Err(error) = renamed {
        koebi_core::warn!("the row could not be renamed: {error:?}");
    }
}

/// Starts renaming row `key` in place: an object's, a collection's, a page's, a layer's.
pub(super) fn start_renaming(view: &mut View, key: u64) {
    let (list, rows, _) = view.parts();
    if let Some(row) = rows.of(key)
        && matches!(
            row.target,
            Target::Object(_) | Target::Collection(_) | Target::Page(_) | Target::Layer(_)
        )
    {
        list.rename(key, rows.name(row));
    }
}

/// Starts renaming the row of `collection`, which a menu just added, when it is listed: what
/// holds it unfolds, and it scrolls to the middle.
pub(super) fn rename_added(view: &mut View, collection: CollectionId) {
    let (list, rows, listing) = view.parts();
    let target = Target::Collection(collection);
    let Some(at) = rows.rows().iter().position(|row| row.target == target) else {
        return;
    };
    let at = u32::try_from(at).unwrap_or(u32::MAX);
    let Some(row) = rows
        .at(at)
        .filter(|_| listing.listed().iter().any(|l| l.row == at))
    else {
        return;
    };
    // The rows of the collections above it, up to the project's.
    let mut container = row.container;
    while let Some(above) = rows.at(container) {
        list.set_folded(above.key, false);
        if container == 0 {
            break;
        }
        container = above.container;
    }
    list.rename(row.key, rows.name(row));
    list.center(row.key);
}

/// Unfolds the rows listed above the active object's first listed row and scrolls it to the
/// middle, active in the list.
pub(super) fn show_active(view: &mut View, document: &Document) {
    let Some(object) = document.selection().active() else {
        return;
    };
    let (list, rows, listing) = view.parts();
    let listed = listing.listed();
    let row_of = |shown: &Listed| rows.at(shown.row);
    let Some(at) = listed
        .iter()
        .position(|shown| row_of(shown).is_some_and(|row| row.target == Target::Object(object)))
    else {
        return;
    };
    let Some(key) = row_of(&listed[at]).map(|row| row.key) else {
        return;
    };
    // Its ancestors: the last row above it at each lower depth.
    let mut depth = listed[at].depth;
    for shown in listed[..at].iter().rev() {
        if shown.depth < depth {
            if let Some(row) = row_of(shown) {
                list.set_folded(row.key, false);
            }
            depth = shown.depth;
        }
    }
    list.set_active(Some(key));
    list.center(key);
}

/// Folds every listed row that holds others (but the project) when `fold` was triggered and
/// one is unfolded, unfolds them when `unfold` was and all are folded: each action acts under
/// its condition, which excludes the other's, so that given one key the two fold what is
/// unfolded, then unfold it again.
pub(super) fn fold_all(view: &mut View, fold: bool, unfold: bool) {
    if !fold && !unfold {
        return;
    }
    let (list, rows, listing) = view.parts();
    let unfolded = holding(rows, listing).any(|key| !list.is_folded(key));
    let fold = unfolded && fold;
    if fold || (!unfolded && unfold) {
        for key in holding(rows, listing) {
            list.set_folded(key, fold);
        }
    }
}

/// The keys of the rows listed that hold others, the project's aside.
fn holding<'a>(rows: &'a Rows, listing: &'a Listing) -> impl Iterator<Item = u64> + 'a {
    let listed = listing.listed();
    listed.iter().enumerate().filter_map(move |(index, shown)| {
        let row = rows.at(shown.row)?;
        let holds = listed
            .get(index + 1)
            .is_some_and(|next| next.depth > shown.depth);
        (holds && row.target != Target::Project).then_some(row.key)
    })
}

/// The rows of objects a list has met: those holding others start folded, as Blender's
/// objects do, then keep the folds asked of them. One met holding nothing stays open as it
/// comes to hold rows: what is put under it shows.
#[derive(Clone, Debug, Default)]
pub(super) struct Met(HashSet<u64>);

impl Met {
    /// Folds in `list` the rows of `rows` of objects holding others that it meets for the
    /// first time, and forgets the rows gone. Once the rows are built: they hold their keys.
    pub(super) fn fold_new(&mut self, list: &mut ListState, rows: &Rows) {
        self.0.retain(|&key| rows.of(key).is_some());
        let all = rows.rows();
        for (index, row) in all.iter().enumerate() {
            if !matches!(row.target, Target::Object(_)) || !self.0.insert(row.key) {
                continue;
            }
            if all
                .get(index + 1)
                .is_some_and(|next| next.depth > row.depth)
            {
                list.set_folded(row.key, true);
            }
        }
    }
}
