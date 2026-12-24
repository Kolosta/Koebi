//! Arrays ([`crate::kinds::array`]): where each copy of a layer lies, in its object's space,
//! and the copies, bottom first, the original among them.
//!
//! An Array lays out [`MOST`] copies at most, and fewer of what weighs much: the copies of one
//! Array hold [`MOST_WEIGHT`] segments and draws at most, so that Arrays of Arrays, or of a
//! detailed drawing, stay within what the evaluator can hold. Past those bounds, a count is a
//! mistake: the Array lays out as many as they let it.

use core::f64::consts::TAU;
use std::sync::Arc;

use koebi_geom::{Affine, Contours, Vector};

use super::{Context, CoverageValue, Evaluator, LayerValue, Out, layer_bounds, transformed};
use crate::graph::{MergeEntry, NodeId};
use crate::kinds::array;
use crate::value::{ArrayLine, ArrayMode, ArraySpread};

/// The most copies an Array lays out.
pub(crate) const MOST: usize = 10_000;

/// The most an Array's copies weigh together: their outlines' segments and their draws
/// ([`weight`]).
pub(crate) const MOST_WEIGHT: usize = 1_000_000;

/// What an Array's inputs say of its layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Layout {
    /// How the copies are laid out.
    pub(crate) mode: ArrayMode,
    /// How many there are, the original among them: from 1 to [`MOST`].
    pub(crate) count: usize,
    /// What moves each copy from the one before it (Transform).
    pub(crate) step: Affine,
    /// What a line's step reads (Line).
    pub(crate) line: ArrayLine,
    /// The step in shares of the object's size (Line, Relative).
    pub(crate) factors: Vector,
    /// The step (Line, Offset).
    pub(crate) offset: Vector,
    /// The last copy's place (Line, Endpoint).
    pub(crate) end: Vector,
    /// How much more each copy turns (Line).
    pub(crate) spin: f64,
    /// How much more each copy scales (Line).
    pub(crate) growth: Vector,
    /// The circle's radius (Circle).
    pub(crate) radius: f64,
    /// How the copies spread round it (Circle).
    pub(crate) spread: ArraySpread,
    /// The arc they spread over (Circle, Arc).
    pub(crate) sweep: f64,
    /// The angle between two (Circle, Step).
    pub(crate) angle: f64,
    /// Whether each copy turns as its place does (Circle).
    pub(crate) is_aligned: bool,
}

impl Layout {
    /// Whether it reads the size of what it copies: a line whose step is in shares of it.
    pub(crate) fn reads_size(&self) -> bool {
        self.mode == ArrayMode::Line && self.line == ArrayLine::Relative
    }

    /// The step from one copy to the next along a line, what it copies `size` wide and high.
    fn line_step(&self, size: Vector) -> Vector {
        match self.line {
            ArrayLine::Relative => Vector::new(self.factors.x * size.x, self.factors.y * size.y),
            ArrayLine::Offset => self.offset,
            ArrayLine::Endpoint if self.count > 1 => self.end * (1.0 / (self.count - 1) as f64),
            ArrayLine::Endpoint => Vector::ZERO,
        }
    }

    /// The angle from one copy to the next round a circle.
    fn circle_step(&self) -> f64 {
        match self.spread {
            ArraySpread::Full => TAU / self.count as f64,
            ArraySpread::Arc if self.count > 1 => {
                self.sweep.clamp(-TAU, TAU) / (self.count - 1) as f64
            }
            ArraySpread::Arc => 0.0,
            ArraySpread::Step => self.angle,
        }
    }

    /// Fills `out` with where each copy lies, the original first, what it copies `size` wide
    /// and high. Non-finite numbers lay out the original alone.
    pub(crate) fn placements(&self, size: Vector, out: &mut Vec<Affine>) {
        out.clear();
        let count = self.count;
        out.reserve(count);
        match self.mode {
            ArrayMode::Transform => {
                let mut at = Affine::IDENTITY;
                for _ in 0..count {
                    out.push(at);
                    at = at * self.step;
                }
            }
            ArrayMode::Line => {
                let step = self.line_step(size);
                let mut turn = Affine::IDENTITY;
                let (mut x, mut y) = (1.0, 1.0);
                for k in 0..count {
                    let offset = step * k as f64;
                    out.push(Affine::translate(offset) * turn * Affine::scale(x, y));
                    turn = turn * Affine::rotate(self.spin);
                    x *= self.growth.x;
                    y *= self.growth.y;
                }
            }
            ArrayMode::Circle => {
                let step = self.circle_step();
                for k in 0..count {
                    let angle = step * k as f64;
                    let (sin, cos) = angle.sin_cos();
                    let at = Affine::translate(Vector::new(self.radius * cos, self.radius * sin));
                    out.push(if self.is_aligned {
                        at * Affine::rotate(angle)
                    } else {
                        at
                    });
                }
            }
        }
        if !out.iter().all(|placement| placement.is_finite()) {
            out.clear();
            out.push(Affine::IDENTITY);
        }
    }
}

