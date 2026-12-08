//! Tracing along the drawing's curves with the pen (#308, [ADR 0032]), as Carto's pen did.
//!
//! - **Holding Shift** with the pen of a Bézier curve or of a free shape, a diamond marks the
//!   point of the drawing's curves nearest the pointer, within
//!   `component.viewport.pen.follow-reach` ([`aimed`]): on a stroke's line or a fill's
//!   outline, the curve being drawn left out.
//! - **A click on it** places a point there and locks onto that curve ([`Trace`]): however far
//!   the pointer goes, the part traced runs along the curve to where the pointer projects onto
//!   it; on a closed curve, on across its seam the way the pointer went round.
//! - **A click while locked** keeps the part traced as it is ([`extend`]): the pieces of the
//!   curve's segments, cut at both ends, become the next points and their handles. The tracing
//!   goes on from there.
//! - **Releasing Shift** lets the curve go.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_core::{Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::eval::{Program, Step};
use koebi_geom::{Anchor, Contours, HandleKind, Point, Segment, Vector, fit};
use koebi_render::{IconColors, IconPrimitive, Scene};
use koebi_ui::Ui;

use super::CanvasInput;
use super::pen::{PenStyle, pixels_per_unit};

/// The shortest part of a segment traced, in its parameter: shorter ones are left out.
const SHORTEST: f64 = 1e-9;

/// How far a point may be from the tangent through the other handle and still make a smooth
/// point, as the sine of the angle between them.
const ALIGNED: f64 = 1e-6;

/// A point of a curve of the drawing the pen aims at.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Hit {
    /// The curves it lies on, in the world: a stroke's line or a fill's outline.
    curves: Arc<Contours>,
    /// Which of them.
    contour: usize,
    /// Where on it: the index of a segment plus the parameter on it.
    at: f64,
    /// The point.
    pub(crate) point: Point,
}

/// The position of the parameter `t` of the segment `index`: the two as one number.
#[allow(
    clippy::cast_precision_loss,
    reason = "a curve has far fewer than 2^52 segments"
)]
fn position(index: usize, t: f64) -> f64 {
    index as f64 + t
}

/// The point the pen aims at with Shift held, the pointer over the canvas: the nearest point
/// of the curves the canvas draws within `component.viewport.pen.follow-reach`, but those of
/// `skip` (the curve being drawn). `None` without Shift.
pub(crate) fn aimed(ui: &Ui<'_>, canvas: &CanvasInput<'_>, skip: Option<NodeId>) -> Option<Hit> {
    if !ui.input().modifiers().shift() {
        return None;
    }
    let (area, blocked) = (canvas.area, canvas.blocked);
    let at = ui
        .pointer()
        .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free())?;
    let point = (canvas.to_document)(at);
    aim(canvas.pages, point, reach(canvas, point), skip)
}

/// How near `point` a curve is aimed at, in document units: the
/// `component.viewport.pen.follow-reach` pixels of the view.
pub(crate) fn reach(canvas: &CanvasInput<'_>, point: Point) -> f64 {
    f64::from(canvas.style.pen.follow_reach) / pixels_per_unit(canvas, point)
}

/// The point of the curves `pages` draw nearest to `point` within `reach` (world units), but
/// those of `skip`: a stroke's line, a fill's outline.
pub(crate) fn aim(
    pages: &[Arc<Program>],
    point: Point,
    reach: f64,
    skip: Option<NodeId>,
) -> Option<Hit> {
    let mut best: Option<Hit> = None;
    let mut nearest = reach;
    for step in pages.iter().flat_map(|page| page.steps()) {
        let (object, curves) = match step {
            Step::Draw(draw) => (draw.object, draw.line.as_ref().unwrap_or(&draw.outline)),
            Step::ViewStroke(stroke) => (stroke.object, &stroke.geometry),
            _ => continue,
        };
        if object.is_none() || object == skip {
            continue;
        }
        for (contour, curve) in curves.contours().iter().enumerate() {
            for (index, segment) in curve.segments().iter().enumerate() {
                // Farther than the nearest so far: it cannot be nearer.
                if !segment.bounds().inflated(nearest).contains(point) {
                    continue;
                }
                let (t, squared) = segment.nearest(point);
                let distance = squared.sqrt();
                if distance <= nearest {
                    nearest = distance;
                    best = Some(Hit {
                        curves: Arc::clone(curves),
                        contour,
                        at: position(index, t),
                        point: segment.eval(t),
                    });
                }
            }
        }
    }
    best
}

