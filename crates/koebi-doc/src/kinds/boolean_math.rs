//! A Boolean Math node: a boolean computed from the booleans A and B by an operation
//! ([`BooleanMathOp`]). The graph alone decides it: evaluation and what an editor shows of an
//! input it drives read it alike ([`apply`]). Muted, it gives A.

use super::*;
use crate::value::BooleanMathOp;

kind!(BooleanMath);
/// What it does.
pub const OPERATION: In<BooleanMath, BooleanMathOp> = In::new(0);
/// The first boolean.
pub const A: In<BooleanMath, bool> = In::new(1);
/// The second boolean.
pub const B: In<BooleanMath, bool> = In::new(2);
/// The result.
pub const BOOLEAN: Out<BooleanMath, bool> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.logic.boolean",
    name: "Boolean Math",
    family: Family::Logic,
    inputs: &[
        OPERATION
            .decl("Operation")
            .initial(Initial::Enum(EnumKind::BooleanMathOp, 0)),
        A.decl("A").initial(Initial::Bool(false)),
        B.decl("B").initial(Initial::Bool(false)),
    ],
    outputs: &[BOOLEAN.decl("Boolean")],
};

/// What output `output` gives, `read` giving the value each input takes: the operation read
/// first, then A, then B when it uses it; a boolean that gives none does not hold. `None` for
/// an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != BOOLEAN.index() {
        return None;
    }
    let op = (read(OPERATION.index()).as_ref())
        .and_then(BooleanMathOp::from_value)
        .unwrap_or_default();
    let mut boolean = |input: usize| {
        (read(input).as_ref())
            .and_then(bool::from_value)
            .unwrap_or(false)
    };
    let a = boolean(A.index());
    let b = op.reads_b() && boolean(B.index());
    Some(Value::Bool(apply(op, a, b)))
}

/// `op` on `a` and `b`.
#[must_use]
pub const fn apply(op: BooleanMathOp, a: bool, b: bool) -> bool {
    match op {
        BooleanMathOp::And => a && b,
        BooleanMathOp::Or => a || b,
        BooleanMathOp::Not => !a,
        BooleanMathOp::Nand => !(a && b),
        BooleanMathOp::Nor => !(a || b),
        BooleanMathOp::Xor => a != b,
        BooleanMathOp::Xnor => a == b,
        BooleanMathOp::Imply => !a || b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What `op` gives for (false, false), (false, true), (true, false) and (true, true).
    fn table(op: BooleanMathOp) -> [bool; 4] {
        [(false, false), (false, true), (true, false), (true, true)].map(|(a, b)| apply(op, a, b))
    }

    #[test]
    fn every_operation_gives_its_truth_table() {
        assert_eq!(table(BooleanMathOp::And), [false, false, false, true]);
        assert_eq!(table(BooleanMathOp::Or), [false, true, true, true]);
        assert_eq!(table(BooleanMathOp::Not), [true, true, false, false]);
        assert_eq!(table(BooleanMathOp::Nand), [true, true, true, false]);
        assert_eq!(table(BooleanMathOp::Nor), [true, false, false, false]);
        assert_eq!(table(BooleanMathOp::Xor), [false, true, true, false]);
        assert_eq!(table(BooleanMathOp::Xnor), [true, false, false, true]);
        assert_eq!(table(BooleanMathOp::Imply), [true, true, false, true]);
    }

    #[test]
    fn not_reads_no_b() {
        let mut asked = Vec::new();
        let values = [
            BooleanMathOp::Not.into_value(),
            Value::Bool(true),
            Value::Bool(true),
        ];
        let value = computed(BOOLEAN.index(), |index| {
            asked.push(index);
            values.get(index).cloned()
        });
        assert_eq!(value, Some(Value::Bool(false)));
        assert_eq!(asked, [OPERATION.index(), A.index()]);
        assert_eq!(computed(1, |_| None), None);
    }
}
