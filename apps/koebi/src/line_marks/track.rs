//! A contour of a stroked line measured for marks moving along it (#310): where a share of its
//! length in its object's space, as evaluation places marks, lies along it in the world, and
//! back.

use std::sync::Arc;

use koebi_geom::{Affine, Contour, Contours, Point, Segment};

use super::{Line, locate};

/// A contour marks lie along, measured in its object's space and in the world: where slides
/// and pastes measure how far they go, as the eye sees the lines.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Track {
    /// The line's contours, in the world.
    curves: Arc<Contours>,
    contour: usize,
    /// The map from the world into the object's space.
    local: Affine,
    /// Where each segment starts along the contour in the object's space, then its length.
    own: Vec<f64>,
    /// The same, in the world.
    world: Vec<f64>,
    pub(super) closed: bool,
}

impl Track {
    /// Contour `contour` of `line`; `None` when it has no such contour.
    pub(super) fn new(line: &Line, contour: usize) -> Option<Self> {
        let curve = line.curves.contours().get(contour)?;
        let own = line.contours.get(contour)?.starts.clone();
        let mut world = Vec::with_capacity(own.len());
        let mut length = 0.0;
        world.push(length);
        for segment in curve.segments() {
            length += segment.arc_length();
            world.push(length);
        }
        Some(Self {
            curves: Arc::clone(&line.curves),
            contour,
            local: line.local,
            own,
            world,
            closed: curve.is_closed(),
        })
    }

    /// Whether it measures contour `contour` of `line` as it lies: the same curves, placed the
    /// same way.
    pub(super) fn follows(&self, line: &Line, contour: usize) -> bool {
        self.contour == contour
            && self.local == line.local
            && Arc::ptr_eq(&self.curves, &line.curves)
    }

    /// Its segments, in the world.
    fn segments(&self) -> &[Segment] {
        self.curves
            .contours()
            .get(self.contour)
            .map_or(&[], Contour::segments)
    }

    /// Its length in the world.
    pub(super) fn length(&self) -> f64 {
        self.world.last().copied().unwrap_or(0.0)
    }

    /// `along` kept on it: around a closed contour, past its start; stopped at the ends of an
    /// open one.
    pub(super) fn kept(&self, along: f64) -> f64 {
        let length = self.length();
        if self.closed && length > 0.0 {
            along.rem_euclid(length)
        } else {
            along.clamp(0.0, length)
        }
    }

    /// How far along it in the world `share` of its length in the object's space lies.
    pub(super) fn along(&self, share: f64) -> Option<f64> {
        let segments = self.segments();
        let (index, t) = locate(&self.own, segments, self.local, share)?;
        let segment = segments.get(index)?;
        let within = segment.arc_length_between(0.0, t, segment.hull_length() * 1e-9);
        Some(self.world.get(index)? + within)
    }

    /// The share of its length in the object's space that lies `along` it in the world.
    pub(super) fn share(&self, along: f64) -> f64 {
        let segments = self.segments();
        let total = self.own.last().copied().unwrap_or(0.0);
        let Some(last) = segments.len().checked_sub(1).filter(|_| total > 0.0) else {
            return 0.0;
        };
        let along = along.clamp(0.0, self.length());
        let index = self
            .world
            .get(1..)
            .map_or(0, |ends| ends.partition_point(|end| *end < along))
            .min(last);
        let (Some(segment), Some(start), Some(end), Some(own_start)) = (
            segments.get(index),
            self.world.get(index),
            self.world.get(index + 1),
            self.own.get(index),
        ) else {
            return 0.0;
        };
        let t = segment.param_at_length(along - start, (end - start).max(1.0) * 1e-12);
        let own = segment.transformed(self.local);
        let length = own_start + own.arc_length_between(0.0, t, own.hull_length() * 1e-9);
        (length / total).clamp(0.0, 1.0)
    }

    /// How far along it in the world its point nearest `point` (in the world) lies.
    pub(super) fn nearest(&self, point: Point) -> Option<f64> {
        let segments = self.segments();
        let (index, t, _) = segments
            .iter()
            .enumerate()
            .map(|(index, segment)| {
                let (t, squared) = segment.nearest(point);
                (index, t, squared)
            })
            .min_by(|a, b| a.2.total_cmp(&b.2))?;
        let segment = segments.get(index)?;
        let within = segment.arc_length_between(0.0, t, segment.hull_length() * 1e-9);
        Some(self.world.get(index)? + within)
    }
}
