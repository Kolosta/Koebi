//! A Math node: a number computed from the numbers A, B and C by an operation ([`MathOp`]),
//! clamped between 0 and 1 when asked. The graph alone decides it: evaluation and what an editor
//! shows of an input it drives read it alike ([`apply`]). Muted, it gives A.
//!
//! A result that is no finite number gives 0: a division by zero, the logarithm or the square
//! root of a negative, an arcsine beyond ±1. Angles are in radians.

use super::*;
use crate::value::MathOp;

kind!(Math);
/// What it does.
pub const OPERATION: In<Math, MathOp> = In::new(0);
/// The first number.
pub const A: In<Math, f64> = In::new(1);
/// The second number.
pub const B: In<Math, f64> = In::new(2);
/// The third number: a range's end, a tolerance, a distance.
pub const C: In<Math, f64> = In::new(3);
/// Whether the result is clamped between 0 and 1.
pub const CLAMP: In<Math, bool> = In::new(4);
/// The result.
pub const VALUE: Out<Math, f64> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.math.math",
    name: "Math",
    family: Family::Math,
    inputs: &[
        OPERATION
            .decl("Operation")
            .initial(Initial::Enum(EnumKind::MathOp, 0)),
        A.decl("A").initial(Initial::Float(0.5)),
        B.decl("B").initial(Initial::Float(0.5)),
        C.decl("C").initial(Initial::Float(0.5)),
        CLAMP.decl("Clamp").initial(Initial::Bool(false)),
    ],
    outputs: &[VALUE.decl("Value")],
};

/// What output `output` gives, `read` giving the value each input takes: the operation read
/// first, then only the numbers it uses ([`MathOp::operands`]), each 0 when it gives none.
/// `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != VALUE.index() {
        return None;
    }
    let op = (read(OPERATION.index()).as_ref())
        .and_then(MathOp::from_value)
        .unwrap_or_default();
    let mut operands = [0.0; 3];
    for (operand, input) in operands.iter_mut().zip([A, B, C]).take(op.operands()) {
        *operand = (read(input.index()).as_ref())
            .and_then(f64::from_value)
            .unwrap_or(0.0);
    }
    let clamp = (read(CLAMP.index()).as_ref())
        .and_then(bool::from_value)
        .unwrap_or(false);
    Some(Value::Float(apply(op, operands, clamp)))
}

/// `op` on `a`, `b` and `c`, what it reads of them ([`MathOp`]), clamped between 0 and 1 when
/// `clamp`; 0 for a result that is no finite number.
pub fn apply(op: MathOp, [a, b, c]: [f64; 3], clamp: bool) -> f64 {
    let result = match op {
        MathOp::Add => a + b,
        MathOp::Subtract => a - b,
        MathOp::Multiply => a * b,
        MathOp::Divide => a / b,
        MathOp::Power => a.powf(b),
        MathOp::Logarithm => a.ln() / b.ln(),
        MathOp::SquareRoot => a.sqrt(),
        MathOp::Absolute => a.abs(),
        MathOp::Minimum => a.min(b),
        MathOp::Maximum => a.max(b),
        MathOp::Compare => f64::from(u8::from((a - b).abs() <= c.abs())),
        MathOp::SmoothMinimum => smooth_minimum(a, b, c),
        MathOp::SmoothMaximum => -smooth_minimum(-a, -b, c),
        MathOp::Sign => sign(a),
        MathOp::Round => a.round(),
        MathOp::Floor => a.floor(),
        MathOp::Ceil => a.ceil(),
        MathOp::Truncate => a.trunc(),
        MathOp::Fraction => (a - a.floor()).min(BELOW_ONE),
        MathOp::Modulo => a % b,
        MathOp::Wrap => wrap(a, b, c),
        MathOp::Snap => snap(a, b),
        MathOp::PingPong => ping_pong(a, b),
        MathOp::Sine => a.sin(),
        MathOp::Cosine => a.cos(),
        MathOp::Tangent => a.tan(),
        MathOp::Arcsine => a.asin(),
        MathOp::Arccosine => a.acos(),
        MathOp::Arctangent => a.atan(),
        MathOp::Arctan2 => a.atan2(b),
        MathOp::ToRadians => a.to_radians(),
        MathOp::ToDegrees => a.to_degrees(),
    };
    let result = finite(result);
    if clamp {
        result.clamp(0.0, 1.0)
    } else {
        result
    }
}

/// The largest number below 1: a fraction rounding up to 1 stays below it.
const BELOW_ONE: f64 = 1.0 - f64::EPSILON / 2.0;

/// `a` down to a multiple of `step`'s size: 0 for no step.
pub(crate) fn snap(a: f64, step: f64) -> f64 {
    let step = step.abs();
    (a / step).floor() * step
}

/// `value`, or 0 when it is no finite number.
pub(crate) const fn finite(value: f64) -> f64 {
    if value.is_finite() { value } else { 0.0 }
}

/// −1, 0 or 1, as `a` is negative, zero or positive.
fn sign(a: f64) -> f64 {
    if a > 0.0 {
        1.0
    } else if a < 0.0 {
        -1.0
    } else {
        0.0
    }
}

