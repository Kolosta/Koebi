//! The header's Overlays control: what the viewport shows besides the document.
//!
//! A dropdown of options in sections: *Guides* (the grid, a ruler on each side, their unit),
//! *Objects* (the selection's origins and relationship lines) and *2D Cursor* (shown or not,
//! back to the origin, onto the selection).

use koebi_core::Rect;
use koebi_geom::Point;
use koebi_i18n::tr;
use koebi_icons::{interface, pivot, tools, view as icons};
use koebi_ui::{Dropdown, MenuItem, MenuState, Ui, WidgetId};

use super::super::View;
use super::super::rulers::Units;
use super::super::snap_pie::{self, Around, Snap};
use crate::document::DocumentState;

/// Items of the menu that do something, by their index.
mod item {
    pub(super) const GRID: usize = 1;
    /// The four rulers: top, left, bottom, right.
    pub(super) const RULERS: usize = 2;
    pub(super) const UNIT: usize = 6;
    pub(super) const ORIGINS: usize = 9;
    pub(super) const RELATIONS: usize = 10;
    pub(super) const CURSOR: usize = 13;
    pub(super) const RESET_CURSOR: usize = 14;
    pub(super) const CURSOR_TO_SELECTION: usize = 15;
}

/// The control, opening `items` with the menu `state`.
fn dropdown<'a>(id: WidgetId, state: &'a mut MenuState, items: &'a [MenuItem<'a>]) -> Dropdown<'a> {
    Dropdown::new(id, state, items).icon(icons::BACKGROUND_DOT_SMALL)
}

/// How wide the control is.
pub(super) fn width(ui: &mut Ui<'_>) -> f32 {
    let mut state = MenuState::new();
    dropdown(WidgetId::new("overlays-measure"), &mut state, &[])
        .size(ui)
        .x
}

/// Shows the control at `rect` and its menu while open, inside `window`; applies what is chosen
/// to `view` and to the cursor of `document`.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    rect: Rect,
    document: &mut DocumentState,
    window: Rect,
) {
    let units = Units::ALL.map(|units| {
        MenuItem::action(units.label())
            .tooltip(units.name())
            .radio(units == view.units)
    });
    // What the cursor can go to: selected collections lie nowhere.
    let selection = document.session_mut().selection();
    let selected = !(selection.objects().is_empty()
        && selection.elements().is_empty()
        && selection.marks().is_empty());
    let [top, left, bottom, right] = view.rulers;
    let items = [
        MenuItem::Title(tr("Guides")),
        MenuItem::action(tr("Grid"))
            .icon(icons::GRID_ON)
            .tooltip(tr("Shows a grid of dots behind the pages."))
            .checked(view.overlays.grid),
        MenuItem::action(tr("Top Ruler"))
            .icon(icons::RULER_TOP)
            .tooltip(tr("Shows a ruler along the top of the view."))
            .checked(top),
        MenuItem::action(tr("Left Ruler"))
            .icon(icons::RULER_LEFT)
            .tooltip(tr("Shows a ruler along the left of the view."))
            .checked(left),
        MenuItem::action(tr("Bottom Ruler"))
            .icon(icons::RULER_BOTTOM)
            .tooltip(tr("Shows a ruler along the bottom of the view."))
            .checked(bottom),
        MenuItem::action(tr("Right Ruler"))
            .icon(icons::RULER_RIGHT)
            .tooltip(tr("Shows a ruler along the right of the view."))
            .checked(right),
        MenuItem::submenu(tr("Ruler Unit"), &units).icon(icons::RULER),
        MenuItem::Separator,
        MenuItem::Title(tr("Objects")),
        MenuItem::action(tr("Origins"))
            .icon(pivot::INDIVIDUAL_ORIGINS)
            .tooltip(tr("Shows the origin of each selected object."))
            .checked(view.overlays.origins),
        MenuItem::action(tr("Relationship Lines"))
            .icon(icons::RELATIONSHIP_LINES)
            .tooltip(tr(
                "Shows a dashed line from each selected object to its parent.",
            ))
            .checked(view.overlays.relations),
        MenuItem::Separator,
        MenuItem::Title(tr("2D Cursor")),
        MenuItem::action(tr("Show 2D Cursor"))
            .icon(tools::CURSOR_2D)
            .tooltip(tr("Shows the 2D cursor in the view."))
            .checked(view.overlays.cursor),
        MenuItem::action(tr("Reset to Origin"))
            .icon(interface::RESET)
            .tooltip(tr(snap_pie::CURSOR_TO_WORLD_ORIGIN.description)),
        MenuItem::action(tr("Move to Selection"))
            .icon(pivot::BOUNDING_BOX_CENTER)
            .tooltip(if selected {
                tr(snap_pie::CURSOR_TO_SELECTED.description)
            } else {
                tr("Select an object, a point or a mark to move the 2D cursor to it.")
            })
            .enabled(selected),
    ];
    let choice = dropdown(id, &mut view.header.overlays, &items).show(ui, rect, window);
    ui.tooltip(id, tr("Overlays"), rect);
    let Some(choice) = choice else {
        return;
    };
    match choice.path() {
        [item::GRID] => view.overlays.grid = !view.overlays.grid,
        [item::ORIGINS] => view.overlays.origins = !view.overlays.origins,
        [item::RELATIONS] => view.overlays.relations = !view.overlays.relations,
        [index] if (item::RULERS..item::UNIT).contains(index) => {
            let ruler = &mut view.rulers[index - item::RULERS];
            *ruler = !*ruler;
        }
        [item::UNIT, unit] => {
            if let Some(units) = Units::ALL.get(*unit) {
                view.units = *units;
            }
        }
        [item::CURSOR] => view.overlays.cursor = !view.overlays.cursor,
        [item::RESET_CURSOR] => {
            let around = around(document);
            Snap::CursorToWorldOrigin.run(document.session_mut(), around);
        }
        [item::CURSOR_TO_SELECTION] => {
            let around = around(document);
            Snap::CursorToSelected.run(document.session_mut(), around);
        }
        _ => {}
    }
}

/// What moving the cursor to the selection reads: the selection's bounds and the page.
fn around(document: &mut DocumentState) -> Around {
    let page = document.page().map_or(Point::ORIGIN, |page| page.min);
    let (session, pages, _) = document.editing();
    Around {
        grid: session.context().snapping.move_increment,
        bounds: crate::selection::selected_bounds(session.document(), pages)
            .map(|bounds| bounds.min.midpoint(bounds.max)),
        page,
    }
}
