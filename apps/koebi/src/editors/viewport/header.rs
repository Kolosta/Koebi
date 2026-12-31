//! The Viewport's header: what its top bar holds after the editor type ([ADR 0032]).
//!
//! - **The mode** (a dropdown): Object, Edit (when a path is selected) and Line Mark, each
//!   explained in a tooltip. In Edit mode, **the element modes** follow: points, segments or
//!   faces (1, 2, 3), three fused buttons, the current one pressed. In Line Mark mode, **the
//!   shape** of the marks a click places follows (a dropdown of icons, or an empty mark), and
//!   **Subtract**, on when their objects erase the stroke rather than add to it.
//! - **Fill and stroke chips** ([`paint`], in Object and Edit modes): the active path object's
//!   style, or the one new objects take; each opens a picker.
//! - **Transform Orientation and Pivot Point** (dropdowns of icons, each choice explained in a
//!   tooltip), and **snapping** ([`snapping`]): the magnet fused to a dropdown of its settings.
//!   They lie in the middle of the bar when it has room, after the chips otherwise.
//! - **Overlays** (at the right end): the grid, the selection's origins and relationship lines,
//!   each ruler and their unit, and the 2D cursor: shown or not, back to the origin, onto the
//!   selection.
//!
//! Choosing changes the session's edit context, which every viewport shares, or this
//! viewport's overlays; the chips' changes to the selection are undo steps.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

mod line_mark;
mod paint;
mod snapping;
#[cfg(test)]
mod tests;

use koebi_core::{Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::{Orientation, Owner, Pivot};
use koebi_doc::{Mode, Session};
use koebi_geom::Point;
use koebi_i18n::{n_, tr};
use koebi_icons::IconId;
use koebi_tokens::component;
use koebi_ui::{
    BarLayout, Button, ButtonGroup, Dropdown, GroupCell, MenuItem, MenuState, Placement, Ui,
    WidgetId,
};
use koebi_workspace::EditorId;

use super::View;
use super::rulers::Units;
use super::snap_pie::{Around, Snap};
use crate::document::DocumentState;
use crate::editors::lengths::Lengths;
use crate::modules::Capabilities;
use crate::operations::edit::element_mode;
pub(super) use paint::Chip;
use paint::{ChipStyle, Paint};

/// A choice of a header's dropdown: its value, its name, its icon and what it does.
#[derive(Clone, Copy, Debug)]
struct Choice<T> {
    value: T,
    label: &'static str,
    icon: IconId,
    tooltip: &'static str,
}

impl<T: Copy + PartialEq> Choice<T> {
    /// Its item in a dropdown whose value is `current`.
    fn item(&self, current: T) -> MenuItem<'static> {
        MenuItem::action(tr(self.label))
            .icon(self.icon)
            .tooltip(tr(self.tooltip))
            .selected(self.value == current)
    }
}

/// The choice of `table` holding `value` (the first when none does).
fn chosen<T: Copy + PartialEq>(table: &[Choice<T>], value: T) -> &Choice<T> {
    table
        .iter()
        .find(|choice| choice.value == value)
        .unwrap_or(&table[0])
}

/// The modes, as the mode dropdown lists them.
const MODES: [Choice<Mode>; 3] = [
    Choice {
        value: Mode::Object,
        label: n_!("Object Mode"),
        icon: koebi_icons::modes::OBJECT,
        tooltip: n_!("Selects, transforms and adds objects."),
    },
    Choice {
        value: Mode::Edit,
        label: n_!("Edit Mode"),
        icon: koebi_icons::modes::EDIT,
        tooltip: n_!("Edits the points and handles of the selected paths."),
    },
    Choice {
        value: Mode::LineMark,
        label: n_!("Line Mark Mode"),
        icon: koebi_icons::modes::LINE_MARK,
        tooltip: n_!("Places and edits marks along stroked lines."),
    },
];

