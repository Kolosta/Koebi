//! Where a stroke's objects go and what they add to it ([`decorate()`]): each placed at a
//! point of the line, turned to its tangent, then fused into the stroke's outline, drawn on
//! its own or cut out of the stroke by its [`StampMode`](crate::instanced::StampMode).
//!
//! - **Placement:** rigid shapes (*Hard*), on the chord between the line's points at either
//!   end (*Chord*), or a rectangle that follows the line (*Follow*: the band of the line's
//!   stretch). Sides are judged walking from the start: right toward the stroke's normal,
//!   left away; inside and outside follow the fill on closed subpaths and the curvature on
//!   open ones. Objects on the left and in the middle are mirrored ([`mirrored`]).
//! - **Gaps** open the line alone, with their caps and the objects at their two ends, or cut
//!   the objects they meet along that line too.
//! - **Repeats** lay their groups out along the whole line, pinned by the marks that ask
//!   ([`repeat`](super::repeat)).
//!
//! Each subpath places its objects on its own ([`line`](mod@line)).

mod line;

use koebi_core::LinearRgba;
use koebi_geom::{
    BooleanOp, Contour, Contours, FillRule, Path, Point, Rect, Segment, StrokeStyle, Vector,
};

use self::line::{Line, Place};
use super::repeat::{MOST_OBJECTS, RepeatAnchor, positions};
use super::{
    MarkBend, MarkObject, MarkShape, MarkSide, RepeatPhase, StrokeMark, StrokeRepeat,
    StrokeSettings,
};
use crate::value::BlendMode;

/// What a stroke's objects add to it: the outline fused into the stroke's, the gaps opening its
/// line, the draws over or under it, and the outlines that cut it all.
#[derive(Clone, Debug, Default)]
pub struct Decorations {
    /// Fused into the stroke's outline.
    pub fused: Contours,
    /// Cut out of the line before anything is fused: the openings of its gaps.
    pub opened: Contours,
    /// Fading the line, around what is fused: the openings of the gaps that let some of it
    /// show, and how much each erases.
    pub faded: Vec<(Contours, f64)>,
    /// Drawn on their own: the outline, color, opacity, blend mode, and in front or behind.
    pub drawn: Vec<(Contours, LinearRgba, f64, BlendMode, bool)>,
    /// Cutting the stroke: the outline and how much it erases.
    pub cut: Vec<(Contours, f64)>,
}

impl Decorations {
    /// Whether nothing was added.
    pub fn is_empty(&self) -> bool {
        self.fused.is_empty()
            && self.opened.is_empty()
            && self.faded.is_empty()
            && self.drawn.is_empty()
            && self.cut.is_empty()
    }
}

/// A point of the line: where, its unit tangent, and its right normal (toward the stroke's
/// normal).
#[derive(Clone, Copy, Debug)]
struct Frame {
    point: Point,
    tangent: Vector,
    right: Vector,
}

/// The frame of `contour` at arc length `at`, round it when it is closed, and the side its
/// curvature turns to there (positive: right).
fn frame(contour: &Contour, at: f64) -> Option<(Frame, f64)> {
    let (segment, t) = contour.locate(at)?;
    let tangent = segment
        .tangent(t)
        .or_else(|| (segment.end() - segment.start()).normalized())
        .unwrap_or(Vector::new(1.0, 0.0));
    let frame = Frame {
        point: segment.eval(t),
        tangent,
        right: Vector::new(-tangent.y, tangent.x),
    };
    Some((frame, segment.curvature(t)))
}

/// The signed area of `contour`, flattened: positive when its inside lies to its right.
fn signed_area(contour: &Contour) -> f64 {
    let mut points = Vec::new();
    for segment in contour.segments() {
        segment.flatten(0.1, &mut points);
    }
    let mut area = 0.0;
    for (a, b) in points.iter().zip(points.iter().cycle().skip(1)) {
        area += a.x * b.y - b.x * a.y;
    }
    0.5 * area
}

/// Whether an object on `side` of `contour` at arc length `at` shows mirrored as [`decorate`]
/// places it: its y toward the line's left, so that its rotation turns it the other way round
/// than on the right. The center is the left's.
pub fn mirrored(contour: &Contour, at: f64, side: MarkSide) -> bool {
    frame(contour, at)
        .is_some_and(|(frame, bend)| toward_left(across(side, frame, contour, bend), frame))
}

