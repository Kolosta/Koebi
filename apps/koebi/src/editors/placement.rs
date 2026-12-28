//! The fields of an object's placement, shared by a Viewport's Item tab and a Properties
//! editor's Object tab: its location, rotation and scale, each part with a padlock.
//!
//! - **A drag** of a field is a gesture of the editor that sets the object's transform, which
//!   every viewport shows at once, kept as one undo step; a typed value, a step or a notch of
//!   the wheel is one undo step of its own ([`fields`](super::fields)).
//! - **While another gesture runs** (a curve the pen draws, a transform), the fields are dimmed:
//!   they wait for it.
//! - **A padlock** beside the location, the rotation and the scale locks that part of the
//!   object's placement ([`Locks`], one undo step): G, R, S and the snap pie leave it as it is
//!   ([`crate::transform`]), and its fields turn read-only: a lock holds the value against
//!   transforms and by hand, as the locks a module forces will (ADR 0033).
//! - **A part a link drives** shows the value the link gives, as evaluation draws it, and is
//!   held as a locked part is ([`transforms::driven`]); its padlock stays the user's. A row
//!   below its fields says where the value comes from and unlinks it ([`link`]).
//! - **A space a link gives** (a parent, or any transform linked into the object's Parent input)
//!   shows on a *Parent* row above the fields, which apply in it ([`link::parent_row`]).

use koebi_core::expr::DEGREE;
use koebi_doc::session::Owner;
use koebi_doc::transforms::{self, Locks};
use koebi_doc::{NodeId, Session, ops};
use koebi_geom::Transform;
use koebi_i18n::{n_, tr};
use koebi_icons::actions::{LOCK, LOCK_OPEN};
use koebi_ui::{Button, NumberField, PropertyGroup, Ui, WidgetId};

use super::fields::Edits;
use super::inputs::link;
use super::lengths::Lengths;

/// The fields that edit, in order: location x and y, rotation, scale x and y. Their ids are
/// `0` to `4` under the placement's.
pub(crate) const FIELDS: usize = 5;

/// The id of the first padlock under the placement's; the rotation's and the scale's follow.
const PADLOCK: u64 = 20;

/// The key of the row of the object's space, when a link gives it.
pub(crate) const PARENT_ROW: u64 = 25;

/// The undo step of each field.
const STEPS: [&str; FIELDS] = [
    n_!("Move"),
    n_!("Move"),
    n_!("Rotate"),
    n_!("Scale"),
    n_!("Scale"),
];

/// The part of each field: location, rotation, scale.
const PARTS: [usize; FIELDS] = [0, 0, 1, 2, 2];

/// The first field of each part: the row of where a link drives the part from is under its id.
const FIRST_FIELDS: [u64; 3] = [0, 2, 3];

/// The padlock of a part: what it locks, and its undo step when it locks and when it unlocks,
/// which is also its hint.
struct Padlock {
    part: fn(&mut Locks) -> &mut bool,
    lock: &'static str,
    unlock: &'static str,
}

/// The padlocks of the parts: location, rotation, scale.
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

/// What edits the document for the fields: the session, the editor's owner of its gestures,
/// and the field holding a gesture open.
pub(crate) struct Editing<'a> {
    /// The session of the document shown.
    pub(crate) session: &'a mut Session,
    /// The owner of the editor's gestures.
    pub(crate) owner: Owner,
    /// The editor's field edits.
    pub(crate) edits: &'a mut Edits,
}

/// Shows the placement of `object`, whose local transform is `local`, in the rows of `group`
/// (decorated, for the padlocks), its lengths counted in `lengths`, editing it through
/// `editing`. The fields' ids are `0` to `4` under `id`, the padlocks' `20` to `22`, the row of
/// its space `25`.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    group: &mut PropertyGroup<'_>,
    editing: &mut Editing<'_>,
    (object, local): (NodeId, Transform),
    lengths: Lengths,
) {
    let graph = editing.session.document().graph();
    let locks = transforms::locks(graph, object);
    // A part a link drives shows the link's value, left as it is like a locked part.
    let driven = transforms::driven(graph, object);
    let inputs = ops::placement_inputs(editing.session.document(), object);
    // Another gesture holds the document: the fields wait for it, and the padlocks for any
    // gesture, the editor's own drag included.
    let enabled = editing.session.may_edit(editing.owner);
    let idle = editing.session.owner().is_none();
    let length = lengths.per_unit;
    let mut values = [
        local.location.x / length,
        local.location.y / length,
        local.rotation.to_degrees(),
        local.scale.x,
        local.scale.y,
    ];
    // A locked part's labels are dimmed like its fields, and a driven part's.
    let locked = [locks.location, locks.rotation, locks.scale];
    let held = locks.union(driven);
    let held = [held.location, held.rotation, held.scale];
    // The space they apply in, when a link gives it (#515): in equal spaces, with equal parent
    // inverses, two objects differ by their own placements.
    group.set_enabled(true);
    let space = inputs.map(|inputs| inputs.parent);
    link::parent_row(ui, group, editing, (id.with(PARENT_ROW), object, space));
    // Each part's rows, then the row of where a link drives it from.
    let mut source = |ui: &mut Ui<'_>, group: &mut PropertyGroup<'_>, part: usize| {
        group.set_enabled(true);
        let input = inputs.map(|inputs| [inputs.location, inputs.rotation, inputs.scale][part]);
        if let Some(input) =
            input.filter(|_| [driven.location, driven.rotation, driven.scale][part])
        {
            let first = id.with(FIRST_FIELDS[part]);
            link::source_row(ui, group, editing, (first, input));
        }
    };
    group.set_enabled(!held[0]);
    let [x, y] = group.vector(ui, tr("Location"), ["X", "Y"]);
    source(ui, group, 0);
    group.set_enabled(!held[1]);
    let rotation = group.row(ui, tr("Rotation"));
    source(ui, group, 1);
    group.set_enabled(!held[2]);
    let [width, height] = group.vector(ui, tr("Scale"), ["X", "Y"]);
    source(ui, group, 2);
    let rows = [x, y, rotation, width, height];
    // Each padlock across its part's rows: a click locks or unlocks, as one undo step.
    let parts = [x.union(&y), rotation, width.union(&height)];
    for (index, (rows, padlock)) in parts.into_iter().zip(&PADLOCKS).enumerate() {
        let (key, rect) = (id.with(PADLOCK + index as u64), group.decorator(rows));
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
            Edits::once(editing.session, step, |document| {
                ops::set_locks(document, object, edited)
            });
        }
    }
    for (index, (value, rect)) in values.iter_mut().zip(rows).enumerate() {
        let free = !held[PARTS[index]];
        let field = NumberField::new(id.with(index as u64), value).enabled(enabled && free);
        let field = match index {
            0 | 1 => field.unit(lengths.unit).decimals(lengths.decimals),
            2 => field.unit(&DEGREE).decimals(2),
            _ => field.decimals(3),
        };
        let response = field.show(ui, rect);
        let edited = with(local, index, *value, length);
        editing.edits.answer(
            editing.session,
            editing.owner,
            id.with(index as u64),
            STEPS[index],
            response,
            |document| ops::set_transform(document, object, edited),
        );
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