/// The transform orientations.
const ORIENTATIONS: [Choice<Orientation>; 5] = [
    Choice {
        value: Orientation::Global,
        label: n_!("Global"),
        icon: koebi_icons::orientation::GLOBAL,
        tooltip: n_!("Transforms along the document's axes."),
    },
    Choice {
        value: Orientation::Local,
        label: n_!("Local"),
        icon: koebi_icons::orientation::LOCAL,
        tooltip: n_!("Transforms along the active object's own axes."),
    },
    Choice {
        value: Orientation::View,
        label: n_!("View"),
        icon: koebi_icons::orientation::VIEW,
        tooltip: n_!("Transforms along the view's axes."),
    },
    Choice {
        value: Orientation::Cursor,
        label: n_!("Cursor"),
        icon: koebi_icons::tools::CURSOR_2D,
        tooltip: n_!("Transforms along the 2D cursor's axes."),
    },
    Choice {
        value: Orientation::Parent,
        label: n_!("Parent"),
        icon: koebi_icons::orientation::PARENT,
        tooltip: n_!("Transforms along the axes of the active object's parent."),
    },
];

/// The pivot points.
const PIVOTS: [Choice<Pivot>; 5] = [
    Choice {
        value: Pivot::BoundingBoxCenter,
        label: n_!("Bounding Box Center"),
        icon: koebi_icons::pivot::BOUNDING_BOX_CENTER,
        tooltip: n_!("Turns and scales about the center of the selection's bounds."),
    },
    Choice {
        value: Pivot::Cursor,
        label: n_!("2D Cursor"),
        icon: koebi_icons::tools::CURSOR_2D,
        tooltip: n_!("Turns and scales about the 2D cursor."),
    },
    Choice {
        value: Pivot::IndividualOrigins,
        label: n_!("Individual Origins"),
        icon: koebi_icons::pivot::INDIVIDUAL_ORIGINS,
        tooltip: n_!("Turns and scales each object about its own origin."),
    },
    Choice {
        value: Pivot::MedianPoint,
        label: n_!("Median Point"),
        icon: koebi_icons::pivot::MEDIAN_POINT,
        tooltip: n_!("Turns and scales about the mean of the selected origins."),
    },
    Choice {
        value: Pivot::ActiveElement,
        label: n_!("Active Element"),
        icon: koebi_icons::pivot::ACTIVE_ELEMENT,
        tooltip: n_!("Turns and scales about the active object."),
    },
];

/// Where the header's controls lay on the last frame.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Rects {
    pub(super) mode: Rect,
    /// The element modes' buttons, in Edit mode.
    pub(super) elements: Rect,
    /// The marks' shape and Subtract, in Line Mark mode.
    pub(super) shape: Rect,
    pub(super) subtract: Rect,
    pub(super) fill: Rect,
    pub(super) stroke: Rect,
    pub(super) orientation: Rect,
    pub(super) pivot: Rect,
    /// The magnet and its dropdown, fused.
    pub(super) snapping: Rect,
    pub(super) overlays: Rect,
    /// The content of the open popup: a chip's picker or the snapping settings.
    pub(super) popup: Rect,
}

/// What a viewport's header keeps between frames: its menus and the chips' pickers.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Header {
    mode: MenuState,
    shape: MenuState,
    orientation: MenuState,
    pivot: MenuState,
    snapping: MenuState,
    overlays: MenuState,
    fill: Chip,
    stroke: Chip,
    pub(super) rects: Rects,
}

impl Default for Header {
    fn default() -> Self {
        Self {
            mode: MenuState::new(),
            shape: MenuState::new(),
            orientation: MenuState::new(),
            pivot: MenuState::new(),
            snapping: MenuState::new(),
            overlays: MenuState::new(),
            fill: Chip::new(Paint::Fill),
            stroke: Chip::new(Paint::Stroke),
            rects: Rects::default(),
        }
    }
}

/// How the header looks, from the `viewport.header.*` and `viewport.chip.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeaderStyle {
    /// Space between groups of controls.
    gap: f32,
    chip: ChipStyle,
}

impl HeaderStyle {
    fn resolve(design: &DesignSystem) -> Self {
        Self {
            gap: design.get(component::VIEWPORT_HEADER_GAP),
            chip: ChipStyle {
                ring: design.get(component::VIEWPORT_CHIP_RING),
                none: design.get(component::VIEWPORT_CHIP_NONE),
            },
        }
    }
}

