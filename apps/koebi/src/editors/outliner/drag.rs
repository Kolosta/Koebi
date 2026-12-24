//! Dragging rows in Collections mode: objects into collections, collections into collections,
//! as Blender's Outliner does. Each drop is one undo step.
//!
//! - **Where rows go** is a collection or the project ([`place`]): a drop anywhere on a
//!   collection's row goes into it, a drop on any other row into the collection that row lies
//!   in, the project for the rows in none. Its row is highlighted; the place a single row lands
//!   at opens among its rows, in the order the rows will take ([`landing`]).
//! - **An object moves** out of the collection each of its dragged rows lies in and into the
//!   one it is dropped in; its other collections keep it, and so does what it lies under (its
//!   parent, its group). With the platform's primary modifier (Ctrl, Command on Apple
//!   platforms), it is linked instead: it stays where it was too. Into the project, it only
//!   leaves; linked there, it goes nowhere.
//! - **A collection moves** inside the one it is dropped in, or to the top; never inside
//!   itself.
//! - A drop that would change nothing is refused: the rows go back.

use koebi_core::input::{ModifierKey, Modifiers};
use koebi_doc::{CollectionId, Document, NodeId, Session, ops, transforms};
use koebi_i18n::n_;
use koebi_input::ModifierRule;
use koebi_ui::{DropPlace, Landing, RowSummary};

use super::rows::{Kind, Row, Rows, Target, by_name};
use crate::editors::objects::ObjectKind;

/// Where dragged rows go: a collection, or the project (`None`: in no collection).
type Container = Option<CollectionId>;

/// Whether `modifiers` link dropped objects instead of moving them: the platform's primary
/// modifier is held.
pub(super) fn links(modifiers: Modifiers) -> bool {
    match ModifierRule::PRIMARY {
        ModifierKey::Gui => modifiers.gui(),
        _ => modifiers.ctrl(),
    }
}

/// Whether the row of key `key` drags: an object's or a collection's.
pub(super) fn can_drag(rows: &Rows, key: u64) -> bool {
    rows.of(key)
        .is_some_and(|row| matches!(row.target, Target::Object(_) | Target::Collection(_)))
}

/// The collection the row at `index` lies in, or the project, and where that one's row lies.
fn container_of(rows: &Rows, index: usize) -> (Container, usize) {
    let at = rows.rows()[index].container as usize;
    match rows.rows().get(at).map(|row| row.target) {
        Some(Target::Collection(id)) => (Some(id), at),
        _ => (None, at),
    }
}

/// Whether collection `id` holds `object`.
fn holds(document: &Document, id: CollectionId, object: NodeId) -> bool {
    document
        .collections()
        .get(id)
        .is_some_and(|collection| collection.members.contains(&object))
}

/// Where the rows `dragged` go when the pointer points at `place`: into the row of the
/// collection or of the project that takes them, `None` when the drop would change nothing or
/// is not allowed. Objects are linked rather than moved when `link`.
pub(super) fn place(
    rows: &Rows,
    document: &Document,
    link: bool,
    dragged: &[u64],
    place: DropPlace,
) -> Option<DropPlace> {
    let key = place.row();
    let index = rows.index_of(key)?;
    let row = rows.rows()[index];
    let (container, at) = match (place, row.target) {
        // Its order fixed, a collection takes what is dropped anywhere on its row.
        (_, Target::Collection(id)) => (Some(id), index),
        (DropPlace::Into(_), Target::Project) => (None, index),
        // Nothing lies beside the project.
        (DropPlace::Before(_) | DropPlace::After(_), Target::Project) => return None,
        _ => container_of(rows, index),
    };
    changes(rows, document, link, dragged, container).then(|| DropPlace::Into(rows.rows()[at].key))
}

/// Whether dropping the rows `dragged` into `container` changes something and is allowed.
fn changes(
    rows: &Rows,
    document: &Document,
    link: bool,
    dragged: &[u64],
    container: Container,
) -> bool {
    let collections = document.collections();
    let mut changes = false;
    for &key in dragged {
        let Some(index) = rows.index_of(key) else {
            continue;
        };
        match rows.rows()[index].target {
            Target::Collection(id) => {
                // Never inside itself.
                if container.is_some_and(|into| collections.contains(id, into)) {
                    return false;
                }
                changes |= collections
                    .get(id)
                    .is_some_and(|collection| collection.parent != container);
            }
            Target::Object(object) => {
                let (from, _) = container_of(rows, index);
                let joins = container.is_some_and(|into| !holds(document, into, object));
                changes |= if link {
                    joins
                } else {
                    container != from
                        && (joins || from.is_some_and(|from| holds(document, from, object)))
                };
            }
            Target::Project | Target::Page(_) => return false,
            // What an object holds goes nowhere on its own.
            Target::Paint { .. }
            | Target::Mark { .. }
            | Target::Linked { .. }
            | Target::Layer(_) => {}
        }
    }
    changes
}

