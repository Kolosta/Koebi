//! The Object tab of a Properties editor ([`super`]): the active object's Transform and
//! Compositing panels.
//!
//! - **Transform**: its location, rotation and scale with their padlocks, as a Viewport's Item
//!   tab shows them ([`placement`]), in the document's unit; then *Apply Scale*, the operation
//!   of the Apply menu (Ctrl+A) that bakes the selected objects' scales into what they hold.
//! - **Compositing**, its toggles across the panel and its values in the columns: its eye
//!   ([`ops::set_visible`]); its own opacity, which what it draws, clips and masks takes before
//!   its stack blends it ([`ops::set_opacity`]); its blend mode in its stack
//!   ([`ops::set_blend`]), dimmed when it lies in none; for a group, *Clip to First Child*
//!   ([`ops::set_clip_to_first`]). What a link drives is dimmed: what shows is the link's, and a
//!   row below says where it comes from and unlinks it ([`link`]).

use koebi_core::Rect;
use koebi_doc::{NodeId, kinds, ops};
use koebi_geom::Transform;
use koebi_i18n::{n_, tr, trc};
use koebi_ui::{
    BarMapping, Button, Checkbox, Dropdown, MenuItem, MenuState, NumberField, Ui, WidgetId,
};

use crate::editors::blend_modes::{BLEND, BLENDS};
use crate::editors::fields::Edits;
use crate::editors::inputs::link;
use crate::editors::lengths::Lengths;
use crate::editors::panels::group;
use crate::editors::placement::{self, Editing};
use crate::operations::object::origin::APPLY_SCALE;

/// The ids of the Transform panel's parts, under its own; the placement's fields and padlocks
/// take theirs below these ([`placement::show`]).
pub(super) const APPLY: u64 = 30;

/// The ids of the Compositing panel's parts, under its own.
pub(super) mod ids {
    /// The eye's checkbox.
    pub(in super::super) const VISIBLE: u64 = 0;
    /// The opacity's field.
    pub(in super::super) const OPACITY: u64 = 1;
    /// The blend mode's dropdown.
    pub(in super::super) const BLEND: u64 = 2;
    /// The group's *Clip to First Child* checkbox.
    pub(in super::super) const CLIP: u64 = 3;
}

/// The content of the Transform panel in `rect` for `active` (the object and its local
/// transform), editing it through `editing`: its height, and the operation *Apply Scale* asks
/// the window to run.
pub(super) fn transform(
    ui: &mut Ui<'_>,
    (id, rect): (WidgetId, Rect),
    editing: &mut Editing<'_>,
    active: (NodeId, Transform),
) -> (f32, Option<&'static str>) {
    let mut rows = group(ui, rect).decorated();
    let lengths = Lengths::of_document(editing.session.document());
    placement::show(ui, id, &mut rows, editing, active, lengths);
    rows.start_group();
    let at = rows.unlabeled_row();
    let runs = crate::operations::polls(&APPLY_SCALE, editing.session);
    let clicked = Button::new(id.with(APPLY))
        .label(tr("Apply Scale"))
        .enabled(runs)
        .show(ui, at)
        .clicked;
    ui.tooltip(id.with(APPLY), tr(APPLY_SCALE.description), at);
    (rows.height(), clicked.then_some(APPLY_SCALE.id))
}

/// The content of the Compositing panel in `rect` for `object`, its blend menu `blend` opening
/// inside `window`, editing it through `editing`: its height.
pub(super) fn compositing(
    ui: &mut Ui<'_>,
    (id, rect, window): (WidgetId, Rect, Rect),
    editing: &mut Editing<'_>,
    blend: &mut MenuState,
    object: NodeId,
) -> f32 {
    let mut rows = group(ui, rect);
    // Another gesture holds the document: the fields wait for it, and the other controls for
    // any gesture, the editor's own drag included.
    let enabled = editing.session.may_edit(editing.owner);
    let idle = editing.session.owner().is_none();
    let document = editing.session.document();
    let visibility = ops::visibility(document, object);
    let opacity = ops::opacity(document, object);
    let entry = ops::entry_of(document, object);
    let is_group = ops::type_of(document, object) == Some(kinds::group_object::KIND.id);
    let clips = ops::clips_to_first(document, object);
    let inputs = ops::placement_inputs(document, object);
    // The eye.
    if let Some(visibility) = visibility {
        let mut visible = visibility.visible;
        Checkbox::new(id.with(ids::VISIBLE), &mut visible)
            .label(tr("Visible"))
            .enabled(idle && !visibility.linked)
            .show(ui, rows.wide_row());
        if visible != visibility.visible {
            let step = if visible { n_!("Show") } else { n_!("Hide") };
            Edits::once(editing.session, step, |document| {
                ops::set_visible(document, object, visible)
            });
        }
        if let Some(inputs) = inputs.filter(|_| visibility.linked) {
            link::source_row(
                ui,
                &mut rows,
                editing,
                (id.with(ids::VISIBLE), inputs.visible),
            );
        }
    }
    // Its own opacity, on a bar, and its blend mode: values in the columns, between the
    // toggles across the panel.
    rows.start_group();
    if let Some(opacity) = opacity {
        let mut value = opacity.value;
        let at = rows.row(ui, tr("Opacity"));
        let response = NumberField::new(id.with(ids::OPACITY), &mut value)
            .range(0.0, 1.0)
            .bar(BarMapping::Linear)
            .decimals(3)
            .enabled(enabled && !opacity.linked)
            .show(ui, at);
        editing.edits.answer(
            editing.session,
            editing.owner,
            id.with(ids::OPACITY),
            n_!("Opacity"),
            response,
            |document| ops::set_opacity(document, object, value),
        );
        if let Some(inputs) = inputs.filter(|_| opacity.linked) {
            link::source_row(
                ui,
                &mut rows,
                editing,
                (id.with(ids::OPACITY), inputs.opacity),
            );
        }
    }
    // Its blend mode in its stack.
    let current = entry.map(|entry| entry.blend);
    let items = BLENDS
        .map(|(mode, name)| MenuItem::action(trc(BLEND, name)).selected(Some(mode) == current));
    let label = BLENDS
        .iter()
        .find(|choice| Some(choice.0) == current)
        .map_or("", |choice| trc(BLEND, choice.1));
    let at = rows.row(ui, tr("Blend Mode"));
    if let Some(choice) = Dropdown::new(id.with(ids::BLEND), blend, &items)
        .label(label)
        .enabled(idle && entry.is_some())
        .show(ui, at, window)
        && let Some(&(mode, _)) = BLENDS.get(choice.index())
        && Some(mode) != current
    {
        Edits::once(editing.session, n_!("Blend Mode"), |document| {
            ops::set_blend(document, object, mode)
        });
    }
    // A group's first child clipping the others.
    if is_group {
        let mut clip = clips;
        rows.start_group();
        Checkbox::new(id.with(ids::CLIP), &mut clip)
            .label(tr("Clip to First Child"))
            .enabled(idle)
            .show(ui, rows.wide_row());
        if clip != clips {
            Edits::once(editing.session, n_!("Clip to First Child"), |document| {
                ops::set_clip_to_first(document, object, clip)
            });
        }
    }
    rows.height()
}
