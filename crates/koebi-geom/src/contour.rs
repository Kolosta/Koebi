//! [`Contours`]: a path's segments, ready to be measured, hit-tested and drawn. Built once per
//! edit by [`crate::Path::contours`]; every query here is allocation-free.

use crate::{Affine, Point, Rect, Segment, Vector};

/// How the inside of overlapping contours is decided, as in SVG.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum FillRule {
    /// Inside where the winding number is not zero.
    #[default]
    NonZero,
    /// Inside where the winding number is odd.
    EvenOdd,
}

/// The segments of one subpath, end to end.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contour {
    segments: Vec<Segment>,
    closed: bool,
}

/// The contours of a path.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contours {
    contours: Vec<Contour>,
}

/// The point of a contour nearest to a query, from [`Contours::nearest`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Nearest {
    /// The contour's index.
    pub contour: usize,
    /// The segment's index in its contour.
    pub segment: usize,
    /// The parameter on that segment.
    pub t: f64,
    /// The point itself.
    pub point: Point,
    /// Its distance to the query.
    pub distance: f64,
}

impl Contour {
    /// A contour of `segments`, closed or not.
    pub const fn new(segments: Vec<Segment>, closed: bool) -> Self {
        Self { segments, closed }
    }

    /// Its segments.
    pub fn segments(&self) -> &[Segment] {
        &self.segments
    }

    /// Whether its end joins its start.
    pub const fn is_closed(&self) -> bool {
        self.closed
    }

    /// Its length.
    pub fn length(&self) -> f64 {
        self.segments.iter().map(Segment::arc_length).sum()
    }

    /// The segment arc length `length` from the start falls on, and the parameter there: on a
    /// closed contour, going round past its start or its end; on an open one, clamped to it.
    /// `None` when it is empty.
    pub fn locate(&self, length: f64) -> Option<(&Segment, f64)> {
        // Its whole length is worked out only for what lies off it.
        if length >= 0.0
            && let Some(found) = self.walk(length)
        {
            return Some(found);
        }
        if self.closed
            && let Some(found) = self.walk(round(length, self.length()))
        {
            return Some(found);
        }
        if length > 0.0 {
            self.segments.last().map(|segment| (segment, 1.0))
        } else {
            self.segments.first().map(|segment| (segment, 0.0))
        }
    }

    /// The segment `length` from the start falls on, walking from there, and the parameter on
    /// it; `None` past the end.
    fn walk(&self, length: f64) -> Option<(&Segment, f64)> {
        let mut remaining = length;
        for segment in &self.segments {
            let own = segment.arc_length();
            if remaining <= own {
                let t = segment.param_at_length(remaining, own.max(1.0) * 1e-12);
                return Some((segment, t));
            }
            remaining -= own;
        }
        None
    }

    /// The point and the unit tangent at arc length `length` from the start
    /// ([`Contour::locate`]); `None` when it is empty.
    pub fn point_at_length(&self, length: f64) -> Option<(Point, Vector)> {
        let (segment, t) = self.locate(length)?;
        let tangent = segment.derivative(t).normalized().unwrap_or_else(|| {
            (segment.end() - segment.start())
                .normalized()
                .unwrap_or(Vector::new(1.0, 0.0))
        });
        Some((segment.eval(t), tangent))
    }

    /// The stretch of the contour from arc length `from` to `to`: an open contour of the pieces
    /// of its segments in between. A closed one is gone round past its start or its end, once at
    /// most; on an open one, both are clamped to it. Empty when `to` does not lie past `from`.
    #[must_use]
    pub fn between(&self, from: f64, to: f64) -> Self {
        let total = self.length();
        let mut segments = Vec::new();
        if self.closed && to > from {
            let start = round(from, total);
            let end = start + (to - from).min(total);
            self.pieces(start, end.min(total), &mut segments);
            self.pieces(0.0, end - total, &mut segments);
        } else {
            self.pieces(from.max(0.0), to.min(total), &mut segments);
        }
        Self::new(segments, false)
    }

