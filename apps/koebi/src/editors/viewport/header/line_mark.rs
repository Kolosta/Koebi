//! Line Mark mode's part of the Viewport's header: the shape of the marks a click places, a
//! dropdown of icons (or an empty mark), and Subtract, on when their objects erase the stroke.
//! Both edit the session's edit context ([`koebi_doc::session::NewMark`]).

use koebi_core::Rect;
use koebi_doc::Session;
use koebi_doc::marks::MarkShape;
use koebi_i18n::{n_, tr};
use koebi_ui::{BarLayout, Button, Dropdown, Ui, WidgetId};

use super::super::View;
use super::{Choice, chosen};

/// The shapes of the marks a click places in Line Mark mode; `None`, an empty mark.
const MARK_SHAPES: [Choice<Option<MarkShape>>; 8] = [
    Choice {
        value: Some(MarkShape::Circle),
        label: n_!("Circle"),
        icon: koebi_icons::marks::SHAPE_CIRCLE,
        tooltip: n_!("Places a disc on the line."),
    },
    Choice {
        value: Some(MarkShape::Rectangle),
        label: n_!("Rectangle"),
        icon: koebi_icons::marks::SHAPE_RECTANGLE,
        tooltip: n_!("Places a rectangle across the line, bending with it."),
    },
    Choice {
        value: Some(MarkShape::Diamond),
        label: n_!("Diamond"),
        icon: koebi_icons::marks::SHAPE_DIAMOND,
        tooltip: n_!("Places a diamond on the line."),
    },
    Choice {
        value: Some(MarkShape::Triangle),
        label: n_!("Triangle"),
        icon: koebi_icons::marks::SHAPE_TRIANGLE,
        tooltip: n_!("Places a triangle standing on the line."),
    },
    Choice {
        value: Some(MarkShape::HalfCircle),
        label: n_!("Half Circle"),
        icon: koebi_icons::marks::SHAPE_HALF_CIRCLE,
        tooltip: n_!("Places a half disc, its flat side on the line."),
    },
    Choice {
        value: Some(MarkShape::Line),
        label: n_!("Line"),
        icon: koebi_icons::marks::SHAPE_LINE,
        tooltip: n_!("Places a bar standing out from the line."),
    },
    Choice {
        value: Some(MarkShape::Gap),
        label: n_!("Gap"),
        icon: koebi_icons::marks::SHAPE_GAP,
        tooltip: n_!("Cuts the line open."),
    },
    Choice {
        value: None,
        label: n_!("Empty"),
        icon: koebi_icons::marks::EMPTY,
        tooltip: n_!("Places a mark without objects, to center a dash or a gap."),
    },
];

/// The shape of the marks a click places, and Subtract, from the left of `bar`; their
/// rectangles. Subtract does not apply to gaps and empty marks.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    view: &mut View,
    bar: &mut BarLayout,
    session: &mut Session,
    window: Rect,
) -> (Rect, Rect) {
    let mark = session.context().mark;
    let items = MARK_SHAPES.map(|choice| choice.item(mark.shape));
    let current = chosen(&MARK_SHAPES, mark.shape);
    let dropdown = Dropdown::new(id, &mut view.header.shape, &items).icon(current.icon);
    let shape = bar.left(dropdown.size(ui).x);
    if let Some(choice) = dropdown.show(ui, shape, window)
        && let Some(choice) = MARK_SHAPES.get(choice.index())
    {
        session.context_mut().mark.shape = choice.value;
    }
    ui.tooltip(id, tr("Mark Shape"), shape);
    let applies = !matches!(mark.shape, None | Some(MarkShape::Gap));
    let mut subtract = mark.subtract;
    let button = Button::new(id.with(1))
        .icon(koebi_icons::marks::SUBTRACT)
        .toggle(&mut subtract)
        .enabled(applies);
    let toggle = bar.left(button.size(ui).x);
    button.show(ui, toggle);
    if subtract != mark.subtract {
        session.context_mut().mark.subtract = subtract;
    }
    ui.tooltip(
        id.with(1),
        tr("Subtract: the marks' objects erase the stroke"),
        toggle,
    );
    (shape, toggle)
}