impl Evaluator {
    /// What Array `node` reads of its layout.
    fn array_layout(&mut self, context: &Context<'_>, node: NodeId) -> Layout {
        let mut float =
            |index: usize, default: f64| self.value::<f64>(context, node, index).unwrap_or(default);
        let radius = float(array::RADIUS.index(), 100.0);
        let spin = float(array::SPIN.index(), 0.0);
        let sweep = float(array::SWEEP.index(), core::f64::consts::PI);
        let angle = float(array::ANGLE.index(), core::f64::consts::FRAC_PI_6);
        let mut vector = |index: usize, default: Vector| {
            self.value::<Vector>(context, node, index)
                .unwrap_or(default)
        };
        let factors = vector(array::FACTORS.index(), Vector::new(1.0, 0.0));
        let offset = vector(array::OFFSET.index(), Vector::ZERO);
        let end = vector(array::END.index(), Vector::ZERO);
        let growth = vector(array::GROWTH.index(), Vector::new(1.0, 1.0));
        // A count past what a pointer holds is past the most.
        let count = self
            .value::<i64>(context, node, array::COUNT.index())
            .unwrap_or(1)
            .max(1);
        let count = usize::try_from(count).unwrap_or(MOST).min(MOST);
        Layout {
            mode: self
                .value(context, node, array::MODE.index())
                .unwrap_or_default(),
            count,
            step: self
                .value(context, node, array::STEP.index())
                .unwrap_or(Affine::IDENTITY),
            line: self
                .value(context, node, array::LINE.index())
                .unwrap_or_default(),
            factors,
            offset,
            end,
            spin,
            growth,
            radius,
            spread: self
                .value(context, node, array::SPREAD.index())
                .unwrap_or_default(),
            sweep,
            angle,
            is_aligned: self
                .value(context, node, array::ALIGN.index())
                .unwrap_or(true),
        }
    }

    /// What Array `node` gives: the copies of its layer, bottom first, each moved as its place
    /// says. A line in shares of the layer's size reads it as the layer is drawn.
    pub(super) fn array_value(&mut self, context: &Context<'_>, node: NodeId) -> Out {
        let Out::Layer(content) = self.input(context, node, array::LAYER.index()) else {
            return Out::Layer(Arc::new(LayerValue::Empty));
        };
        let mut layout = self.array_layout(context, node);
        layout.count = layout
            .count
            .min(MOST_WEIGHT / weight(&content).max(1))
            .max(1);
        let size = if layout.reads_size() {
            layer_bounds(&content).map_or(Vector::ZERO, |bounds| {
                Vector::new(bounds.width(), bounds.height())
            })
        } else {
            Vector::ZERO
        };
        let mut placements = core::mem::take(&mut self.placements);
        layout.placements(size, &mut placements);
        self.placed.laid(node, placements.len());
        let out = if let [only] = placements.as_slice()
            && *only == Affine::IDENTITY
        {
            content
        } else {
            // A slot each, its own among the copies of every Array.
            let copies = (placements.iter().enumerate())
                .map(|(at, &placement)| {
                    let copy = if placement == Affine::IDENTITY {
                        Arc::clone(&content)
                    } else {
                        let moved = (placement, Some((node, at)));
                        Arc::new(transformed(&content, moved, None, &mut self.placed))
                    };
                    (copy, MergeEntry::default())
                })
                .collect();
            Arc::new(LayerValue::Merge(copies))
        };
        self.placements = placements;
        Out::Layer(out)
    }
}

/// What `layer` weighs: the segments of the outlines it draws, and one for each of its parts,
/// counting each part as often as it shows.
pub(crate) fn weight(layer: &LayerValue) -> usize {
    let segments = |contours: &Contours| -> usize {
        (contours.contours().iter())
            .map(|contour| contour.segments().len())
            .sum()
    };
    1 + match layer {
        LayerValue::Empty => 0,
        LayerValue::Draw(draw) => {
            segments(&draw.outline) + draw.line.as_deref().map_or(0, segments)
        }
        LayerValue::ViewStroke(stroke) => segments(&stroke.geometry),
        LayerValue::Pattern(pattern) => weight(&pattern.motif),
        LayerValue::Instanced(instanced) => instanced.region.as_deref().map_or(0, segments),
        LayerValue::Merge(layers) => (layers.iter())
            .map(|(layer, _)| weight(layer))
            .fold(0, usize::saturating_add),
        LayerValue::Blend {
            backdrop, source, ..
        } => weight(backdrop).saturating_add(weight(source)),
        LayerValue::Mask {
            content, coverage, ..
        } => weight(content).saturating_add(match coverage.as_ref() {
            CoverageValue::Outline { outline, .. } => segments(outline),
            CoverageValue::Layer(layer) => weight(layer),
        }),
    }
}

#[cfg(test)]
mod tests {
    use koebi_geom::Point;

    use super::*;

