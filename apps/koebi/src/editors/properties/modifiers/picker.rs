//! The row of the object a modifier reads ([`super`]): a Boolean's operand, an Along Path's
//! content. The object shows by its kind's icon and its name, a click selecting it; the other
//! path object selected last takes its place; the cross clears it. Picking any object comes
//! with the object pickers (#380, part 6).

use koebi_core::{Rect, Vec2};
use koebi_doc::kinds::path_object;
use koebi_doc::{Document, NodeId, ops};
use koebi_i18n::{n_, tr, trc};
use koebi_ui::{Align, Button, ButtonGroup, GroupCell, PropertyGroup, Track, Ui, WidgetId};

use super::super::kind_of;
use crate::editors::placement::Editing;

/// The object a modifier kind reads, as its row shows it and sets it.
#[derive(Debug)]
pub(in super::super) struct Picked {
    /// Its row's label, a message to translate.
    pub(in super::super) label: &'static str,
    /// The object a modifier reads.
    pub(in super::super) of: fn(&Document, NodeId) -> Option<NodeId>,
    /// Sets the object a modifier reads, or clears it.
    pub(in super::super) set: fn(&mut Document, NodeId, Option<NodeId>) -> Result<(), ops::OpError>,
    /// The name of the step that does it, a message to translate.
    pub(in super::super) step: &'static str,
    /// The tips, to translate, of the object's name, of the button picking the selected one
    /// and of the one clearing it.
    pub(in super::super) tips: [&'static str; 3],
}

/// A Boolean's operand.
pub(super) const OPERAND: Picked = Picked {
    label: n_!("Operand"),
    of: ops::operand_of,
    set: ops::set_operand,
    step: n_!("Set Operand"),
    tips: [
        n_!("Selects the object the geometry is combined with"),
        n_!("Combines the geometry with the other path object selected"),
        n_!("Combines the geometry with nothing: it passes unchanged"),
    ],
};

/// An Along Path's content.
pub(super) const CONTENT: Picked = Picked {
    label: n_!("Content"),
    of: ops::copied_by,
    set: ops::set_copied,
    step: n_!("Set Content"),
    tips: [
        n_!("Selects the object copied along the path"),
        n_!("Copies the other path object selected along the path"),
        n_!("Copies nothing: what the object draws passes unchanged"),
    ],
};

/// What a click on the row asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Picking {
    /// Selects this object alone.
    Select(NodeId),
    /// Makes this object, or none, the one the modifier reads.
    Set(Option<NodeId>),
}

/// Whether node `node` of `document` is a path object.
fn is_path_object(document: &Document, node: NodeId) -> bool {
    (document.graph().node(node)).is_some_and(|node| node.kind().id() == path_object::KIND.id)
}

/// The row of what `modifier` of path object `object` reads as `picked` says, in `rows`, under
/// `id`: the object by its kind's icon and its name, selecting it; the other path object
/// selected last, taking its place; clearing it. What it asks for.
pub(super) fn row(
    ui: &mut Ui<'_>,
    (id, rows): (WidgetId, &mut PropertyGroup<'_>),
    editing: &Editing<'_>,
    (object, modifier, picked): (NodeId, NodeId, &Picked),
) -> Option<Picking> {
    let session = &*editing.session;
    let document = session.document();
    let current = (picked.of)(document, modifier);
    let is_idle = session.owner().is_none();
    let selected = (session.selection().objects().iter().rev().copied()).find(|&other| {
        other != object && Some(other) != current && is_path_object(document, other)
    });
    let at = rows.row(ui, tr(picked.label));
    let named = Button::new(id.with(0))
        .align(Align::Start)
        .enabled(is_idle && current.is_some());
    let named = match current {
        Some(current) => named
            .label((document.graph().node(current)).map_or("", |node| node.name.as_str()))
            .leading_icon(kind_of(session, current).0),
        // No object: as an object's name reads.
        None => named.label(trc("object", "None")),
    };
    let side = at.height();
    let mut cells = [
        GroupCell::new(named),
        GroupCell::new(
            Button::new(id.with(1))
                .icon(koebi_icons::tools::SELECT)
                .enabled(is_idle && selected.is_some()),
        ),
        GroupCell::new(
            Button::new(id.with(2))
                .icon(koebi_icons::interface::CLOSE)
                .enabled(is_idle && current.is_some()),
        ),
    ];
    let tracks = [Track::Share(1.0), Track::Fixed(side), Track::Fixed(side)];
    let response = ButtonGroup::horizontal()
        .columns(&tracks)
        .show(ui, at, &mut cells);
    // Under each cell: the name up to the buttons, each button a square at the end.
    let span =
        |from: f32, to: f32| Rect::from_min_max(Vec2::new(from, at.min.y), Vec2::new(to, at.max.y));
    let (select, clear) = (at.max.x - 2.0 * side, at.max.x - side);
    let cells = [
        span(at.min.x, select),
        span(select, clear),
        span(clear, at.max.x),
    ];
    for (index, (cell, tip)) in cells.into_iter().zip(picked.tips).enumerate() {
        ui.tooltip(id.with(index as u64), tr(tip), cell);
    }
    match response.clicked {
        Some(0) => current.map(Picking::Select),
        Some(1) => selected.map(|selected| Picking::Set(Some(selected))),
        Some(2) => Some(Picking::Set(None)),
        _ => None,
    }
}
