//! The choices of the nodes that turn values of one type into another
//! ([`crate::kinds::float_to_int`]): how a number becomes a whole number.

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};

/// How a number becomes a whole number ([`crate::kinds::float_to_int::apply`]).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Rounding {
    /// To the nearest, halves away from zero.
    #[default]
    Round,
    /// To the nearest below.
    Floor,
    /// To the nearest above.
    Ceil,
    /// Toward zero: its fraction dropped.
    Truncate,
}

impl Rounding {
    /// `value` rounded so, as a number.
    #[must_use]
    pub fn apply(self, value: f64) -> f64 {
        match self {
            Self::Round => value.round(),
            Self::Floor => value.floor(),
            Self::Ceil => value.ceil(),
            Self::Truncate => value.trunc(),
        }
    }
}

impl SocketEnum for Rounding {
    const KIND: EnumKind = EnumKind::Rounding;
    const ALL: &'static [Self] = &[Self::Round, Self::Floor, Self::Ceil, Self::Truncate];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(Rounding, Rounding);
impl Stored for Rounding {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_choice_lies_at_its_index() {
        for (at, variant) in Rounding::ALL.iter().enumerate() {
            assert_eq!(variant.index() as usize, at);
            assert_eq!(Rounding::from_value(&variant.into_value()), Some(*variant));
        }
    }

    #[test]
    fn each_rounds_its_own_way_on_both_sides_of_zero() {
        let all = |value| -> Vec<f64> {
            Rounding::ALL
                .iter()
                .map(|rounding| rounding.apply(value))
                .collect()
        };
        assert_eq!(all(2.5), [3.0, 2.0, 3.0, 2.0]);
        assert_eq!(all(-2.5), [-3.0, -3.0, -2.0, -2.0]);
        assert_eq!(all(-0.2), [-0.0, -1.0, -0.0, -0.0]);
    }
}