/// The owner of the gestures the header runs for `editor`: another than its canvas's, so that
/// a chip's change and a transform never share one.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((1 << 32) | u64::from(editor.get()))
}

/// What the header edits besides the viewport: its editor, the document, the window.
pub(crate) struct Edited<'a> {
    /// The viewport.
    pub(crate) editor: EditorId,
    /// The document and its session.
    pub(crate) document: &'a mut DocumentState,
    pub(crate) design: &'a DesignSystem,
    /// The window, where menus open.
    pub(crate) window: Rect,
    /// What the document's module offers: the modes the dropdown lists.
    pub(crate) capabilities: Capabilities,
}

/// Draws the header of `view` in `bar` and applies what is chosen.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    edited: Edited<'_>,
) {
    let Edited {
        editor,
        document,
        design,
        window,
        capabilities,
    } = edited;
    let style = HeaderStyle::resolve(design);
    let side = bar.rect().height();
    let bar_gap = ui.styles().workspace.top_bar_gap;
    // A space between groups: the bar puts its own gap on each side of it.
    let spacer = (style.gap - 2.0 * bar_gap).max(0.0);
    let overlays = bar.right(side);
    let mode = document.session_mut().mode();
    view.header.rects.mode = mode_dropdown(
        ui,
        id.with(1),
        (view, bar),
        (document.session_mut(), capabilities),
        window,
    );
    view.header.rects.elements = if mode == Mode::Edit {
        bar.left(spacer);
        element_modes(ui, id.with(7), bar, document.session_mut())
    } else {
        Rect::ZERO
    };
    (view.header.rects.shape, view.header.rects.subtract) = if mode == Mode::LineMark {
        bar.left(spacer);
        line_mark::show(ui, id.with(8), view, bar, document.session_mut(), window)
    } else {
        (Rect::ZERO, Rect::ZERO)
    };
    if mode == Mode::LineMark {
        view.header.rects.fill = Rect::ZERO;
        view.header.rects.stroke = Rect::ZERO;
    } else {
        bar.left(spacer);
        let fill = bar.left(side);
        let stroke = bar.left(side);
        view.header.rects.fill = fill;
        view.header.rects.stroke = stroke;
        let owner = owner(editor);
        let session = document.session_mut();
        let popup = paint::show(
            ui,
            id.with(2),
            &mut view.header.fill,
            fill,
            window,
            session,
            owner,
            style.chip,
        );
        let popup = paint::show(
            ui,
            id.with(3),
            &mut view.header.stroke,
            stroke,
            window,
            session,
            owner,
            style.chip,
        )
        .or(popup);
        view.header.rects.popup = popup.unwrap_or(Rect::ZERO);
    }
    transforms_group(ui, id, view, bar, document.session_mut(), window, spacer);
    view.header.rects.overlays = overlays;
    overlays_menu(ui, id.with(100), view, overlays, document, window);
}

/// The mode dropdown, from the left of `bar`, listing the modes the document's module offers
/// (`capabilities`); its rectangle.
fn mode_dropdown(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (view, bar): (&mut View, &mut BarLayout),
    (session, capabilities): (&mut Session, Capabilities),
    window: Rect,
) -> Rect {
    let mode = session.mode();
    let paths = koebi_doc::ops::can_edit_paths(session.document());
    // The offered modes, in their order, moved to the front.
    let mut offered = MODES;
    let mut count = 0;
    for choice in MODES {
        if capabilities.offers_mode(choice.value) {
            offered[count] = choice;
            count += 1;
        }
    }
    let offered = &offered[..count];
    let mut items = [MenuItem::Separator; MODES.len()];
    for (item, choice) in items.iter_mut().zip(offered) {
        *item = choice
            .item(mode)
            .enabled(choice.value != Mode::Edit || paths || mode == Mode::Edit);
    }
    let current = chosen(&MODES, mode);
    let dropdown = Dropdown::new(id, &mut view.header.mode, &items[..count])
        .leading_icon(current.icon)
        .label(tr(current.label));
    let width = dropdown.size(ui).x;
    let rect = bar.left(width);
    if let Some(choice) = dropdown.show(ui, rect, window)
        && let Some(choice) = offered.get(choice.index())
    {
        super::enter_mode(session, choice.value);
    }
    ui.tooltip(id, tr("Mode"), rect);
    rect
}

