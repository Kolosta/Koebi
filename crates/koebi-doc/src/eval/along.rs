//! Along Paths ([`crate::kinds::along_path`]): where each copy of their content lies along
//! their path, in their object's space, and the copies over what their chain gives.
//!
//! Their groups spread over each subpath as a stroke's repeats do ([`crate::marks`]): round a
//! closed subpath they are not trimmed of, from the phase, the pitch fitted to the lap, so that
//! no seam shows where it starts. A group on each point is laid out here. Like an Array's, their copies weigh
//! [`MOST_WEIGHT`](super::arrays::MOST_WEIGHT) at most: past it, the last ones are left out.

use std::sync::Arc;

use koebi_geom::{Affine, Contour, Point, Rect, Segment, Vector};

use super::arrays::{MOST, MOST_WEIGHT, weight};
use super::{Context, Evaluator, LayerValue, Out, layer_bounds, transformed};
use crate::graph::{MergeEntry, NodeId, SocketRef};
use crate::kinds::{along_path, path_object};
use crate::marks::{Distribute, StrokeRepeat, TrimMeasure, repeat_positions};
use crate::value::{AlongDistribution, AlongSide, BlendMode};

/// How close two places along a path are one.
const SAME: f64 = 1e-9;

/// What an Along Path's inputs say of where its copies lie.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Spread {
    /// How its groups spread along the path.
    pub(crate) distribution: AlongDistribution,
    /// Groups along each subpath (Count), from 1 to [`MOST`].
    pub(crate) count: usize,
    /// The distance between groups' centers (Spacing).
    pub(crate) spacing: f64,
    /// The distance between groups' edges (Gap).
    pub(crate) gap: f64,
    /// Groups per 100 units (Density).
    pub(crate) density: f64,
    /// Whether each copy turns with the path.
    pub(crate) is_aligned: bool,
    /// How much more each copy turns.
    pub(crate) rotation: f64,
    /// How much each copy is scaled.
    pub(crate) scale: f64,
    /// Where they lie across the path.
    pub(crate) side: AlongSide,
    /// How far beside it.
    pub(crate) offset: f64,
    /// Copies per group, from 1 to [`MOST`].
    pub(crate) group_count: usize,
    /// The distance between copies within a group.
    pub(crate) group_pitch: f64,
    /// How far the groups are moved along.
    pub(crate) phase: f64,
    /// The lengths left out at each end of a subpath.
    pub(crate) trims: [f64; 2],
}

impl Spread {
    /// The linear part of each copy's placement before the path turns it: its own turn and
    /// scale.
    fn own(&self) -> Affine {
        Affine::rotate(self.rotation) * Affine::scale(self.scale, self.scale)
    }

    /// How a stroke's repeat would spread the groups: everything but the points.
    fn repeat(&self) -> StrokeRepeat {
        let distribute = match self.distribution {
            AlongDistribution::Spacing => Distribute::Pitch(self.spacing),
            AlongDistribution::Gap => Distribute::Gap(self.gap),
            AlongDistribution::Density => Distribute::Density(self.density),
            AlongDistribution::Count | AlongDistribution::Points => Distribute::Count(self.count),
        };
        StrokeRepeat {
            distribute,
            phase: self.phase,
            group_count: self.group_count,
            group_pitch: self.group_pitch,
            trims: self.trims,
            trim_measure: TrimMeasure::Center,
            ..StrokeRepeat::default()
        }
    }

