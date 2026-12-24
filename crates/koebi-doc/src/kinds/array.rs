//! An Array: copies of a layer laid out in its object's space, the original first (ADR 0028,
//! *Modifiers*). It lies in a path object's instancing chain, between what the object draws
//! and the layer it gives: a turn or a scale of the object carries the copies with it.
//!
//! - **Transform:** each copy is the one before it moved by `STEP`: rows, spirals, orbits.
//! - **Line:** copies on a straight line, a step apart (shares of the object's size as it is
//!   drawn, a distance, or the last copy's place), each turned by `SPIN` and scaled by
//!   `GROWTH` about its own origin once more than the one before.
//! - **Circle:** copies on a circle of `RADIUS` about the object's origin, spread round it, over
//!   an arc or a fixed angle apart, turned to face out with `ALIGN`.

use super::*;
use crate::value::{ArrayLine, ArrayMode, ArraySpread};

kind!(Array);
/// What is copied: what its object draws, or what the Array before it gives.
pub const LAYER: In<Array, Layer> = In::new(0);
/// How the copies are laid out.
pub const MODE: In<Array, ArrayMode> = In::new(1);
/// How many there are, the original among them: one at least, 10 000 at most, and fewer of
/// what weighs much (many outlines, many segments), so that Arrays of Arrays stay within bounds.
pub const COUNT: In<Array, i64> = In::new(2);
/// What moves each copy from the one before it (Transform).
pub const STEP: In<Array, Affine> = In::new(3);
/// What a line's step reads (Line).
pub const LINE: In<Array, ArrayLine> = In::new(4);
/// The step in shares of the object's width and height (Line, Relative).
pub const FACTORS: In<Array, Vector> = In::new(5);
/// The step, in document units (Line, Offset).
pub const OFFSET: In<Array, Vector> = In::new(6);
/// Where the last copy lies (Line, Endpoint).
pub const END: In<Array, Vector> = In::new(7);
/// How much more each copy turns than the one before, about its origin (Line).
pub const SPIN: In<Array, f64> = In::new(8);
/// How much more each copy scales than the one before, about its origin (Line).
pub const GROWTH: In<Array, Vector> = In::new(9);
/// The circle's radius (Circle).
pub const RADIUS: In<Array, f64> = In::new(10);
/// How the copies spread round it (Circle).
pub const SPREAD: In<Array, ArraySpread> = In::new(11);
/// The arc they spread over (Circle, Arc).
pub const SWEEP: In<Array, f64> = In::new(12);
/// The angle between two copies (Circle, Step).
pub const ANGLE: In<Array, f64> = In::new(13);
/// Whether each copy turns as its place on the circle does (Circle).
pub const ALIGN: In<Array, bool> = In::new(14);
/// The copies, bottom first.
pub const RESULT: Out<Array, Layer> = Out::new(0);
/// Its definition.
pub const KIND: &NodeKind = &NodeKind {
    id: "koebi.instancing.array",
    name: "Array",
    family: Family::Instancing,
    inputs: &[
        LAYER.decl("Layer"),
        MODE.decl("Mode")
            .initial(Initial::Enum(EnumKind::ArrayMode, 1)),
        COUNT.decl("Count").initial(Initial::Int(3)),
        STEP.decl("Step").initial(Initial::Translation(110.0, 0.0)),
        LINE.decl("Line")
            .initial(Initial::Enum(EnumKind::ArrayLine, 0)),
        FACTORS
            .decl("Relative offset")
            .initial(Initial::Vector(1.0, 0.0)),
        OFFSET
            .decl("Offset")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(110.0, 0.0)),
        END.decl("End")
            .quantity(Quantity::Length)
            .initial(Initial::Vector(220.0, 0.0)),
        SPIN.decl("Spin")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(0.0)),
        GROWTH.decl("Growth").initial(Initial::Vector(1.0, 1.0)),
        RADIUS
            .decl("Radius")
            .quantity(Quantity::Length)
            .initial(Initial::Float(100.0)),
        SPREAD
            .decl("Spread")
            .initial(Initial::Enum(EnumKind::ArraySpread, 0)),
        SWEEP
            .decl("Sweep")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(core::f64::consts::PI)),
        ANGLE
            .decl("Angle")
            .quantity(Quantity::Angle)
            .initial(Initial::Float(core::f64::consts::FRAC_PI_6)),
        ALIGN.decl("Align").initial(Initial::Bool(true)),
    ],
    outputs: &[RESULT.decl("Layer")],
};
