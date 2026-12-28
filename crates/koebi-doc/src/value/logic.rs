//! The choices of the logic nodes ([`crate::kinds::boolean_math`], [`crate::kinds::compare`]):
//! what a Boolean Math node does with its booleans, and how a Compare node compares numbers,
//! vectors and colors.

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};

/// What a Boolean Math node does with its booleans A and B
/// ([`crate::kinds::boolean_math::apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum BooleanMathOp {
    /// Whether A and B both hold.
    #[default]
    And,
    /// Whether A or B holds.
    Or,
    /// Whether A does not hold: B is not read.
    Not,
    /// Whether A and B do not both hold.
    Nand,
    /// Whether neither A nor B holds.
    Nor,
    /// Whether exactly one of A and B holds.
    Xor,
    /// Whether A and B both hold or both do not.
    Xnor,
    /// Whether B holds whenever A does.
    Imply,
}

impl BooleanMathOp {
    /// Whether it reads B.
    #[must_use]
    pub const fn reads_b(self) -> bool {
        !matches!(self, Self::Not)
    }
}

impl SocketEnum for BooleanMathOp {
    const KIND: EnumKind = EnumKind::BooleanMathOp;
    const ALL: &'static [Self] = &[
        Self::And,
        Self::Or,
        Self::Not,
        Self::Nand,
        Self::Nor,
        Self::Xor,
        Self::Xnor,
        Self::Imply,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(BooleanMathOp, BooleanMathOp);
impl Stored for BooleanMathOp {}

/// How a Compare node of numbers, whole numbers or vectors compares A with B
/// ([`crate::kinds::compare`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum CompareOp {
    /// A < B.
    #[default]
    LessThan,
    /// A ≤ B.
    LessEqual,
    /// A > B.
    GreaterThan,
    /// A ≥ B.
    GreaterEqual,
    /// A = B, within the node's Epsilon for numbers and vectors.
    Equal,
    /// A ≠ B, beyond the node's Epsilon for numbers and vectors.
    NotEqual,
}

impl CompareOp {
    /// Whether it reads an Epsilon: equality.
    #[must_use]
    pub const fn uses_epsilon(self) -> bool {
        matches!(self, Self::Equal | Self::NotEqual)
    }
}

impl SocketEnum for CompareOp {
    const KIND: EnumKind = EnumKind::CompareOp;
    const ALL: &'static [Self] = &[
        Self::LessThan,
        Self::LessEqual,
        Self::GreaterThan,
        Self::GreaterEqual,
        Self::Equal,
        Self::NotEqual,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(CompareOp, CompareOp);
impl Stored for CompareOp {}

/// What a Compare node of vectors compares ([`crate::kinds::compare::vector`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum VectorCompareMode {
    /// Each component of A with B's: true when both hold; Not Equal when either differs.
    #[default]
    ElementWise,
    /// The lengths of A and B.
    Length,
    /// The averages of A's and B's components.
    Average,
    /// The dot product of A and B with C.
    DotProduct,
    /// The angle between A and B, from none to a half turn, with Angle.
    Direction,
}

impl VectorCompareMode {
    /// Whether it reads C: a dot product.
    #[must_use]
    pub const fn reads_c(self) -> bool {
        matches!(self, Self::DotProduct)
    }

    /// Whether it reads Angle: a direction.
    #[must_use]
    pub const fn reads_angle(self) -> bool {
        matches!(self, Self::Direction)
    }
}

impl SocketEnum for VectorCompareMode {
    const KIND: EnumKind = EnumKind::VectorCompareMode;
    const ALL: &'static [Self] = &[
        Self::ElementWise,
        Self::Length,
        Self::Average,
        Self::DotProduct,
        Self::Direction,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(VectorCompareMode, VectorCompareMode);
impl Stored for VectorCompareMode {}

/// How a Compare node of colors compares A with B ([`crate::kinds::compare::color`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ColorCompareOp {
    /// Each linear component and the alpha of A within the Epsilon of B's.
    #[default]
    Equal,
    /// Some linear component or the alpha of A beyond the Epsilon of B's.
    NotEqual,
    /// A's relative luminance above B's.
    Brighter,
    /// A's relative luminance below B's.
    Darker,
}

impl ColorCompareOp {
    /// Whether it reads an Epsilon: equality.
    #[must_use]
    pub const fn uses_epsilon(self) -> bool {
        matches!(self, Self::Equal | Self::NotEqual)
    }
}

impl SocketEnum for ColorCompareOp {
    const KIND: EnumKind = EnumKind::ColorCompareOp;
    const ALL: &'static [Self] = &[Self::Equal, Self::NotEqual, Self::Brighter, Self::Darker];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ColorCompareOp, ColorCompareOp);
impl Stored for ColorCompareOp {}

#[cfg(test)]
mod tests {
    use super::*;

    /// Checks that every variant of `T` lies at its index and goes through a value.
    fn at_their_indexes<T: SocketEnum + SocketValue + core::fmt::Debug + PartialEq>() {
        for (at, variant) in T::ALL.iter().enumerate() {
            assert_eq!(variant.index() as usize, at);
            assert_eq!(T::from_value(&variant.into_value()).as_ref(), Some(variant));
        }
    }

    #[test]
    fn every_choice_lies_at_its_index() {
        at_their_indexes::<BooleanMathOp>();
        at_their_indexes::<CompareOp>();
        at_their_indexes::<VectorCompareMode>();
        at_their_indexes::<ColorCompareOp>();
    }

    #[test]
    fn choices_read_what_they_need() {
        assert!(!BooleanMathOp::Not.reads_b());
        assert!(BooleanMathOp::Imply.reads_b());
        assert!(VectorCompareMode::DotProduct.reads_c());
        assert!(!VectorCompareMode::Length.reads_c());
        assert!(!VectorCompareMode::Direction.reads_c());
        assert!(VectorCompareMode::Direction.reads_angle());
        assert!(!VectorCompareMode::DotProduct.reads_angle());
    }
}
