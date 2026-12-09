//! Changing a subpath's spline ([`set_spline`]): what keeps the curve, and what keeps the points.
//!
//! - **Bézier to NURBS keeps the curve exactly:** the anchors and their handles' tips become the
//!   control points of a cubic NURBS with Bézier knots, which draws the same cubics.
//! - **NURBS to Bézier keeps the curve:** exactly for a cubic NURBS with Bézier knots and no
//!   weights (the inverse of the above, anchors back where they were); otherwise each span
//!   becomes cubics, exact for polynomial spans up to the third degree, within a ten-thousandth
//!   of their size for rational or higher ones. Each anchor takes the kind its handles show.
//! - **To and from polylines keeps the points:** the anchors or control points stay, a polyline
//!   drawing straight between them, a NURBS made from one smoothing them, a Bézier subpath made
//!   from one straight until handles grow.
//! - **Junctions and hidden points stay** where their points stay: an anchor or control point
//!   kept, or an end of the curve made where it was. The subpaths changed are those of the anchors selected
//!   themselves, not those of the junctions they belong to: a branch keeps its spline.

use super::topology::Remap;
use crate::nurbs::NurbsKnots;
use crate::path::{Anchor, HandleKind, Path, Spline, SplineKind, Subpath};
use crate::{Point, Segment, Vector};

/// The spline of a NURBS made from a Bézier subpath: cubic, its knots laying out Bézier spans.
const BEZIER_NURBS: Spline = Spline::Nurbs {
    order: 4,
    knots: NurbsKnots {
        endpoint: true,
        bezier: true,
    },
};

/// How far an approximated cubic may stray from the span it stands for, as a share of the
/// span's control polygon's length.
const TOLERANCE: f64 = 1e-4;

/// How many times a span is halved, at most, for its cubics to follow it.
const MAX_SPLITS: u32 = 10;

/// Makes the subpaths with an anchor `selected` (by subpath and anchor index) of the spline
/// `kind`, as the module says; subpaths of that kind already stay as they are.
pub fn set_spline(
    path: &mut Path,
    selected: &dyn Fn(usize, usize) -> bool,
    kind: SplineKind,
) -> Remap {
    let mut remap = Remap::identity(path);
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        let count = subpath.anchors.len();
        if subpath.spline.kind() == kind || !(0..count).any(|a| selected(s, a)) {
            continue;
        }
        let marked: Vec<(usize, Anchor)> = (subpath.anchors.iter().enumerate())
            .filter(|(_, anchor)| anchor.junction.is_some() || anchor.hidden)
            .map(|(a, anchor)| (a, *anchor))
            .collect();
        match (subpath.spline.kind(), kind) {
            (_, SplineKind::Poly) => {
                for anchor in &mut subpath.anchors {
                    *anchor = Anchor {
                        junction: anchor.junction,
                        hidden: anchor.hidden,
                        ..Anchor::corner(anchor.position)
                    };
                }
                subpath.spline = Spline::Poly;
            }
            (SplineKind::Poly, SplineKind::Bezier) => subpath.spline = Spline::Bezier,
            (SplineKind::Poly, SplineKind::Nurbs) => subpath.spline = Spline::NURBS,
            (SplineKind::Bezier, SplineKind::Nurbs) => {
                *subpath = bezier_to_nurbs(subpath);
                // Each anchor is every third control point.
                remap.set_subpath(s, (0..count).map(|a| Some((s, 3 * a))));
            }
            (SplineKind::Nurbs, SplineKind::Bezier) => {
                if let Some(bezier) = nurbs_as_bezier(subpath) {
                    *subpath = bezier;
                    remap.set_subpath(s, (0..count).map(|a| (a % 3 == 0).then_some((s, a / 3))));
                } else {
                    *subpath = nurbs_to_bezier(subpath);
                    remap.set_subpath(s, (0..count).map(|_| None));
                }
            }
            (SplineKind::Bezier, SplineKind::Bezier) | (SplineKind::Nurbs, SplineKind::Nurbs) => {}
        }
        keep_marks(subpath, s, &marked, &remap);
    }
    path.settle();
    remap
}

/// Gives the junctions and hidden flags of the anchors `marked` (by index) of the subpath `s`
/// before back to the anchors of `subpath` they became, as `remap` says, or else to an anchor
/// made where they were: an end of a curve made anew. A point that left the curve, as a NURBS
/// control point does, lets its junction go and shows again.
fn keep_marks(subpath: &mut Subpath, s: usize, marked: &[(usize, Anchor)], remap: &Remap) {
    for &(a, before) in marked {
        let position = before.position;
        let near = |anchor: &Anchor| {
            let scale = position.x.abs().max(position.y.abs()).max(1.0);
            anchor.position.distance(position) <= 1e-9 * scale
        };
        let made = match remap.get(s, a) {
            Some((_, b)) => subpath.anchors.get_mut(b),
            None => subpath.anchors.iter_mut().find(|anchor| near(anchor)),
        };
        if let Some(anchor) = made {
            anchor.junction = before.junction;
            anchor.hidden = before.hidden;
        }
    }
}