    /// The arc lengths of the copies along `contour`, whose segments end at `ends` (from its
    /// start), what is copied reaching `half` either way along it: `limit` at most, pushed onto
    /// `out`.
    fn positions(
        &self,
        contour: &Contour,
        ends: &[f64],
        half: f64,
        limit: usize,
        out: &mut Vec<f64>,
    ) {
        let closed = contour.is_closed();
        let length = ends.last().copied().unwrap_or(0.0);
        if self.distribution != AlongDistribution::Points {
            let is_round = closed && length > 0.0 && self.trims.iter().all(|trim| *trim <= 0.0);
            let from = is_round.then(|| self.phase.rem_euclid(length));
            let line = (length, closed);
            out.extend(repeat_positions(&self.repeat(), line, half, from, limit));
            return;
        }
        // A group about each point its trims keep, once where points coincide, its copies past
        // an open end left out.
        let (start, end) = (self.trims[0].max(0.0), length - self.trims[1].max(0.0));
        let pitch = self.group_pitch.abs();
        #[allow(clippy::cast_precision_loss, reason = "a small count of copies")]
        let span = self.group_count.saturating_sub(1) as f64 * pitch;
        let points = core::iter::once(0.0).chain(ends.iter().copied());
        // The end of a closed subpath is its start.
        let last = if closed { length - SAME } else { f64::INFINITY };
        let mut previous = f64::NEG_INFINITY;
        'points: for at in points {
            if at - previous < SAME || at >= last {
                continue;
            }
            previous = at;
            if !(start - SAME..=end + SAME).contains(&at) {
                continue;
            }
            for k in 0..self.group_count {
                if out.len() >= limit {
                    break 'points;
                }
                #[allow(clippy::cast_precision_loss, reason = "a small index")]
                let copy = at + k as f64 * pitch - span * 0.5;
                if closed || (-SAME..=length + SAME).contains(&copy) {
                    out.push(copy);
                }
            }
        }
    }

    /// Where the copy at arc length `at` of `contour`, whose segments end at `ends`, lies, what
    /// is copied within `bounds`.
    fn placement(&self, contour: &Contour, ends: &[f64], at: f64, bounds: Rect) -> Option<Affine> {
        let (segment, t) = locate(contour, ends, at)?;
        let tangent = segment
            .tangent(t)
            .or_else(|| (segment.end() - segment.start()).normalized())
            .unwrap_or(Vector::new(1.0, 0.0));
        let right = Vector::new(-tangent.y, tangent.x);
        let turn = if self.is_aligned {
            Affine::new([tangent.x, tangent.y, right.x, right.y, 0.0, 0.0])
        } else {
            Affine::IDENTITY
        };
        let linear = turn * self.own();
        // Beside the path, its nearest edge the offset away.
        let shift = if self.side == AlongSide::Center || bounds.is_empty() {
            0.0
        } else {
            let (low, high) = extent(
                corners(bounds).map(|corner| right.dot(linear.apply(corner) - Point::ORIGIN)),
            );
            match self.side {
                AlongSide::Left => -self.offset.abs() - high,
                _ => self.offset.abs() - low,
            }
        };
        let point = segment.eval(t) + right * shift;
        let placed = Affine::translate(point - Point::ORIGIN) * linear;
        placed.is_finite().then_some(placed)
    }

    /// How far what is copied, within `bounds`, reaches either way along the path once turned
    /// and scaled: along its own x when it turns with the path; else, keeping the document's
    /// axes whichever way the path goes, as far as its bounds' half diagonal, which no turn
    /// changes.
    fn half(&self, bounds: Rect) -> f64 {
        if bounds.is_empty() {
            return 0.0;
        }
        if !self.is_aligned {
            let size = bounds.max - bounds.min;
            return 0.5 * self.scale.abs() * size.length();
        }
        let own = self.own();
        let (low, high) = extent(corners(bounds).map(|corner| own.apply(corner).x));
        (high - low) * 0.5
    }
}

/// The four corners of `bounds`.
fn corners(bounds: Rect) -> [Point; 4] {
    [
        bounds.min,
        Point::new(bounds.max.x, bounds.min.y),
        bounds.max,
        Point::new(bounds.min.x, bounds.max.y),
    ]
}

/// The least and the greatest of `values`.
fn extent(values: [f64; 4]) -> (f64, f64) {
    values
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), &x| {
            (low.min(x), high.max(x))
        })
}

/// The arc length from its start where each segment of `contour` ends, into `ends`.
fn segment_ends(contour: &Contour, ends: &mut Vec<f64>) {
    ends.clear();
    let mut length = 0.0;
    for segment in contour.segments() {
        length += segment.arc_length();
        ends.push(length);
    }
}

