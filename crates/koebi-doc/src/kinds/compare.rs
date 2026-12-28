//! Compare nodes (ADR 0039): a boolean telling how A compares with B, one kind per type of A
//! and B ([`FAMILY`]): numbers within an Epsilon, whole numbers, vectors by a mode, colors in
//! linear light ([`numbers`], [`whole_numbers`], [`vectors`], [`colors`]). The graph alone
//! decides it: evaluation and what an editor shows of an input it drives read it alike. Muted,
//! they give nothing: no input is a boolean.

use super::*;
use crate::kind::KindFamily;
use crate::value::{ColorCompareOp, CompareOp, SocketType, VectorCompareMode};

/// The Compare kinds, numbers first.
pub const FAMILY: &KindFamily = &KindFamily {
    name: "Compare",
    kinds: &[
        (SocketType::Float, float::KIND),
        (SocketType::Int, int::KIND),
        (SocketType::Vector, vector::KIND),
        (SocketType::Color, color::KIND),
    ],
};

/// The Epsilon a node starts with.
const INITIAL_EPSILON: f64 = 0.001;

/// What output `output` of a Compare node of `kind` gives, `read` giving the value each input
/// takes, asked only for those its operation uses. `None` for another kind, or an output it
/// does not have.
pub(crate) fn computed(
    kind: &NodeKind,
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    // Every kind's only output is its result.
    if output != 0 {
        return None;
    }
    let mut get = |index: usize| read(index).unwrap_or(Value::None);
    let number = |value: Value| f64::from_value(&value).unwrap_or(0.0);
    let result = if kind.id == float::KIND.id {
        let op = CompareOp::from_value(&get(float::OPERATION.index())).unwrap_or_default();
        let (a, b) = (number(get(float::A.index())), number(get(float::B.index())));
        let epsilon = if op.uses_epsilon() {
            number(get(float::EPSILON.index()))
        } else {
            0.0
        };
        numbers(op, a, b, epsilon)
    } else if kind.id == int::KIND.id {
        let op = CompareOp::from_value(&get(int::OPERATION.index())).unwrap_or_default();
        let whole = |value: Value| i64::from_value(&value).unwrap_or(0);
        whole_numbers(op, whole(get(int::A.index())), whole(get(int::B.index())))
    } else if kind.id == vector::KIND.id {
        let op = CompareOp::from_value(&get(vector::OPERATION.index())).unwrap_or_default();
        let mode = VectorCompareMode::from_value(&get(vector::MODE.index())).unwrap_or_default();
        let point = |value: Value| Vector::from_value(&value).unwrap_or(Vector::ZERO);
        let (a, b) = (point(get(vector::A.index())), point(get(vector::B.index())));
        let c = if mode.reads_c() {
            number(get(vector::C.index()))
        } else if mode.reads_angle() {
            number(get(vector::ANGLE.index()))
        } else {
            0.0
        };
        let epsilon = if op.uses_epsilon() {
            number(get(vector::EPSILON.index()))
        } else {
            0.0
        };
        vectors(op, mode, (a, b, c), epsilon)
    } else if kind.id == color::KIND.id {
        let op = ColorCompareOp::from_value(&get(color::OPERATION.index())).unwrap_or_default();
        let paint = |value: Value| LinearRgba::from_value(&value).unwrap_or_default();
        let (a, b) = (paint(get(color::A.index())), paint(get(color::B.index())));
        let epsilon = if op.uses_epsilon() {
            number(get(color::EPSILON.index()))
        } else {
            0.0
        };
        colors(op, a, b, epsilon)
    } else {
        return None;
    };
    Some(Value::Bool(result))
}

/// How `a` compares with `b` by `op`, equal within `epsilon`'s size.
#[must_use]
pub fn numbers(op: CompareOp, a: f64, b: f64, epsilon: f64) -> bool {
    let within = (a - b).abs() <= epsilon.abs();
    match op {
        CompareOp::LessThan => a < b,
        CompareOp::LessEqual => a <= b,
        CompareOp::GreaterThan => a > b,
        CompareOp::GreaterEqual => a >= b,
        CompareOp::Equal => within,
        CompareOp::NotEqual => !within,
    }
}