/// Where the single row `dragged` shows once dropped at `place` (a place [`place`] gave), and
/// whether its own row goes: in the order the rows take, child collections first by id, then
/// objects by name; under what it lies under when the collection holds that too.
pub(super) fn landing(
    rows: &Rows,
    document: &Document,
    link: bool,
    dragged: u64,
    place: DropPlace,
) -> Landing {
    let (DropPlace::Into(key), Some(index)) = (place, rows.index_of(dragged)) else {
        return Landing::moved(place);
    };
    let Some(at) = rows.index_of(key) else {
        return Landing::moved(place);
    };
    let container = match rows.rows()[at].target {
        Target::Collection(id) => Some(id),
        Target::Project => None,
        Target::Object(_)
        | Target::Page(_)
        | Target::Paint { .. }
        | Target::Mark { .. }
        | Target::Linked { .. }
        | Target::Layer(_) => return Landing::moved(place),
    };
    let row = rows.rows()[index];
    match row.target {
        Target::Collection(id) => Landing::moved(collection_slot(rows, at, id)),
        Target::Object(object) => {
            let (from, from_at) = container_of(rows, index);
            // Its row goes when it lies right in what it leaves: a member, or an object in
            // none at the top (no longer in none once linked); under its parent, it shows
            // there still.
            let directly = row.depth == rows.rows()[from_at].depth + 1;
            Landing {
                at: object_slot(rows, document, (at, container), object, from, link),
                leaves: directly && (!link || from.is_none()),
            }
        }
        Target::Project
        | Target::Page(_)
        | Target::Paint { .. }
        | Target::Mark { .. }
        | Target::Linked { .. }
        | Target::Layer(_) => Landing::moved(place),
    }
}

/// The rows right under the row at `index`, with where each lies.
fn children(rows: &Rows, index: usize) -> impl Iterator<Item = (usize, &Row)> {
    let all = rows.rows();
    let depth = all[index].depth;
    all[index + 1..]
        .iter()
        .take_while(move |row| row.depth > depth)
        .enumerate()
        .filter(move |(_, row)| row.depth == depth + 1)
        .map(move |(offset, row)| (index + 1 + offset, row))
}

/// Where collection `id` shows among the rows under the row at `at`: after the collections
/// of smaller ids, before the rest.
fn collection_slot(rows: &Rows, at: usize, id: CollectionId) -> DropPlace {
    let next = children(rows, at).find(|(_, row)| match row.target {
        Target::Collection(child) => child > id,
        Target::Project
        | Target::Object(_)
        | Target::Page(_)
        | Target::Paint { .. }
        | Target::Mark { .. }
        | Target::Linked { .. }
        | Target::Layer(_) => true,
    });
    next.map_or(DropPlace::Into(rows.rows()[at].key), |(_, row)| {
        DropPlace::Before(row.key)
    })
}

/// Where `object` shows once dropped into `container`, whose row lies at `at`, from the
/// collection `from` (moved out of it unless `link`): `None` where it shows no row of its own.
fn object_slot(
    rows: &Rows,
    document: &Document,
    (at, container): (usize, Container),
    object: NodeId,
    from: Container,
    link: bool,
) -> Option<DropPlace> {
    let graph = document.graph();
    let above = transforms::above(graph, object);
    let holder = if let Some(into) = container {
        // It shows there already when the collection holds it, or what it lies under: an
        // object shows under what it lies under wherever that shows.
        let mut up = Some(object);
        while let Some(node) = up {
            if holds(document, into, node) {
                return None;
            }
            up = transforms::above(graph, node);
        }
        at
    } else {
        // At the top only when it lies under nothing and no collection keeps it.
        let kept = document
            .collections()
            .of(object)
            .any(|collection| link || Some(collection.id) != from);
        if above.is_some() || kept {
            return None;
        }
        at
    };
    let next = children(rows, holder).find(|(_, row)| match row.target {
        Target::Object(other) => by_name(document, object, other).is_lt(),
        // The objects follow the collections and come before the pages; what a holder holds
        // of its own comes before its objects.
        Target::Collection(_)
        | Target::Project
        | Target::Paint { .. }
        | Target::Mark { .. }
        | Target::Linked { .. }
        | Target::Layer(_) => false,
        Target::Page(_) => true,
    });
    Some(
        next.map_or(DropPlace::Into(rows.rows()[holder].key), |(_, row)| {
            DropPlace::Before(row.key)
        }),
    )
}

