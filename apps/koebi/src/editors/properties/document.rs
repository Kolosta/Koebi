//! The Document tab of a Properties editor ([`super`]): how the document is set up, whatever is
//! active.
//!
//! - **Units**: its *Unit System*, which every field of a length shows and reads lengths in,
//!   and the rulers following the document count in ([`lengths`](crate::editors::lengths)):
//!   metric (millimetres), imperial (inches), typographic (points) or pixels (96 an inch). The
//!   document holds millimetres whatever it is: choosing another moves nothing.
//! - **Color**: its *Color Mode*, RGB for screens or CMYK for print, side by side; for print,
//!   its *Print Technique*: which inks the press lays.
//!
//! Each choice is one undo step ([`ops::set_setup`]) and is saved in the document's file. The
//! labels of both panels share one column, so that their choices line up. A module may pin the
//! unit system or the color mode ([`crate::modules::Capabilities`]): it shows, disabled, and
//! tells why.

use koebi_core::{Rect, Vec2};
use koebi_doc::{ColorMode, PrintTechnique, Setup, UnitSystem, ops};
use koebi_i18n::{n_, nc_, tr, trc};
use koebi_ui::{
    Button, ButtonGroup, Dropdown, GroupCell, MenuItem, MenuState, PropertyGroup, Track, Ui,
    WidgetId,
};

use crate::editors::fields::Edits;
use crate::editors::panels::group;
use crate::editors::placement::Editing;

/// The ids of the tab's parts, under their panel's.
pub(super) mod ids {
    /// The unit system's dropdown, under the Units panel.
    pub(in super::super) const UNITS: u64 = 0;
    /// The color mode's buttons, each under it, under the Color panel.
    pub(in super::super) const COLOR_MODE: u64 = 1;
    /// The print technique's dropdown, under the Color panel.
    pub(in super::super) const PRINT: u64 = 2;
}

/// The labels of the rows, to translate: unit system, color mode, print technique.
const LABELS: [&str; 3] = [
    n_!("Unit System"),
    n_!("Color Mode"),
    n_!("Print Technique"),
];

/// The unit systems, with their names and the unit each counts in.
const UNIT_SYSTEMS: [(UnitSystem, &str); 4] = [
    (UnitSystem::Metric, n_!("Metric (mm)")),
    (UnitSystem::Imperial, n_!("Imperial (in)")),
    (UnitSystem::Typographic, n_!("Typographic (pt)")),
    (UnitSystem::Pixel, n_!("Pixel (px)")),
];

/// The color modes, with their names and what each is for.
const COLOR_MODES: [(ColorMode, &str, &str); 2] = [
    (
        ColorMode::Rgb,
        n_!("RGB"),
        n_!("For screens: colors of red, green and blue light"),
    ),
    (
        ColorMode::Cmyk,
        n_!("CMYK"),
        n_!("For print: colors of cyan, magenta, yellow and black inks"),
    ),
];

/// The print techniques, with their names, to translate in their context ([`PRINT`]): the
/// process inks (cyan, magenta, yellow and black) mixed, spot inks laid as their own.
const PRINT_TECHNIQUES: [(PrintTechnique, &str); 3] = [
    (PrintTechnique::Process, nc_!("print technique", "Process")),
    (
        PrintTechnique::ProcessAndSpot,
        nc_!("print technique", "Process and Spot"),
    ),
    (PrintTechnique::Spot, nc_!("print technique", "Spot")),
];

/// The context of the print techniques' names.
const PRINT: &str = "print technique";

/// What the print technique's dropdown tells, to translate.
const PRINT_TIP: &str =
    n_!("Which inks the press lays: what each color is made of, never where it lies in the stack");

/// What the unit system's dropdown tells when the document's module pins it, to translate.
const UNITS_PINNED: &str = n_!("The document's module keeps its unit system");

/// What the color mode's buttons tell when the document's module pins it, to translate.
const COLOR_MODE_PINNED: &str = n_!("The document's module keeps its color mode");

/// The rows of a panel in `rect`, their labels in the column both panels share.
fn rows<'a>(ui: &mut Ui<'a>, rect: Rect) -> PropertyGroup<'a> {
    let widest = LABELS
        .iter()
        .map(|label| PropertyGroup::label_width(ui, &[tr(label)]))
        .fold(0.0, f32::max);
    group(ui, rect).fit_label(widest)
}

/// Sets the setup `editing`'s document takes from its own by `change`, as one step named
/// `step`.
fn set(editing: &mut Editing<'_>, step: &str, change: impl FnOnce(&mut Setup)) {
    let mut setup = editing.session.document().setup();
    change(&mut setup);
    Edits::once(editing.session, step, |document| {
        ops::set_setup(document, setup)
    });
}

