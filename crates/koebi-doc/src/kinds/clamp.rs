//! A Clamp node: a number kept between a Min and a Max, read as its mode says ([`ClampMode`]).
//! The graph alone decides it: evaluation and what an editor shows of an input it drives read
//! it alike ([`apply`]). Muted, it gives its Value.

use super::*;
use crate::value::ClampMode;

kind!(Clamp);
/// How it reads Min and Max.
pub const MODE: In<Clamp, ClampMode> = In::new(0);
/// The number it keeps within the bounds.
pub const VALUE: In<Clamp, f64> = In::new(1);
/// The least it gives.
pub const MIN: In<Clamp, f64> = In::new(2);
/// The most it gives.
pub const MAX: In<Clamp, f64> = In::new(3);
/// The number kept within the bounds.
pub const RESULT: Out<Clamp, f64> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.math.clamp",
    name: "Clamp",
    family: Family::Math,
    inputs: &[
        MODE.decl("Mode")
            .initial(Initial::Enum(EnumKind::ClampMode, 0)),
        VALUE.decl("Value").initial(Initial::Float(1.0)),
        MIN.decl("Min").initial(Initial::Float(0.0)),
        MAX.decl("Max").initial(Initial::Float(1.0)),
    ],
    outputs: &[RESULT.decl("Result")],
};

/// What output `output` gives, `read` giving the value each input takes, each 0 when it gives
/// none. `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != RESULT.index() {
        return None;
    }
    let mode = (read(MODE.index()).as_ref())
        .and_then(ClampMode::from_value)
        .unwrap_or_default();
    let mut number = |input: In<Clamp, f64>| {
        (read(input.index()).as_ref())
            .and_then(f64::from_value)
            .unwrap_or(0.0)
    };
    let (value, min, max) = (number(VALUE), number(MIN), number(MAX));
    Some(Value::Float(apply(mode, value, min, max)))
}

/// `value` kept between `min` and `max` as `mode` reads them: Min then Max, so that a Min above
/// Max gives Max, or between whichever is the smaller and the larger. A result that is no
/// finite number gives 0.
#[must_use]
pub fn apply(mode: ClampMode, value: f64, min: f64, max: f64) -> f64 {
    let result = match mode {
        ClampMode::MinMax => value.max(min).min(max),
        ClampMode::Range => value.max(min.min(max)).min(max.max(min)),
    };
    if result.is_finite() { result } else { 0.0 }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn min_max_takes_max_last_and_range_either_way() {
        assert_eq!(apply(ClampMode::MinMax, 5.0, 0.0, 1.0), 1.0);
        assert_eq!(apply(ClampMode::MinMax, -5.0, 0.0, 1.0), 0.0);
        assert_eq!(apply(ClampMode::MinMax, 0.5, 0.0, 1.0), 0.5);
        // Min above Max: Max wins, or the range holds either way.
        assert_eq!(apply(ClampMode::MinMax, 0.5, 2.0, 1.0), 1.0);
        assert_eq!(apply(ClampMode::Range, 1.5, 2.0, 1.0), 1.5);
        assert_eq!(apply(ClampMode::Range, 3.0, 2.0, 1.0), 2.0);
        assert_eq!(
            apply(ClampMode::Range, f64::INFINITY, 0.0, f64::INFINITY),
            0.0
        );
    }

    #[test]
    fn it_computes_its_result_alone() {
        let read = |index: usize| KIND.inputs.get(index).map(|input| input.initial.value());
        assert_eq!(computed(RESULT.index(), read), Some(Value::Float(1.0)));
        assert_eq!(computed(1, |_| None), None);
    }
}
