//! A Translate geometry node: geometry moved by a translation, its field saying how far. Muted,
//! it gives its geometry.

use super::*;

kind!(TranslateGeometry);
/// The geometry.
pub const GEOMETRY: In<TranslateGeometry, Geometry> = In::new(0);
/// How far it moves.
pub const TRANSLATION: In<TranslateGeometry, Vector> = In::new(1);
/// The moved geometry.
pub const RESULT: Out<TranslateGeometry, Geometry> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.geometry.translate",
    name: "Translate geometry",
    family: Family::Geometry,
    inputs: &[
        GEOMETRY.decl("Geometry"),
        TRANSLATION
            .decl("Translation")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(0.0, 0.0)),
    ],
    outputs: &[RESULT.decl("Geometry")],
};

/// What it moves geometry by.
#[must_use]
pub const fn affine(translation: Vector) -> Affine {
    Affine::translate(translation)
}
