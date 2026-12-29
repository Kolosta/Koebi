//! An Object Info node (ADR 0042): what the object its input refers to gives, its geometry, its
//! transform and what it draws, without a link from it. In its own space by default
//! ([`ObjectSpace`]), or in the world's. Without an object, each output gives its type's zero:
//! no geometry, the identity, nothing drawn. Muted, it gives nothing. Its transform and its
//! parts are the graph's alone to decide: what an editor shows of an input they drive reads
//! them as evaluation does (`transforms::input_value`).

use super::*;
use crate::value::{ObjectRef, ObjectSpace};

kind!(ObjectInfo);
/// The object.
pub const OBJECT: In<ObjectInfo, ObjectRef> = In::new(0);
/// The space its data is given in.
pub const SPACE: In<ObjectInfo, ObjectSpace> = In::new(1);
/// Its geometry: a path object's path, an instance's source's placed by it, a group's members'.
pub const GEOMETRY: Out<ObjectInfo, Geometry> = Out::new(0);
/// Its transform: the world's, or in its own space its placement in its parent's space.
pub const TRANSFORM: Out<ObjectInfo, Affine> = Out::new(1);
/// That transform's location.
pub const LOCATION: Out<ObjectInfo, Vector> = Out::new(2);
/// That transform's rotation, in radians.
pub const ROTATION: Out<ObjectInfo, f64> = Out::new(3);
/// That transform's scale.
pub const SCALE: Out<ObjectInfo, Vector> = Out::new(4);
/// What it draws, placed in the world.
pub const LAYER: Out<ObjectInfo, Layer> = Out::new(5);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.value.object_info",
    name: "Object Info",
    family: Family::Value,
    inputs: &[
        OBJECT.decl("Object").initial(Initial::NoObject),
        SPACE
            .decl("Space")
            .initial(Initial::Enum(EnumKind::ObjectSpace, 0)),
    ],
    outputs: &[
        GEOMETRY.decl("Geometry"),
        TRANSFORM.decl("Transform"),
        LOCATION.decl("Location"),
        ROTATION.decl("Rotation"),
        SCALE.decl("Scale"),
        LAYER.decl("Layer"),
    ],
};

/// What output `output` gives of `transform`, the object's in the space asked for: the
/// transform, or its location, rotation or scale. `None` for another output. Without an object,
/// the identity's: no move, no turn, a scale of 1.
pub(crate) fn transformed(transform: Affine, output: usize) -> Option<Value> {
    let parts = transform.decompose().transform;
    Some(match output {
        _ if output == TRANSFORM.index() => Value::Transform(transform),
        _ if output == LOCATION.index() => Value::Vector(parts.location),
        _ if output == ROTATION.index() => Value::Float(parts.rotation),
        _ if output == SCALE.index() => Value::Vector(parts.scale),
        _ => return None,
    })
}
