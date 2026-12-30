//! The choices of the nodes that compute and convert, and of those that read objects: their
//! operations, modes and spaces, as [`super::of`] lists them, each a message in its
//! enumeration's context.

use koebi_doc::{
    BooleanMathOp, ClampMode, ColorCompareOp, CompareOp, MapRangeMode, MathOp, ObjectPaints,
    ObjectSpace, Rounding, VectorCompareMode, VectorMathOp,
};
use koebi_i18n::nc_;

use super::HEADING;

/// The math operations, under the headings of their groups.
pub(super) const MATH: [(u32, &str); 37] = [
    (HEADING, nc_!("choice heading", "Functions")),
    (MathOp::Add as u32, nc_!("math operation", "Add")),
    (MathOp::Subtract as u32, nc_!("math operation", "Subtract")),
    (MathOp::Multiply as u32, nc_!("math operation", "Multiply")),
    (MathOp::Divide as u32, nc_!("math operation", "Divide")),
    (MathOp::Power as u32, nc_!("math operation", "Power")),
    (
        MathOp::Logarithm as u32,
        nc_!("math operation", "Logarithm"),
    ),
    (
        MathOp::SquareRoot as u32,
        nc_!("math operation", "Square Root"),
    ),
    (MathOp::Absolute as u32, nc_!("math operation", "Absolute")),
    (HEADING, nc_!("choice heading", "Comparison")),
    (MathOp::Minimum as u32, nc_!("math operation", "Minimum")),
    (MathOp::Maximum as u32, nc_!("math operation", "Maximum")),
    (MathOp::Compare as u32, nc_!("math operation", "Compare")),
    (
        MathOp::SmoothMinimum as u32,
        nc_!("math operation", "Smooth Minimum"),
    ),
    (
        MathOp::SmoothMaximum as u32,
        nc_!("math operation", "Smooth Maximum"),
    ),
    (MathOp::Sign as u32, nc_!("math operation", "Sign")),
    (HEADING, nc_!("choice heading", "Rounding")),
    (MathOp::Round as u32, nc_!("math operation", "Round")),
    (MathOp::Floor as u32, nc_!("math operation", "Floor")),
    (MathOp::Ceil as u32, nc_!("math operation", "Ceil")),
    (MathOp::Truncate as u32, nc_!("math operation", "Truncate")),
    (MathOp::Fraction as u32, nc_!("math operation", "Fraction")),
    (MathOp::Modulo as u32, nc_!("math operation", "Modulo")),
    (MathOp::Wrap as u32, nc_!("math operation", "Wrap")),
    (MathOp::Snap as u32, nc_!("math operation", "Snap")),
    (MathOp::PingPong as u32, nc_!("math operation", "Ping-Pong")),
    (HEADING, nc_!("choice heading", "Trigonometric")),
    (MathOp::Sine as u32, nc_!("math operation", "Sine")),
    (MathOp::Cosine as u32, nc_!("math operation", "Cosine")),
    (MathOp::Tangent as u32, nc_!("math operation", "Tangent")),
    (MathOp::Arcsine as u32, nc_!("math operation", "Arcsine")),
    (
        MathOp::Arccosine as u32,
        nc_!("math operation", "Arccosine"),
    ),
    (
        MathOp::Arctangent as u32,
        nc_!("math operation", "Arctangent"),
    ),
    (MathOp::Arctan2 as u32, nc_!("math operation", "Arctan2")),
    (HEADING, nc_!("choice heading", "Conversion")),
    (
        MathOp::ToRadians as u32,
        nc_!("math operation", "To Radians"),
    ),
    (
        MathOp::ToDegrees as u32,
        nc_!("math operation", "To Degrees"),
    ),
];

/// The vector math operations, under the headings of their groups.
pub(super) const VECTOR_MATH: [(u32, &str); 24] = [
    (HEADING, nc_!("choice heading", "Functions")),
    (
        VectorMathOp::Add as u32,
        nc_!("vector math operation", "Add"),
    ),
    (
        VectorMathOp::Subtract as u32,
        nc_!("vector math operation", "Subtract"),
    ),
    (
        VectorMathOp::Multiply as u32,
        nc_!("vector math operation", "Multiply"),
    ),
    (
        VectorMathOp::Divide as u32,
        nc_!("vector math operation", "Divide"),
    ),
    (
        VectorMathOp::Scale as u32,
        nc_!("vector math operation", "Scale"),
    ),
    (
        VectorMathOp::Absolute as u32,
        nc_!("vector math operation", "Absolute"),
    ),
    (
        VectorMathOp::Minimum as u32,
        nc_!("vector math operation", "Minimum"),
    ),
    (
        VectorMathOp::Maximum as u32,
        nc_!("vector math operation", "Maximum"),
    ),
    (HEADING, nc_!("choice heading", "Rounding")),
    (
        VectorMathOp::Floor as u32,
        nc_!("vector math operation", "Floor"),
    ),
    (
        VectorMathOp::Ceil as u32,
        nc_!("vector math operation", "Ceil"),
    ),
    (
        VectorMathOp::Round as u32,
        nc_!("vector math operation", "Round"),
    ),
    (
        VectorMathOp::Snap as u32,
        nc_!("vector math operation", "Snap"),
    ),
    (HEADING, nc_!("choice heading", "Measures")),
    (
        VectorMathOp::Length as u32,
        nc_!("vector math operation", "Length"),
    ),
    (
        VectorMathOp::Distance as u32,
        nc_!("vector math operation", "Distance"),
    ),
    (
        VectorMathOp::DotProduct as u32,
        nc_!("vector math operation", "Dot Product"),
    ),
    (
        VectorMathOp::CrossProduct as u32,
        nc_!("vector math operation", "Cross Product"),
    ),
    (HEADING, nc_!("choice heading", "Directions")),
    (
        VectorMathOp::Normalize as u32,
        nc_!("vector math operation", "Normalize"),
    ),
    (
        VectorMathOp::Rotate as u32,
        nc_!("vector math operation", "Rotate"),
    ),
    (
        VectorMathOp::Project as u32,
        nc_!("vector math operation", "Project"),
    ),
    (
        VectorMathOp::Reflect as u32,
        nc_!("vector math operation", "Reflect"),
    ),
];

