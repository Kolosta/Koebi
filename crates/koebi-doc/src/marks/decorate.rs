//! Where a stroke's objects go and what they add to it ([`decorate()`]): each placed at a
//! point of the line, turned to its tangent, then fused into the stroke's outline, drawn on
//! its own or cut out of the stroke by its [`StampMode`].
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

use koebi_core::LinearRgba;
use koebi_geom::{
    Affine, Align, BooleanOp, Cap, Contour, Contours, Dashes, FillRule, Join, Path, Point, Rect,
    Segment, StrokeOffset, StrokeStyle, Vector,
};

use super::repeat::{RepeatAnchor, positions};
use super::{
    GapCap, MarkBend, MarkObject, MarkShape, MarkSide, RepeatPhase, StrokeRepeat, StrokeSettings,
    units,
};
use crate::instanced::StampMode;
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

/// Where an object goes on its line.
#[derive(Clone, Copy, Debug)]
struct Place {
    /// How far along it.
    at: f64,
    side: MarkSide,
    /// How far across it, toward that side.
    offset: f64,
    /// What the gap opens when the object stands at one of its ends.
    end_of: Option<Stretch>,
}

impl Place {
    /// How far across the line its object stands: none on it.
    fn across(self) -> f64 {
        match self.side {
            MarkSide::Center => 0.0,
            _ => self.offset,
        }
    }
}

/// A stretch of a line, between two arc lengths.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Stretch {
    from: f64,
    to: f64,
}

impl Stretch {
    /// Its first half and its second.
    fn halves(self) -> [Self; 2] {
        let middle = f64::midpoint(self.from, self.to);
        [(self.from, middle), (middle, self.to)].map(|(from, to)| Self { from, to })
    }
}

/// A gap that cuts the objects of its line.
#[derive(Debug)]
struct Cut {
    stretch: Stretch,
    /// What it opens of the line.
    opening: Contours,
    /// How far its caps may reach past the stretch.
    cap: f64,
}

/// Everything placing objects on one subpath takes.
struct Line<'a> {
    contour: &'a Contour,
    length: f64,
    width: f64,
    stroke_color: LinearRgba,
    tolerance: f64,
    /// The gaps that cut its objects.
    cuts: Vec<Cut>,
}

