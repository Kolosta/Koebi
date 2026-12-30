//! The Instance panel of a Properties editor's Object tab ([`super`]): the object an instance
//! shows, its source, and the parts of its placement it copies of the source's.
//!
//! - **The source** shows by its kind's icon and its name in a dropdown listing the shapes and
//!   groups it may show instead, searched by name, or takes the one its eyedropper picks
//!   ([`super::picker`], [`ops::set_source`]); what the instance copied of its source's
//!   placement, it copies of the new one's.
//! - **Copy Location, Copy Rotation and Copy Scale** link the instance's part from the source's,
//!   as it resolves ([`ops::set_copies`]): the Transform panel then shows the part driven, and
//!   the viewports' transforms hold it. Unchecked, the part keeps the value it took, and the
//!   instance stays where it lies.
//! - **Make Single** makes it an object of its own ([`ops::make_single`]), as the Outliner's
//!   menu does; what it copied keeps the value it took. The panel gives way to those of a
//!   shape or a group.
//! - **Each change is one undo step.** While a gesture runs, the controls wait.

use koebi_core::Rect;
use koebi_doc::NodeId;
use koebi_doc::ops::{self, Copies};
use koebi_i18n::{n_, tr};
use koebi_ui::{Button, Checkbox, Ui, WidgetId};

use super::picker::{self, PickerState};
use crate::editors::fields::Edits;
use crate::editors::panels::group;
use crate::editors::picking::Picking;
use crate::editors::placement::Editing;

/// The ids of the Instance panel's parts, under its own.
pub(super) mod ids {
    /// The source's row.
    pub(in super::super) const SOURCE: u64 = 0;
    /// *Copy Location*.
    pub(in super::super) const LOCATION: u64 = 1;
    /// *Copy Rotation*.
    pub(in super::super) const ROTATION: u64 = 2;
    /// *Copy Scale*.
    pub(in super::super) const SCALE: u64 = 3;
    /// *Make Single*.
    pub(in super::super) const SINGLE: u64 = 4;
}

/// The parts an instance copies, with their toggles' ids and names.
const PARTS: [(u64, &str); 3] = [
    (ids::LOCATION, n_!("Copy Location")),
    (ids::ROTATION, n_!("Copy Rotation")),
    (ids::SCALE, n_!("Copy Scale")),
];

/// The part of `copies` that the toggle `part` sets.
fn part_of(copies: &mut Copies, part: u64) -> &mut bool {
    match part {
        ids::LOCATION => &mut copies.location,
        ids::ROTATION => &mut copies.rotation,
        _ => &mut copies.scale,
    }
}

/// The content of the Instance panel in `rect` for the instance `object`, editing it through
/// `editing`, its source's menu kept in `source`, beside the eyedropper's session, and shown
/// inside `window`: its height.
/// Nothing shows for an instance showing no object.
pub(super) fn instance(
    ui: &mut Ui<'_>,
    (id, rect, window): (WidgetId, Rect, Rect),
    editing: &mut Editing<'_>,
    source: (&mut PickerState, &mut Picking),
    object: NodeId,
) -> f32 {
    let mut rows = group(ui, rect);
    let document = editing.session.document();
    if ops::source_of(document, object).is_none() {
        return rows.height();
    }
    let copies = ops::copies(document, object);
    let single = ops::can_make_single(document, object);
    let idle = editing.session.owner().is_none();
    // The source.
    let row = (id.with(ids::SOURCE), &mut rows, window);
    let read = (object, &picker::SOURCE);
    if let Some(picker::Pick::Object(chosen)) = picker::row(ui, row, editing, read, source) {
        Edits::once(editing.session, picker::SOURCE.step, |document| {
            (picker::SOURCE.set)(document, object, Some(chosen))
        });
    }
    // What it copies, across the panel.
    rows.start_group();
    for (part, name) in PARTS {
        let mut copied = copies;
        let toggle = part_of(&mut copied, part);
        let response = Checkbox::new(id.with(part), toggle)
            .label(tr(name))
            .enabled(idle)
            .show(ui, rows.wide_row());
        if response.changed {
            Edits::once(editing.session, name, |document| {
                ops::set_copies(document, object, copied)
            });
        }
    }
    rows.start_group();
    let at = rows.unlabeled_row();
    let clicked = Button::new(id.with(ids::SINGLE))
        .label(tr("Make Single"))
        .enabled(idle && single)
        .show(ui, at)
        .clicked;
    ui.tooltip(
        id.with(ids::SINGLE),
        tr("Makes the instance an object of its own, drawing its own copy of its source"),
        at,
    );
    if clicked {
        Edits::once(editing.session, n_!("Make Single"), |document| {
            ops::make_single(document, object)
        });
    }
    rows.height()
}