/// What a Boolean Math node does.
pub(super) const BOOLEAN_MATH: &[(u32, &str)] = &[
    (
        BooleanMathOp::And as u32,
        nc_!("boolean math operation", "And"),
    ),
    (
        BooleanMathOp::Or as u32,
        nc_!("boolean math operation", "Or"),
    ),
    (
        BooleanMathOp::Not as u32,
        nc_!("boolean math operation", "Not"),
    ),
    (
        BooleanMathOp::Nand as u32,
        nc_!("boolean math operation", "Not And"),
    ),
    (
        BooleanMathOp::Nor as u32,
        nc_!("boolean math operation", "Not Or"),
    ),
    (
        BooleanMathOp::Xor as u32,
        nc_!("boolean math operation", "Exclusive Or"),
    ),
    (
        BooleanMathOp::Xnor as u32,
        nc_!("boolean math operation", "Not Exclusive Or"),
    ),
    (
        BooleanMathOp::Imply as u32,
        nc_!("boolean math operation", "Imply"),
    ),
];

/// How a Compare node compares.
pub(super) const COMPARE: &[(u32, &str)] = &[
    (
        CompareOp::LessThan as u32,
        nc_!("compare operation", "Less Than"),
    ),
    (
        CompareOp::LessEqual as u32,
        nc_!("compare operation", "Less Than or Equal"),
    ),
    (
        CompareOp::GreaterThan as u32,
        nc_!("compare operation", "Greater Than"),
    ),
    (
        CompareOp::GreaterEqual as u32,
        nc_!("compare operation", "Greater Than or Equal"),
    ),
    (CompareOp::Equal as u32, nc_!("compare operation", "Equal")),
    (
        CompareOp::NotEqual as u32,
        nc_!("compare operation", "Not Equal"),
    ),
];

/// What a Compare node of vectors compares.
pub(super) const VECTOR_COMPARE: &[(u32, &str)] = &[
    (
        VectorCompareMode::ElementWise as u32,
        nc_!("vector compare mode", "Element-Wise"),
    ),
    (
        VectorCompareMode::Length as u32,
        nc_!("vector compare mode", "Length"),
    ),
    (
        VectorCompareMode::Average as u32,
        nc_!("vector compare mode", "Average"),
    ),
    (
        VectorCompareMode::DotProduct as u32,
        nc_!("vector compare mode", "Dot Product"),
    ),
    (
        VectorCompareMode::Direction as u32,
        nc_!("vector compare mode", "Direction"),
    ),
];

/// How a Compare node of colors compares.
pub(super) const COLOR_COMPARE: &[(u32, &str)] = &[
    (
        ColorCompareOp::Equal as u32,
        nc_!("color compare operation", "Equal"),
    ),
    (
        ColorCompareOp::NotEqual as u32,
        nc_!("color compare operation", "Not Equal"),
    ),
    (
        ColorCompareOp::Brighter as u32,
        nc_!("color compare operation", "Brighter"),
    ),
    (
        ColorCompareOp::Darker as u32,
        nc_!("color compare operation", "Darker"),
    ),
];

/// How a Map Range node goes from its range to the other.
pub(super) const MAP_RANGE: &[(u32, &str)] = &[
    (
        MapRangeMode::Linear as u32,
        nc_!("map range mode", "Linear"),
    ),
    (
        MapRangeMode::Stepped as u32,
        nc_!("map range mode", "Stepped"),
    ),
    (
        MapRangeMode::SmoothStep as u32,
        nc_!("map range mode", "Smooth Step"),
    ),
    (
        MapRangeMode::SmootherStep as u32,
        nc_!("map range mode", "Smoother Step"),
    ),
];

/// How a Clamp node reads its bounds.
pub(super) const CLAMP: &[(u32, &str)] = &[
    (ClampMode::MinMax as u32, nc_!("clamp mode", "Min Max")),
    (ClampMode::Range as u32, nc_!("clamp mode", "Range")),
];

/// The spaces Object Info and Object to Geometry give an object's data in.
pub(super) const OBJECT_SPACE: &[(u32, &str)] = &[
    (ObjectSpace::Local as u32, nc_!("object space", "Local")),
    (ObjectSpace::World as u32, nc_!("object space", "World")),
];

/// The paints of an object whose region Object to Geometry gives.
pub(super) const OBJECT_PAINTS: &[(u32, &str)] = &[
    (
        ObjectPaints::Strokes as u32,
        nc_!("object paints", "Strokes"),
    ),
    (ObjectPaints::Fills as u32, nc_!("object paints", "Fills")),
    (ObjectPaints::All as u32, nc_!("object paints", "All")),
];

/// How a Float to Integer node rounds.
pub(super) const ROUNDING: &[(u32, &str)] = &[
    (Rounding::Round as u32, nc_!("rounding", "Round")),
    (Rounding::Floor as u32, nc_!("rounding", "Floor")),
    (Rounding::Ceil as u32, nc_!("rounding", "Ceil")),
    (Rounding::Truncate as u32, nc_!("rounding", "Truncate")),
];
