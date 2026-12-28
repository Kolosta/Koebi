//! A Combine XY node: a vector made of two numbers, its X and its Y, a part that is no finite
//! number 0. The graph alone decides it: evaluation and what an editor shows of an input it
//! drives read it alike. Muted, it gives nothing: none of its inputs is a vector.

use super::*;
use crate::kinds::math::finite;

kind!(CombineXy);
/// The vector's X.
pub const X: In<CombineXy, f64> = In::new(0);
/// The vector's Y.
pub const Y: In<CombineXy, f64> = In::new(1);
/// The vector.
pub const VECTOR: Out<CombineXy, Vector> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.convert.combine_xy",
    name: "Combine XY",
    family: Family::Conversion,
    inputs: &[
        X.decl("X").initial(Initial::Float(0.0)),
        Y.decl("Y").initial(Initial::Float(0.0)),
    ],
    outputs: &[VECTOR.decl("Vector")],
};

/// What output `output` gives, `read` giving the value each input takes, each 0 when it gives
/// none. `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output != VECTOR.index() {
        return None;
    }
    let mut number = |input: In<CombineXy, f64>| {
        (read(input.index()).as_ref())
            .and_then(f64::from_value)
            .unwrap_or(0.0)
    };
    let x = finite(number(X));
    Some(Value::Vector(Vector::new(x, finite(number(Y)))))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_vector_is_its_x_and_its_y() {
        let read = |index: usize| Some(Value::Float([3.0, -4.0][index]));
        assert_eq!(
            computed(VECTOR.index(), read),
            Some(Value::Vector(Vector::new(3.0, -4.0)))
        );
        assert_eq!(
            computed(VECTOR.index(), |_| None),
            Some(Value::Vector(Vector::ZERO))
        );
        let read = |_| Some(Value::Float(f64::NAN));
        assert_eq!(
            computed(VECTOR.index(), read),
            Some(Value::Vector(Vector::ZERO))
        );
        assert_eq!(computed(1, |_| None), None);
    }
}