/// A curve the pen locked onto, and the part of it traced since the last point placed.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Trace {
    /// The curve's segments, in the world.
    segments: Vec<Segment>,
    /// Whether its end joins its start.
    closed: bool,
    /// Where the part traced starts: the index of a segment plus the parameter on it.
    from: f64,
    /// Where it ends: where the pointer projects onto the curve. On a closed curve, counted on
    /// past the seam (past the last segment, or below the first) the way the pointer went
    /// round, a turn from `from` at most.
    to: f64,
}

impl Trace {
    /// Locks onto the curve of `hit`, nothing traced yet.
    pub(crate) fn lock(hit: &Hit) -> Option<Self> {
        let curve = hit.curves.contours().get(hit.contour)?;
        if curve.segments().is_empty() {
            return None;
        }
        Some(Self {
            segments: curve.segments().to_vec(),
            closed: curve.is_closed(),
            from: hit.at,
            to: hit.at,
        })
    }

    /// The whole curve, as a position: its number of segments.
    fn span(&self) -> f64 {
        position(self.segments.len(), 0.0)
    }

    /// Follows the pointer at `point`: the part traced ends where it projects onto the curve.
    /// `false` when that moves nothing.
    pub(crate) fn follow(&mut self, point: Point) -> bool {
        let Some(mut at) = self.project(point) else {
            return false;
        };
        if self.closed {
            let span = self.span();
            // Across the seam: the turn of the curve nearest where the trace ended.
            at += ((self.to - at) / span).round() * span;
            at = at.clamp(self.from - span, self.from + span);
        }
        if (at - self.to).abs() < SHORTEST {
            return false;
        }
        self.to = at;
        true
    }

    /// Where `point` projects onto the curve: the position of its nearest point.
    fn project(&self, point: Point) -> Option<f64> {
        let mut best: Option<(f64, f64)> = None;
        for (index, segment) in self.segments.iter().enumerate() {
            if let Some((_, squared)) = best
                && !segment.bounds().inflated(squared.sqrt()).contains(point)
            {
                continue;
            }
            let (t, squared) = segment.nearest(point);
            if best.is_none_or(|(_, nearest)| squared < nearest) {
                best = Some((position(index, t), squared));
            }
        }
        best.map(|(at, _)| at)
    }

    /// The segment at position `at` and the parameter on it; past the seam of a closed curve,
    /// counted round again.
    fn locate(&self, at: f64) -> (usize, f64) {
        let span = self.span();
        let at = if self.closed {
            at.rem_euclid(span)
        } else {
            at.clamp(0.0, span)
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "a position from 0 to the number of segments"
        )]
        let index = (at.floor() as usize).min(self.segments.len() - 1);
        (index, (at - position(index, 0.0)).clamp(0.0, 1.0))
    }

    /// The point the part traced ends on.
    pub(crate) fn end(&self) -> Point {
        let (index, t) = self.locate(self.to);
        self.segments[index].eval(t)
    }

    /// Whether anything is traced.
    pub(crate) fn traced(&self) -> bool {
        (self.to - self.from).abs() >= SHORTEST
    }

    /// Appends the part traced to `out`, in the way it was traced: a piece of each segment it
    /// crosses, cut at both ends.
    pub(crate) fn pieces(&self, out: &mut Vec<Segment>) {
        let start = out.len();
        let backward = self.to < self.from;
        let (low, high) = if backward {
            (self.to, self.from)
        } else {
            (self.from, self.to)
        };
        let mut at = low;
        while high - at >= SHORTEST {
            let next = (at.floor() + 1.0).min(high);
            if next - at >= SHORTEST {
                let (index, t) = self.locate(at);
                let end = (t + (next - at)).min(1.0);
                out.push(self.segments[index].subsegment(t, end));
            }
            at = next;
        }
        if backward {
            let traced = &mut out[start..];
            traced.reverse();
            for piece in traced {
                *piece = piece.reversed();
            }
        }
    }

    /// Starts the part traced again where it ends, once it was kept.
    pub(crate) fn restart(&mut self) {
        if self.closed {
            self.to = self.to.rem_euclid(self.span());
        }
        self.from = self.to;
    }
}

