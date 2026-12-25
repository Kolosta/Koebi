//! The buttons beside a rail ([`super`]): one adding a paint on top of each path object's, a
//! menu of the paints for the stack, and one removing the chosen paint's place.

use koebi_core::{Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::ops::{self, NewPaint, PaintTargets};
use koebi_i18n::{n_, tr};
use koebi_ui::{Button, MenuItem, MenuState, Placement, Ui, WidgetId};

use super::{Paint, Rail, Rails, choose, ids, place_in};
use crate::editors::fields::Edits;
use crate::editors::placement::Editing;

/// The paints the stack's menu adds, in its order.
const ADDED: [NewPaint; 3] = [NewPaint::Fill, NewPaint::InstancedFill, NewPaint::Stroke];

/// The undo step adding `paint`.
const fn adding(paint: NewPaint) -> &'static str {
    match paint {
        NewPaint::Fill => n_!("Add Fill"),
        NewPaint::InstancedFill => n_!("Add Instanced Fill"),
        NewPaint::Stroke => n_!("Add Stroke"),
    }
}

/// The undo step removing a paint of kind `paint`.
const fn removing(paint: Paint) -> &'static str {
    match paint {
        Paint::Stroke => n_!("Remove Stroke"),
        Paint::Fill | Paint::Pattern | Paint::Instanced => n_!("Remove Fill"),
    }
}

/// The buttons in `column`, beside the rail, `gap` apart: one adding a paint on top of the
/// paints of each of `targets` (a menu of them, inside `window`, for the stack), the lead's
/// chosen once added; then one removing the paints at the place of the lead's paint chosen in
/// `rails`' state of `rail`.
pub(super) fn buttons(
    ui: &mut Ui<'_>,
    (id, column, gap, window): (WidgetId, Rect, f32, Rect),
    editing: &mut Editing<'_>,
    rails: &mut Rails,
    (rail, targets): (Rail, PaintTargets<'_>),
) {
    let object = targets.lead;
    let is_idle = editing.session.owner().is_none();
    let document = editing.session.document();
    let chosen = (rails.state(rail).active().map(NodeId))
        .filter(|paint| ops::paints(document, object).any(|held| held == *paint));
    let side = column.width();
    let square = |index: f32| {
        let top = column.min.y + (side + gap) * index;
        Rect::from_min_max(
            Vec2::new(column.min.x, top),
            Vec2::new(column.max.x, top + side),
        )
    };
    // The tooltips name the paint the buttons add and remove; the stack's, any paint.
    let add = rail.added().map_or(n_!("Add Paint"), adding);
    let remove = match rail.added() {
        Some(NewPaint::Stroke) => n_!("Remove Stroke"),
        Some(NewPaint::Fill | NewPaint::InstancedFill) => n_!("Remove Fill"),
        None => n_!("Remove Paint"),
    };
    // The undo step removing names the paint chosen.
    let removed = chosen
        .and_then(|paint| Paint::of(document, paint))
        .map_or(remove, removing);
    let (adds, removes) = (id.with(ids::ADD), id.with(ids::REMOVE));
    let at = square(0.0);
    let button = Button::new(adds)
        .icon(koebi_icons::interface::PLUS)
        .enabled(is_idle);
    let added = if let Some(paint) = rail.added() {
        button.show(ui, at).clicked.then_some(paint)
    } else {
        button
            .menu(&mut rails.adding, Placement::BELOW)
            .show(ui, at);
        added_from_menu(ui, adds.with(ids::MENU), &mut rails.adding, window)
    };
    ui.tooltip(adds, tr(add), at);
    let at = square(1.0);
    let is_removed = Button::new(removes)
        .icon(koebi_icons::interface::MINUS)
        .enabled(is_idle && chosen.is_some())
        .show(ui, at)
        .clicked;
    ui.tooltip(removes, tr(remove), at);
    if let Some(added) = added {
        let place = Edits::once(editing.session, adding(added), |document| {
            ops::add_paints(document, &targets, added)
        });
        let document = editing.session.document();
        if let Some(paint) = place.and_then(|place| ops::paint_at(document, object, place)) {
            choose(rails.state(rail), Some(paint.0));
        }
    }
    if is_removed && let Some(paint) = chosen {
        Edits::once(editing.session, removed, |document| {
            let place = place_in(document, object, paint)?;
            ops::remove_paints_at(document, &targets, place)
        });
    }
}

/// The menu `id` of `state`, open inside `window`, of the paints the stack adds, each as its
/// rows show it: the one chosen.
fn added_from_menu(
    ui: &mut Ui<'_>,
    id: WidgetId,
    state: &mut MenuState,
    window: Rect,
) -> Option<NewPaint> {
    if !state.is_open() {
        return None;
    }
    let items = ADDED.map(|paint| {
        let (label, icon) = Paint::from(paint).look();
        MenuItem::action(tr(label)).icon(icon)
    });
    let choice = ui.menu(id, state, &items, window)?;
    ADDED.get(choice.index()).copied()
}