/// The segment of `contour`, whose segments end at `ends`, that arc length `at` falls on, and
/// the parameter there: going round a closed contour past its start or its end, clamped to an
/// open one. `None` when it is empty.
fn locate<'a>(contour: &'a Contour, ends: &[f64], at: f64) -> Option<(&'a Segment, f64)> {
    let length = *ends.last()?;
    let at = if contour.is_closed() && length > 0.0 {
        at.rem_euclid(length)
    } else {
        at.clamp(0.0, length)
    };
    let index = ends.partition_point(|&end| end < at).min(ends.len() - 1);
    let start = index
        .checked_sub(1)
        .and_then(|before| ends.get(before))
        .copied()
        .unwrap_or(0.0);
    let segment = contour.segments().get(index)?;
    let own = ends[index] - start;
    Some((
        segment,
        segment.param_at_length(at - start, own.max(1.0) * 1e-12),
    ))
}

impl Evaluator {
    /// What Along Path `node` reads of where its copies lie.
    fn spread(&mut self, context: &Context<'_>, node: NodeId) -> Spread {
        let mut float =
            |index: usize, default: f64| self.value::<f64>(context, node, index).unwrap_or(default);
        let spacing = float(along_path::SPACING.index(), 20.0);
        let gap = float(along_path::GAP.index(), 5.0);
        let density = float(along_path::DENSITY.index(), 5.0);
        let rotation = float(along_path::ROTATION.index(), 0.0);
        let scale = float(along_path::SCALE.index(), 1.0);
        let offset = float(along_path::OFFSET.index(), 0.0);
        let group_pitch = float(along_path::GROUP_PITCH.index(), 10.0);
        let phase = float(along_path::PHASE.index(), 0.0);
        let trims = [
            float(along_path::START_TRIM.index(), 0.0),
            float(along_path::END_TRIM.index(), 0.0),
        ];
        let mut whole = |index: usize| {
            let count = self.value::<i64>(context, node, index).unwrap_or(1).max(1);
            usize::try_from(count).unwrap_or(MOST).min(MOST)
        };
        let count = whole(along_path::COUNT.index());
        let group_count = whole(along_path::GROUP_COUNT.index());
        Spread {
            distribution: self
                .value(context, node, along_path::DISTRIBUTION.index())
                .unwrap_or_default(),
            count,
            spacing,
            gap,
            density,
            is_aligned: self
                .value(context, node, along_path::ALIGN.index())
                .unwrap_or(true),
            rotation,
            scale,
            side: self
                .value(context, node, along_path::SIDE.index())
                .unwrap_or_default(),
            offset,
            group_count,
            group_pitch,
            phase,
            trims,
        }
    }

    /// What Along Path `node` gives: what its chain gives, its content's copies over it, each
    /// placed along its path as its settings say, given to the object whose path it follows.
    pub(super) fn along_value(&mut self, context: &Context<'_>, node: NodeId) -> Out {
        let layer = match self.input(context, node, along_path::LAYER.index()) {
            Out::Layer(layer) => layer,
            _ => Arc::new(LayerValue::Empty),
        };
        let (Out::Geometry(path), Out::Layer(content)) = (
            self.input(context, node, along_path::PATH.index()),
            self.input(context, node, along_path::CONTENT.index()),
        ) else {
            // Nothing copied: the copies it laid out are let go at once.
            self.placed.laid(node, 0);
            return Out::Layer(layer);
        };
        let mut spread = self.spread(context, node);
        let bounds = layer_bounds(&content).unwrap_or(Rect::EMPTY);
        let half = spread.half(bounds);
        // Nor does a group hold more copies than may be laid out at all.
        let most = MOST_WEIGHT / weight(&content).max(1);
        spread.group_count = spread.group_count.min(most.max(1));
        let mut placements = core::mem::take(&mut self.placements);
        let mut positions = core::mem::take(&mut self.positions);
        let mut ends = core::mem::take(&mut self.ends);
        placements.clear();
        for contour in path.contours() {
            let limit = most.saturating_sub(placements.len());
            if limit == 0 {
                break;
            }
            segment_ends(contour, &mut ends);
            positions.clear();
            spread.positions(contour, &ends, half, limit, &mut positions);
            let placed = (positions.iter().take(limit))
                .filter_map(|&at| spread.placement(contour, &ends, at, bounds));
            placements.extend(placed);
        }
        self.placed.laid(node, placements.len());
        let owner = follower(context, node);
        let out = if placements.is_empty() {
            layer
        } else {
            let copies = (placements.iter().enumerate())
                .map(|(at, &placement)| {
                    let moved = (placement, Some((node, at)));
                    let copy = Arc::new(transformed(&content, moved, owner, &mut self.placed));
                    (copy, MergeEntry::default())
                })
                .collect();
            let entry = MergeEntry {
                blend: self
                    .value(context, node, along_path::BLEND.index())
                    .unwrap_or(BlendMode::Normal),
                opacity: self
                    .value::<f64>(context, node, along_path::OPACITY.index())
                    .unwrap_or(1.0)
                    .clamp(0.0, 1.0),
                visible: true,
            };
            let copies = Arc::new(LayerValue::Merge(copies));
            Arc::new(LayerValue::Merge(vec![
                (layer, MergeEntry::default()),
                (copies, entry),
            ]))
        };
        self.placements = placements;
        self.positions = positions;
        self.ends = ends;
        Out::Layer(out)
    }
}

