//! The shapes of the objects marks carry, as the editors name and show them: the Marks tab's
//! dropdowns and the Outliner's rows of marks.

use koebi_doc::marks::MarkShape;
use koebi_i18n::n_;
use koebi_icons::IconId;

/// The shapes an object of a mark takes, as the Marks tab's dropdown lists them; the gap last,
/// which it offers only where it opens the line.
pub(super) const SHAPES: [(MarkShape, &str, IconId); 7] = [
    (
        MarkShape::Circle,
        n_!("Circle"),
        koebi_icons::marks::SHAPE_CIRCLE,
    ),
    (
        MarkShape::Rectangle,
        n_!("Rectangle"),
        koebi_icons::marks::SHAPE_RECTANGLE,
    ),
    (
        MarkShape::Diamond,
        n_!("Diamond"),
        koebi_icons::marks::SHAPE_DIAMOND,
    ),
    (
        MarkShape::Triangle,
        n_!("Triangle"),
        koebi_icons::marks::SHAPE_TRIANGLE,
    ),
    (
        MarkShape::HalfCircle,
        n_!("Half Circle"),
        koebi_icons::marks::SHAPE_HALF_CIRCLE,
    ),
    (MarkShape::Line, n_!("Line"), koebi_icons::marks::SHAPE_LINE),
    (MarkShape::Gap, n_!("Gap"), koebi_icons::marks::SHAPE_GAP),
];

/// The choice of [`SHAPES`] holding `shape`.
pub(super) fn shape_choice(shape: MarkShape) -> (MarkShape, &'static str, IconId) {
    SHAPES
        .into_iter()
        .find(|choice| choice.0 == shape)
        .unwrap_or(SHAPES[0])
}
