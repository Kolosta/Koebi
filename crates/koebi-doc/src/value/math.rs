//! The operations of the Math and Vector Math nodes ([`crate::kinds::math`],
//! [`crate::kinds::vector_math`]): what each reads of the node's inputs, and what it gives.

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};

/// What a Math node does with its numbers A, B and C ([`crate::kinds::math::apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MathOp {
    /// A + B.
    #[default]
    Add,
    /// A − B.
    Subtract,
    /// A × B.
    Multiply,
    /// A ÷ B.
    Divide,
    /// A to the power B.
    Power,
    /// The logarithm of A in base B.
    Logarithm,
    /// The square root of A.
    SquareRoot,
    /// A without its sign.
    Absolute,
    /// The smaller of A and B.
    Minimum,
    /// The larger of A and B.
    Maximum,
    /// 1 when A and B lie within C of each other, else 0.
    Compare,
    /// The smaller of A and B, blended over a distance C.
    SmoothMinimum,
    /// The larger of A and B, blended over a distance C.
    SmoothMaximum,
    /// −1, 0 or 1, as A is negative, zero or positive.
    Sign,
    /// A to the nearest whole number, halves away from zero.
    Round,
    /// The largest whole number not above A.
    Floor,
    /// The smallest whole number not below A.
    Ceil,
    /// A without its fraction.
    Truncate,
    /// What A has beyond its floor, from 0 to 1, 1 left out.
    Fraction,
    /// What remains of A after dividing it by B, of A's sign.
    Modulo,
    /// A brought back into the range from B to C, C left out.
    Wrap,
    /// A down to a multiple of B's size.
    Snap,
    /// A going back and forth between 0 and B.
    PingPong,
    /// The sine of A, in radians.
    Sine,
    /// The cosine of A.
    Cosine,
    /// The tangent of A.
    Tangent,
    /// The angle whose sine is A.
    Arcsine,
    /// The angle whose cosine is A.
    Arccosine,
    /// The angle whose tangent is A.
    Arctangent,
    /// The angle of the point (B, A) from the x axis.
    Arctan2,
    /// A, in degrees, as radians.
    ToRadians,
    /// A, in radians, as degrees.
    ToDegrees,
}

impl MathOp {
    /// How many of A, B and C it reads: the first one, two or three.
    pub const fn operands(self) -> usize {
        match self {
            Self::SquareRoot
            | Self::Absolute
            | Self::Sign
            | Self::Round
            | Self::Floor
            | Self::Ceil
            | Self::Truncate
            | Self::Fraction
            | Self::Sine
            | Self::Cosine
            | Self::Tangent
            | Self::Arcsine
            | Self::Arccosine
            | Self::Arctangent
            | Self::ToRadians
            | Self::ToDegrees => 1,
            Self::Compare | Self::SmoothMinimum | Self::SmoothMaximum | Self::Wrap => 3,
            _ => 2,
        }
    }
}

impl SocketEnum for MathOp {
    const KIND: EnumKind = EnumKind::MathOp;
    const ALL: &'static [Self] = &[
        Self::Add,
        Self::Subtract,
        Self::Multiply,
        Self::Divide,
        Self::Power,
        Self::Logarithm,
        Self::SquareRoot,
        Self::Absolute,
        Self::Minimum,
        Self::Maximum,
        Self::Compare,
        Self::SmoothMinimum,
        Self::SmoothMaximum,
        Self::Sign,
        Self::Round,
        Self::Floor,
        Self::Ceil,
        Self::Truncate,
        Self::Fraction,
        Self::Modulo,
        Self::Wrap,
        Self::Snap,
        Self::PingPong,
        Self::Sine,
        Self::Cosine,
        Self::Tangent,
        Self::Arcsine,
        Self::Arccosine,
        Self::Arctangent,
        Self::Arctan2,
        Self::ToRadians,
        Self::ToDegrees,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(MathOp, MathOp);
impl Stored for MathOp {}

/// What a Vector Math node does with its vectors A and B, its Scale and its Angle
/// ([`crate::kinds::vector_math::apply`]): a vector, or a number for the measures.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VectorMathOp {
    /// A + B.
    #[default]
    Add,
    /// A − B.
    Subtract,
    /// A × B, component by component.
    Multiply,
    /// A ÷ B, component by component.
    Divide,
    /// A × Scale.
    Scale,
    /// A's components without their signs.
    Absolute,
    /// The smaller of each of A's and B's components.
    Minimum,
    /// The larger of each of A's and B's components.
    Maximum,
    /// Each of A's components down to a whole number.
    Floor,
    /// Each of A's components up to a whole number.
    Ceil,
    /// Each of A's components to the nearest whole number, halves away from zero.
    Round,
    /// Each of A's components down to a multiple of B's size.
    Snap,
    /// The length of A: a number.
    Length,
    /// The distance from A to B: a number.
    Distance,
    /// The dot product of A and B: a number.
    DotProduct,
    /// The cross product of A and B, its z alone: a number.
    CrossProduct,
    /// A at length 1, in its direction.
    Normalize,
    /// A turned by Angle about the origin.
    Rotate,
    /// A projected onto B's direction.
    Project,
    /// A reflected off a line across B, B its normal.
    Reflect,
}

impl VectorMathOp {
    /// Whether it gives a number (the Value output) rather than a vector.
    pub const fn gives_number(self) -> bool {
        matches!(
            self,
            Self::Length | Self::Distance | Self::DotProduct | Self::CrossProduct
        )
    }

    /// Which of A, B, Scale and Angle it reads, in that order.
    pub const fn reads(self) -> [bool; 4] {
        match self {
            Self::Scale => [true, false, true, false],
            Self::Rotate => [true, false, false, true],
            Self::Absolute
            | Self::Floor
            | Self::Ceil
            | Self::Round
            | Self::Length
            | Self::Normalize => [true, false, false, false],
            _ => [true, true, false, false],
        }
    }
}

impl SocketEnum for VectorMathOp {
    const KIND: EnumKind = EnumKind::VectorMathOp;
    const ALL: &'static [Self] = &[
        Self::Add,
        Self::Subtract,
        Self::Multiply,
        Self::Divide,
        Self::Scale,
        Self::Absolute,
        Self::Minimum,
        Self::Maximum,
        Self::Floor,
        Self::Ceil,
        Self::Round,
        Self::Snap,
        Self::Length,
        Self::Distance,
        Self::DotProduct,
        Self::CrossProduct,
        Self::Normalize,
        Self::Rotate,
        Self::Project,
        Self::Reflect,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(VectorMathOp, VectorMathOp);
impl Stored for VectorMathOp {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_operation_lies_at_its_index() {
        for (at, op) in MathOp::ALL.iter().enumerate() {
            assert_eq!(op.index() as usize, at);
            assert_eq!(MathOp::from_value(&op.into_value()), Some(*op));
        }
        for (at, op) in VectorMathOp::ALL.iter().enumerate() {
            assert_eq!(op.index() as usize, at);
            assert_eq!(VectorMathOp::from_value(&op.into_value()), Some(*op));
        }
    }

    #[test]
    fn operations_read_what_they_need() {
        assert_eq!(MathOp::Add.operands(), 2);
        assert_eq!(MathOp::Sine.operands(), 1);
        assert_eq!(MathOp::Wrap.operands(), 3);
        assert_eq!(VectorMathOp::Scale.reads(), [true, false, true, false]);
        assert_eq!(VectorMathOp::Rotate.reads(), [true, false, false, true]);
        assert!(VectorMathOp::DotProduct.gives_number());
        assert!(!VectorMathOp::Normalize.gives_number());
    }
}