/// Whether `toward`, across the line at `frame`, goes to its left: where an object's y goes,
/// mirroring it.
fn toward_left(toward: Vector, frame: Frame) -> bool {
    toward.dot(frame.right) <= 0.0
}

/// The unit vector across the line toward `side` at `frame` of `contour` (`bend` the
/// curvature's sign there); the left normal for the center.
fn across(side: MarkSide, frame: Frame, contour: &Contour, bend: f64) -> Vector {
    let left = -frame.right;
    let inside_right = || {
        if contour.is_closed() {
            signed_area(contour) > 0.0
        } else {
            bend > 0.0
        }
    };
    match side {
        MarkSide::Center | MarkSide::Left => left,
        MarkSide::Right => frame.right,
        MarkSide::Inside => {
            if inside_right() {
                frame.right
            } else {
                left
            }
        }
        MarkSide::Outside => {
            if inside_right() {
                left
            } else {
                frame.right
            }
        }
    }
}

/// A closed polygon through `points`.
fn polygon(points: &[Point]) -> Contours {
    let segments = points
        .iter()
        .zip(points.iter().cycle().skip(1))
        .map(|(&a, &b)| Segment::line(a, b))
        .collect();
    let mut contours = Contours::default();
    contours.push(Contour::new(segments, true));
    contours
}

/// The outline of a rigid `shape` of `size` and `width`, in its own frame: x along the line,
/// y across it toward its side, centered on the origin (a line starting there).
fn rigid(shape: MarkShape, size: f64, width: f64) -> Option<Contours> {
    let (size, width) = (size.abs(), width.abs());
    if size <= 0.0 || !size.is_finite() {
        return None;
    }
    Some(match shape {
        MarkShape::Circle => Path::ellipse(Point::ORIGIN, Vector::new(size, size)).contours(),
        MarkShape::Rectangle => Path::rectangle(Rect::new(
            Point::new(-size, -width),
            Point::new(size, width),
        ))
        .contours(),
        MarkShape::Diamond => polygon(&[
            Point::new(size, 0.0),
            Point::new(0.0, width),
            Point::new(-size, 0.0),
            Point::new(0.0, -width),
        ]),
        MarkShape::Triangle => polygon(&[
            Point::new(-size, 0.0),
            Point::new(size, 0.0),
            Point::new(0.0, width),
        ]),
        MarkShape::HalfCircle => {
            let k = 0.552_284_749_830_793_6 * size;
            let segments = vec![
                Segment::cubic(
                    Point::new(size, 0.0),
                    Point::new(size, k),
                    Point::new(k, size),
                    Point::new(0.0, size),
                ),
                Segment::cubic(
                    Point::new(0.0, size),
                    Point::new(-k, size),
                    Point::new(-size, k),
                    Point::new(-size, 0.0),
                ),
                Segment::line(Point::new(-size, 0.0), Point::new(size, 0.0)),
            ];
            let mut contours = Contours::default();
            contours.push(Contour::new(segments, true));
            contours
        }
        MarkShape::Line => {
            Path::rectangle(Rect::new(Point::new(-width, 0.0), Point::new(width, size))).contours()
        }
        MarkShape::Gap => return None,
    })
}

/// The loops of `region` that meet `bounds`: all that fills it there, a loop winding nothing
/// beyond its own bounds.
fn near(region: &Contours, bounds: Rect) -> Contours {
    let mut near = Contours::default();
    for contour in region.contours() {
        let own = contour
            .segments()
            .iter()
            .fold(Rect::EMPTY, |own, segment| own.union(segment.bounds()));
        if own.intersects(bounds) {
            near.push(contour.clone());
        }
    }
    near
}

/// The objects of `settings`, in the order they draw, each with its line among `lines` and the
/// place of its point there: those of its repeats (`runs`) along every line, then those of its
/// marks.
fn places<'a>(
    lines: &[Line<'_>],
    runs: &'a [(&StrokeRepeat, MarkObject)],
    settings: &'a StrokeSettings,
) -> Vec<(usize, &'a MarkObject, Place)> {
    let mut places = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        if runs.is_empty() {
            break;
        }
        let along = (line.length, line.contour.is_closed());
        let anchors = settings.repeat_anchors(index, along);
        for (repeat, object) in runs {
            let half = line.units(object.size, object.percent);
            let offset = line.units(repeat.offset, object.percent);
            for at in positions(repeat, along, half, &anchors, MOST_OBJECTS) {
                let place = Place {
                    at,
                    side: repeat.side,
                    offset,
                    end_of: None,
                };
                places.push((index, object, place));
            }
        }
    }
    for mark in &settings.marks {
        let Some(line) = lines.get(mark.contour) else {
            continue;
        };
        for object in &mark.objects {
            let place = Place {
                at: mark.at.clamp(0.0, 1.0) * line.length,
                side: mark.side,
                offset: line.units(mark.offset, object.percent),
                end_of: None,
            };
            places.push((mark.contour, object, place));
        }
    }
    places
}

