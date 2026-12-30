//! A Rotate geometry node: geometry turned by an angle about a pivot, its object's origin
//! unless it says another point. Muted, it gives its geometry.

use super::*;
use koebi_geom::Transform;

kind!(RotateGeometry);
/// The geometry.
pub const GEOMETRY: In<RotateGeometry, Geometry> = In::new(0);
/// How far it turns, from x toward y.
pub const ANGLE: In<RotateGeometry, f64> = In::new(1);
/// The point it turns about, in the geometry's space: its object's origin at 0, 0.
pub const PIVOT: In<RotateGeometry, Vector> = In::new(2);
/// The turned geometry.
pub const RESULT: Out<RotateGeometry, Geometry> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.geometry.rotate",
    name: "Rotate geometry",
    family: Family::Geometry,
    inputs: &[
        GEOMETRY.decl("Geometry"),
        ANGLE
            .decl("Angle")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(0.0)),
        PIVOT
            .decl("Pivot")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(0.0, 0.0)),
    ],
    outputs: &[RESULT.decl("Geometry")],
};

/// What it turns geometry by.
#[must_use]
pub fn affine(angle: f64, pivot: Vector) -> Affine {
    let turn = Transform {
        rotation: angle,
        ..Transform::IDENTITY
    };
    turn.about(pivot)
}