/// The cubic NURBS with Bézier knots drawing what the Bézier `subpath` draws.
fn bezier_to_nurbs(subpath: &Subpath) -> Subpath {
    let anchors = &subpath.anchors;
    let count = anchors.len();
    let tip = |anchor: &Anchor, handle: Option<Vector>| {
        Anchor::corner(anchor.position + handle.unwrap_or(Vector::ZERO))
    };
    let mut points = Vec::with_capacity(3 * count);
    for (a, anchor) in anchors.iter().enumerate() {
        if a > 0 && !subpath.closed {
            points.push(tip(anchor, anchor.handle_in));
        }
        points.push(Anchor::corner(anchor.position));
        if subpath.closed {
            let next = &anchors[(a + 1) % count];
            points.push(tip(anchor, anchor.handle_out));
            points.push(tip(next, next.handle_in));
        } else if a + 1 < count {
            points.push(tip(anchor, anchor.handle_out));
        }
    }
    Subpath {
        anchors: points,
        closed: subpath.closed,
        spline: BEZIER_NURBS,
    }
}

/// The Bézier subpath of a cubic NURBS with Bézier knots and no weights, its anchors every
/// third control point and its handles the points between; `None` for any other NURBS.
fn nurbs_as_bezier(subpath: &Subpath) -> Option<Subpath> {
    let points = &subpath.anchors;
    let count = points.len();
    let Spline::Nurbs { order: 4, knots } = subpath.spline else {
        return None;
    };
    let fits = if subpath.closed {
        count >= 3 && count.is_multiple_of(3)
    } else {
        count >= 4 && (count - 1).is_multiple_of(3)
    };
    if !knots.bezier || !fits || points.iter().any(|point| point.weight != 1.0) {
        return None;
    }
    let at = |i: usize| points[i % count].position;
    let anchors = (0..count)
        .step_by(3)
        .map(|i| {
            let position = at(i);
            let handle_in = (i > 0 || subpath.closed).then(|| at(i + count - 1) - position);
            let handle_out = (i + 1 < count).then(|| at(i + 1) - position);
            with_kind(position, handle_in, handle_out)
        })
        .collect();
    Some(Subpath {
        anchors,
        closed: subpath.closed,
        spline: Spline::Bezier,
    })
}

/// The Bézier subpath following any NURBS: its spans as cubics, each anchor where spans meet.
fn nurbs_to_bezier(subpath: &Subpath) -> Subpath {
    let mut spans = Vec::new();
    subpath.segments_into(&mut spans);
    let mut cubics = Vec::with_capacity(spans.len());
    for span in &spans {
        cubics_of(
            span,
            span.hull_length() * TOLERANCE,
            MAX_SPLITS,
            &mut cubics,
        );
    }
    if cubics.is_empty() {
        return Subpath {
            spline: Spline::Bezier,
            ..subpath.clone()
        };
    }
    let count = cubics.len();
    // An anchor at the start of each cubic, and one at the end of an open subpath.
    let ends = if subpath.closed { count } else { count + 1 };
    let anchors = (0..ends)
        .map(|i| {
            let before = (i > 0 || subpath.closed).then(|| cubics[(i + count - 1) % count]);
            let after = (i < count).then(|| cubics[i]);
            let position = after.map_or_else(|| before.expect("a cubic")[3], |after| after[0]);
            with_kind(
                position,
                before.map(|before| before[2] - position),
                after.map(|after| after[1] - position),
            )
        })
        .collect();
    Subpath {
        anchors,
        closed: subpath.closed,
        spline: Spline::Bezier,
    }
}

/// Appends to `out` cubics following `span` within `tolerance`, halving it up to `splits` times.
fn cubics_of(span: &Segment, tolerance: f64, splits: u32, out: &mut Vec<[Point; 4]>) {
    let cubic = match *span {
        Segment::Line([a, b]) => [a, a, b, b],
        Segment::Quad([a, b, c]) => [a, a + (b - a) * (2.0 / 3.0), c + (b - c) * (2.0 / 3.0), c],
        Segment::Cubic(points) => points,
        Segment::Rational(_) => {
            // The cubic with the span's ends and end derivatives; halved until close enough.
            let (start, end) = (span.start(), span.end());
            let cubic = [
                start,
                start + span.derivative(0.0) / 3.0,
                end - span.derivative(1.0) / 3.0,
                end,
            ];
            let strays = [0.25, 0.5, 0.75]
                .into_iter()
                .any(|t| Segment::Cubic(cubic).eval(t).distance(span.eval(t)) > tolerance);
            if strays && splits > 0 {
                let (left, right) = span.split(0.5);
                cubics_of(&left, tolerance, splits - 1, out);
                cubics_of(&right, tolerance, splits - 1, out);
                return;
            }
            cubic
        }
    };
    out.push(cubic);
}

