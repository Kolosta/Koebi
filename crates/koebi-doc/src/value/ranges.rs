//! The choices of the nodes that bring numbers into a range ([`crate::kinds::map_range`],
//! [`crate::kinds::clamp`]): how a Map Range node goes from one range to the other, and how a
//! Clamp node reads its bounds.

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};

/// How a Map Range node takes a number from its range to the other
/// ([`crate::kinds::map_range::apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MapRangeMode {
    /// In proportion.
    #[default]
    Linear,
    /// In proportion, by whole steps: the node's Steps of the range.
    Stepped,
    /// Easing in and out of the range's ends, which it does not pass.
    SmoothStep,
    /// Easing in and out more gently: its curvature too is none at the ends.
    SmootherStep,
}

impl MapRangeMode {
    /// Whether it reads Steps.
    #[must_use]
    pub const fn reads_steps(self) -> bool {
        matches!(self, Self::Stepped)
    }

    /// Whether it reads Clamp: the smooth modes stay within the range.
    #[must_use]
    pub const fn reads_clamp(self) -> bool {
        matches!(self, Self::Linear | Self::Stepped)
    }
}

impl SocketEnum for MapRangeMode {
    const KIND: EnumKind = EnumKind::MapRangeMode;
    const ALL: &'static [Self] = &[
        Self::Linear,
        Self::Stepped,
        Self::SmoothStep,
        Self::SmootherStep,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(MapRangeMode, MapRangeMode);
impl Stored for MapRangeMode {}

/// How a Clamp node reads its bounds ([`crate::kinds::clamp::apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ClampMode {
    /// Min, then Max: a Min above Max gives Max.
    #[default]
    MinMax,
    /// Between Min and Max, whichever is the larger.
    Range,
}

impl SocketEnum for ClampMode {
    const KIND: EnumKind = EnumKind::ClampMode;
    const ALL: &'static [Self] = &[Self::MinMax, Self::Range];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ClampMode, ClampMode);
impl Stored for ClampMode {}

#[cfg(test)]
mod tests {
    use super::*;

    fn at_their_indexes<T: SocketEnum + SocketValue + core::fmt::Debug + PartialEq>() {
        for (at, variant) in T::ALL.iter().enumerate() {
            assert_eq!(variant.index() as usize, at);
            assert_eq!(T::from_value(&variant.into_value()).as_ref(), Some(variant));
        }
    }

    #[test]
    fn every_choice_lies_at_its_index() {
        at_their_indexes::<MapRangeMode>();
        at_their_indexes::<ClampMode>();
    }

    #[test]
    fn choices_read_what_they_need() {
        assert!(MapRangeMode::Stepped.reads_steps());
        assert!(!MapRangeMode::Linear.reads_steps());
        assert!(MapRangeMode::Linear.reads_clamp());
        assert!(!MapRangeMode::SmootherStep.reads_clamp());
    }
}
