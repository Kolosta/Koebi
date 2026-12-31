//! An Object to Geometry node: the region an object's paints cover, as geometry, read by a
//! reference to the object (ADR 0042) and in its own space by default ([`ObjectSpace`]). Its
//! strokes' outlines, the regions of its fills, or both, united ([`ObjectPaints`]), each paint as
//! [`super::paint_to_geometry`] gives it; a group's are its members', an instance's its source's.
//! Its masks, what clips it and its instancing chain cut and copy what it draws: they are left
//! aside, as its paths are given whole ([`super::object_info`]). Muted, it gives nothing.

use super::*;
use crate::value::{ObjectPaints, ObjectRef, ObjectSpace};

kind!(ObjectToGeometry);
/// The object.
pub const OBJECT: In<ObjectToGeometry, ObjectRef> = In::new(0);
/// Which of its paints.
pub const PAINTS: In<ObjectToGeometry, ObjectPaints> = In::new(1);
/// The space the region is given in.
pub const SPACE: In<ObjectToGeometry, ObjectSpace> = In::new(2);
/// The region they cover: loops that neither overlap nor cross, their inside toward their normal.
pub const RESULT: Out<ObjectToGeometry, Geometry> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.geometry.from_object",
    name: "Object to Geometry",
    family: Family::Geometry,
    inputs: &[
        OBJECT.decl("Object").initial(Initial::NoObject),
        PAINTS
            .decl("Paints")
            .initial(Initial::Enum(EnumKind::ObjectPaints, 0)),
        SPACE
            .decl("Space")
            .initial(Initial::Enum(EnumKind::ObjectSpace, 0)),
    ],
    outputs: &[RESULT.decl("Geometry")],
};
