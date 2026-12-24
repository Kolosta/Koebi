//! An Along Path: copies of a layer laid out along a path, groups of them spread over each of
//! its subpaths, added to what the chain gives (ADR 0028, *Modifiers*). It lies in a path
//! object's instancing chain, the path its own geometry: the object is the spine its copies
//! follow, and a turn or a scale of it carries them.
//!
//! - **Content:** what is copied, an object's own layer, as an instance shows it: its origin
//!   on the path, its own transform aside.
//! - **Distribution:** a count of groups over each subpath, a spacing between their centers, a
//!   gap between their edges, a density per 100 units, or a group on each of its points; the
//!   phase moves the groups a distribution spreads along, the trims keep them off its ends. Round a closed subpath it is not
//!   trimmed of, they go round from the phase, their pitch fitted to the lap: no seam shows. A
//!   group holds its copies a pitch apart.
//! - **Placement:** each copy turned with the path where it lies, or not; turned and scaled
//!   further; on the path, or beside it on either side, its nearest edge an offset away. The
//!   copies composite over what the chain gives by their blend mode and opacity.

use super::*;
use crate::value::{AlongDistribution, AlongSide, BlendMode};

kind!(AlongPath);
/// What the copies are added to: what its object draws, or what the node before it gives.
pub const LAYER: In<AlongPath, Layer> = In::new(0);
/// The path they follow: its object's geometry, in the object's space.
pub const PATH: In<AlongPath, Geometry> = In::new(1);
/// What is copied: an object's own layer.
pub const CONTENT: In<AlongPath, Layer> = In::new(2);
/// How the groups spread along the path.
pub const DISTRIBUTION: In<AlongPath, AlongDistribution> = In::new(3);
/// How many groups lie along each subpath (Count).
pub const COUNT: In<AlongPath, i64> = In::new(4);
/// The distance between two groups' centers (Spacing).
pub const SPACING: In<AlongPath, f64> = In::new(5);
/// The distance between two groups' edges (Gap).
pub const GAP: In<AlongPath, f64> = In::new(6);
/// How many groups lie along 100 units (Density).
pub const DENSITY: In<AlongPath, f64> = In::new(7);
/// Whether each copy turns with the path where it lies.
pub const ALIGN: In<AlongPath, bool> = In::new(8);
/// How much more each copy turns, about its origin.
pub const ROTATION: In<AlongPath, f64> = In::new(9);
/// How much each copy is scaled, about its origin.
pub const SCALE: In<AlongPath, f64> = In::new(10);
/// Where the copies lie across the path.
pub const SIDE: In<AlongPath, AlongSide> = In::new(11);
/// How far their nearest edge lies from the path, beside it.
pub const OFFSET: In<AlongPath, f64> = In::new(12);
/// How many copies a group holds.
pub const GROUP_COUNT: In<AlongPath, i64> = In::new(13);
/// The distance between two copies' centers within a group.
pub const GROUP_PITCH: In<AlongPath, f64> = In::new(14);
/// How far along the path the groups are moved.
pub const PHASE: In<AlongPath, f64> = In::new(15);
/// The length left out at the start of each subpath.
pub const START_TRIM: In<AlongPath, f64> = In::new(16);
/// The length left out at its end.
pub const END_TRIM: In<AlongPath, f64> = In::new(17);
/// How the copies blend onto what the chain gives.
pub const BLEND: In<AlongPath, BlendMode> = In::new(18);
/// Their opacity.
pub const OPACITY: In<AlongPath, f64> = In::new(19);
/// What the chain gives, the copies over it.
pub const RESULT: Out<AlongPath, Layer> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.instancing.along_path",
    name: "Along Path",
    family: Family::Instancing,
    inputs: &[
        LAYER.decl("Layer"),
        PATH.decl("Path"),
        CONTENT.decl("Content"),
        DISTRIBUTION
            .decl("Distribution")
            .initial(Initial::Enum(EnumKind::AlongDistribution, 0)),
        COUNT.decl("Count").initial(Initial::Int(5)),
        SPACING
            .decl("Spacing")
            .quantity(Quantity::Length)
            .initial(Initial::Float(20.0)),
        GAP.decl("Gap")
            .quantity(Quantity::Length)
            .initial(Initial::Float(5.0)),
        DENSITY.decl("Density").initial(Initial::Float(5.0)),
        ALIGN.decl("Align").initial(Initial::Bool(true)),
        ROTATION
            .decl("Rotation")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(0.0)),
        SCALE.decl("Scale").initial(Initial::Float(1.0)),
        SIDE.decl("Side")
            .initial(Initial::Enum(EnumKind::AlongSide, 0)),
        OFFSET
            .decl("Offset")
            .quantity(Quantity::Length)
            .initial(Initial::Float(0.0)),
        GROUP_COUNT.decl("Group count").initial(Initial::Int(1)),
        GROUP_PITCH
            .decl("Group pitch")
            .quantity(Quantity::Length)
            .initial(Initial::Float(10.0)),
        PHASE
            .decl("Phase")
            .quantity(Quantity::Length)
            .initial(Initial::Float(0.0)),
        START_TRIM
            .decl("Start trim")
            .quantity(Quantity::Length)
            .initial(Initial::Float(0.0)),
        END_TRIM
            .decl("End trim")
            .quantity(Quantity::Length)
            .initial(Initial::Float(0.0)),
        BLEND
            .decl("Blend mode")
            .initial(Initial::Enum(EnumKind::BlendMode, 0)),
        OPACITY
            .decl("Opacity")
            .quantity(Quantity::Percent)
            .initial(Initial::Float(1.0)),
    ],
    outputs: &[RESULT.decl("Layer")],
};