/// The path object whose geometry Along Path `node` follows, which its copies are given to:
/// picking one finds the object it lies along, as picking what an instance shows finds the
/// instance. `None` when its path comes from elsewhere.
fn follower(context: &Context<'_>, node: NodeId) -> Option<NodeId> {
    let graph = context.doc.graph();
    let input = SocketRef::new(node, along_path::PATH.index());
    let link = graph.link_of(*graph.links_into(input).first()?)?;
    let from = link.from.node;
    (graph.node(from)?.kind().id() == path_object::KIND.id).then_some(from)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spread(distribution: AlongDistribution) -> Spread {
        Spread {
            distribution,
            count: 3,
            spacing: 10.0,
            gap: 4.0,
            density: 10.0,
            is_aligned: true,
            rotation: 0.0,
            scale: 1.0,
            side: AlongSide::Center,
            offset: 0.0,
            group_count: 1,
            group_pitch: 2.0,
            phase: 0.0,
            trims: [0.0; 2],
        }
    }

    /// An open line from the origin, `length` along x, then as long down y when `bent`.
    fn line(length: f64, bent: bool) -> Contour {
        let corner = Point::new(length, 0.0);
        let mut segments = vec![Segment::line(Point::ORIGIN, corner)];
        if bent {
            segments.push(Segment::line(corner, Point::new(length, length)));
        }
        Contour::new(segments, false)
    }

    fn positions(spread: &Spread, contour: &Contour, half: f64) -> Vec<f64> {
        let (mut ends, mut out) = (Vec::new(), Vec::new());
        segment_ends(contour, &mut ends);
        spread.positions(contour, &ends, half, usize::MAX, &mut out);
        out
    }

    /// Where `spread` places the copy at `at` of `contour`.
    fn placement(spread: &Spread, contour: &Contour, at: f64, bounds: Rect) -> Option<Affine> {
        let mut ends = Vec::new();
        segment_ends(contour, &mut ends);
        spread.placement(contour, &ends, at, bounds)
    }

    fn near(a: &[f64], b: &[f64]) -> bool {
        a.len() == b.len() && a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-9)
    }

    #[test]
    fn groups_spread_by_count_spacing_gap_density_or_on_each_point() {
        let straight = line(40.0, false);
        let count = spread(AlongDistribution::Count);
        assert!(near(&positions(&count, &straight, 0.0), &[0.0, 20.0, 40.0]));
        // Each in the middle of its cell.
        let spacing = spread(AlongDistribution::Spacing);
        assert!(near(
            &positions(&spacing, &straight, 0.0),
            &[5.0, 15.0, 25.0, 35.0]
        ));
        // Edges 4 apart, each copy 3 either way: centers 10 apart.
        let gap = spread(AlongDistribution::Gap);
        assert!(near(
            &positions(&gap, &straight, 3.0),
            &[5.0, 15.0, 25.0, 35.0]
        ));
        let density = spread(AlongDistribution::Density);
        assert!(near(
            &positions(&density, &straight, 0.0),
            &[5.0, 15.0, 25.0, 35.0]
        ));
        // The start, the corner and the end of the bent line; two copies about each.
        let mut points = spread(AlongDistribution::Points);
        assert!(near(
            &positions(&points, &line(40.0, true), 0.0),
            &[0.0, 40.0, 80.0]
        ));
        points.group_count = 2;
        points.trims = [10.0, 0.0];
        assert!(near(
            &positions(&points, &line(40.0, true), 0.0),
            &[39.0, 41.0, 79.0]
        ));
    }

    #[test]
    fn groups_go_round_a_closed_subpath_from_the_phase_unless_it_is_trimmed() {
        let corners = [(0.0, 0.0), (40.0, 0.0), (40.0, 40.0), (0.0, 40.0)];
        let segments = (0..4)
            .map(|at| {
                let ((x0, y0), (x1, y1)) = (corners[at], corners[(at + 1) % 4]);
                Segment::line(Point::new(x0, y0), Point::new(x1, y1))
            })
            .collect();
        let square = Contour::new(segments, true);
        // Four copies a quarter of the way round each: none doubles the first at the end.
        let mut count = spread(AlongDistribution::Count);
        count.count = 4;
        assert!(near(
            &positions(&count, &square, 0.0),
            &[0.0, 40.0, 80.0, 120.0]
        ));
        count.phase = 50.0;
        assert!(near(
            &positions(&count, &square, 0.0),
            &[10.0, 50.0, 90.0, 130.0]
        ));
        // A spacing fitted to the lap: five copies, 32 apart.
        let mut spacing = spread(AlongDistribution::Spacing);
        spacing.spacing = 30.0;
        assert!(near(
            &positions(&spacing, &square, 0.0),
            &[0.0, 32.0, 64.0, 96.0, 128.0]
        ));
        // Trimmed, it has ends: from one to the other.
        count.phase = 0.0;
        count.trims = [10.0, 30.0];
        assert!(near(
            &positions(&count, &square, 0.0),
            &[10.0, 50.0, 90.0, 130.0]
        ));
    }

    #[test]
    fn a_copy_turns_with_the_path_and_lies_on_it_or_beside_it() {
        let bent = line(40.0, true);
        let bounds = Rect::new(Point::new(-2.0, -1.0), Point::new(2.0, 3.0));
        let mut spread = spread(AlongDistribution::Count);
        // Down the second segment: x along the path is the document's y.
        let placed = placement(&spread, &bent, 60.0, bounds).unwrap();
        let origin = placed.apply(Point::ORIGIN);
        assert!((origin.x - 40.0).abs() < 1e-9 && (origin.y - 20.0).abs() < 1e-9);
        let along = placed.apply_vector(Vector::new(1.0, 0.0));
        assert!(along.x.abs() < 1e-9 && (along.y - 1.0).abs() < 1e-9);
        // On the left walking down: toward +x, the nearest edge 1 away. On the right, toward -x.
        spread.side = AlongSide::Left;
        spread.offset = 1.0;
        let placed = placement(&spread, &bent, 60.0, bounds).unwrap();
        let near_edge = placed.apply(Point::new(0.0, 3.0));
        assert!((near_edge.x - 41.0).abs() < 1e-9, "{near_edge:?}");
        spread.side = AlongSide::Right;
        let placed = placement(&spread, &bent, 60.0, bounds).unwrap();
        let near_edge = placed.apply(Point::new(0.0, -1.0));
        assert!((near_edge.x - 39.0).abs() < 1e-9, "{near_edge:?}");
        // Unaligned, it keeps the document's axes, turned and scaled further.
        spread.side = AlongSide::Center;
        spread.is_aligned = false;
        spread.scale = 2.0;
        let placed = placement(&spread, &bent, 60.0, bounds).unwrap();
        let along = placed.apply_vector(Vector::new(1.0, 0.0));
        assert!((along.x - 2.0).abs() < 1e-9 && along.y.abs() < 1e-9);
    }
}