    fn layout(mode: ArrayMode) -> Layout {
        Layout {
            mode,
            count: 3,
            step: Affine::translate(Vector::new(10.0, 0.0)) * Affine::rotate(0.5),
            line: ArrayLine::Offset,
            factors: Vector::new(1.0, 0.0),
            offset: Vector::new(10.0, 0.0),
            end: Vector::new(30.0, 0.0),
            spin: 0.0,
            growth: Vector::new(1.0, 1.0),
            radius: 10.0,
            spread: ArraySpread::Full,
            sweep: core::f64::consts::PI,
            angle: core::f64::consts::FRAC_PI_2,
            is_aligned: false,
        }
    }

    fn origins(layout: &Layout, size: Vector) -> Vec<Point> {
        let mut out = Vec::new();
        layout.placements(size, &mut out);
        out.iter().map(|at| at.apply(Point::ORIGIN)).collect()
    }

    fn near(a: &[Point], b: &[(f64, f64)]) -> bool {
        a.len() == b.len()
            && a.iter()
                .zip(b)
                .all(|(a, &(x, y))| (a.x - x).abs() < 1e-9 && (a.y - y).abs() < 1e-9)
    }

    #[test]
    fn a_transform_step_composes_once_more_for_each_copy() {
        let layout = layout(ArrayMode::Transform);
        let mut out = Vec::new();
        layout.placements(Vector::ZERO, &mut out);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0], Affine::IDENTITY);
        assert_eq!(out[1], layout.step);
        assert_eq!(out[2], layout.step * layout.step);
    }

    #[test]
    fn a_line_steps_by_shares_of_the_size_a_distance_or_up_to_its_end() {
        let mut line = layout(ArrayMode::Line);
        line.line = ArrayLine::Relative;
        line.factors = Vector::new(1.5, 0.5);
        let size = Vector::new(10.0, 4.0);
        let relative = [(0.0, 0.0), (15.0, 2.0), (30.0, 4.0)];
        assert!(near(&origins(&line, size), &relative));
        line.line = ArrayLine::Offset;
        let offset = [(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)];
        assert!(near(&origins(&line, size), &offset));
        line.line = ArrayLine::Endpoint;
        let ends = [(0.0, 0.0), (15.0, 0.0), (30.0, 0.0)];
        assert!(near(&origins(&line, size), &ends));
        // One copy: the original, wherever the end lies.
        line.count = 1;
        assert!(near(&origins(&line, size), &[(0.0, 0.0)]));
    }

    #[test]
    fn a_line_turns_and_scales_each_copy_about_its_own_origin() {
        let mut line = layout(ArrayMode::Line);
        line.spin = 0.25;
        line.growth = Vector::new(2.0, 0.5);
        let mut out = Vec::new();
        line.placements(Vector::ZERO, &mut out);
        // The places stay on the line; the copies turn and scale more each.
        assert!(near(
            &origins(&line, Vector::ZERO),
            &[(0.0, 0.0), (10.0, 0.0), (20.0, 0.0)]
        ));
        let second = Affine::translate(Vector::new(20.0, 0.0))
            * Affine::rotate(0.5)
            * Affine::scale(4.0, 0.25);
        let found = out[2].coefficients;
        for (a, b) in found.iter().zip(second.coefficients) {
            assert!((a - b).abs() < 1e-12, "{found:?} {second:?}");
        }
    }

    #[test]
    fn a_circle_spreads_round_it_over_an_arc_or_by_a_step() {
        let mut circle = layout(ArrayMode::Circle);
        circle.count = 4;
        let full = [(10.0, 0.0), (0.0, 10.0), (-10.0, 0.0), (0.0, -10.0)];
        assert!(near(&origins(&circle, Vector::ZERO), &full));
        circle.spread = ArraySpread::Arc;
        circle.count = 3;
        let arc = [(10.0, 0.0), (0.0, 10.0), (-10.0, 0.0)];
        assert!(near(&origins(&circle, Vector::ZERO), &arc));
        circle.spread = ArraySpread::Step;
        circle.angle = core::f64::consts::PI;
        let stepped = [(10.0, 0.0), (-10.0, 0.0), (10.0, 0.0)];
        assert!(near(&origins(&circle, Vector::ZERO), &stepped));
        // Aligned, each copy turns as its place does.
        circle.is_aligned = true;
        let mut out = Vec::new();
        circle.placements(Vector::ZERO, &mut out);
        let turned = out[1].apply_vector(Vector::new(1.0, 0.0));
        assert!((turned.x + 1.0).abs() < 1e-12 && turned.y.abs() < 1e-12);
    }

    #[test]
    fn a_mistake_lays_out_the_original_and_the_count_spreads_a_circle() {
        let mut line = layout(ArrayMode::Line);
        line.offset = Vector::new(f64::NAN, 0.0);
        assert!(near(&origins(&line, Vector::ZERO), &[(0.0, 0.0)]));
        // The most copies, round the whole circle: the last one step short of the first.
        let mut circle = layout(ArrayMode::Circle);
        circle.count = MOST;
        let placed = origins(&circle, Vector::ZERO);
        assert_eq!(placed.len(), MOST);
        let step = TAU / MOST as f64;
        let last = placed[MOST - 1];
        assert!((last.x - 10.0 * step.cos()).abs() < 1e-9);
        assert!((last.y + 10.0 * step.sin()).abs() < 1e-9);
    }
}