/// How `a` compares with `b` by `op`, exactly.
#[must_use]
pub const fn whole_numbers(op: CompareOp, a: i64, b: i64) -> bool {
    match op {
        CompareOp::LessThan => a < b,
        CompareOp::LessEqual => a <= b,
        CompareOp::GreaterThan => a > b,
        CompareOp::GreaterEqual => a >= b,
        CompareOp::Equal => a == b,
        CompareOp::NotEqual => a != b,
    }
}

/// How vector `a` compares with `b` by `op`, `mode` saying what of them, `c` the number a dot
/// product is compared with or the angle a direction is (in radians), equal within `epsilon`'s
/// size. Element by element, both components must hold, but for Not Equal, which holds when
/// either differs.
#[must_use]
pub fn vectors(
    op: CompareOp,
    mode: VectorCompareMode,
    (a, b, c): (Vector, Vector, f64),
    epsilon: f64,
) -> bool {
    let length = |v: Vector| v.x.hypot(v.y);
    match mode {
        VectorCompareMode::ElementWise => {
            if op == CompareOp::NotEqual {
                return !vectors(CompareOp::Equal, mode, (a, b, c), epsilon);
            }
            numbers(op, a.x, b.x, epsilon) && numbers(op, a.y, b.y, epsilon)
        }
        VectorCompareMode::Length => numbers(op, length(a), length(b), epsilon),
        VectorCompareMode::Average => numbers(op, a.x.midpoint(a.y), b.x.midpoint(b.y), epsilon),
        VectorCompareMode::DotProduct => numbers(op, a.dot(b), c, epsilon),
        VectorCompareMode::Direction => {
            // The angle between them, from 0 to π; 0 when one has no direction.
            let angle = a.cross(b).abs().atan2(a.dot(b));
            numbers(op, angle, c, epsilon)
        }
    }
}

/// How color `a` compares with `b` by `op`: their linear components and alphas within
/// `epsilon`'s size, or their relative luminances.
#[must_use]
pub fn colors(op: ColorCompareOp, a: LinearRgba, b: LinearRgba, epsilon: f64) -> bool {
    let components = |c: LinearRgba| [c.r, c.g, c.b, c.a].map(f64::from);
    let luminance =
        |c: LinearRgba| 0.2126 * f64::from(c.r) + 0.7152 * f64::from(c.g) + 0.0722 * f64::from(c.b);
    let equal =
        (components(a).iter().zip(components(b))).all(|(a, b)| (a - b).abs() <= epsilon.abs());
    match op {
        ColorCompareOp::Equal => equal,
        ColorCompareOp::NotEqual => !equal,
        ColorCompareOp::Brighter => luminance(a) > luminance(b),
        ColorCompareOp::Darker => luminance(a) < luminance(b),
    }
}

/// A Compare node of numbers.
pub mod float {
    use super::*;
    kind!(CompareFloat);
    /// How it compares.
    pub const OPERATION: In<CompareFloat, CompareOp> = In::new(0);
    /// The first number.
    pub const A: In<CompareFloat, f64> = In::new(1);
    /// The second number.
    pub const B: In<CompareFloat, f64> = In::new(2);
    /// How far apart equal numbers may lie.
    pub const EPSILON: In<CompareFloat, f64> = In::new(3);
    /// Whether A compares with B so.
    pub const RESULT: Out<CompareFloat, bool> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.logic.compare.float",
        name: "Compare",
        family: Family::Logic,
        inputs: &[
            OPERATION
                .decl("Operation")
                .initial(Initial::Enum(EnumKind::CompareOp, 0)),
            A.decl("A").initial(Initial::Float(0.0)),
            B.decl("B").initial(Initial::Float(0.0)),
            EPSILON
                .decl("Epsilon")
                .initial(Initial::Float(INITIAL_EPSILON)),
        ],
        outputs: &[RESULT.decl("Result")],
    };
}

/// A Compare node of whole numbers.
pub mod int {
    use super::*;
    kind!(CompareInt);
    /// How it compares.
    pub const OPERATION: In<CompareInt, CompareOp> = In::new(0);
    /// The first whole number.
    pub const A: In<CompareInt, i64> = In::new(1);
    /// The second whole number.
    pub const B: In<CompareInt, i64> = In::new(2);
    /// Whether A compares with B so.
    pub const RESULT: Out<CompareInt, bool> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.logic.compare.int",
        name: "Compare",
        family: Family::Logic,
        inputs: &[
            OPERATION
                .decl("Operation")
                .initial(Initial::Enum(EnumKind::CompareOp, 0)),
            A.decl("A").initial(Initial::Int(0)),
            B.decl("B").initial(Initial::Int(0)),
        ],
        outputs: &[RESULT.decl("Result")],
    };
}