    /// Adds to `pieces` those of its segments from arc length `from` to `to`, both on it: none
    /// when `to` does not lie past `from`.
    fn pieces(&self, from: f64, to: f64, pieces: &mut Vec<Segment>) {
        if to <= from {
            return;
        }
        let mut start = 0.0;
        for segment in &self.segments {
            let own = segment.arc_length();
            let end = start + own;
            if end > from && start < to && own > 0.0 {
                let accuracy = own.max(1.0) * 1e-12;
                let t0 = if from > start {
                    segment.param_at_length(from - start, accuracy)
                } else {
                    0.0
                };
                let t1 = if to < end {
                    segment.param_at_length(to - start, accuracy)
                } else {
                    1.0
                };
                if t1 > t0 {
                    pieces.push(segment.subsegment(t0, t1));
                }
            }
            start = end;
        }
    }

    /// The same contour, walked backward: what it winds counts the other way.
    #[must_use]
    pub fn reversed(&self) -> Self {
        Self::new(
            self.segments.iter().rev().map(Segment::reversed).collect(),
            self.closed,
        )
    }

    /// The winding of the ray from `point` toward +x, the contour closed by a line if it is
    /// open (as fills treat open subpaths).
    pub(crate) fn winding(&self, point: Point) -> i32 {
        let mut winding: i32 = self.segments.iter().map(|s| s.winding(point)).sum();
        if !self.closed
            && let (Some(first), Some(last)) = (self.segments.first(), self.segments.last())
        {
            winding += Segment::line(last.end(), first.start()).winding(point);
        }
        winding
    }
}

impl Contours {
    /// Removes every contour, keeping the storage.
    pub fn clear(&mut self) {
        self.contours.clear();
    }

    /// Adds `contour`.
    pub fn push(&mut self, contour: Contour) {
        self.contours.push(contour);
    }

    /// Adds every contour of `other`.
    pub fn append(&mut self, other: Self) {
        self.contours.extend(other.contours);
    }

    /// The contours.
    pub fn contours(&self) -> &[Contour] {
        &self.contours
    }

    /// Whether there is no segment at all.
    pub fn is_empty(&self) -> bool {
        self.contours.iter().all(|c| c.segments.is_empty())
    }

    /// The tight bounds of every segment.
    pub fn bounds(&self) -> Rect {
        self.contours
            .iter()
            .flat_map(|c| &c.segments)
            .fold(Rect::EMPTY, |bounds, segment| {
                bounds.union(segment.bounds())
            })
    }

    /// The contours mapped by `transform`.
    #[must_use]
    pub fn transformed(&self, transform: Affine) -> Self {
        Self {
            contours: self
                .contours
                .iter()
                .map(|c| Contour {
                    segments: c
                        .segments
                        .iter()
                        .map(|s| s.transformed(transform))
                        .collect(),
                    closed: c.closed,
                })
                .collect(),
        }
    }

    /// The winding number of `point`: how many times the contours turn around it, counted with
    /// their direction.
    pub fn winding(&self, point: Point) -> i32 {
        self.contours.iter().map(|c| c.winding(point)).sum()
    }

    /// Whether `point` lies inside the fill under `rule`.
    pub fn contains(&self, point: Point, rule: FillRule) -> bool {
        let winding = self.winding(point);
        match rule {
            FillRule::NonZero => winding != 0,
            FillRule::EvenOdd => winding % 2 != 0,
        }
    }

    /// The point of the contours nearest to `point`; `None` when there is no segment.
    pub fn nearest(&self, point: Point) -> Option<Nearest> {
        let mut best: Option<Nearest> = None;
        for (contour_index, contour) in self.contours.iter().enumerate() {
            for (segment_index, segment) in contour.segments.iter().enumerate() {
                // A segment whose bounds lie farther than the best so far cannot win.
                if let Some(found) = best {
                    let bounds = segment.bounds().inflated(found.distance);
                    if !bounds.contains(point) {
                        continue;
                    }
                }
                let (t, squared) = segment.nearest(point);
                let distance = squared.sqrt();
                if best.is_none_or(|found| distance < found.distance) {
                    best = Some(Nearest {
                        contour: contour_index,
                        segment: segment_index,
                        t,
                        point: segment.eval(t),
                        distance,
                    });
                }
            }
        }
        best
    }

    /// The distance from `point` to the nearest segment, infinite without segments.
    pub fn distance(&self, point: Point) -> f64 {
        self.nearest(point)
            .map_or(f64::INFINITY, |found| found.distance)
    }
}

