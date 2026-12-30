//! What names an object (ADR 0042): the reference an object input holds, the space the nodes
//! reading it give its data in ([`crate::kinds::object_info`]), and which of its paints Object to
//! Geometry takes ([`crate::kinds::object_to_geometry`]).

use super::{EnumKind, Socket, SocketEnum, SocketType, SocketValue, Stored, Value};
use crate::graph::NodeId;

/// A reference to an object of the document's top graph, by its id: what an object input holds
/// ([`SocketType::Object`]). `None` refers to nothing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct ObjectRef(pub Option<NodeId>);

impl Socket for ObjectRef {
    const TYPE: SocketType = SocketType::Object;
}

impl SocketValue for ObjectRef {
    fn from_value(value: &Value) -> Option<Self> {
        match value {
            Value::Object(object) => Some(Self(*object)),
            _ => None,
        }
    }

    fn into_value(self) -> Value {
        Value::Object(self.0)
    }
}

/// The space an object's data is given in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ObjectSpace {
    /// The object's own: its geometry before its transform, its placement in its parent's space.
    #[default]
    Local,
    /// The world's: its geometry placed, its world transform.
    World,
}

impl SocketEnum for ObjectSpace {
    const KIND: EnumKind = EnumKind::ObjectSpace;
    const ALL: &'static [Self] = &[Self::Local, Self::World];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ObjectSpace, ObjectSpace);
impl Stored for ObjectSpace {}

/// Which of an object's paints give the region they cover.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum ObjectPaints {
    /// Its strokes: its outline.
    #[default]
    Strokes,
    /// Its fills.
    Fills,
    /// Both, united.
    All,
}

impl SocketEnum for ObjectPaints {
    const KIND: EnumKind = EnumKind::ObjectPaints;
    const ALL: &'static [Self] = &[Self::Strokes, Self::Fills, Self::All];
    fn index(self) -> u32 {
        self as u32
    }
}
enum_socket!(ObjectPaints, ObjectPaints);
impl Stored for ObjectPaints {}
