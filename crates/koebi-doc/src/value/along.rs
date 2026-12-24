//! The enumerations of an Along Path ([`crate::kinds::along_path`]): how it spreads its copies
//! along its path, and on which side of it they lie.

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};

/// How an Along Path spreads its groups of copies along its path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlongDistribution {
    /// This many groups, evenly over each subpath.
    #[default]
    Count,
    /// A fixed distance between groups' centers.
    Spacing,
    /// A fixed distance between groups' edges.
    Gap,
    /// This many groups per 100 units.
    Density,
    /// A group on each of the path's points.
    Points,
}

impl SocketEnum for AlongDistribution {
    const KIND: EnumKind = EnumKind::AlongDistribution;
    const ALL: &'static [Self] = &[
        Self::Count,
        Self::Spacing,
        Self::Gap,
        Self::Density,
        Self::Points,
    ];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(AlongDistribution, AlongDistribution);
impl Stored for AlongDistribution {}

/// Where an Along Path's copies lie across its path.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum AlongSide {
    /// On it: each copy's origin on the path.
    #[default]
    Center,
    /// Beside it on the left, walking from its start, their nearest edge an offset away.
    Left,
    /// Beside it on the right.
    Right,
}

impl SocketEnum for AlongSide {
    const KIND: EnumKind = EnumKind::AlongSide;
    const ALL: &'static [Self] = &[Self::Center, Self::Left, Self::Right];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(AlongSide, AlongSide);
impl Stored for AlongSide {}