/// Scratch space for [`summarize`]: for each dragged row, its object (none for a
/// collection's), where it came among them, and its kind.
pub(super) type Carried = Vec<(Option<NodeId>, u32, Kind)>;

/// Counts what the rows `dragged` carry for the pill, by kind (collections, shapes, groups,
/// instances, each by the icon of `icon_of`) in the order each kind first comes. An object
/// dragged through several rows (in several collections) counts once.
pub(super) fn summarize(
    rows: &Rows,
    dragged: &[u64],
    icon_of: impl Fn(Kind) -> koebi_icons::IconId,
    (carried, summary): (&mut Carried, &mut RowSummary),
) {
    carried.clear();
    for (at, row) in (0..).zip(dragged.iter().filter_map(|&key| rows.of(key))) {
        let (object, kind) = match (row.target, row.kind) {
            (Target::Collection(_), _) => (None, Kind::Collection(koebi_doc::ColorTag::None)),
            (
                Target::Object(object),
                Kind::Object(
                    ObjectKind::Rectangle
                    | ObjectKind::Ellipse
                    | ObjectKind::Polygon
                    | ObjectKind::Path,
                ),
            ) => (Some(object), Kind::Object(ObjectKind::Path)),
            (Target::Object(object), kind) => (Some(object), kind),
            (
                Target::Project
                | Target::Page(_)
                | Target::Paint { .. }
                | Target::Mark { .. }
                | Target::Linked { .. }
                | Target::Layer(_),
                _,
            ) => continue,
        };
        carried.push((object, at, kind));
    }
    carried.sort_unstable_by_key(|&(object, at, _)| (object, at));
    carried.dedup_by(|later, first| later.0.is_some() && later.0 == first.0);
    carried.sort_unstable_by_key(|&(_, at, _)| at);
    for &(_, _, kind) in carried.iter() {
        summary.add(icon_of(kind), 1);
    }
}

/// Drops the rows `dragged` at `place` (a place [`place`] gave), in one undo step: each
/// object row moves its object out of the collection it lies in, or links it when `link`;
/// collections move. What [`changes`] accepts, row by row, is what is done.
pub(super) fn apply(
    session: &mut Session,
    rows: &Rows,
    dragged: &[u64],
    place: DropPlace,
    link: bool,
) {
    let DropPlace::Into(key) = place else {
        return;
    };
    let Some(container) = rows.of(key).and_then(|row| match row.target {
        Target::Collection(id) => Some(Some(id)),
        Target::Project => Some(None),
        Target::Object(_)
        | Target::Page(_)
        | Target::Paint { .. }
        | Target::Mark { .. }
        | Target::Linked { .. }
        | Target::Layer(_) => None,
    }) else {
        return;
    };
    let objects = dragged
        .iter()
        .filter_map(|&key| rows.of(key))
        .any(|row| matches!(row.target, Target::Object(_)));
    // Linked into the project, objects go nowhere: only collections move.
    let label = if !objects || link && container.is_none() {
        n_!("Move Collection")
    } else if link {
        n_!("Link to Collection")
    } else if container.is_none() {
        n_!("Move to Project")
    } else {
        n_!("Move to Collection")
    };
    let done = session.run(label, |document| {
        for &key in dragged {
            let Some(index) = rows.index_of(key) else {
                continue;
            };
            match rows.rows()[index].target {
                Target::Collection(id) => {
                    if document
                        .collections()
                        .get(id)
                        .is_some_and(|c| c.parent != container)
                    {
                        ops::move_collection(document, id, container)?;
                    }
                }
                Target::Object(object) => {
                    if let Some(into) = container
                        && !holds(document, into, object)
                    {
                        ops::link_to_collection(document, into, object)?;
                    }
                    let (from, _) = container_of(rows, index);
                    if !link
                        && from != container
                        && let Some(from) = from
                        && holds(document, from, object)
                    {
                        ops::unlink_from_collection(document, from, object)?;
                    }
                }
                Target::Project
                | Target::Page(_)
                | Target::Paint { .. }
                | Target::Mark { .. }
                | Target::Linked { .. }
                | Target::Layer(_) => {}
            }
        }
        Ok::<(), ops::OpError>(())
    });
    if let Err(error) = done {
        koebi_core::warn!("the rows could not be dropped: {error:?}");
    }
}
