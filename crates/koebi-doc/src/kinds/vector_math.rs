//! A Vector Math node: a vector, or a number for the measures, computed from the vectors A and
//! B, a Scale and an Angle by an operation ([`VectorMathOp`]). The graph alone decides it:
//! evaluation and what an editor shows of an input it drives read it alike ([`apply`]).
//!
//! An operation giving a vector gives the number 0, one giving a number the vector (0, 0). A
//! component that is no finite number gives 0: a division by zero, the direction of no vector.
//! Muted, as any node, each output gives its node's first input of its type: the Vector A, the
//! Value the Scale.

use super::*;
use crate::value::VectorMathOp;

kind!(VectorMath);
/// What it does.
pub const OPERATION: In<VectorMath, VectorMathOp> = In::new(0);
/// The first vector.
pub const A: In<VectorMath, Vector> = In::new(1);
/// The second vector.
pub const B: In<VectorMath, Vector> = In::new(2);
/// What Scale multiplies A by.
pub const SCALE: In<VectorMath, f64> = In::new(3);
/// What Rotate turns A by, in radians.
pub const ANGLE: In<VectorMath, f64> = In::new(4);
/// The vector it gives.
pub const VECTOR: Out<VectorMath, Vector> = Out::new(0);
/// The number it gives: a length, a distance, a product.
pub const VALUE: Out<VectorMath, f64> = Out::new(1);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.math.vector",
    name: "Vector Math",
    family: Family::Math,
    inputs: &[
        OPERATION
            .decl("Operation")
            .initial(Initial::Enum(EnumKind::VectorMathOp, 0)),
        A.decl("A").initial(Initial::Vector(0.0, 0.0)),
        B.decl("B").initial(Initial::Vector(0.0, 0.0)),
        SCALE.decl("Scale").initial(Initial::Float(1.0)),
        ANGLE
            .decl("Angle")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(0.0)),
    ],
    outputs: &[VECTOR.decl("Vector"), VALUE.decl("Value")],
};

/// What output `output` gives, `read` giving the value each input takes: the operation read
/// first, then only the inputs it uses ([`VectorMathOp::reads`]), none for the output it does
/// not give. `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    let vector_asked = output == VECTOR.index();
    if !vector_asked && output != VALUE.index() {
        return None;
    }
    let op = (read(OPERATION.index()).as_ref())
        .and_then(VectorMathOp::from_value)
        .unwrap_or_default();
    if op.gives_number() == vector_asked {
        return Some(if vector_asked {
            Value::Vector(Vector::ZERO)
        } else {
            Value::Float(0.0)
        });
    }
    let [reads_a, reads_b, reads_scale, reads_angle] = op.reads();
    let mut take = |input: usize, reads: bool| if reads { read(input) } else { None };
    let mut vector = |input: usize, reads: bool| {
        (take(input, reads).as_ref())
            .and_then(Vector::from_value)
            .unwrap_or(Vector::ZERO)
    };
    let (a, b) = (vector(A.index(), reads_a), vector(B.index(), reads_b));
    let mut number = |input: usize, reads: bool| {
        (take(input, reads).as_ref())
            .and_then(f64::from_value)
            .unwrap_or(0.0)
    };
    let scale = number(SCALE.index(), reads_scale);
    let angle = number(ANGLE.index(), reads_angle);
    let (vector, number) = apply(op, a, b, scale, angle);
    Some(if vector_asked {
        Value::Vector(vector)
    } else {
        Value::Float(number)
    })
}