/// A Compare node of vectors.
pub mod vector {
    use super::*;
    kind!(CompareVector);
    /// How it compares.
    pub const OPERATION: In<CompareVector, CompareOp> = In::new(0);
    /// What of the vectors it compares.
    pub const MODE: In<CompareVector, VectorCompareMode> = In::new(1);
    /// The first vector.
    pub const A: In<CompareVector, Vector> = In::new(2);
    /// The second vector.
    pub const B: In<CompareVector, Vector> = In::new(3);
    /// What a dot product is compared with.
    pub const C: In<CompareVector, f64> = In::new(4);
    /// What a direction is compared with: an angle between A and B.
    pub const ANGLE: In<CompareVector, f64> = In::new(5);
    /// How far apart equal numbers may lie.
    pub const EPSILON: In<CompareVector, f64> = In::new(6);
    /// Whether A compares with B so.
    pub const RESULT: Out<CompareVector, bool> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.logic.compare.vector",
        name: "Compare",
        family: Family::Logic,
        inputs: &[
            OPERATION
                .decl("Operation")
                .initial(Initial::Enum(EnumKind::CompareOp, 0)),
            MODE.decl("Mode")
                .initial(Initial::Enum(EnumKind::VectorCompareMode, 0)),
            A.decl("A").initial(Initial::Vector(0.0, 0.0)),
            B.decl("B").initial(Initial::Vector(0.0, 0.0)),
            C.decl("C").initial(Initial::Float(0.0)),
            ANGLE
                .decl("Angle")
                .quantity(Quantity::Angle)
                .initial(Initial::Float(0.0)),
            EPSILON
                .decl("Epsilon")
                .initial(Initial::Float(INITIAL_EPSILON)),
        ],
        outputs: &[RESULT.decl("Result")],
    };
}

/// A Compare node of colors.
pub mod color {
    use super::*;
    kind!(CompareColor);
    /// How it compares.
    pub const OPERATION: In<CompareColor, ColorCompareOp> = In::new(0);
    /// The first color.
    pub const A: In<CompareColor, LinearRgba> = In::new(1);
    /// The second color.
    pub const B: In<CompareColor, LinearRgba> = In::new(2);
    /// How far apart the components of equal colors may lie.
    pub const EPSILON: In<CompareColor, f64> = In::new(3);
    /// Whether A compares with B so.
    pub const RESULT: Out<CompareColor, bool> = Out::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.logic.compare.color",
        name: "Compare",
        family: Family::Logic,
        inputs: &[
            OPERATION
                .decl("Operation")
                .initial(Initial::Enum(EnumKind::ColorCompareOp, 0)),
            A.decl("A").initial(BLACK),
            B.decl("B").initial(WHITE),
            EPSILON
                .decl("Epsilon")
                .initial(Initial::Float(INITIAL_EPSILON)),
        ],
        outputs: &[RESULT.decl("Result")],
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn v(x: f64, y: f64) -> Vector {
        Vector::new(x, y)
    }

    #[test]
    fn numbers_compare_exactly_but_for_equality() {
        assert!(numbers(CompareOp::LessThan, 1.0, 2.0, 0.0));
        assert!(!numbers(CompareOp::LessThan, 2.0, 2.0, 0.0));
        assert!(numbers(CompareOp::LessEqual, 2.0, 2.0, 0.0));
        assert!(numbers(CompareOp::GreaterThan, 3.0, 2.0, 0.0));
        assert!(numbers(CompareOp::GreaterEqual, 2.0, 2.0, 0.0));
        assert!(numbers(CompareOp::Equal, 1.0, 1.05, 0.1));
        assert!(numbers(CompareOp::Equal, 1.0, 1.05, -0.1));
        assert!(!numbers(CompareOp::Equal, 1.0, 1.5, 0.1));
        assert!(numbers(CompareOp::NotEqual, 1.0, 1.5, 0.1));
        assert!(whole_numbers(CompareOp::LessThan, -3, 2));
        assert!(whole_numbers(CompareOp::Equal, 7, 7));
        assert!(whole_numbers(CompareOp::NotEqual, 7, 8));
    }

