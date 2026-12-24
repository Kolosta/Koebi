//! The header's snapping control: the magnet, fused to a dropdown of the snapping settings.
//!
//! - **The magnet** turns snapping on and off (Ctrl inverts it while a gesture runs).
//! - **The dropdown** shows the icon of the first target and opens the settings: *Snap To*
//!   (increments, the grid, vertices, edges, faces, edge centers, each a toggle), *Snap Base*
//!   (the point of the selection that lands), *Affect* (which transforms snap), and the
//!   increments of moves and turns with their precision under Shift.

use koebi_core::expr::DEGREE;
use koebi_core::{Rect, Vec2};
use koebi_doc::session::{SnapAffect, SnapBase, SnapTargets, Snapping};
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;
use koebi_ui::{
    Align, Button, ButtonGroup, GroupCell, MenuState, NumberField, Placement, Track, Ui, WidgetId,
};

use crate::editors::lengths::Lengths;

/// The targets, in the order the settings list them.
const TARGETS: [(SnapTargets, &str, IconId); 6] = [
    (
        SnapTargets::INCREMENT,
        n_!("Increment"),
        koebi_icons::snap::INCREMENT,
    ),
    (SnapTargets::GRID, n_!("Grid"), koebi_icons::snap::GRID),
    (
        SnapTargets::VERTEX,
        n_!("Vertex"),
        koebi_icons::snap::VERTEX,
    ),
    (SnapTargets::EDGE, n_!("Edge"), koebi_icons::snap::EDGE),
    (SnapTargets::FACE, n_!("Face"), koebi_icons::snap::FACE),
    (
        SnapTargets::EDGE_CENTER,
        n_!("Edge Center"),
        koebi_icons::snap::EDGE_CENTER,
    ),
];

/// The bases.
const BASES: [(SnapBase, &str); 4] = [
    (SnapBase::Closest, n_!("Closest")),
    (SnapBase::Pivot, n_!("Pivot")),
    (SnapBase::Median, n_!("Median")),
    (SnapBase::Active, n_!("Active")),
];

/// The transforms snapping affects.
const AFFECTED: [(SnapAffect, &str); 3] = [
    (SnapAffect::MOVE, n_!("Move")),
    (SnapAffect::ROTATE, n_!("Rotate")),
    (SnapAffect::SCALE, n_!("Scale")),
];

/// The icon of the first target of `targets`.
fn icon(targets: SnapTargets) -> IconId {
    TARGETS
        .iter()
        .find(|(target, ..)| targets.contains(*target))
        .map_or(koebi_icons::snap::INCREMENT, |(_, _, icon)| *icon)
}

/// The magnet and the dropdown, as cells of a group.
fn cells<'a>(
    id: WidgetId,
    enabled: &'a mut bool,
    targets: SnapTargets,
    menu: &'a mut MenuState,
) -> [GroupCell<'a>; 2] {
    [
        GroupCell::new(
            Button::new(id.with(1))
                .icon(koebi_icons::snap::MAGNET)
                .toggle(enabled),
        ),
        GroupCell::new(
            Button::new(id.with(2))
                .dropdown_look()
                .icon(icon(targets))
                .trailing_icon(koebi_icons::interface::CHEVRON_DOWN)
                .menu(menu, Placement::BELOW),
        ),
    ]
}

/// How wide the control is, showing `snapping`.
pub(super) fn width(ui: &mut Ui<'_>, snapping: &Snapping) -> f32 {
    let (mut enabled, mut menu) = (snapping.enabled, MenuState::new());
    let cells = cells(
        WidgetId::new("snapping-measure"),
        &mut enabled,
        snapping.targets,
        &mut menu,
    );
    ButtonGroup::horizontal().size(ui, &cells).x
}

/// Shows the control at `rect` and its settings while open, inside `window`; edits
/// `snapping`. Returns the settings' content while open.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    menu: &mut MenuState,
    (rect, window): (Rect, Rect),
    snapping: &mut Snapping,
    lengths: Lengths,
) -> Option<Rect> {
    let targets = snapping.targets;
    let mut cells = cells(id, &mut snapping.enabled, targets, menu);
    let response = ButtonGroup::horizontal().show(ui, rect, &mut cells);
    let magnet = Rect::from_min_max(rect.min, Vec2::new(rect.min.x + rect.height(), rect.max.y));
    if response.hovered == Some(0) {
        ui.tooltip(id.with(1), tr("Snap"), magnet);
    } else {
        ui.tooltip(id.with(2), tr("Snapping"), rect);
    }
    if !menu.is_open() {
        return None;
    }
    let (row, gap) = (
        ui.styles().button.height,
        ui.styles().property_group.row_gap,
    );
    let width = settings_width(ui);
    // Five titles, six targets, the base, the affected transforms, two rows of fields.
    let rows = 15.0;
    let size = Vec2::new(width, rows * row + (rows - 1.0) * gap);
    let mut content = None;
    ui.popup(id.with(3), menu, size, window, |ui, inside| {
        content = Some(inside);
        settings(ui, id, inside, (row, gap), (snapping, lengths));
    });
    content.filter(|_| menu.is_open())
}