/// The decorations of a stroke of `style` on `geometry`: its repeats along every subpath and
/// its marks, in `stroke_color` when they take the stroke's, outlined within `tolerance`.
pub fn decorate(
    geometry: &Contours,
    style: &StrokeStyle,
    settings: &StrokeSettings,
    stroke_color: LinearRgba,
    tolerance: f64,
) -> Decorations {
    let mut lines: Vec<Line<'_>> = geometry
        .contours()
        .iter()
        .map(|contour| Line {
            contour,
            length: contour.length(),
            width: style.width.abs(),
            stroke_color,
            tolerance,
            cuts: Vec::new(),
        })
        .collect();
    // A repeat's objects are rigid, whatever their bend.
    let runs: Vec<(&StrokeRepeat, MarkObject)> = settings
        .repeats
        .iter()
        .filter(|repeat| repeat.enabled)
        .map(|repeat| {
            let object = MarkObject {
                bend: MarkBend::Hard,
                ..repeat.object.clone()
            };
            (repeat, object)
        })
        .collect();
    let places = places(&lines, &runs, settings);
    // A gap cuts the objects placed before it and after.
    for &(index, object, place) in &places {
        if let Some(line) = lines.get_mut(index)
            && let Some(cut) = line.cutting(object, place)
        {
            line.cuts.push(cut);
        }
    }
    let mut decorations = Decorations::default();
    for &(index, object, place) in &places {
        if let Some(line) = lines.get(index) {
            line.add(object, place, &mut decorations);
        }
    }
    // Fused objects and the stroke make one region: united, they wind once. The gaps that fade
    // the line do it around them.
    if !decorations.fused.is_empty() {
        decorations.fused = koebi_geom::simplify(&decorations.fused, FillRule::NonZero);
        for (opening, _) in &mut decorations.faded {
            let near = near(&decorations.fused, opening.bounds());
            if !near.is_empty() {
                *opening = koebi_geom::boolean(
                    opening,
                    FillRule::NonZero,
                    &near,
                    FillRule::NonZero,
                    BooleanOp::Subtract,
                );
            }
        }
    }
    decorations
}

impl StrokeSettings {
    /// The marks repeats pin their groups to on subpath `contour`, `length` long and `closed`
    /// or not, in order along it.
    fn repeat_anchors(&self, contour: usize, (length, closed): (f64, bool)) -> Vec<RepeatAnchor> {
        let anchors = self
            .marks
            .iter()
            .filter(|mark| mark.contour == contour && mark.repeat != RepeatPhase::Neutral)
            .map(|mark| RepeatAnchor {
                at: mark.at.clamp(0.0, 1.0) * length,
                between: mark.repeat == RepeatPhase::Between,
                pitch: mark.repeat_pitch,
            });
        RepeatAnchor::in_order(anchors, (length, closed))
    }
}

impl StrokeMark {
    /// Whether each of its objects shows mirrored on `contour`, its subpath in its object's
    /// space ([`mirrored`]), pushed on `out` depth first: an object, then the objects at its
    /// gap's ends. Each is read at the mark's place: an object shifted along the line, or at a
    /// gap's end, is told apart only on the inside or the outside of an open subpath, and only
    /// past where its bend changes side.
    pub fn mirrored(&self, contour: &Contour, out: &mut Vec<bool>) {
        /// `object` on `side` unless it has its own, at `at`, then its gap's ends.
        fn push(object: &MarkObject, side: MarkSide, line: (&Contour, f64), out: &mut Vec<bool>) {
            let side = object.side.map_or(side, |(side, _)| side);
            out.push(mirrored(line.0, line.1, side));
            for end in object.gap_objects.iter().flatten() {
                push(end, side, line, out);
            }
        }
        let at = self.at.clamp(0.0, 1.0) * contour.length();
        for object in &self.objects {
            push(object, self.side, (contour, at), out);
        }
    }
}

#[cfg(test)]
pub(super) mod tests;
