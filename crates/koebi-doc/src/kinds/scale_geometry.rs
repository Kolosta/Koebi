//! A Scale geometry node: geometry scaled along the axes about a pivot, its object's origin
//! unless it says another point. A scale alike on both axes takes the same number for both, as
//! a Combine XY of one value gives it. Muted, it gives its geometry.

use super::*;
use koebi_geom::Transform;

kind!(ScaleGeometry);
/// The geometry.
pub const GEOMETRY: In<ScaleGeometry, Geometry> = In::new(0);
/// How much it scales along each axis.
pub const SCALE: In<ScaleGeometry, Vector> = In::new(1);
/// The point it scales about, in the geometry's space: its object's origin at 0, 0.
pub const PIVOT: In<ScaleGeometry, Vector> = In::new(2);
/// The scaled geometry.
pub const RESULT: Out<ScaleGeometry, Geometry> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.geometry.scale",
    name: "Scale geometry",
    family: Family::Geometry,
    inputs: &[
        GEOMETRY.decl("Geometry"),
        SCALE.decl("Scale").initial(Initial::Vector(1.0, 1.0)),
        PIVOT
            .decl("Pivot")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(0.0, 0.0)),
    ],
    outputs: &[RESULT.decl("Geometry")],
};

/// What it scales geometry by.
#[must_use]
pub fn affine(scale: Vector, pivot: Vector) -> Affine {
    let scaled = Transform {
        scale,
        ..Transform::IDENTITY
    };
    scaled.about(pivot)
}