/// Arc length `length` from the start of a closed contour `total` long, brought onto it by going
/// round it. Its end is its own, not its start.
fn round(length: f64, total: f64) -> f64 {
    if (0.0..=total).contains(&length) {
        length
    } else {
        // No place at all when either is no length: the start.
        length.rem_euclid(total).max(0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Path, Rect};

    fn square(min: f64, max: f64, clockwise: bool) -> Vec<Segment> {
        let mut corners = [
            Point::new(min, min),
            Point::new(max, min),
            Point::new(max, max),
            Point::new(min, max),
        ];
        if !clockwise {
            corners.reverse();
        }
        (0..4)
            .map(|i| Segment::line(corners[i], corners[(i + 1) % 4]))
            .collect()
    }

    #[test]
    fn a_contour_walked_backward_winds_the_other_way() {
        let square = Path::rectangle(Rect::new(Point::new(0.0, 0.0), Point::new(4.0, 2.0)));
        let contour = square.contours().contours()[0].clone();
        let mut backward = Contours::default();
        backward.push(contour.reversed());
        let inside = Point::new(1.0, 1.0);
        assert_eq!(backward.winding(inside), -square.contours().winding(inside));
        assert_eq!(backward.winding(Point::new(5.0, 1.0)), 0);
        assert!(contour.reversed().is_closed());
        assert_eq!(contour.reversed().reversed(), contour);
    }

    #[test]
    fn rules_decide_holes() {
        // An outer square and an inner one: same direction makes a hole only under even-odd;
        // the opposite direction makes a hole under both rules.
        let point = Point::new(5.0, 5.0);
        let mut same = Contours::default();
        same.push(Contour::new(square(0.0, 10.0, true), true));
        same.push(Contour::new(square(3.0, 7.0, true), true));
        assert!(same.contains(point, FillRule::NonZero));
        assert!(!same.contains(point, FillRule::EvenOdd));
        let mut opposite = Contours::default();
        opposite.push(Contour::new(square(0.0, 10.0, true), true));
        opposite.push(Contour::new(square(3.0, 7.0, false), true));
        assert!(!opposite.contains(point, FillRule::NonZero));
        assert!(opposite.contains(Point::new(1.0, 1.0), FillRule::NonZero));
        assert!(!opposite.contains(Point::new(11.0, 1.0), FillRule::NonZero));
    }

    #[test]
    fn rays_through_corners_count_once() {
        let mut square_contours = Contours::default();
        square_contours.push(Contour::new(square(0.0, 10.0, true), true));
        // The ray at the height of the top edge and of a corner.
        assert!(square_contours.contains(Point::new(5.0, 0.0), FillRule::NonZero));
        assert!(!square_contours.contains(Point::new(-1.0, 0.0), FillRule::NonZero));
        assert!(!square_contours.contains(Point::new(-1.0, 10.0), FillRule::NonZero));
    }

    #[test]
    fn curved_contours_contain_what_they_enclose() {
        let ellipse = Path::exact_ellipse(Point::new(0.0, 0.0), Vector::new(10.0, 5.0)).contours();
        assert!(ellipse.contains(Point::new(9.9, 0.0), FillRule::NonZero));
        assert!(!ellipse.contains(Point::new(10.1, 0.0), FillRule::NonZero));
        assert!(ellipse.contains(Point::new(0.0, 4.99), FillRule::EvenOdd));
        assert!(!ellipse.contains(Point::new(7.2, 3.6), FillRule::EvenOdd));
        let bounds = ellipse.bounds();
        assert!(bounds.min.distance(Point::new(-10.0, -5.0)) < 1e-9);
        assert!(bounds.max.distance(Point::new(10.0, 5.0)) < 1e-9);
    }

    #[test]
    fn an_open_subpath_fills_as_if_closed() {
        let mut open = Contours::default();
        let mut segments = square(0.0, 10.0, true);
        segments.pop();
        open.push(Contour::new(segments, false));
        assert!(open.contains(Point::new(5.0, 5.0), FillRule::NonZero));
    }

    #[test]
    fn distances_and_lengths_on_a_circle() {
        let circle = Path::exact_ellipse(Point::new(0.0, 0.0), Vector::new(2.0, 2.0)).contours();
        let distance = circle.distance(Point::new(5.0, 0.0));
        assert!((distance - 3.0).abs() < 1e-9, "{distance}");
        let contour = &circle.contours()[0];
        let length = contour.length();
        assert!(
            (length - 4.0 * core::f64::consts::PI).abs() < 1e-8,
            "{length}"
        );
        let (point, tangent) = contour.point_at_length(length / 2.0).unwrap();
        assert!(point.distance(Point::new(-2.0, 0.0)) < 1e-8, "{point:?}");
        assert!((tangent.length() - 1.0).abs() < 1e-12);
        assert!(Rect::EMPTY.is_empty());
    }

    #[test]
    fn a_stretch_between_two_lengths_follows_the_contour() {
        // An L: 10 along x, then 10 down.
        let contour = Contour::new(
            vec![
                Segment::line(Point::new(0.0, 0.0), Point::new(10.0, 0.0)),
                Segment::line(Point::new(10.0, 0.0), Point::new(10.0, 10.0)),
            ],
            false,
        );
        let stretch = contour.between(5.0, 13.0);
        assert!(!stretch.is_closed());
        assert!((stretch.length() - 8.0).abs() < 1e-9);
        let start = stretch.segments()[0].start();
        let end = stretch.segments()[stretch.segments().len() - 1].end();
        assert!((start - Point::new(5.0, 0.0)).length() < 1e-9);
        assert!((end - Point::new(10.0, 3.0)).length() < 1e-9);
        // Clamped, and empty when backwards.
        assert!((contour.between(-4.0, 40.0).length() - 20.0).abs() < 1e-9);
        assert_eq!(contour.between(7.0, 3.0).segments().len(), 0);
    }

    #[test]
    fn a_closed_contour_is_gone_round_past_its_start_and_its_end() {
        // Clockwise from the corner (0, 0): along the top first, up the left side last.
        let contour = Contour::new(square(0.0, 10.0, true), true);
        for lap in [-40.0, 0.0, 40.0, 80.0] {
            let (point, _) = contour.point_at_length(lap + 37.0).unwrap();
            assert!(point.distance(Point::new(0.0, 3.0)) < 1e-9, "{lap}");
        }
        // Over the start, from before it or from past its end: one stretch, in order.
        for lap in [0.0, 40.0] {
            let stretch = contour.between(lap - 3.0, lap + 2.0);
            let ends: Vec<_> = stretch
                .segments()
                .iter()
                .map(|segment| (segment.start(), segment.end()))
                .collect();
            let expected = [
                (Point::new(0.0, 3.0), Point::new(0.0, 0.0)),
                (Point::new(0.0, 0.0), Point::new(2.0, 0.0)),
            ];
            assert_eq!(ends.len(), expected.len());
            for (end, expected) in ends.iter().zip(expected) {
                assert!(
                    end.0.distance(expected.0) < 1e-9 && end.1.distance(expected.1) < 1e-9,
                    "{lap}: {ends:?}"
                );
            }
        }
        // Its ends are its own: a stretch up to either does not go past it.
        assert_eq!(contour.between(35.0, 40.0).segments().len(), 1);
        assert_eq!(contour.between(0.0, 5.0).segments().len(), 1);
        // Once round at most, from where it starts.
        let lap = contour.between(5.0, 95.0);
        assert!((lap.length() - 40.0).abs() < 1e-9 && !lap.is_closed());
        assert!(lap.segments()[0].start().distance(Point::new(5.0, 0.0)) < 1e-9);
        assert_eq!(contour.between(7.0, 3.0).segments().len(), 0);
        // Without length, it is nowhere to go round.
        let nothing = Contour::new(Vec::new(), true);
        assert_eq!(nothing.point_at_length(3.0), None);
        assert_eq!(nothing.between(-1.0, 1.0).segments().len(), 0);
        // Nor does what is no length lead anywhere but to an end.
        for length in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            let (point, _) = contour.point_at_length(length).unwrap();
            assert!(point.distance(Point::ORIGIN) < 1e-9, "{length}");
            assert!(contour.between(length, 5.0).length() <= 40.0 + 1e-9);
        }
    }
}