impl Line<'_> {
    /// A length in units: `value` as is, or a share of the stroke's width in percent.
    fn units(&self, value: f64, percent: bool) -> f64 {
        units(value, percent, self.width)
    }

    /// The outline of `object` at `place`.
    fn outline(&self, object: &MarkObject, place: Place) -> Option<Contours> {
        let Place { at, side, .. } = place;
        let offset = place.across();
        let size = self.units(object.size, object.percent);
        let width = self.units(object.width, object.percent);
        let (frame, bend) = frame(self.contour, at)?;
        let toward = across(side, frame, self.contour, bend);
        if object.wraps() {
            // The band of the line's stretch the rectangle spans, moved across by the offset.
            let stretch = self.contour.between(at - size, at + size);
            let signed = if toward.dot(frame.right) > 0.0 {
                offset
            } else {
                -offset
            };
            let style = StrokeStyle {
                width: 2.0 * width,
                align: if signed >= 0.0 {
                    Align::Right
                } else {
                    Align::Left
                },
                offset: StrokeOffset::Units(signed.abs()),
                cap: Cap::Butt { tilt: 0.0 },
                join: Join::Round,
                dashes: Dashes::default(),
            };
            let mut wrapped = Contours::default();
            wrapped.push(stretch);
            return Some(koebi_geom::outline(&wrapped, &style, self.tolerance));
        }
        let shape = rigid(object.shape, size, width)?;
        // Chord: the shape spans straight between the line's points at its two ends.
        let (center, direction) = if object.bend == MarkBend::Chord {
            let ends = (
                frame_point(self.contour, at - size),
                frame_point(self.contour, at + size),
            );
            match ends {
                (Some(a), Some(b)) => {
                    (a.midpoint(b), (b - a).normalized().unwrap_or(frame.tangent))
                }
                _ => (frame.point, frame.tangent),
            }
        } else {
            (frame.point, frame.tangent)
        };
        // The shape's y goes toward its side: mirrored when that is the left.
        let mirrored = toward_left(toward, frame);
        let normal = if mirrored {
            Vector::new(direction.y, -direction.x)
        } else {
            Vector::new(-direction.y, direction.x)
        };
        let place = Affine::new([
            direction.x,
            direction.y,
            normal.x,
            normal.y,
            center.x + toward.x * offset,
            center.y + toward.y * offset,
        ]) * Affine::rotate(object.rotation);
        let placed = shape.transformed(place);
        if !mirrored {
            return Some(placed);
        }
        // A mirror turns its outline round: every outline winds the same way, for those that
        // overlap to make one region.
        let mut outline = Contours::default();
        for contour in placed.contours() {
            outline.push(contour.reversed());
        }
        Some(outline)
    }

    /// Where `object` of a point at `place` goes: shifted along by its own distance, on its own
    /// side when it has one.
    fn read(&self, object: &MarkObject, place: Place) -> Place {
        let (side, offset) = object
            .side
            .map_or((place.side, place.offset), |(side, offset)| {
                (side, self.units(offset, object.percent))
            });
        Place {
            at: place.at + self.units(object.along, object.percent),
            side,
            offset,
            ..place
        }
    }

    /// Adds `object` of a point at `place` to `decorations`.
    fn add(&self, object: &MarkObject, place: Place, decorations: &mut Decorations) {
        let place = self.read(object, place);
        if object.shape == MarkShape::Gap {
            self.gap(object, place, decorations);
            return;
        }
        let Some(outline) = self.outline(object, place) else {
            return;
        };
        if object.mode == StampMode::Subtract {
            decorations.cut.push((outline, object.opacity));
            return;
        }
        let outline = self.cut(outline, object, place);
        if outline.is_empty() {
            return;
        }
        if object.mode == StampMode::Fusion {
            decorations.fused.append(outline);
            return;
        }
        let color = if object.stroke_color {
            self.stroke_color
        } else {
            object.color
        };
        decorations
            .drawn
            .push((outline, color, object.opacity, object.blend, object.front));
    }

    /// Opens the line over `object.size` centered on `place`, with its caps, and adds the
    /// objects at its two ends.
    fn gap(&self, object: &MarkObject, place: Place, decorations: &mut Decorations) {
        let stretch = self.stretch(object, place);
        if stretch.to > stretch.from && object.opacity > 0.0 {
            let opening = self.opening(object, stretch, place.offset);
            if object.opacity >= 1.0 {
                decorations.opened.append(opening);
            } else {
                decorations.faded.push((opening, object.opacity));
            }
        }
        for (at, objects) in [stretch.from, stretch.to]
            .into_iter()
            .zip(&object.gap_objects)
        {
            let end = Place {
                at,
                end_of: Some(stretch),
                ..place
            };
            for marker in objects {
                if marker.shape != MarkShape::Gap {
                    self.add(marker, end, decorations);
                }
            }
        }
    }

    /// What a gap `object` at `place` opens.
    fn stretch(&self, object: &MarkObject, place: Place) -> Stretch {
        let half = self.units(object.size, object.percent).abs() * 0.5;
        Stretch {
            from: place.at - half,
            to: place.at + half,
        }
    }

    /// The opening of a gap `object` over `stretch`, its objects `offset` across: wider than the
    /// stroke, each end of its cap.
    fn opening(&self, object: &MarkObject, stretch: Stretch, offset: f64) -> Contours {
        let half = self.width + offset.abs();
        let [start, end] = object.gap_caps;
        if start == end {
            return self.band(stretch, half, start);
        }
        // Two caps: each half of the opening with its own.
        let [first, second] = stretch.halves();
        let mut opening = self.band(first, half, start);
        opening.append(self.band(second, half, end));
        opening
    }

    /// The line's `stretch` outlined `half` a width either way, its ends of `cap`.
    fn band(&self, stretch: Stretch, half: f64, cap: GapCap) -> Contours {
        let mut line = Contours::default();
        line.push(self.contour.between(stretch.from, stretch.to));
        let style = StrokeStyle {
            width: 2.0 * half,
            cap: match cap {
                GapCap::Butt => Cap::Butt { tilt: 0.0 },
                GapCap::Round => Cap::Round,
                GapCap::Square => Cap::Square,
            },
            join: Join::Round,
            ..StrokeStyle::default()
        };
        koebi_geom::outline(&line, &style, self.tolerance)
    }

    /// What a gap `object` of a point at `place` cuts of the objects of the line; `None` when it
    /// is no gap or cuts none.
    fn cutting(&self, object: &MarkObject, place: Place) -> Option<Cut> {
        let cuts = object.shape == MarkShape::Gap && object.gap_cuts_objects;
        if !cuts || object.opacity < 1.0 {
            return None;
        }
        let place = self.read(object, place);
        let stretch = self.stretch(object, place);
        (stretch.to > stretch.from).then(|| Cut {
            stretch,
            opening: self.opening(object, stretch, place.offset),
            cap: self.width + place.offset.abs(),
        })
    }

    /// How far `object`, outlined as `outline` at `place`, reaches along the line and across it.
    fn reach(&self, outline: &Contours, object: &MarkObject, place: Place) -> Option<[f64; 2]> {
        if object.wraps() {
            let [size, width] =
                [object.size, object.width].map(|value| self.units(value, object.percent).abs());
            return Some([size, width + place.across().abs() + self.tolerance]);
        }
        // Rigid, whichever way it turns: to the farthest corner of its bounds.
        let point = frame_point(self.contour, place.at)?;
        let Rect { min, max } = outline.bounds();
        let farthest = |at: f64, from: f64, to: f64| (at - from).abs().max((to - at).abs());
        let reach = farthest(point.x, min.x, max.x).hypot(farthest(point.y, min.y, max.y));
        Some([reach; 2])
    }

    /// `outline`, of `object` at `place`, cut by the gaps that do and lie about it on the line,
    /// but the one at whose end it stands: as each opens the line, and straight across as far as
    /// the object reaches, for nothing of it to stay over the gap. What is near off the line, on
    /// the other side of a bend, is left alone.
    fn cut(&self, outline: Contours, object: &MarkObject, place: Place) -> Contours {
        if self.cuts.is_empty() {
            return outline;
        }
        let Some([along, across]) = self.reach(&outline, object, place) else {
            return outline;
        };
        let mut openings = Contours::default();
        for cut in &self.cuts {
            if place.end_of != Some(cut.stretch)
                && self.distance(place.at, cut.stretch) <= along + cut.cap
            {
                openings.append(cut.opening.clone());
                openings.append(self.band(cut.stretch, across, GapCap::Butt));
            }
        }
        if openings.is_empty() {
            return outline;
        }
        let rule = FillRule::NonZero;
        koebi_geom::boolean(&outline, rule, &openings, rule, BooleanOp::Subtract)
    }

    /// How far along the line an object at `at` is from `stretch`, the shorter way round a
    /// closed one; none on it.
    fn distance(&self, at: f64, stretch: Stretch) -> f64 {
        let middle = f64::midpoint(stretch.from, stretch.to);
        let away = if self.contour.is_closed() {
            let round = (at - middle).rem_euclid(self.length);
            round.min(self.length - round)
        } else {
            // Past an end, it stands at that end.
            (at.max(0.0).min(self.length) - middle).abs()
        };
        (away - 0.5 * (stretch.to - stretch.from)).max(0.0)
    }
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

/// The point of `contour` at arc length `at`, round it when it is closed.
fn frame_point(contour: &Contour, at: f64) -> Option<Point> {
    contour.point_at_length(at).map(|(point, _)| point)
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
            for at in positions(repeat, along, half, &anchors) {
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

#[cfg(test)]
pub(super) mod tests;
