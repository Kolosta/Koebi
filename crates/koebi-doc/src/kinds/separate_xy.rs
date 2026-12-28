//! A Separate XY node: a vector's two numbers, its X and its Y, a part that is no finite number
//! 0. The graph alone decides it: evaluation and what an editor shows of an input it drives read
//! it alike. Muted, it gives nothing: its input is no number.

use super::*;
use crate::kinds::math::finite;

kind!(SeparateXy);
/// The vector it takes apart.
pub const VECTOR: In<SeparateXy, Vector> = In::new(0);
/// Its X.
pub const X: Out<SeparateXy, f64> = Out::new(0);
/// Its Y.
pub const Y: Out<SeparateXy, f64> = Out::new(1);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.convert.separate_xy",
    name: "Separate XY",
    family: Family::Conversion,
    inputs: &[VECTOR.decl("Vector").initial(Initial::Vector(0.0, 0.0))],
    outputs: &[X.decl("X"), Y.decl("Y")],
};

/// What output `output` gives, `read` giving the value its input takes, the zero vector when it
/// gives none. `None` for an output it does not have.
pub(crate) fn computed(
    output: usize,
    mut read: impl FnMut(usize) -> Option<Value>,
) -> Option<Value> {
    if output > Y.index() {
        return None;
    }
    let vector = (read(VECTOR.index()).as_ref())
        .and_then(Vector::from_value)
        .unwrap_or(Vector::ZERO);
    Some(Value::Float(finite(if output == X.index() {
        vector.x
    } else {
        vector.y
    })))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_outputs_are_its_vector_s_x_and_y() {
        let read = |_| Some(Value::Vector(Vector::new(3.0, -4.0)));
        assert_eq!(computed(X.index(), read), Some(Value::Float(3.0)));
        assert_eq!(computed(Y.index(), read), Some(Value::Float(-4.0)));
        assert_eq!(computed(Y.index(), |_| None), Some(Value::Float(0.0)));
        let read = |_| Some(Value::Vector(Vector::new(f64::INFINITY, f64::NAN)));
        assert_eq!(computed(X.index(), read), Some(Value::Float(0.0)));
        assert_eq!(computed(Y.index(), read), Some(Value::Float(0.0)));
        // An output it does not have reads nothing.
        let mut asked = false;
        assert_eq!(
            computed(2, |_| {
                asked = true;
                None
            }),
            None
        );
        assert!(!asked);
    }
}