/// The content of the Units panel in `rect`, editing through `editing` unless the unit system
/// `is_pinned`, its dropdown's menu in `menu`, opening inside `window`: its height.
pub(super) fn units(
    ui: &mut Ui<'_>,
    (id, rect, window): (WidgetId, Rect, Rect),
    (editing, is_pinned): (&mut Editing<'_>, bool),
    menu: &mut MenuState,
) -> f32 {
    let mut rows = rows(ui, rect);
    let current = editing.session.document().setup().units;
    let items =
        UNIT_SYSTEMS.map(|(units, name)| MenuItem::action(tr(name)).selected(units == current));
    let label = UNIT_SYSTEMS
        .iter()
        .find(|choice| choice.0 == current)
        .map_or("", |choice| tr(choice.1));
    let at = rows.row(ui, tr(LABELS[0]));
    let idle = editing.session.owner().is_none();
    let key = id.with(ids::UNITS);
    let chosen = Dropdown::new(key, menu, &items)
        .label(label)
        .enabled(idle && !is_pinned)
        .show(ui, at, window);
    if is_pinned {
        ui.tooltip(key, tr(UNITS_PINNED), at);
    }
    if let Some(&(units, _)) = chosen.and_then(|choice| UNIT_SYSTEMS.get(choice.index()))
        && units != current
        && !is_pinned
    {
        set(editing, LABELS[0], |setup| setup.units = units);
    }
    rows.height()
}

/// The content of the Color panel in `rect`, editing through `editing` (the color mode unless
/// it `is_pinned`), the print technique's menu in `menu`, opening inside `window`: its height.
pub(super) fn color(
    ui: &mut Ui<'_>,
    (id, rect, window): (WidgetId, Rect, Rect),
    (editing, is_pinned): (&mut Editing<'_>, bool),
    menu: &mut MenuState,
) -> f32 {
    let mut rows = rows(ui, rect);
    let setup = editing.session.document().setup();
    let idle = editing.session.owner().is_none();
    // The color mode: its two choices side by side, each half of the row.
    let at = rows.row(ui, tr(LABELS[1]));
    let modes = id.with(ids::COLOR_MODE);
    let mut cells: [GroupCell<'_>; 2] = core::array::from_fn(|index| {
        let (mode, name, _) = COLOR_MODES[index];
        GroupCell::new(
            Button::new(modes.with(index as u64))
                .label(tr(name))
                .selected(mode == setup.color_mode)
                .enabled(idle && !is_pinned),
        )
    });
    let clicked = ButtonGroup::horizontal()
        .columns(&[Track::Share(1.0); 2])
        .show(ui, at, &mut cells)
        .clicked;
    let middle = at.center().x;
    let halves = [(at.min.x, middle), (middle, at.max.x)];
    for (index, ((from, to), (_, _, tip))) in halves.into_iter().zip(COLOR_MODES).enumerate() {
        let cell = Rect::from_min_max(Vec2::new(from, at.min.y), Vec2::new(to, at.max.y));
        let tip = if is_pinned { COLOR_MODE_PINNED } else { tip };
        ui.tooltip(modes.with(index as u64), tr(tip), cell);
    }
    if let Some(&(mode, _, _)) = clicked.and_then(|index| COLOR_MODES.get(index))
        && mode != setup.color_mode
        && !is_pinned
    {
        set(editing, LABELS[1], |setup| setup.color_mode = mode);
    }
    // For print, the inks it is printed in.
    if editing.session.document().setup().color_mode == ColorMode::Cmyk {
        let current = setup.print_technique;
        let items = PRINT_TECHNIQUES.map(|(technique, name)| {
            MenuItem::action(trc(PRINT, name)).selected(technique == current)
        });
        let label = PRINT_TECHNIQUES
            .iter()
            .find(|choice| choice.0 == current)
            .map_or("", |choice| trc(PRINT, choice.1));
        let at = rows.row(ui, tr(LABELS[2]));
        let key = id.with(ids::PRINT);
        let chosen = Dropdown::new(key, menu, &items)
            .label(label)
            .enabled(idle)
            .show(ui, at, window);
        ui.tooltip(key, tr(PRINT_TIP), at);
        if let Some(&(technique, _)) =
            chosen.and_then(|choice| PRINT_TECHNIQUES.get(choice.index()))
            && technique != current
        {
            set(editing, LABELS[2], |setup| {
                setup.print_technique = technique;
            });
        }
    } else if menu.is_open() {
        // Its row gone (undone back to RGB): its menu with it, not to open again later.
        menu.close();
    }
    rows.height()
}