    #[test]
    fn vectors_compare_by_their_mode() {
        let (a, b) = (v(1.0, 5.0), v(2.0, 4.0));
        let element = VectorCompareMode::ElementWise;
        assert!(!vectors(CompareOp::LessThan, element, (a, b, 0.0), 0.0));
        assert!(vectors(
            CompareOp::LessThan,
            element,
            (a, v(2.0, 6.0), 0.0),
            0.0
        ));
        assert!(vectors(
            CompareOp::Equal,
            element,
            (a, v(1.0, 5.05), 0.0),
            0.1
        ));
        assert!(vectors(
            CompareOp::NotEqual,
            element,
            (a, v(1.0, 6.0), 0.0),
            0.1
        ));
        assert!(!vectors(CompareOp::NotEqual, element, (a, a, 0.0), 0.1));
        let length = VectorCompareMode::Length;
        assert!(vectors(
            CompareOp::Equal,
            length,
            (v(3.0, 4.0), v(0.0, 5.0), 0.0),
            1e-12
        ));
        let average = VectorCompareMode::Average;
        assert!(vectors(CompareOp::Equal, average, (a, b, 0.0), 1e-12));
        let dot = VectorCompareMode::DotProduct;
        assert!(vectors(CompareOp::GreaterThan, dot, (a, b, 21.0), 0.0));
        let direction = VectorCompareMode::Direction;
        let right = core::f64::consts::FRAC_PI_2;
        let crossing = (v(1.0, 0.0), v(0.0, -3.0), right);
        assert!(vectors(CompareOp::Equal, direction, crossing, 1e-12));
        assert!(vectors(
            CompareOp::Equal,
            direction,
            (a, Vector::ZERO, 0.0),
            0.0
        ));
    }

    #[test]
    fn colors_compare_their_components_or_their_luminances() {
        let grey = LinearRgba::new(0.5, 0.5, 0.5, 1.0);
        let near = LinearRgba::new(0.5, 0.505, 0.5, 1.0);
        assert!(colors(ColorCompareOp::Equal, grey, near, 0.01));
        assert!(!colors(ColorCompareOp::Equal, grey, near, 0.001));
        assert!(colors(ColorCompareOp::NotEqual, grey, near, 0.001));
        let see_through = LinearRgba::new(0.5, 0.5, 0.5, 0.5);
        assert!(colors(ColorCompareOp::NotEqual, grey, see_through, 0.01));
        // Green weighs more than red and blue together.
        let (red, green) = (
            LinearRgba::new(1.0, 0.0, 0.0, 1.0),
            LinearRgba::new(0.0, 1.0, 0.0, 1.0),
        );
        assert!(colors(ColorCompareOp::Brighter, green, red, 0.0));
        assert!(colors(ColorCompareOp::Darker, red, green, 0.0));
    }

    #[test]
    fn computed_reads_only_what_its_operation_uses() {
        let values = [
            CompareOp::LessThan.into_value(),
            Value::Float(1.0),
            Value::Float(2.0),
            Value::Float(0.5),
        ];
        let mut asked = Vec::new();
        let value = computed(float::KIND, 0, |index| {
            asked.push(index);
            values.get(index).cloned()
        });
        assert_eq!(value, Some(Value::Bool(true)));
        assert_eq!(asked, [0, 1, 2]);
        assert_eq!(computed(float::KIND, 1, |_| None), None);
        assert_eq!(computed(math::KIND, 0, |_| None), None);
    }

    #[test]
    fn the_family_lists_each_type_once_numbers_first() {
        assert_eq!(FAMILY.kinds[0].1.id, float::KIND.id);
        for (ty, kind) in FAMILY.kinds {
            assert_eq!(FAMILY.kind_of(*ty).map(|kind| kind.id), Some(kind.id));
            assert_eq!(FAMILY.type_of(kind), Some(*ty));
            assert_eq!(kind.name, FAMILY.name);
            assert_eq!(kind.inputs[0].name, "Operation");
        }
    }
}