/// `op` on `a` and `b`, `scale` and `angle`, what it reads of them ([`VectorMathOp`]): the
/// vector and the number it gives, 0 for a component that is no finite number.
pub fn apply(op: VectorMathOp, a: Vector, b: Vector, scale: f64, angle: f64) -> (Vector, f64) {
    let each = |f: fn(f64, f64) -> f64| Vector::new(f(a.x, b.x), f(a.y, b.y));
    let own = |f: fn(f64) -> f64| Vector::new(f(a.x), f(a.y));
    // Measured without squaring, which would lose the largest and smallest vectors.
    let length = |v: Vector| v.x.hypot(v.y);
    let direction = |v: Vector| {
        let length = length(v);
        if length > 0.0 {
            Vector::new(v.x / length, v.y / length)
        } else {
            Vector::ZERO
        }
    };
    let (vector, number) = match op {
        VectorMathOp::Add => (a + b, 0.0),
        VectorMathOp::Subtract => (a - b, 0.0),
        VectorMathOp::Multiply => (each(|a, b| a * b), 0.0),
        VectorMathOp::Divide => (each(|a, b| a / b), 0.0),
        VectorMathOp::Scale => (a * scale, 0.0),
        VectorMathOp::Absolute => (own(f64::abs), 0.0),
        VectorMathOp::Minimum => (each(f64::min), 0.0),
        VectorMathOp::Maximum => (each(f64::max), 0.0),
        VectorMathOp::Floor => (own(f64::floor), 0.0),
        VectorMathOp::Ceil => (own(f64::ceil), 0.0),
        VectorMathOp::Round => (own(f64::round), 0.0),
        VectorMathOp::Snap => (each(math::snap), 0.0),
        VectorMathOp::Length => (Vector::ZERO, length(a)),
        VectorMathOp::Distance => (Vector::ZERO, length(a - b)),
        VectorMathOp::DotProduct => (Vector::ZERO, a.dot(b)),
        VectorMathOp::CrossProduct => (Vector::ZERO, a.cross(b)),
        VectorMathOp::Normalize => (direction(a), 0.0),
        VectorMathOp::Rotate => {
            let (sin, cos) = angle.sin_cos();
            (
                Vector::new(a.x * cos - a.y * sin, a.x * sin + a.y * cos),
                0.0,
            )
        }
        VectorMathOp::Project => {
            let along = direction(b);
            (along * a.dot(along), 0.0)
        }
        VectorMathOp::Reflect => {
            let normal = direction(b);
            (a - normal * (2.0 * a.dot(normal)), 0.0)
        }
    };
    let vector = Vector::new(math::finite(vector.x), math::finite(vector.y));
    (vector, math::finite(number))
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn v(x: f64, y: f64) -> Vector {
        Vector::new(x, y)
    }

    /// The vector `op` gives for `a` and `b`, Scale 1 and Angle 0.
    fn vector(op: VectorMathOp, a: Vector, b: Vector) -> Vector {
        apply(op, a, b, 1.0, 0.0).0
    }

    /// The number `op` gives for `a` and `b`.
    fn number(op: VectorMathOp, a: Vector, b: Vector) -> f64 {
        apply(op, a, b, 1.0, 0.0).1
    }

    #[test]
    fn component_by_component() {
        let (a, b) = (v(3.0, -4.0), v(2.0, 8.0));
        assert_eq!(vector(VectorMathOp::Add, a, b), v(5.0, 4.0));
        assert_eq!(vector(VectorMathOp::Subtract, a, b), v(1.0, -12.0));
        assert_eq!(vector(VectorMathOp::Multiply, a, b), v(6.0, -32.0));
        assert_eq!(vector(VectorMathOp::Divide, a, b), v(1.5, -0.5));
        assert_eq!(vector(VectorMathOp::Minimum, a, b), v(2.0, -4.0));
        assert_eq!(vector(VectorMathOp::Maximum, a, b), v(3.0, 8.0));
        assert_eq!(vector(VectorMathOp::Absolute, a, b), v(3.0, 4.0));
        let c = v(-1.5, 2.5);
        assert_eq!(vector(VectorMathOp::Floor, c, b), v(-2.0, 2.0));
        assert_eq!(vector(VectorMathOp::Ceil, c, b), v(-1.0, 3.0));
        assert_eq!(vector(VectorMathOp::Round, c, b), v(-2.0, 3.0));
        assert_eq!(
            vector(VectorMathOp::Snap, v(7.5, -0.5), v(2.0, 2.0)),
            v(6.0, -2.0)
        );
        assert_eq!(apply(VectorMathOp::Scale, a, b, -2.0, 0.0).0, v(-6.0, 8.0));
    }

    #[test]
    fn measures_give_numbers() {
        let (a, b) = (v(3.0, 4.0), v(1.0, 2.0));
        assert_eq!(number(VectorMathOp::Length, a, b), 5.0);
        assert_eq!(number(VectorMathOp::Distance, a, v(0.0, 8.0)), 5.0);
        assert_eq!(number(VectorMathOp::DotProduct, a, b), 11.0);
        assert_eq!(number(VectorMathOp::CrossProduct, a, b), 2.0);
        // Their vector is none, and a vector's number 0.
        assert_eq!(vector(VectorMathOp::Length, a, b), Vector::ZERO);
        assert_eq!(number(VectorMathOp::Add, a, b), 0.0);
    }

    #[test]
    fn directions() {
        use core::f64::consts::FRAC_PI_2;

        let near = |got: Vector, expected: Vector| (got - expected).length() < 1e-12;
        let unit = vector(VectorMathOp::Normalize, v(3.0, 4.0), v(0.0, 0.0));
        assert!(near(unit, v(0.6, 0.8)), "{unit:?}");
        let turned = apply(
            VectorMathOp::Rotate,
            v(1.0, 2.0),
            v(9.0, 9.0),
            1.0,
            FRAC_PI_2,
        )
        .0;
        assert!(near(turned, v(-2.0, 1.0)), "{turned:?}");
        assert_eq!(
            vector(VectorMathOp::Project, v(3.0, 4.0), v(2.0, 0.0)),
            v(3.0, 0.0)
        );
        // Off a floor whose normal points up: the vertical part turns back.
        assert_eq!(
            vector(VectorMathOp::Reflect, v(3.0, -4.0), v(0.0, 2.0)),
            v(3.0, 4.0)
        );
    }

    #[test]
    fn what_is_no_number_gives_zero() {
        let a = v(1.0, 2.0);
        assert_eq!(vector(VectorMathOp::Divide, a, v(0.0, 2.0)), v(0.0, 1.0));
        assert_eq!(vector(VectorMathOp::Snap, a, Vector::ZERO), Vector::ZERO);
        assert_eq!(
            vector(VectorMathOp::Normalize, Vector::ZERO, a),
            Vector::ZERO
        );
        assert_eq!(vector(VectorMathOp::Project, a, Vector::ZERO), Vector::ZERO);
        // No normal: nothing to reflect off.
        assert_eq!(vector(VectorMathOp::Reflect, a, Vector::ZERO), a);
        let huge = v(1e308, 1e308);
        assert_eq!(number(VectorMathOp::DotProduct, huge, huge), 0.0);
    }
}
