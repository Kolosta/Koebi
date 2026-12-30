//! A Paint to Geometry node: the region a paint covers of a geometry, as geometry. A fill gives
//! what its rule fills; a stroke its outline, with its joins, its caps, its dashes and what its
//! repeats and marks draw. A stroke measured in the view's pixels covers another region at each
//! zoom: it gives none; nor does a pattern or an instanced fill, which draw pictures over a
//! region. It paints nothing: a paint that paints an object is read here without being shared.
//! Muted, it gives its geometry.

use super::*;

kind!(PaintToGeometry);
/// The geometry painted.
pub const GEOMETRY: In<PaintToGeometry, Geometry> = In::new(0);
/// What paints it: a fill, or a stroke measured in document units.
pub const PAINT: In<PaintToGeometry, Paint> = In::new(1);
/// The region it covers: loops that neither overlap nor cross, their inside toward their normal.
pub const RESULT: Out<PaintToGeometry, Geometry> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.geometry.from_paint",
    name: "Paint to Geometry",
    family: Family::Geometry,
    inputs: &[GEOMETRY.decl("Geometry"), PAINT.decl("Paint")],
    outputs: &[RESULT.decl("Geometry")],
};
