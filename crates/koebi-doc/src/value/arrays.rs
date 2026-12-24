//! The enumerations of an Array ([`crate::kinds::array`]): how it lays its copies out.

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};

/// How an Array lays its copies out, in its object's space.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArrayMode {
    /// Each copy is the one before it moved by a transform: rows, spirals, orbits.
    Transform,
    /// On a straight line, each copy turned and scaled about its own origin.
    #[default]
    Line,
    /// On a circle about the object's origin.
    Circle,
}

impl SocketEnum for ArrayMode {
    const KIND: EnumKind = EnumKind::ArrayMode;
    const ALL: &'static [Self] = &[Self::Transform, Self::Line, Self::Circle];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ArrayMode, ArrayMode);
impl Stored for ArrayMode {}

/// What a line of copies reads its step from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArrayLine {
    /// Shares of the object's size, as it is drawn: 1 puts each copy just past the one before.
    #[default]
    Relative,
    /// A distance from one copy to the next, in document units.
    Offset,
    /// Where the last copy lies: the others spread evenly up to it.
    Endpoint,
}

impl SocketEnum for ArrayLine {
    const KIND: EnumKind = EnumKind::ArrayLine;
    const ALL: &'static [Self] = &[Self::Relative, Self::Offset, Self::Endpoint];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ArrayLine, ArrayLine);
impl Stored for ArrayLine {}

/// How a circle of copies spreads them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ArraySpread {
    /// Evenly round the whole circle.
    #[default]
    Full,
    /// Evenly over an arc, the first and the last at its ends.
    Arc,
    /// A fixed angle apart.
    Step,
}

impl SocketEnum for ArraySpread {
    const KIND: EnumKind = EnumKind::ArraySpread;
    const ALL: &'static [Self] = &[Self::Full, Self::Arc, Self::Step];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ArraySpread, ArraySpread);
impl Stored for ArraySpread {}
