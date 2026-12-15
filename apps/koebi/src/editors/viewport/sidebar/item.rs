//! The Item tab of a Viewport's sidebar: the active object's location, rotation and scale, in
//! fields that edit it, and its dimensions, read-only. Lengths count in the rulers' unit.
//!
//! - **A drag** of a field is a gesture of the sidebar that sets the object's transform, which
//!   every viewport shows at once, kept as one undo step; a typed value, a step or a notch of
//!   the wheel is one undo step of its own ([`fields`](super::fields)).
//! - **While another gesture runs** (a curve the pen draws, a transform), the fields are dimmed:
//!   they wait for it.
//! - **A padlock** beside the location, the rotation and the scale locks that part of the
//!   object's placement ([`Locks`], one undo step): G, R, S and the snap pie leave it as it is
//!   ([`crate::transform`]), and its fields turn read-only. Blender's locks hold its transforms
//!   only; here a lock holds the value by hand too, as Carto's padlocks did and as the locks a
//!   module forces will (ADR 0033).
//! - **The dimensions** are what the object draws along its own axes, without its strokes'
//!   widths, at its world scale ([`selection::dimensions`]), worked out again only when the
//!   document or the pages change.

use koebi_core::Rect;
use koebi_core::expr::DEGREE;
use koebi_doc::transforms::{self, Locks};
use koebi_doc::{NodeId, ops};
use koebi_geom::{Transform, Vector};
use koebi_i18n::{n_, tr};
use koebi_icons::actions::{LOCK, LOCK_OPEN};
use koebi_ui::{Button, NumberField, PropertyGroup, Ui, WidgetId};

use super::super::Shown;
use super::super::rulers::Scale;
use super::fields::Edits;
use crate::selection;

/// The fields that edit, in order: location x and y, rotation, scale x and y.
const EDITED: usize = 5;

/// The undo step of each field that edits.
const STEPS: [&str; EDITED] = [
    n_!("Move"),
    n_!("Move"),
    n_!("Rotate"),
    n_!("Scale"),
    n_!("Scale"),
];

/// The group of each field that edits: location, rotation, scale.
const GROUPS: [usize; EDITED] = [0, 0, 1, 2, 2];

/// The padlock of a group: the part of the placement it locks, and its undo step when it locks
/// and when it unlocks, which is also its hint.
struct Padlock {
    part: fn(&mut Locks) -> &mut bool,
    lock: &'static str,
    unlock: &'static str,
}

/// The padlocks of the groups: location, rotation, scale.
const PADLOCKS: [Padlock; 3] = [
    Padlock {
        part: |locks| &mut locks.location,
        lock: n_!("Lock Location"),
        unlock: n_!("Unlock Location"),
    },
    Padlock {
        part: |locks| &mut locks.rotation,
        lock: n_!("Lock Rotation"),
        unlock: n_!("Unlock Rotation"),
    },
    Padlock {
        part: |locks| &mut locks.scale,
        lock: n_!("Lock Scale"),
        unlock: n_!("Unlock Scale"),
    },
];

/// What the Item tab remembers between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Item {
    /// The dimensions worked out last, and what from.
    measured: Option<Measured>,
}

/// An object's dimensions, and the document and pages they were worked out from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Measured {
    object: NodeId,
    revision: u64,
    pages: u64,
    dimensions: Option<Vector>,
}