/// How wide the settings are: as their widest row asks.
fn settings_width(ui: &mut Ui<'_>) -> f32 {
    let bases =
        BASES.map(|(_, label)| GroupCell::new(Button::new(WidgetId::new("base")).label(tr(label))));
    let affected = AFFECTED
        .map(|(_, label)| GroupCell::new(Button::new(WidgetId::new("affect")).label(tr(label))));
    // Two fields a row: each its name, a value of thousands of the document's unit, its
    // padding and step buttons.
    let font = ui.styles().text.label.clone();
    let number = ui.styles().number_field;
    let field = ui.text_width(tr("Rotate"), &font)
        + ui.text_width("00000.00 mm", &font)
        + 2.0 * (number.padding + number.step_width);
    let fields = 2.0 * field + ui.styles().property_group.row_gap;
    let group = ButtonGroup::horizontal();
    let targets = TARGETS
        .iter()
        .map(|(_, label, icon)| {
            Button::new(WidgetId::new("target"))
                .leading_icon(*icon)
                .label(tr(label))
                .size(ui)
                .x
        })
        .fold(0.0, f32::max);
    group
        .size(ui, &bases)
        .x
        .max(group.size(ui, &affected).x)
        .max(targets)
        .max(fields)
}

/// The settings, in `inside`, rows `row` high and `gap` apart, their distances counted in
/// `lengths`.
fn settings(
    ui: &mut Ui<'_>,
    id: WidgetId,
    inside: Rect,
    (row, gap): (f32, f32),
    (snapping, lengths): (&mut Snapping, Lengths),
) {
    let mut y = inside.min.y;
    let mut next = || {
        let line = Rect::from_min_max(Vec2::new(inside.min.x, y), Vec2::new(inside.max.x, y + row));
        y += row + gap;
        line
    };
    let title = |ui: &mut Ui<'_>, text: &str, at: Rect| {
        let (font, color) = (
            ui.styles().text.detail.clone(),
            ui.styles().menu.title_color,
        );
        ui.label(text, at, &font, color, Align::Start);
    };
    title(ui, tr("Snap To"), next());
    for (index, (target, label, icon)) in TARGETS.iter().enumerate() {
        let on = snapping.targets.contains(*target);
        let clicked = Button::new(id.with(10 + index as u64))
            .leading_icon(*icon)
            .label(tr(label))
            .align(Align::Start)
            .selected(on)
            .show(ui, next())
            .clicked;
        if clicked {
            snapping.targets = snapping.targets.with(*target, !on);
        }
    }
    title(ui, tr("Snap Base"), next());
    let mut bases: [GroupCell<'_>; 4] = core::array::from_fn(|index| {
        let (base, label) = BASES[index];
        GroupCell::new(
            Button::new(id.with(20 + index as u64))
                .label(tr(label))
                .selected(snapping.base == base),
        )
    });
    let shares = [Track::Share(1.0); 4];
    if let Some(index) = ButtonGroup::horizontal()
        .columns(&shares)
        .show(ui, next(), &mut bases)
        .clicked
    {
        snapping.base = BASES[index].0;
    }
    title(ui, tr("Affect"), next());
    let mut affected: [GroupCell<'_>; 3] = core::array::from_fn(|index| {
        let (affect, label) = AFFECTED[index];
        GroupCell::new(
            Button::new(id.with(30 + index as u64))
                .label(tr(label))
                .selected(snapping.affect.contains(affect)),
        )
    });
    if let Some(index) = ButtonGroup::horizontal()
        .columns(&shares[..3])
        .show(ui, next(), &mut affected)
        .clicked
    {
        let affect = AFFECTED[index].0;
        snapping.affect = snapping
            .affect
            .with(affect, !snapping.affect.contains(affect));
    }
    let fields = |ui: &mut Ui<'_>, at: Rect, key: u64, (moves, turns): (&mut f64, &mut f64)| {
        let middle = at.center().x;
        let half = gap * 0.5;
        let left = Rect::from_min_max(at.min, Vec2::new(middle - half, at.max.y));
        let right = Rect::from_min_max(Vec2::new(middle + half, at.min.y), at.max);
        let mut shown = lengths.shown(*moves);
        let field = NumberField::new(id.with(key), &mut shown)
            .range(lengths.shown(0.001), lengths.shown(100_000.0))
            .label(tr("Move"));
        if lengths.field(field).show(ui, left).changed {
            *moves = lengths.stored(shown);
        }
        NumberField::new(id.with(key + 1), turns)
            .range(0.001, 360.0)
            .unit(&DEGREE)
            .decimals(1)
            .label(tr("Rotate"))
            .show(ui, right);
    };
    title(ui, tr("Increments"), next());
    let at = next();
    fields(
        ui,
        at,
        40,
        (&mut snapping.move_increment, &mut snapping.rotate_increment),
    );
    title(ui, tr("Precision (Shift)"), next());
    let at = next();
    fields(
        ui,
        at,
        42,
        (&mut snapping.move_precision, &mut snapping.rotate_precision),
    );
}