/// The element modes' buttons, from the left of `bar`, the session's mode pressed; a click
/// runs its operation. Their rectangle.
fn element_modes(
    ui: &mut Ui<'_>,
    id: WidgetId,
    bar: &mut BarLayout,
    session: &mut Session,
) -> Rect {
    let current = session.context().element_mode;
    let mut cells: [GroupCell<'_>; 3] = core::array::from_fn(|index| {
        let (mode, _, icon) = element_mode::MODES[index];
        GroupCell::new(
            Button::new(id.with(index as u64))
                .icon(icon)
                .selected(mode == current),
        )
    });
    let group = ButtonGroup::horizontal();
    let rect = bar.left(group.size(ui, &cells).x);
    let response = group.show(ui, rect, &mut cells);
    if let Some((_, action, _)) = response.clicked.and_then(|at| element_mode::MODES.get(at)) {
        // The mode in use, or a gesture running, changes nothing.
        drop(crate::operations::run(action.id, session));
    }
    // Icon buttons are square: the cell under the pointer explains its mode.
    let side = rect.height();
    let mut x = rect.min.x;
    for (index, (_, action, _)) in element_mode::MODES.iter().enumerate() {
        if response.hovered == Some(index) {
            let cell =
                Rect::from_min_max(Vec2::new(x, rect.min.y), Vec2::new(x + side, rect.max.y));
            ui.tooltip(id.with(index as u64), tr(action.label), cell);
        }
        x += side;
    }
    rect
}

/// Transform Orientation, Pivot Point and snapping: in the middle of `bar` when they fit
/// between its groups, from the left otherwise, `spacer` after what lies there.
fn transforms_group(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    session: &mut Session,
    window: Rect,
    spacer: f32,
) {
    let context = session.context();
    let (current_orientation, current_pivot, snapping) =
        (context.orientation, context.pivot, context.snapping);
    let gap = ui.styles().workspace.top_bar_gap;
    let orientation_items = ORIENTATIONS.map(|choice| choice.item(current_orientation));
    let pivot_items = PIVOTS.map(|choice| choice.item(current_pivot));
    let orientation = chosen(&ORIENTATIONS, current_orientation);
    let pivot = chosen(&PIVOTS, current_pivot);
    let header = &mut view.header;
    let orientation_dropdown =
        Dropdown::new(id.with(4), &mut header.orientation, &orientation_items)
            .leading_icon(orientation.icon)
            .label(tr(orientation.label));
    let pivot_dropdown =
        Dropdown::new(id.with(5), &mut header.pivot, &pivot_items).icon(pivot.icon);
    let widths = [
        orientation_dropdown.size(ui).x,
        pivot_dropdown.size(ui).x,
        snapping::width(ui, &snapping),
    ];
    let total = widths.iter().sum::<f32>() + 2.0 * gap;
    let middle = bar.center(total);
    let free = bar.remaining();
    let rects = if middle.min.x >= free.min.x + spacer && middle.max.x <= free.max.x {
        let mut x = middle.min.x;
        widths.map(|width| {
            let rect = Rect::from_min_max(
                Vec2::new(x, middle.min.y),
                Vec2::new(x + width, middle.max.y),
            );
            x += width + gap;
            rect
        })
    } else {
        bar.left(spacer);
        widths.map(|width| bar.left(width))
    };
    if let Some(choice) = orientation_dropdown.show(ui, rects[0], window)
        && let Some(choice) = ORIENTATIONS.get(choice.index())
    {
        session.context_mut().orientation = choice.value;
    }
    ui.tooltip(id.with(4), tr("Transform Orientation"), rects[0]);
    if let Some(choice) = pivot_dropdown.show(ui, rects[1], window)
        && let Some(choice) = PIVOTS.get(choice.index())
    {
        session.context_mut().pivot = choice.value;
    }
    ui.tooltip(id.with(5), tr("Transform Pivot Point"), rects[1]);
    let lengths = Lengths::of_document(session.document());
    let popup = snapping::show(
        ui,
        id.with(6),
        &mut header.snapping,
        (rects[2], window),
        &mut session.context_mut().snapping,
        lengths,
    );
    header.rects.orientation = rects[0];
    header.rects.pivot = rects[1];
    header.rects.snapping = rects[2];
    if let Some(popup) = popup {
        header.rects.popup = popup;
    }
}