/// The smaller of `a` and `b`, the corner between them rounded over `distance`: a cubic blend
/// within it, the smaller one beyond.
fn smooth_minimum(a: f64, b: f64, distance: f64) -> f64 {
    let distance = distance.abs();
    if distance == 0.0 {
        return a.min(b);
    }
    let h = (distance - (a - b).abs()).max(0.0) / distance;
    a.min(b) - h * h * h * distance / 6.0
}

/// `a` brought back into the range from `start` to `end`, the end left out; `start` for an
/// empty range, `a` for one too wide for a number.
fn wrap(a: f64, start: f64, end: f64) -> f64 {
    let range = end - start;
    if range == 0.0 {
        return start;
    }
    if !range.is_finite() {
        return a;
    }
    let wrapped = a - range * ((a - start) / range).floor();
    // Rounding may land on the end, which belongs to the next turn.
    let past = if range > 0.0 {
        wrapped >= end
    } else {
        wrapped <= end
    };
    if past { start } else { wrapped }
}

/// `a` going back and forth between 0 and `length`: 0 for no length, `a`'s size for one too
/// long for a number.
fn ping_pong(a: f64, length: f64) -> f64 {
    if length == 0.0 {
        return 0.0;
    }
    let period = length * 2.0;
    if !period.is_finite() {
        return a.abs();
    }
    let at = (a - length) / period;
    ((at - at.floor()) * period - length).abs()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `op` on `a` and `b`, C at 0, unclamped.
    fn of(op: MathOp, a: f64, b: f64) -> f64 {
        apply(op, [a, b, 0.0], false)
    }

    #[test]
    fn arithmetic() {
        assert_eq!(of(MathOp::Add, 2.0, 3.0), 5.0);
        assert_eq!(of(MathOp::Subtract, 2.0, 3.0), -1.0);
        assert_eq!(of(MathOp::Multiply, 2.0, 3.0), 6.0);
        assert_eq!(of(MathOp::Divide, 3.0, 2.0), 1.5);
        assert_eq!(of(MathOp::Power, 2.0, 10.0), 1024.0);
        assert!((of(MathOp::Logarithm, 8.0, 2.0) - 3.0).abs() < 1e-12);
        assert_eq!(of(MathOp::SquareRoot, 9.0, 0.0), 3.0);
        assert_eq!(of(MathOp::Absolute, -4.5, 0.0), 4.5);
    }

    #[test]
    fn what_is_no_number_gives_zero() {
        assert_eq!(of(MathOp::Divide, 1.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Logarithm, -1.0, 2.0), 0.0);
        assert_eq!(of(MathOp::Logarithm, 8.0, 1.0), 0.0);
        assert_eq!(of(MathOp::SquareRoot, -1.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Power, -8.0, 0.5), 0.0);
        assert_eq!(of(MathOp::Power, 10.0, 400.0), 0.0);
        assert_eq!(of(MathOp::Modulo, 1.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Snap, 1.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Arcsine, 2.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Arccosine, -2.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Add, f64::INFINITY, 1.0), 0.0);
    }

    #[test]
    fn comparisons() {
        assert_eq!(of(MathOp::Minimum, 2.0, -3.0), -3.0);
        assert_eq!(of(MathOp::Maximum, 2.0, -3.0), 2.0);
        assert_eq!(apply(MathOp::Compare, [1.0, 1.05, 0.1], false), 1.0);
        assert_eq!(apply(MathOp::Compare, [1.0, 1.5, 0.1], false), 0.0);
        assert_eq!(apply(MathOp::Compare, [1.0, 1.0, 0.0], false), 1.0);
        // Beyond the distance, the plain minimum and maximum; at equal values, a blend below.
        assert_eq!(apply(MathOp::SmoothMinimum, [0.0, 5.0, 1.0], false), 0.0);
        assert_eq!(apply(MathOp::SmoothMaximum, [0.0, 5.0, 1.0], false), 5.0);
        let blended = apply(MathOp::SmoothMinimum, [1.0, 1.0, 0.6], false);
        assert!((blended - 0.9).abs() < 1e-12);
        let blended = apply(MathOp::SmoothMaximum, [1.0, 1.0, 0.6], false);
        assert!((blended - 1.1).abs() < 1e-12);
        assert_eq!(apply(MathOp::SmoothMinimum, [2.0, 3.0, 0.0], false), 2.0);
        assert_eq!(of(MathOp::Sign, -0.5, 0.0), -1.0);
        assert_eq!(of(MathOp::Sign, 0.0, 0.0), 0.0);
        assert_eq!(of(MathOp::Sign, 3.0, 0.0), 1.0);
    }

    #[test]
    fn rounding() {
        assert_eq!(of(MathOp::Round, 2.5, 0.0), 3.0);
        assert_eq!(of(MathOp::Round, -2.5, 0.0), -3.0);
        assert_eq!(of(MathOp::Floor, -1.5, 0.0), -2.0);
        assert_eq!(of(MathOp::Ceil, -1.5, 0.0), -1.0);
        assert_eq!(of(MathOp::Truncate, -1.5, 0.0), -1.0);
        assert_eq!(of(MathOp::Fraction, -1.25, 0.0), 0.75);
        assert_eq!(of(MathOp::Modulo, -7.0, 3.0), -1.0);
        assert_eq!(of(MathOp::Modulo, 7.0, 3.0), 1.0);
        assert_eq!(apply(MathOp::Wrap, [7.0, 2.0, 5.0], false), 4.0);
        assert_eq!(apply(MathOp::Wrap, [1.0, 2.0, 5.0], false), 4.0);
        assert_eq!(apply(MathOp::Wrap, [5.0, 2.0, 5.0], false), 2.0);
        assert_eq!(apply(MathOp::Wrap, [7.0, 2.0, 2.0], false), 2.0);
        assert_eq!(of(MathOp::Snap, 7.5, 2.0), 6.0);
        assert_eq!(of(MathOp::Snap, -0.5, 2.0), -2.0);
        assert_eq!(of(MathOp::Snap, 7.5, -2.0), 6.0);
        assert_eq!(of(MathOp::PingPong, 0.5, 2.0), 0.5);
        assert_eq!(of(MathOp::PingPong, 3.0, 2.0), 1.0);
        assert_eq!(of(MathOp::PingPong, 5.0, 2.0), 1.0);
        assert_eq!(of(MathOp::PingPong, -1.0, 2.0), 1.0);
        assert_eq!(of(MathOp::PingPong, 3.0, 0.0), 0.0);
    }

    #[test]
    fn ranges_hold_at_their_edges() {
        // A fraction of a tiny negative stays below 1, and a wrap never gives its end.
        let fraction = of(MathOp::Fraction, -1e-17, 0.0);
        assert!((0.0..1.0).contains(&fraction), "{fraction}");
        for a in [-1e-17, -3.0 - 1e-16, 1e15 + 0.5, -0.1] {
            let wrapped = apply(MathOp::Wrap, [a, 0.0, 1.0], false);
            assert!((0.0..1.0).contains(&wrapped), "{a}: {wrapped}");
        }
        // Ranges too wide for a number keep what lies in them.
        assert_eq!(apply(MathOp::Wrap, [5.0, -1e308, 1e308], false), 5.0);
        assert_eq!(of(MathOp::PingPong, 5.0, 1e308), 5.0);
    }

    #[test]
    fn computed_reads_only_the_numbers_its_operation_uses() {
        let mut asked = Vec::new();
        let values = [
            MathOp::SquareRoot.into_value(),
            Value::Float(16.0),
            Value::Float(1.0),
            Value::Float(1.0),
            Value::Bool(false),
        ];
        let value = computed(VALUE.index(), |index| {
            asked.push(index);
            values.get(index).cloned()
        });
        assert_eq!(value, Some(Value::Float(4.0)));
        assert_eq!(asked, [OPERATION.index(), A.index(), CLAMP.index()]);
        assert_eq!(computed(1, |_| None), None);
    }

    #[test]
    fn trigonometry_and_angles() {
        use core::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI};

        let near = |value: f64, expected: f64| (value - expected).abs() < 1e-12;
        assert!(near(of(MathOp::Sine, FRAC_PI_2, 0.0), 1.0));
        assert!(near(of(MathOp::Cosine, PI, 0.0), -1.0));
        assert!(near(of(MathOp::Tangent, FRAC_PI_4, 0.0), 1.0));
        assert!(near(of(MathOp::Arcsine, 1.0, 0.0), FRAC_PI_2));
        assert!(near(of(MathOp::Arccosine, 1.0, 0.0), 0.0));
        assert!(near(of(MathOp::Arctangent, 1.0, 0.0), FRAC_PI_4));
        assert!(near(of(MathOp::Arctan2, 1.0, -1.0), 3.0 * FRAC_PI_4));
        assert!(near(of(MathOp::ToRadians, 180.0, 0.0), PI));
        assert!(near(of(MathOp::ToDegrees, FRAC_PI_2, 0.0), 90.0));
    }

    #[test]
    fn clamping_keeps_results_between_zero_and_one() {
        assert_eq!(apply(MathOp::Add, [0.75, 0.5, 0.0], true), 1.0);
        assert_eq!(apply(MathOp::Subtract, [0.25, 0.5, 0.0], true), 0.0);
        assert_eq!(apply(MathOp::Multiply, [0.5, 0.5, 0.0], true), 0.25);
        assert_eq!(apply(MathOp::Divide, [1.0, 0.0, 0.0], true), 0.0);
    }

    #[test]
    fn every_operation_gives_a_finite_number_for_any_input() {
        let samples = [-1e308, -2.0, -1.0, -0.5, 0.0, 0.5, 1.0, 2.0, 1e308];
        for &op in <MathOp as crate::SocketEnum>::ALL {
            for a in samples {
                for b in samples {
                    for c in samples {
                        assert!(
                            apply(op, [a, b, c], false).is_finite(),
                            "{op:?} {a} {b} {c}"
                        );
                    }
                }
            }
        }
    }
}