/// Appends `pieces` to `anchors`, whose last point is where they start: a point at the end of
/// each piece, with the handles that make the same curve. Lines and Béziers are kept exactly,
/// a quadratic raised to a cubic; a rational piece (an exact conic, a NURBS span) is fitted
/// within `tolerance`. A point where two pieces go on along one tangent is smooth; others are
/// corners.
pub(crate) fn extend(anchors: &mut Vec<Anchor>, pieces: &[Segment], tolerance: f64) {
    for piece in pieces {
        let joint = anchors.len().checked_sub(1);
        match *piece {
            Segment::Line([_, end]) => {
                set_out(anchors, None);
                anchors.push(Anchor::corner(end));
            }
            Segment::Quad([start, control, end]) => {
                let out = (control - start) * (2.0 / 3.0);
                let back = (control - end) * (2.0 / 3.0);
                push_cubic(anchors, out, end, back);
            }
            Segment::Cubic([start, out, back, end]) => {
                push_cubic(anchors, out - start, end, back - end);
            }
            Segment::Rational(_) => {
                let mut points = vec![piece.start()];
                piece.flatten(tolerance / 4.0, &mut points);
                let mut fitted = fit(&points, tolerance, false).anchors.into_iter();
                if let Some(first) = fitted.next() {
                    set_out(anchors, first.handle_out);
                }
                anchors.extend(fitted);
            }
        }
        if let Some(joint) = joint.and_then(|joint| anchors.get_mut(joint)) {
            settle(joint);
        }
    }
}

/// A handle of `vector`, `None` for none.
fn handle(vector: Vector) -> Option<Vector> {
    (vector.length_squared() > 0.0).then_some(vector)
}

/// Gives the last of `anchors` the outgoing handle `out`.
fn set_out(anchors: &mut [Anchor], out: Option<Vector>) {
    if let Some(last) = anchors.last_mut() {
        last.handle_out = out;
    }
}

/// Appends a cubic: the last of `anchors` takes the handle `out`, and a point at `end` the
/// handle `back`.
fn push_cubic(anchors: &mut Vec<Anchor>, out: Vector, end: Point, back: Vector) {
    set_out(anchors, handle(out));
    anchors.push(Anchor {
        handle_in: handle(back),
        ..Anchor::corner(end)
    });
}

/// Gives `anchor` the kind its handles make: smooth when they go on along one line, a corner
/// otherwise.
fn settle(anchor: &mut Anchor) {
    let aligned = anchor
        .handle_in
        .and_then(Vector::normalized)
        .zip(anchor.handle_out.and_then(Vector::normalized))
        .is_some_and(|(back, out)| back.cross(out).abs() < ALIGNED && back.dot(out) < 0.0);
    anchor.kind = if aligned {
        HandleKind::Smooth
    } else {
        HandleKind::Corner
    };
}