/// Items of the overlays menu that do something, by their index.
mod overlay {
    pub(super) const GRID: usize = 1;
    pub(super) const ORIGINS: usize = 2;
    pub(super) const RELATIONS: usize = 3;
    /// The four rulers: top, left, bottom, right.
    pub(super) const RULERS: usize = 6;
    pub(super) const UNIT: usize = 10;
    pub(super) const CURSOR: usize = 13;
    pub(super) const RESET_CURSOR: usize = 14;
    pub(super) const CURSOR_TO_SELECTION: usize = 15;
}

/// The overlays button at `rect` and its menu.
fn overlays_menu(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    rect: Rect,
    document: &mut DocumentState,
    window: Rect,
) {
    Button::new(id)
        .icon(koebi_icons::view::BACKGROUND_DOT_SMALL)
        .menu(&mut view.header.overlays, Placement::BELOW)
        .show(ui, rect);
    ui.tooltip(id, tr("Overlays"), rect);
    if !view.header.overlays.is_open() {
        return;
    }
    let units = Units::ALL.map(|units| MenuItem::action(units.label()).radio(units == view.units));
    // What the cursor can go to: selected collections lie nowhere.
    let selection = document.session_mut().selection();
    let selected = !(selection.objects().is_empty()
        && selection.elements().is_empty()
        && selection.marks().is_empty());
    let items = [
        MenuItem::Title(tr("Overlays")),
        MenuItem::action(tr("Grid")).checked(view.overlays.grid),
        MenuItem::action(tr("Origins")).checked(view.overlays.origins),
        MenuItem::action(tr("Relationship Lines")).checked(view.overlays.relations),
        MenuItem::Separator,
        MenuItem::Title(tr("Rulers")),
        MenuItem::action(tr("Top")).checked(view.rulers[0]),
        MenuItem::action(tr("Left")).checked(view.rulers[1]),
        MenuItem::action(tr("Bottom")).checked(view.rulers[2]),
        MenuItem::action(tr("Right")).checked(view.rulers[3]),
        MenuItem::submenu(tr("Ruler Unit"), &units),
        MenuItem::Separator,
        MenuItem::Title(tr("2D Cursor")),
        MenuItem::action(tr("Show 2D Cursor")).checked(view.overlays.cursor),
        MenuItem::action(tr("Reset to Origin")),
        MenuItem::action(tr("Move to Selection")).enabled(selected),
    ];
    let Some(choice) = ui.menu(id.with(1), &mut view.header.overlays, &items, window) else {
        return;
    };
    match choice.path() {
        [overlay::GRID] => view.overlays.grid = !view.overlays.grid,
        [overlay::ORIGINS] => view.overlays.origins = !view.overlays.origins,
        [overlay::RELATIONS] => view.overlays.relations = !view.overlays.relations,
        [index] if (overlay::RULERS..overlay::RULERS + 4).contains(index) => {
            let ruler = &mut view.rulers[index - overlay::RULERS];
            *ruler = !*ruler;
        }
        [overlay::UNIT, unit] => {
            if let Some(units) = Units::ALL.get(*unit) {
                view.units = *units;
            }
        }
        [overlay::CURSOR] => view.overlays.cursor = !view.overlays.cursor,
        [overlay::RESET_CURSOR] => {
            let around = around(document);
            Snap::CursorToWorldOrigin.run(document.session_mut(), around);
        }
        [overlay::CURSOR_TO_SELECTION] => {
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
