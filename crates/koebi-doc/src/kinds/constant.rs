//! Value nodes of a whole number, a boolean, an angle, a length and a string, beside those of a
//! number, a vector and a color: each gives its input, which its field sets, as its output.

use super::*;
use crate::value::Text;

/// A whole number.
pub mod integer {
    use super::*;
    kind!(IntegerValue);
    /// The whole number, and its output.
    pub const VALUE: In<IntegerValue, i64> = In::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.int",
        name: "Integer",
        family: Family::Value,
        inputs: &[VALUE
            .decl("Integer")
            .initial(Initial::Int(0))
            .pass_through()],
        outputs: &[],
    };
}

/// True or false.
pub mod boolean {
    use super::*;
    kind!(BooleanValue);
    /// The boolean, and its output.
    pub const VALUE: In<BooleanValue, bool> = In::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.bool",
        name: "Boolean",
        family: Family::Value,
        inputs: &[VALUE
            .decl("Boolean")
            .initial(Initial::Bool(false))
            .pass_through()],
        outputs: &[],
    };
}

/// An angle, in radians, its field in degrees.
pub mod angle {
    use super::*;
    kind!(AngleValue);
    /// The angle, and its output.
    pub const VALUE: In<AngleValue, f64> = In::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.angle",
        name: "Angle",
        family: Family::Value,
        inputs: &[VALUE
            .decl("Angle")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(0.0))
            .pass_through()],
        outputs: &[],
    };
}

/// A length, in document units, its field in the document's.
pub mod length {
    use super::*;
    kind!(LengthValue);
    /// The length, and its output.
    pub const VALUE: In<LengthValue, f64> = In::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.length",
        name: "Length",
        family: Family::Value,
        inputs: &[VALUE
            .decl("Length")
            .quantity(Quantity::Length)
            .initial(Initial::Float(10.0))
            .pass_through()],
        outputs: &[],
    };
}

/// A string of text.
pub mod string {
    use super::*;
    kind!(StringValue);
    /// The string, and its output.
    pub const VALUE: In<StringValue, Text> = In::new(0);
    /// Its definition.
    pub const KIND: &NodeKind = &NodeKind {
        id: "koebi.value.string",
        name: "String",
        family: Family::Value,
        inputs: &[VALUE
            .decl("String")
            .initial(Initial::Text(""))
            .pass_through()],
        outputs: &[],
    };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::SocketType;

    #[test]
    fn each_gives_its_input_of_its_type() {
        for (kind, ty) in [
            (integer::KIND, SocketType::Int),
            (boolean::KIND, SocketType::Bool),
            (angle::KIND, SocketType::Float),
            (length::KIND, SocketType::Float),
            (string::KIND, SocketType::Text),
        ] {
            assert_eq!(kind.output_count(), 1, "{}", kind.id);
            assert_eq!(kind.output_type(0), Some(ty), "{}", kind.id);
            assert_eq!(kind.pass_through_of(0), Some(0), "{}", kind.id);
            assert_eq!(kind.inputs[0].initial.value().socket_type(), Some(ty));
        }
        assert_eq!(angle::KIND.inputs[0].quantity, Quantity::Angle);
        assert_eq!(length::KIND.inputs[0].quantity, Quantity::Length);
        assert_eq!(
            string::KIND.inputs[0].initial.value(),
            Value::Text(Text("".into()))
        );
    }
}