impl Item {
    /// Shows the tab in `rect`, editing the active object of `shown`'s session through `edits`.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        scale: Scale,
        shown: &mut Shown<'_>,
        edits: &mut Edits,
    ) {
        let owner = super::owner(shown.editor);
        let document = shown.session.document();
        let active = shown.session.selection().active().and_then(|object| {
            transforms::local(document.graph(), object).map(|local| (object, local))
        });
        let Some((object, local)) = active else {
            let style = ui.styles();
            let (font, color) = (style.text.label.clone(), style.text.secondary);
            ui.paragraph(tr("No active object"), rect, &font, color);
            return;
        };
        let dimensions = self.dimensions(shown, object);
        let locks = transforms::locks(document.graph(), object);
        // Another gesture holds the document: the fields wait for it, and the padlocks for any
        // gesture, the sidebar's own drag included.
        let enabled = shown.session.may_edit(owner);
        let idle = shown.session.owner().is_none();
        let length = scale.per_unit;
        let mut values = [
            local.location.x / length,
            local.location.y / length,
            local.rotation.to_degrees(),
            local.scale.x,
            local.scale.y,
        ];
        // A locked group's labels are dimmed like its fields.
        let locked = [locks.location, locks.rotation, locks.scale];
        let mut group = PropertyGroup::new(ui, rect).decorated();
        group.set_enabled(!locked[0]);
        let [x, y] = group.vector(ui, tr("Location"), ["X", "Y"]);
        group.set_enabled(!locked[1]);
        let rotation = group.row(ui, tr("Rotation"));
        group.set_enabled(!locked[2]);
        let [width, height] = group.vector(ui, tr("Scale"), ["X", "Y"]);
        let rows = [x, y, rotation, width, height];
        // Each padlock across its group's rows: a click locks or unlocks, as one undo step.
        let groups = [x.union(&y), rotation, width.union(&height)];
        for (index, (rows, padlock)) in groups.into_iter().zip(&PADLOCKS).enumerate() {
            let (key, rect) = (id.with(20 + index as u64), group.decorator(rows));
            let mut edited = locks;
            let was = locked[index];
            Button::new(key)
                .icon(if was { LOCK } else { LOCK_OPEN })
                .toggle((padlock.part)(&mut edited))
                .enabled(idle)
                .show(ui, rect);
            let step = if was { padlock.unlock } else { padlock.lock };
            ui.tooltip(key, tr(step), rect);
            if edited != locks {
                Edits::once(shown.session, step, |document| {
                    ops::set_locks(document, object, edited)
                });
            }
        }
        let decimals = scale.field_decimals();
        for (index, (value, rect)) in values.iter_mut().zip(rows).enumerate() {
            let free = !locked[GROUPS[index]];
            let field = NumberField::new(id.with(index as u64), value).enabled(enabled && free);
            let field = match index {
                0 | 1 => field.unit(scale.unit).decimals(decimals),
                2 => field.unit(&DEGREE).decimals(2),
                _ => field.decimals(3),
            };
            let response = field.show(ui, rect);
            let edited = with(local, index, *value, length);
            let key = id.with(index as u64);
            edits.answer(
                shown.session,
                owner,
                key,
                STEPS[index],
                response,
                |document| ops::set_transform(document, object, edited),
            );
        }
        // The dimensions follow the transform; they are not edited.
        group.set_enabled(false);
        let rows = group.vector(ui, tr("Dimensions"), ["X", "Y"]);
        let size = dimensions.unwrap_or(Vector::ZERO);
        for (index, (mut value, rect)) in [size.x / length, size.y / length]
            .into_iter()
            .zip(rows)
            .enumerate()
        {
            NumberField::new(id.with((EDITED + index) as u64), &mut value)
                .unit(scale.unit)
                .decimals(decimals)
                .enabled(false)
                .show(ui, rect);
        }
    }

    /// The dimensions of `object`, worked out again when the document or the pages changed.
    fn dimensions(&mut self, shown: &Shown<'_>, object: NodeId) -> Option<Vector> {
        let document = shown.session.document();
        let pages = shown
            .pages
            .iter()
            .fold(0_u64, |key, page| key.rotate_left(7) ^ page.revision());
        let revision = document.revision();
        match self.measured {
            Some(measured)
                if measured.object == object
                    && measured.revision == revision
                    && measured.pages == pages =>
            {
                measured.dimensions
            }
            _ => {
                let dimensions = selection::dimensions(document, shown.pages, object);
                self.measured = Some(Measured {
                    object,
                    revision,
                    pages,
                    dimensions,
                });
                dimensions
            }
        }
    }
}

/// `local` with the component `index` of the fields set to `value`: lengths in units of
/// `length` document units, the rotation in degrees.
fn with(local: Transform, index: usize, value: f64, length: f64) -> Transform {
    let mut edited = local;
    match index {
        0 => edited.location.x = value * length,
        1 => edited.location.y = value * length,
        2 => edited.rotation = value.to_radians(),
        3 => edited.scale.x = value,
        _ => edited.scale.y = value,
    }
    edited
}