/// Draws the diamond on the point the pen aims at, `at` on the screen.
pub(crate) fn diamond(scene: &mut Scene, at: Vec2, style: &PenStyle) {
    scene.push_icon(&IconPrimitive {
        rect: Rect::from_center_size(at, Vec2::splat(style.diamond)),
        icon: koebi_icons::curves::FOLLOW.index(),
        colors: IconColors::zones(&[style.anchors.vertex, style.trace]),
        opacity: 1.0,
        rotation: 0.0,
    });
}

#[cfg(test)]
mod tests {
    use koebi_doc::eval::Evaluator;
    use koebi_doc::ops::{self, Shape};
    use koebi_doc::session::{DefaultStroke, DefaultStyle};
    use koebi_geom::{Path, Spline, Subpath};

    use super::*;

    /// A page with a filled 20 × 20 square centered on (100, 0), and a line from (0, 50) to
    /// (40, 50) stroked 4 wide; its program, and the square.
    fn drawing() -> (Arc<Program>, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(20.0, 20.0));
        let a = ops::add_shape(&mut document, page.stack, square).unwrap();
        ops::set_location(&mut document, a, Vector::new(100.0, 0.0)).unwrap();
        let line = Path {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(Point::new(0.0, 0.0)),
                    Anchor::corner(Point::new(40.0, 0.0)),
                ],
                closed: false,
                spline: Spline::Bezier,
            }],
        };
        let style = DefaultStyle {
            fill: None,
            stroke: Some(DefaultStroke {
                color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
                width: 4.0,
            }),
        };
        let b =
            ops::add_styled_shape(&mut document, page.stack, Shape::Path(line), &style).unwrap();
        ops::set_location(&mut document, b, Vector::new(0.0, 50.0)).unwrap();
        let mut evaluator = Evaluator::new();
        (Arc::clone(&evaluator.programs(&document)[0]), a)
    }

    /// A closed square of side 10 from (0, 0), its sides clockwise on the screen from the top.
    fn square() -> Trace {
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(10.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(0.0, 10.0),
        ];
        Trace {
            segments: (0..4)
                .map(|i| Segment::line(corners[i], corners[(i + 1) % 4]))
                .collect(),
            closed: true,
            from: 0.0,
            to: 0.0,
        }
    }

    fn close(a: Point, b: Point) -> bool {
        (a - b).length() < 1e-9
    }

    /// Whether `a` and `b` draw the same curve.
    fn same(a: &Segment, b: &Segment) -> bool {
        (0..=8).all(|step| close(a.eval(f64::from(step) / 8.0), b.eval(f64::from(step) / 8.0)))
    }

    #[test]
    fn the_pen_aims_at_the_nearest_curve_point_within_reach_but_its_own_curve() {
        let (program, square) = drawing();
        let pages = core::slice::from_ref(&program);
        // Beside the square's right side.
        let hit = aim(pages, Point::new(113.0, 4.0), 5.0, None).unwrap();
        assert!(close(hit.point, Point::new(110.0, 4.0)));
        // Out of reach.
        assert_eq!(aim(pages, Point::new(118.0, 4.0), 5.0, None), None);
        // Left out, the square is not aimed at.
        assert_eq!(aim(pages, Point::new(113.0, 4.0), 5.0, Some(square)), None);
        // On the edge of the stroke: the line itself, not the stroke's outline.
        let hit = aim(pages, Point::new(20.0, 52.0), 5.0, None).unwrap();
        assert!(close(hit.point, Point::new(20.0, 50.0)));
        // The nearer of two: the line, under its end.
        let hit = aim(pages, Point::new(41.0, 49.0), 100.0, None).unwrap();
        assert!(close(hit.point, Point::new(40.0, 50.0)));
    }

    #[test]
    fn tracing_follows_the_pointer_along_the_curve_however_far() {
        let (program, square) = drawing();
        let hit = aim(
            core::slice::from_ref(&program),
            Point::new(113.0, 4.0),
            5.0,
            None,
        )
        .unwrap();
        let mut trace = Trace::lock(&hit).unwrap();
        assert!(!trace.traced());
        // Far from the square, below its right side's bottom end: the corner.
        assert!(trace.follow(Point::new(200.0, 60.0)));
        assert!(close(trace.end(), Point::new(110.0, 10.0)));
        let mut pieces = Vec::new();
        trace.pieces(&mut pieces);
        assert!(close(pieces[0].start(), Point::new(110.0, 4.0)));
        assert!(close(
            pieces[pieces.len() - 1].end(),
            Point::new(110.0, 10.0)
        ));
        // The pointer still: nothing moves.
        assert!(!trace.follow(Point::new(200.0, 60.0)));
        assert!(trace.traced());
        let _ = square;
    }

    #[test]
    fn tracing_goes_on_across_the_seam_of_a_closed_curve_either_way() {
        let mut trace = square();
        // Start on the last side, near its end: the seam at (0, 0) lies ahead.
        trace.from = 3.5;
        trace.to = 3.5;
        assert!(close(trace.end(), Point::new(0.0, 5.0)));
        // On along the last side, then across the seam onto the first.
        trace.follow(Point::new(-1.0, 1.0));
        trace.follow(Point::new(4.0, -1.0));
        assert!((trace.to - 4.4).abs() < 1e-9, "{}", trace.to);
        assert!(close(trace.end(), Point::new(4.0, 0.0)));
        let mut pieces = Vec::new();
        trace.pieces(&mut pieces);
        assert_eq!(pieces.len(), 2);
        assert!(close(pieces[0].start(), Point::new(0.0, 5.0)));
        assert!(close(pieces[0].end(), Point::new(0.0, 0.0)));
        assert!(close(pieces[1].end(), Point::new(4.0, 0.0)));
        // Back the other way, past the start, across the third side.
        trace.follow(Point::new(-1.0, 6.0));
        trace.follow(Point::new(-1.0, 9.0));
        trace.follow(Point::new(4.0, 11.0));
        assert!((trace.to - 2.6).abs() < 1e-9, "{}", trace.to);
        pieces.clear();
        trace.pieces(&mut pieces);
        assert_eq!(pieces.len(), 2);
        assert!(close(pieces[0].start(), Point::new(0.0, 5.0)));
        assert!(close(pieces[0].end(), Point::new(0.0, 10.0)));
        assert!(close(pieces[1].end(), Point::new(4.0, 10.0)));
        // Kept, it starts again where it ended.
        trace.restart();
        assert!(!trace.traced());
        assert!(close(trace.end(), Point::new(4.0, 10.0)));
    }

    #[test]
    fn a_trace_stays_within_a_turn_of_where_it_started() {
        let mut trace = square();
        trace.from = 0.5;
        trace.to = 0.5;
        // All the way round, and on.
        for point in [
            Point::new(11.0, 5.0),
            Point::new(5.0, 11.0),
            Point::new(-1.0, 5.0),
            Point::new(-1.0, 1.0),
            Point::new(3.0, -1.0),
            Point::new(8.0, -1.0),
        ] {
            trace.follow(point);
        }
        assert!((trace.to - 4.5).abs() < 1e-9, "{}", trace.to);
        let mut pieces = Vec::new();
        trace.pieces(&mut pieces);
        assert_eq!(pieces.len(), 5);
        assert!(close(pieces[4].end(), Point::new(5.0, 0.0)));
    }

    #[test]
    fn an_open_curve_is_traced_to_its_ends_and_backwards() {
        let mut trace = Trace {
            segments: vec![
                Segment::line(Point::new(0.0, 0.0), Point::new(10.0, 0.0)),
                Segment::cubic(
                    Point::new(10.0, 0.0),
                    Point::new(15.0, 0.0),
                    Point::new(20.0, 5.0),
                    Point::new(20.0, 10.0),
                ),
            ],
            closed: false,
            from: 1.0,
            to: 1.0,
        };
        // Past the end: the end.
        trace.follow(Point::new(20.0, 30.0));
        assert!((trace.to - 2.0).abs() < 1e-6, "{}", trace.to);
        // Before the start, backwards, both pieces reversed.
        trace.follow(Point::new(-5.0, 0.0));
        assert!(trace.to.abs() < 1e-9);
        let mut pieces = Vec::new();
        trace.pieces(&mut pieces);
        assert_eq!(pieces.len(), 1);
        assert!(close(pieces[0].start(), Point::new(10.0, 0.0)));
        assert!(close(pieces[0].end(), Point::new(0.0, 0.0)));
    }

    #[test]
    fn pieces_kept_become_points_with_the_handles_of_the_same_curve() {
        let cubic = Segment::cubic(
            Point::new(10.0, 0.0),
            Point::new(15.0, 0.0),
            Point::new(20.0, 5.0),
            Point::new(20.0, 10.0),
        );
        let (first, second) = cubic.split(0.5);
        let mut anchors = vec![
            Anchor::corner(Point::new(0.0, 0.0)),
            Anchor::corner(Point::new(10.0, 0.0)),
        ];
        let pieces = [
            first,
            second,
            Segment::line(Point::new(20.0, 10.0), Point::new(0.0, 10.0)),
        ];
        extend(&mut anchors, &pieces, 0.01);
        assert_eq!(anchors.len(), 5);
        // The curve the points make is the pieces themselves.
        let subpath = Subpath {
            anchors: anchors.clone(),
            closed: false,
            spline: Spline::Bezier,
        };
        let mut segments = Vec::new();
        subpath.segments_into(&mut segments);
        assert_eq!(segments.len(), 4);
        assert!(segments[1..].iter().zip(&pieces).all(|(a, b)| same(a, b)));
        // Where the cubic was cut, the point is smooth; where it meets the line, a corner, as
        // where the trace began.
        assert_eq!(anchors[2].kind, HandleKind::Smooth);
        assert_eq!(anchors[3].kind, HandleKind::Corner);
        assert_eq!(anchors[1].kind, HandleKind::Corner);
        assert_eq!(anchors[4].handle_in, None);
    }

    #[test]
    fn a_quadratic_is_raised_and_a_rational_piece_fitted() {
        let mut anchors = vec![Anchor::corner(Point::new(0.0, 0.0))];
        let quad = Segment::Quad([
            Point::new(0.0, 0.0),
            Point::new(10.0, 10.0),
            Point::new(20.0, 0.0),
        ]);
        extend(&mut anchors, &[quad], 0.01);
        let subpath = Subpath {
            anchors: anchors.clone(),
            closed: false,
            spline: Spline::Bezier,
        };
        let mut segments = Vec::new();
        subpath.segments_into(&mut segments);
        for t in [0.1, 0.5, 0.9] {
            assert!(close(segments[0].eval(t), quad.eval(t)));
        }
        // A quarter of an exact circle of radius 10, fitted within 0.01.
        let weight = core::f64::consts::FRAC_1_SQRT_2;
        let arc = koebi_geom::RationalBez::new(
            &[
                Point::new(20.0, 0.0),
                Point::new(20.0, 10.0),
                Point::new(10.0, 10.0),
            ],
            &[1.0, weight, 1.0],
        )
        .map(Segment::Rational)
        .unwrap();
        extend(&mut anchors, &[arc], 0.01);
        let last = anchors.last().unwrap();
        assert!(close(last.position, Point::new(10.0, 10.0)));
        let subpath = Subpath {
            anchors,
            closed: false,
            spline: Spline::Bezier,
        };
        segments.clear();
        subpath.segments_into(&mut segments);
        let center = Point::new(10.0, 0.0);
        for segment in &segments[1..] {
            for step in 0..=10 {
                let radius = (segment.eval(f64::from(step) / 10.0) - center).length();
                assert!((radius - 10.0).abs() < 0.02, "{radius}");
            }
        }
    }
}
