//! A Float to Integer node: a number made a whole number, rounded as its mode says
//! ([`Rounding`]), past the whole numbers' ends their end, and what is no number 0. The graph
//! alone decides it: evaluation and what an editor shows of an input it drives read it alike
//! ([`apply`]). Muted, it gives nothing: none of its inputs is a whole number.

use super::*;
use crate::value::Rounding;

kind!(FloatToInt);
/// How it rounds.
pub const ROUNDING: In<FloatToInt, Rounding> = In::new(0);
/// The number it rounds.
pub const VALUE: In<FloatToInt, f64> = In::new(1);
/// The whole number.
pub const INTEGER: Out<FloatToInt, i64> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.convert.float_to_int",
    name: "Float to Integer",
    family: Family::Conversion,
    inputs: &[
        ROUNDING
            .decl("Rounding")
            .initial(Initial::Enum(EnumKind::Rounding, 0)),
        VALUE.decl("Value").initial(Initial::Float(0.0)),
    ],
    outputs: &[INTEGER.decl("Integer")],
};

/// What output `output` gives, `read` giving the value each input takes, round and 0 when they
/// give none. `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != INTEGER.index() {
        return None;
    }
    let rounding = (read(ROUNDING.index()).as_ref())
        .and_then(Rounding::from_value)
        .unwrap_or_default();
    let value = (read(VALUE.index()).as_ref())
        .and_then(f64::from_value)
        .unwrap_or(0.0);
    Some(Value::Int(apply(rounding, value)))
}

/// `value` rounded by `rounding` to a whole number: past the whole numbers' ends their end, and
/// what is no number 0.
#[must_use]
pub fn apply(rounding: Rounding, value: f64) -> i64 {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "rounded first; the cast saturates at the ends and takes NaN to 0"
    )]
    let whole = rounding.apply(value) as i64;
    whole
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_rounds_as_asked_and_saturates_at_the_ends() {
        assert_eq!(apply(Rounding::Round, 2.5), 3);
        assert_eq!(apply(Rounding::Floor, -2.5), -3);
        assert_eq!(apply(Rounding::Ceil, 2.1), 3);
        assert_eq!(apply(Rounding::Truncate, -2.9), -2);
        assert_eq!(apply(Rounding::Round, 1e30), i64::MAX);
        assert_eq!(apply(Rounding::Round, f64::NEG_INFINITY), i64::MIN);
        assert_eq!(apply(Rounding::Round, f64::NAN), 0);
    }

    #[test]
    fn it_computes_from_its_inputs_or_their_initial_values() {
        let read = |index: usize| KIND.inputs.get(index).map(|input| input.initial.value());
        assert_eq!(computed(INTEGER.index(), read), Some(Value::Int(0)));
        let read = |index: usize| {
            [Rounding::Floor.into_value(), Value::Float(-0.5)]
                .get(index)
                .cloned()
        };
        assert_eq!(computed(INTEGER.index(), read), Some(Value::Int(-1)));
        assert_eq!(computed(1, |_| None), None);
    }
}
