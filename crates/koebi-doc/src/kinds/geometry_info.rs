//! A Geometry Info node: the measures of a geometry, as values that drive others. Its bounds
//! (their corners, size and center), its length, the area it fills under its rule, and how many
//! points and subpaths it has. Of no geometry, or an empty one, every measure is zero. Muted, it
//! gives nothing.

use super::*;

kind!(GeometryInfo);
/// The geometry measured.
pub const GEOMETRY: In<GeometryInfo, Geometry> = In::new(0);
/// How it is filled, for its area.
pub const RULE: In<GeometryInfo, FillRule> = In::new(1);
/// The corner of its bounds at the top left.
pub const MIN: Out<GeometryInfo, Vector> = Out::new(0);
/// The corner of its bounds at the bottom right.
pub const MAX: Out<GeometryInfo, Vector> = Out::new(1);
/// Its width and height.
pub const SIZE: Out<GeometryInfo, Vector> = Out::new(2);
/// The middle of its bounds.
pub const CENTER: Out<GeometryInfo, Vector> = Out::new(3);
/// The length of its subpaths, together.
pub const LENGTH: Out<GeometryInfo, f64> = Out::new(4);
/// The area it fills, what it covers twice counted once.
pub const AREA: Out<GeometryInfo, f64> = Out::new(5);
/// How many points its curves start and end at.
pub const POINTS: Out<GeometryInfo, i64> = Out::new(6);
/// How many subpaths it has.
pub const SUBPATHS: Out<GeometryInfo, i64> = Out::new(7);
/// What its measures but the area read.
const SHAPE: [usize; 1] = [GEOMETRY.index()];
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.value.geometry_info",
    name: "Geometry Info",
    family: Family::Value,
    inputs: &[
        GEOMETRY.decl("Geometry"),
        RULE.decl("Fill rule")
            .initial(Initial::Enum(EnumKind::FillRule, 0)),
    ],
    outputs: &[
        MIN.decl("Min").reads(&SHAPE),
        MAX.decl("Max").reads(&SHAPE),
        SIZE.decl("Size").reads(&SHAPE),
        CENTER.decl("Center").reads(&SHAPE),
        LENGTH.decl("Length").reads(&SHAPE),
        AREA.decl("Area"),
        POINTS.decl("Points").reads(&SHAPE),
        SUBPATHS.decl("Subpaths").reads(&SHAPE),
    ],
};