/// An anchor at `position` with the handles `handle_in` and `handle_out` and the kind they
/// show: symmetric for opposite handles of one length, smooth for opposite ones, else a corner.
/// A handle of no length is none.
fn with_kind(position: Point, handle_in: Option<Vector>, handle_out: Option<Vector>) -> Anchor {
    let some = |handle: Option<Vector>| handle.filter(|handle| handle.length() > 0.0);
    let (handle_in, handle_out) = (some(handle_in), some(handle_out));
    let kind = match (handle_in, handle_out) {
        (Some(back), Some(ahead)) => {
            let scale = back.length().max(ahead.length());
            let opposite = (back.x * ahead.y - back.y * ahead.x).abs() <= 1e-9 * scale * scale
                && back.x * ahead.x + back.y * ahead.y < 0.0;
            if !opposite {
                HandleKind::Corner
            } else if (back.length() - ahead.length()).abs() <= 1e-9 * scale {
                HandleKind::Symmetric
            } else {
                HandleKind::Smooth
            }
        }
        _ => HandleKind::Corner,
    };
    Anchor {
        handle_in,
        handle_out,
        kind,
        ..Anchor::corner(position)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A closed Bézier circle and an open wave with handles of each kind.
    fn shapes() -> Path {
        let mut path = Path::ellipse(Point::new(0.0, 0.0), Vector::new(20.0, 10.0));
        path.subpaths.push(Subpath {
            anchors: vec![
                Anchor {
                    handle_out: Some(Vector::new(3.0, -4.0)),
                    ..Anchor::corner(Point::new(0.0, 40.0))
                },
                Anchor {
                    handle_in: Some(Vector::new(-2.0, 1.0)),
                    handle_out: Some(Vector::new(6.0, -3.0)),
                    kind: HandleKind::Smooth,
                    ..Anchor::corner(Point::new(10.0, 40.0))
                },
                Anchor::corner(Point::new(20.0, 40.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        });
        path
    }

    fn assert_same_curves(a: &Path, b: &Path) {
        let (a, b) = (a.contours(), b.contours());
        for (a, b) in a.contours().iter().zip(b.contours()) {
            assert_eq!(a.segments().len(), b.segments().len());
            for (a, b) in a.segments().iter().zip(b.segments()) {
                for i in 0..=8 {
                    let t = f64::from(i) / 8.0;
                    assert!(a.eval(t).distance(b.eval(t)) < 1e-9);
                }
            }
        }
    }

    #[test]
    fn bezier_to_nurbs_and_back_keeps_the_curves_the_anchors_and_their_kinds() {
        let bezier = shapes();
        let mut path = bezier.clone();
        let remap = set_spline(&mut path, &|_, _| true, SplineKind::Nurbs);
        assert_eq!(path.subpaths[0].anchors.len(), 12);
        assert_eq!(path.subpaths[1].anchors.len(), 7);
        assert_same_curves(&path, &bezier);
        assert_eq!(remap.get(1, 2), Some((1, 6)));
        assert_eq!(path.subpaths[1].anchors[6].position, Point::new(20.0, 40.0));
        let remap = set_spline(&mut path, &|_, _| true, SplineKind::Bezier);
        assert_same_curves(&path, &bezier);
        assert_eq!(path.subpaths[0].anchors, bezier.subpaths[0].anchors);
        let wave = &path.subpaths[1].anchors;
        assert_eq!(wave[1].kind, HandleKind::Smooth);
        assert_eq!((wave[2].handle_in, wave[2].handle_out), (None, None));
        assert_eq!((remap.get(1, 3), remap.get(1, 4)), (Some((1, 1)), None));
    }

    #[test]
    fn rational_nurbs_become_cubics_that_follow_them() {
        let circle = Path::exact_ellipse(Point::new(0.0, 0.0), Vector::new(10.0, 10.0));
        let mut path = circle.clone();
        let remap = set_spline(&mut path, &|_, _| true, SplineKind::Bezier);
        let subpath = &path.subpaths[0];
        assert!(subpath.closed);
        assert_eq!(remap.get(0, 0), None);
        for segment in path.contours().contours()[0].segments() {
            for i in 0..=16 {
                let radius = segment.eval(f64::from(i) / 16.0).distance(Point::ORIGIN);
                assert!((radius - 10.0).abs() < 20.0 * TOLERANCE, "{radius}");
            }
        }
        // A smooth curve: every anchor smooth.
        assert!(
            subpath
                .anchors
                .iter()
                .all(|anchor| matches!(anchor.kind, HandleKind::Smooth | HandleKind::Symmetric))
        );
    }

    #[test]
    fn polylines_keep_their_points_and_unselected_subpaths_stay() {
        let mut path = shapes();
        let remap = set_spline(&mut path, &|s, _| s == 1, SplineKind::Poly);
        assert_eq!(path.subpaths[0], shapes().subpaths[0]);
        let wave = &path.subpaths[1];
        assert_eq!(wave.spline, Spline::Poly);
        assert!(
            wave.anchors
                .iter()
                .all(|anchor| anchor.handle_out.is_none())
        );
        assert_eq!(remap.get(1, 1), Some((1, 1)));
        set_spline(&mut path, &|s, _| s == 1, SplineKind::Nurbs);
        assert_eq!(path.subpaths[1].spline, Spline::NURBS);
        assert_eq!(path.subpaths[1].anchors.len(), 3);
    }
}
