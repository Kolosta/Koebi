//! Stroke repeats and marks (ADR 0029, Carto's fence ticks and line marks): objects stamped
//! along a stroke, as part of its style.
//!
//! - **Repeats** ([`StrokeRepeat`]): runs of objects along the whole stroke, in groups, laid
//!   out by pitch, gap, count or density, trimmed at the ends, on either side of the line.
//! - **Marks** ([`StrokeMark`]): placed by hand at a point of one subpath. A mark may re-phase
//!   the dashes (a dash or a gap centered on it) and the repeats (a group, or the space between
//!   two), and carries objects: shapes, or a gap that opens the line with its own caps and
//!   objects at its two ends. It opens the line alone, objects showing whole, or cuts those it
//!   meets along that line too, but for the ones at its ends.
//! - **Objects** composite with the stroke by their [`StampMode`]: fused into its outline
//!   (one drawing, a translucent stroke never doubles up), blended as draws of their own (in
//!   front of the stroke or behind it), or subtracted, cutting the stroke alone.
//! - **Placement:** at a point of the line, turned to its tangent. Rigid shapes (*Hard*), on
//!   the chord between the line's points at either end (*Chord*), or a rectangle that follows
//!   the line (*Follow*: the band of the line's stretch). Sides are judged walking from the
//!   start: right toward the stroke's normal, left away; inside and outside follow the fill on
//!   closed subpaths and the curvature on open ones.
//!
//! Sizes and offsets are shares of the stroke's width unless told in document units. [`edit`]
//! names an object's place in a mark, to change it there.

pub mod edit;
mod repeat;

use koebi_core::LinearRgba;
use koebi_geom::{
    Affine, Align, BooleanOp, Cap, Contour, Contours, DashAnchor, DashCenter, Dashes, FillRule,
    Join, Path, Point, Rect, Segment, StrokeOffset, StrokeStyle, Vector,
};

use self::repeat::{RepeatAnchor, positions};
use crate::instanced::StampMode;
use crate::value::BlendMode;

/// The shape of a stamped object.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarkShape {
    /// A circle of radius `size`.
    #[default]
    Circle,
    /// A rectangle `size` long either way along the line and `width` either way across.
    Rectangle,
    /// A diamond of half-diagonals `size` (along) and `width` (across).
    Diamond,
    /// An isosceles triangle of half-base `size` on the line and height `width` across it.
    Triangle,
    /// A half disc of radius `size`, its flat side on the line.
    HalfCircle,
    /// A segment across the line, `size` long from its start and `width` either way thick.
    Line,
    /// An opening cut in the line, `size` long: only for marks.
    Gap,
}

/// Which side of the line objects sit on.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarkSide {
    /// Across the line.
    #[default]
    Center,
    /// Away from the stroke's normal, walking from the start.
    Left,
    /// Toward the normal.
    Right,
    /// The fill's side on a closed subpath, the concave side on an open one.
    Inside,
    /// The other side.
    Outside,
}

impl MarkSide {
    /// The next side, as V cycles them: across, left, right, across again. Inside and outside,
    /// which tell the fill's side, go back across.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Center => Self::Left,
            Self::Left => Self::Right,
            Self::Right | Self::Inside | Self::Outside => Self::Center,
        }
    }
}

/// How an object relates to the curve.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarkBend {
    /// Rigid, turned to the tangent at its point.
    #[default]
    Hard,
    /// Rigid, on the chord between the line's points at its two ends along the line.
    Chord,
    /// Bending with the line: a rectangle becomes the band of the line's stretch it spans.
    Follow,
}

/// The ends of a gap's opening.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum GapCap {
    /// Cut square.
    #[default]
    Butt,
    /// Rounded.
    Round,
    /// Square, half the width further.
    Square,
}

/// One object a mark or a repeat stamps.
#[derive(Clone, Debug, PartialEq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent settings of an object, each kept and edited on its own"
)]
pub struct MarkObject {
    /// Its shape.
    pub shape: MarkShape,
    /// How it composites with the stroke.
    pub mode: StampMode,
    /// How it bends with the line.
    pub bend: MarkBend,
    /// Its blend mode, blended.
    pub blend: BlendMode,
    /// Drawn in front of the stroke, or behind it, blended.
    pub front: bool,
    /// Its size, as its shape reads it.
    pub size: f64,
    /// Its width, as its shape reads it.
    pub width: f64,
    /// Whether its sizes, offsets and along shift are shares of the stroke's width (in
    /// percent) rather than document units.
    pub percent: bool,
    /// Its turn about its point.
    pub rotation: f64,
    /// How far along the line it moves from its point.
    pub along: f64,
    /// Its own side and offset across the line; the mark's without.
    pub side: Option<(MarkSide, f64)>,
    /// A gap's opening ends.
    pub gap_caps: [GapCap; 2],
    /// The objects at a gap's start and end.
    pub gap_objects: [Vec<MarkObject>; 2],
    /// Whether a gap cuts the other objects of its subpath too, rather than its line alone: when
    /// it lets nothing of the line show.
    pub gap_cuts_objects: bool,
    /// Whether it takes the stroke's color rather than its own.
    pub stroke_color: bool,
    /// Its own color, linear with straight alpha.
    pub color: LinearRgba,
    /// Its opacity; subtracted, how much it erases.
    pub opacity: f64,
}

impl Default for MarkObject {
    fn default() -> Self {
        Self {
            shape: MarkShape::Circle,
            mode: StampMode::Fusion,
            bend: MarkBend::Hard,
            blend: BlendMode::Normal,
            front: true,
            size: 100.0,
            width: 100.0,
            percent: true,
            rotation: 0.0,
            along: 0.0,
            side: None,
            gap_caps: [GapCap::Butt; 2],
            gap_objects: [Vec::new(), Vec::new()],
            gap_cuts_objects: false,
            stroke_color: true,
            color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
            opacity: 1.0,
        }
    }
}

impl MarkObject {
    /// This object with every length it counts in document units multiplied by `factor`: its
    /// size and width, its along shift and its own offset; and so the objects at a gap's ends.
    /// Shares of the stroke's width stay: the width scales them.
    #[must_use]
    pub fn scaled(&self, factor: f64) -> Self {
        let mut scaled = self.clone();
        if !scaled.percent {
            scaled.size *= factor;
            scaled.width *= factor;
            scaled.along *= factor;
            if let Some((_, offset)) = &mut scaled.side {
                *offset *= factor;
            }
        }
        for objects in &mut scaled.gap_objects {
            for object in objects.iter_mut() {
                *object = object.scaled(factor);
            }
        }
        scaled
    }

    /// An object of `shape` as Line Mark mode places it, sized from the stroke's width: a
    /// circle 200 % across; a rectangle 200 % square, following the line; a diamond and a half
    /// disc as large and a triangle 200 % wide and 150 % tall, rigid; a bar 50 % thick standing
    /// out 300 % from the line; a gap opening 200 % of the line.
    #[must_use]
    pub fn from_shape(shape: MarkShape) -> Self {
        let (size, width, bend) = match shape {
            MarkShape::Rectangle => (100.0, 100.0, MarkBend::Follow),
            MarkShape::Triangle => (100.0, 150.0, MarkBend::Hard),
            MarkShape::Line => (300.0, 25.0, MarkBend::Hard),
            MarkShape::Gap => (200.0, 100.0, MarkBend::Hard),
            MarkShape::Circle | MarkShape::Diamond | MarkShape::HalfCircle => {
                (100.0, 100.0, MarkBend::Hard)
            }
        };
        Self {
            shape,
            bend,
            size,
            width,
            ..Self::default()
        }
    }

    /// Whether it bends as the line does, the band of a stretch of it.
    const fn wraps(&self) -> bool {
        matches!(self.shape, MarkShape::Rectangle) && matches!(self.bend, MarkBend::Follow)
    }

    /// The object counting its sizes, shift along and own offset in shares of the stroke's
    /// width (`percent`) or in document units, converted on a stroke `width` wide so that it
    /// draws the same; the objects at its gap's ends too. On a stroke without width, shares
    /// draw nothing: the values stay as they are.
    pub fn count_in(&mut self, percent: bool, width: f64) {
        if self.percent != percent {
            let factor = factor(percent, width);
            self.size *= factor;
            self.width *= factor;
            self.along *= factor;
            if let Some((_, offset)) = &mut self.side {
                *offset *= factor;
            }
            self.percent = percent;
        }
        for end in self.gap_objects.iter_mut().flatten() {
            end.count_in(percent, width);
        }
    }
}

/// What a length counted one way is multiplied by to count the other way on a stroke `width`
/// wide: into shares of the width (`percent`), or into document units; 1 without a width.
fn factor(percent: bool, width: f64) -> f64 {
    let width = width.abs();
    if width <= 0.0 || !width.is_finite() {
        1.0
    } else if percent {
        100.0 / width
    } else {
        width / 100.0
    }
}

/// What a mark makes of the dashes there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum MarkPhase {
    /// Nothing.
    #[default]
    Neutral,
    /// A dash centered on it.
    Dash,
    /// A gap centered on it.
    Gap,
}

impl MarkPhase {
    /// The next phase, as Ctrl+click and P cycle them: neutral, dash, gap, neutral again.
    #[must_use]
    pub const fn next(self) -> Self {
        match self {
            Self::Neutral => Self::Dash,
            Self::Dash => Self::Gap,
            Self::Gap => Self::Neutral,
        }
    }
}

/// What a mark makes of its stroke's repeats there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum RepeatPhase {
    /// Nothing.
    #[default]
    Neutral,
    /// A group centered on it.
    Group,
    /// The space between two groups centered on it.
    Between,
}

/// A mark placed by hand on one subpath.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrokeMark {
    /// The subpath: its index among the contours.
    pub contour: usize,
    /// Where on it, as a share of its length: 0 at the start, 1 at the end.
    pub at: f64,
    /// What it makes of the dashes.
    pub phase: MarkPhase,
    /// The length of the dash or gap it centers; the pattern's own without.
    pub anchor_size: Option<f64>,
    /// What it makes of the repeats.
    pub repeat: RepeatPhase,
    /// The distance between the groups after it, up to the next mark that asks for some; the
    /// repeats' own without.
    pub repeat_pitch: Option<f64>,
    /// The side its objects sit on, and how far.
    pub side: MarkSide,
    /// That offset.
    pub offset: f64,
    /// Its objects.
    pub objects: Vec<MarkObject>,
}

impl StrokeMark {
    /// This mark with every length it counts in document units multiplied by `factor`: the
    /// dash or gap it centers, the distance between the groups after it, its offset when it
    /// counts in lengths ([`Self::in_percent`]), its objects' ([`MarkObject::scaled`]). Where it
    /// lies, a share of its subpath, stays.
    #[must_use]
    pub fn scaled(&self, factor: f64) -> Self {
        let mut scaled = self.clone();
        scaled.anchor_size = scaled.anchor_size.map(|size| size * factor);
        scaled.repeat_pitch = scaled.repeat_pitch.map(|pitch| pitch * factor);
        if !scaled.in_percent() {
            scaled.offset *= factor;
        }
        for object in &mut scaled.objects {
            *object = object.scaled(factor);
        }
        scaled
    }

    /// Whether its distance from the line shows in shares of the stroke's width: as its first
    /// object counts, in shares without one. Each object reads the distance in its own unit.
    pub fn in_percent(&self) -> bool {
        self.objects.first().is_none_or(|object| object.percent)
    }

    /// The mark's objects counting in shares of the stroke's width (`percent`) or in document
    /// units ([`MarkObject::count_in`]), its distance from the line with them, converted on a
    /// stroke `width` wide so that it draws the same. An object counting apart from the first
    /// read the distance in its own unit: it keeps what it read as a side of its own. A mark
    /// without objects draws nothing and counts no way: it stays as it is.
    pub fn count_in(&mut self, percent: bool, width: f64) {
        let Some(first) = self.objects.first().map(|object| object.percent) else {
            return;
        };
        let read = (self.side, self.offset);
        for object in &mut self.objects {
            if object.percent != first && object.side.is_none() {
                object.side = Some(read);
            }
            object.count_in(percent, width);
        }
        if first != percent {
            self.offset *= factor(percent, width);
        }
    }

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

/// How a repeat's groups are laid out along the line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Distribute {
    /// A fixed distance between groups' centers.
    Pitch(f64),
    /// A fixed distance between groups' edges.
    Gap(f64),
    /// This many groups over the line; about as many once marks pin them, for it to fit between
    /// them.
    Count(usize),
    /// This many groups per 100 units.
    Density(f64),
}

/// What a repeat's trims are measured to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum TrimMeasure {
    /// The first and last groups' centers.
    #[default]
    Center,
    /// Their outer edges.
    Outside,
}

/// A run of objects repeated along the whole stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct StrokeRepeat {
    /// Whether it is drawn.
    pub enabled: bool,
    /// The object stamped: its shape, size, mode and color. Its bend is rigid.
    pub object: MarkObject,
    /// Its side across the line, and how far, as the object's sizes are measured.
    pub side: MarkSide,
    /// That offset.
    pub offset: f64,
    /// How its groups are laid out.
    pub distribute: Distribute,
    /// How far into the line the run starts; without effect once marks pin its groups.
    pub phase: f64,
    /// Objects per group.
    pub group_count: usize,
    /// The distance between objects' centers within a group.
    pub group_pitch: f64,
    /// The length left out at each end.
    pub trims: [f64; 2],
    /// What the trims are measured to.
    pub trim_measure: TrimMeasure,
}

impl Default for StrokeRepeat {
    /// The fence tick: rectangles across the line every 8 units.
    fn default() -> Self {
        Self {
            enabled: true,
            object: MarkObject {
                shape: MarkShape::Rectangle,
                size: 25.0,
                width: 100.0,
                ..MarkObject::default()
            },
            side: MarkSide::Center,
            offset: 50.0,
            distribute: Distribute::Pitch(8.0),
            phase: 0.0,
            group_count: 1,
            group_pitch: 2.0,
            trims: [0.0; 2],
            trim_measure: TrimMeasure::Center,
        }
    }
}

impl StrokeRepeat {
    /// This repeat with every length it counts in document units multiplied by `factor`: its
    /// object's ([`MarkObject::scaled`]) and its offset, measured as the object's sizes are; the
    /// distances its groups are laid out by (a density, groups per length, divided); where the
    /// run starts, the distance between objects of a group, the trims. A count stays.
    #[must_use]
    pub fn scaled(&self, factor: f64) -> Self {
        let mut scaled = self.clone();
        scaled.object = self.object.scaled(factor);
        if !self.object.percent {
            scaled.offset *= factor;
        }
        scaled.distribute = match self.distribute {
            Distribute::Pitch(pitch) => Distribute::Pitch(pitch * factor),
            Distribute::Gap(gap) => Distribute::Gap(gap * factor),
            Distribute::Density(per_hundred) => Distribute::Density(per_hundred / factor),
            Distribute::Count(count) => Distribute::Count(count),
        };
        scaled.phase *= factor;
        scaled.group_pitch *= factor;
        for trim in &mut scaled.trims {
            *trim *= factor;
        }
        scaled
    }

    /// The distance between the centers of its groups along a stroke of `width`; `None` when
    /// the length of the line sets it, or it leaves no second group.
    #[must_use]
    pub fn pitch(&self, width: f64) -> Option<f64> {
        let half = units(self.object.size, self.object.percent, width);
        repeat::pitch(self, half).filter(|pitch| pitch.is_finite())
    }
}

/// A stroke node's settings: its dashes, repeats and marks.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StrokeSettings {
    /// The dashes.
    pub dashes: Dashes,
    /// The repeats, in order.
    pub repeats: Vec<StrokeRepeat>,
    /// The marks.
    pub marks: Vec<StrokeMark>,
}

impl StrokeSettings {
    /// These settings with every length they count in document units multiplied by `factor`,
    /// as the stroke's own lengths are when an object's scale is applied: the dashes', the
    /// repeats' and the marks'. Shares of the stroke's width, of a subpath's length, angles and
    /// counts stay.
    #[must_use]
    pub fn scaled(&self, factor: f64) -> Self {
        Self {
            dashes: self.dashes.scaled(factor),
            repeats: self
                .repeats
                .iter()
                .map(|repeat| repeat.scaled(factor))
                .collect(),
            marks: self.marks.iter().map(|mark| mark.scaled(factor)).collect(),
        }
    }

    /// The dashes with the marks' anchors: a dash or a gap centered on each mark that asks.
    pub fn dashes(&self) -> Dashes {
        let mut dashes = self.dashes.clone();
        for mark in &self.marks {
            let center = match mark.phase {
                MarkPhase::Neutral => continue,
                MarkPhase::Dash => DashCenter::Dash,
                MarkPhase::Gap => DashCenter::Gap,
            };
            dashes.anchors.push(DashAnchor {
                contour: mark.contour,
                at: mark.at,
                center,
                size: mark.anchor_size,
            });
        }
        dashes
    }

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

/// A length in units: `value` as is, or a share of a stroke's `width` in percent.
fn units(value: f64, percent: bool, width: f64) -> f64 {
    if percent { value * 0.01 * width } else { value }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_scale_their_lengths_and_keep_their_shares() {
        let lengths = MarkObject {
            percent: false,
            size: 4.0,
            width: 2.0,
            along: 1.0,
            side: Some((MarkSide::Right, 3.0)),
            ..MarkObject::default()
        };
        let shares = MarkObject::default();
        let gap = MarkObject {
            gap_objects: [vec![lengths.clone()], vec![shares.clone()]],
            ..MarkObject::from_shape(MarkShape::Gap)
        };
        let settings = StrokeSettings {
            dashes: Dashes {
                pattern: vec![4.0, 2.0],
                offset: 1.0,
                ..Dashes::default()
            },
            repeats: vec![StrokeRepeat {
                object: lengths.clone(),
                offset: 5.0,
                distribute: Distribute::Density(10.0),
                phase: 2.0,
                trims: [1.0, 3.0],
                ..StrokeRepeat::default()
            }],
            marks: vec![StrokeMark {
                anchor_size: Some(6.0),
                repeat_pitch: Some(8.0),
                offset: 7.0,
                objects: vec![lengths.clone(), gap],
                ..StrokeMark::default()
            }],
        };
        let scaled = settings.scaled(2.0);
        assert_eq!(scaled.dashes.pattern, [8.0, 4.0]);
        assert_eq!(scaled.dashes.offset, 2.0);
        let repeat = &scaled.repeats[0];
        assert_eq!(repeat.object.size, 8.0);
        assert_eq!(repeat.offset, 10.0);
        assert_eq!(repeat.distribute, Distribute::Density(5.0));
        assert_eq!((repeat.phase, repeat.group_pitch), (4.0, 4.0));
        assert_eq!(repeat.trims, [2.0, 6.0]);
        let mark = &scaled.marks[0];
        assert_eq!(
            (mark.anchor_size, mark.repeat_pitch),
            (Some(12.0), Some(16.0))
        );
        // The mark counts as its first object does: in lengths.
        assert_eq!(mark.offset, 14.0);
        let object = &mark.objects[0];
        assert_eq!((object.size, object.width, object.along), (8.0, 4.0, 2.0));
        assert_eq!(object.side, Some((MarkSide::Right, 6.0)));
        // A gap's end objects: in lengths scaled, in shares kept.
        let ends = &mark.objects[1].gap_objects;
        assert_eq!(ends[0][0].size, 8.0);
        assert_eq!(ends[1][0], shares);
        assert_eq!(mark.objects[1].size, 200.0);
        // Where marks lie stays.
        assert_eq!(mark.at, settings.marks[0].at);
    }

    fn straight(length: f64) -> Contours {
        let mut contours = Contours::default();
        contours.push(Contour::new(
            vec![Segment::line(Point::new(0.0, 0.0), Point::new(length, 0.0))],
            false,
        ));
        contours
    }

    fn style(width: f64) -> StrokeStyle {
        StrokeStyle {
            width,
            ..StrokeStyle::default()
        }
    }

    const BLACK: LinearRgba = LinearRgba::new(0.0, 0.0, 0.0, 1.0);

    #[test]
    fn fused_ticks_join_the_stroke_blended_and_cut_ones_stand_apart() {
        let line = straight(40.0);
        let mut settings = StrokeSettings {
            repeats: vec![StrokeRepeat::default()],
            ..StrokeSettings::default()
        };
        // Fence ticks across a stroke 2 wide: 25% long either way (0.5), 100% across (2).
        let fused = decorate(&line, &style(2.0), &settings, BLACK, 1e-3);
        assert_eq!(fused.fused.contours().len(), 5);
        let tick = fused.fused.contours()[0]
            .segments()
            .iter()
            .fold(Rect::EMPTY, |bounds, segment| {
                bounds.union(segment.bounds())
            });
        assert!(
            (tick.width() - 1.0).abs() < 1e-6 && (tick.height() - 4.0).abs() < 1e-6,
            "{tick:?}"
        );
        settings.repeats[0].object.mode = StampMode::Blend;
        let blended = decorate(&line, &style(2.0), &settings, BLACK, 1e-3);
        assert!(blended.fused.is_empty() && blended.drawn.len() == 5);
        settings.repeats[0].object.mode = StampMode::Subtract;
        assert_eq!(
            decorate(&line, &style(2.0), &settings, BLACK, 1e-3)
                .cut
                .len(),
            5
        );
    }

    #[test]
    fn objects_fused_on_both_sides_of_the_line_unite_where_they_overlap() {
        // Found while editing the objects at a gap's ends (#311): opposite windings cancelled.
        let line = straight(40.0);
        let shapes = [
            (MarkShape::Circle, MarkBend::Hard),
            (MarkShape::Rectangle, MarkBend::Hard),
            (MarkShape::Rectangle, MarkBend::Follow),
            (MarkShape::Diamond, MarkBend::Chord),
        ];
        // Every pair, one a unit to the left of the line, the other to its right, each reaching
        // 4 across: both cover the line.
        for (shape, bend) in shapes {
            for (other, other_bend) in shapes {
                let object = |shape, bend, side| MarkObject {
                    shape,
                    bend,
                    size: 4.0,
                    width: 4.0,
                    percent: false,
                    side: Some((side, 1.0)),
                    ..MarkObject::default()
                };
                let settings = StrokeSettings {
                    marks: vec![StrokeMark {
                        at: 0.5,
                        objects: vec![
                            object(shape, bend, MarkSide::Left),
                            object(other, other_bend, MarkSide::Right),
                        ],
                        ..StrokeMark::default()
                    }],
                    ..StrokeSettings::default()
                };
                let made = decorate(&line, &style(0.5), &settings, BLACK, 1e-3);
                for y in [-4.5, -0.3, 0.3, 4.5] {
                    assert!(
                        made.fused.contains(Point::new(20.0, y), FillRule::NonZero),
                        "{shape:?} {bend:?} with {other:?} {other_bend:?}: a hole at {y}"
                    );
                }
            }
        }
    }

    #[test]
    fn objects_on_the_left_and_the_center_show_mirrored_turning_the_other_way() {
        let line = straight(40.0);
        let contour = &line.contours()[0];
        // The way a turn of `rotation` shows on `side`: positive from x toward y.
        let shown = |side: MarkSide, rotation: f64| {
            let settings = StrokeSettings {
                marks: vec![StrokeMark {
                    at: 0.5,
                    side,
                    objects: vec![MarkObject {
                        shape: MarkShape::Triangle,
                        mode: StampMode::Blend,
                        size: 4.0,
                        width: 2.0,
                        percent: false,
                        rotation,
                        ..MarkObject::default()
                    }],
                    ..StrokeMark::default()
                }],
                ..StrokeSettings::default()
            };
            let made = decorate(&line, &style(1.0), &settings, BLACK, 1e-3);
            made.drawn[0].0.contours()[0].segments()[0].start() - Point::new(20.0, 0.0)
        };
        let sides = [
            MarkSide::Center,
            MarkSide::Left,
            MarkSide::Right,
            MarkSide::Inside,
            MarkSide::Outside,
        ];
        for side in sides {
            let (still, turned) = (shown(side, 0.0), shown(side, 0.1));
            let way = still.x * turned.y - still.y * turned.x;
            assert!(way.abs() > 1e-6, "{side:?} does not turn");
            assert_eq!(mirrored(contour, 20.0, side), way < 0.0, "{side:?}");
        }
        // Straight and open, the line has no inside: it is its left.
        assert!(mirrored(contour, 20.0, MarkSide::Inside));
        assert!(!mirrored(contour, 20.0, MarkSide::Right));
        // A mark tells its objects and its gap's ends, each on its own side or the mark's.
        let end = MarkObject {
            side: Some((MarkSide::Right, 0.0)),
            ..MarkObject::default()
        };
        let mark = StrokeMark {
            at: 0.5,
            side: MarkSide::Left,
            objects: vec![
                MarkObject {
                    shape: MarkShape::Gap,
                    gap_objects: [vec![MarkObject::default()], vec![end]],
                    ..MarkObject::default()
                },
                MarkObject {
                    side: Some((MarkSide::Right, 1.0)),
                    ..MarkObject::default()
                },
            ],
            ..StrokeMark::default()
        };
        let mut flags = Vec::new();
        mark.mirrored(contour, &mut flags);
        assert_eq!(flags, [true, true, false, false]);
    }

    #[test]
    fn marks_stamp_their_objects_on_their_side_and_open_gaps() {
        let line = straight(40.0);
        // A circle on the left of the line, at its middle, 2 units across.
        let settings = StrokeSettings {
            marks: vec![StrokeMark {
                at: 0.5,
                side: MarkSide::Left,
                offset: 2.0,
                objects: vec![MarkObject {
                    size: 1.0,
                    percent: false,
                    ..MarkObject::default()
                }],
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        };
        let made = decorate(&line, &style(1.0), &settings, BLACK, 1e-3);
        let bounds = made.fused.bounds();
        // Left of a line going right is up, y down: centered at (20, -2).
        assert!((bounds.center().x - 20.0).abs() < 1e-6 && (bounds.center().y + 2.0).abs() < 1e-6);
        // A gap 6 long opens the line, its ends' objects at 17 and 23.
        let gap = StrokeSettings {
            marks: vec![StrokeMark {
                at: 0.5,
                objects: vec![MarkObject {
                    shape: MarkShape::Gap,
                    size: 6.0,
                    percent: false,
                    gap_objects: [
                        vec![MarkObject {
                            size: 0.5,
                            percent: false,
                            ..MarkObject::default()
                        }],
                        vec![MarkObject {
                            size: 0.5,
                            percent: false,
                            ..MarkObject::default()
                        }],
                    ],
                    ..MarkObject::default()
                }],
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        };
        let made = decorate(&line, &style(1.0), &gap, BLACK, 1e-3);
        assert_eq!(made.faded.len(), 0);
        let opening = made.opened.bounds();
        assert!((opening.min.x - 17.0).abs() < 1e-6 && (opening.max.x - 23.0).abs() < 1e-6);
        let ends = made.fused.bounds();
        assert!((ends.min.x - 16.5).abs() < 1e-6 && (ends.max.x - 23.5).abs() < 1e-6);
        // A mark that asks for a dash adds an anchor to the dashes.
        let phased = StrokeSettings {
            marks: vec![StrokeMark {
                at: 0.25,
                phase: MarkPhase::Gap,
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        };
        assert_eq!(phased.dashes().anchors.len(), 1);
    }

    #[test]
    fn a_gap_shifted_along_the_line_opens_it_there_its_ends_with_it() {
        // The shift was left out (#311).
        let end = MarkObject {
            size: 0.5,
            percent: false,
            ..MarkObject::default()
        };
        // 6 long at the middle of a line of 40, half a width of 4 further: from 19 to 25.
        let mark = StrokeMark {
            at: 0.5,
            objects: vec![MarkObject {
                shape: MarkShape::Gap,
                size: 150.0,
                along: 50.0,
                gap_objects: [vec![end.clone()], vec![end]],
                ..MarkObject::default()
            }],
            ..StrokeMark::default()
        };
        let (ends, opening) = drawn(&mark);
        assert!(
            (opening.min.x - 19.0).abs() < 1e-6 && (opening.max.x - 25.0).abs() < 1e-6,
            "{opening:?}"
        );
        assert!(
            (ends.min.x - 18.5).abs() < 1e-6 && (ends.max.x - 25.5).abs() < 1e-6,
            "{ends:?}"
        );
    }

    /// A mark of `objects` at `at` along the line.
    fn marked(at: f64, objects: Vec<MarkObject>) -> StrokeMark {
        StrokeMark {
            at,
            objects,
            ..StrokeMark::default()
        }
    }

    /// What `marks` make of a stroke 1 wide along `line`.
    fn made(line: &Contours, marks: Vec<StrokeMark>) -> Decorations {
        let settings = StrokeSettings {
            marks,
            ..StrokeSettings::default()
        };
        decorate(line, &style(1.0), &settings, BLACK, 1e-3)
    }

    /// A circle of radius `size`, blended or fused.
    fn circle(mode: StampMode, size: f64) -> MarkObject {
        MarkObject {
            mode,
            size,
            percent: false,
            ..MarkObject::default()
        }
    }

    /// A gap `length` long that cuts objects.
    fn cutting(length: f64) -> MarkObject {
        MarkObject {
            shape: MarkShape::Gap,
            gap_cuts_objects: true,
            ..circle(StampMode::Fusion, length)
        }
    }

    /// A thin rectangle blended along the line, `size` either way.
    fn bent(size: f64) -> MarkObject {
        MarkObject {
            shape: MarkShape::Rectangle,
            bend: MarkBend::Follow,
            width: 0.5,
            ..circle(StampMode::Blend, size)
        }
    }

    /// Whether `shape` covers (`x`, `y`).
    fn covers(shape: &Contours, x: f64, y: f64) -> bool {
        shape.contains(Point::new(x, y), FillRule::NonZero)
    }

    #[test]
    fn a_gap_that_cuts_objects_leaves_those_at_its_ends() {
        // From 17 to 23, a fused circle at its start and a blended one at its end; before it in
        // its mark a circle wider than it, and after it, in another, one inside it.
        let gap = MarkObject {
            gap_objects: [
                vec![circle(StampMode::Fusion, 1.0)],
                vec![circle(StampMode::Blend, 1.0)],
            ],
            ..cutting(6.0)
        };
        let marks = |gap: MarkObject| {
            let wide = circle(StampMode::Blend, 5.0);
            let inside = circle(StampMode::Fusion, 2.0);
            vec![marked(0.5, vec![wide, gap]), marked(0.5, vec![inside])]
        };
        let line = straight(40.0);
        let cut = made(&line, marks(gap.clone()));
        assert_eq!((cut.drawn.len(), cut.faded.len(), cut.cut.len()), (2, 0, 0));
        let (wide, end) = (&cut.drawn[0].0, &cut.drawn[1].0);
        for x in [16.0, 24.0] {
            assert!(covers(wide, x, 0.0), "{x}");
        }
        // Through all of it, though the line opens 1 either way only.
        for y in [-4.5, -2.0, 0.0, 2.0, 4.5] {
            assert!(!covers(wide, 20.0, y), "{y}");
        }
        assert!(!covers(&cut.fused, 20.0, 0.0) && covers(&cut.opened, 20.0, 0.0));
        // Both ends whole, in the gap and out.
        for x in [-0.9, 0.9] {
            assert!(covers(&cut.fused, 17.0 + x, 0.0), "{x}");
            assert!(covers(end, 23.0 + x, 0.0), "{x}");
        }
        // Letting some of the line show, or opening it alone: every object whole.
        let faint = MarkObject {
            opacity: 0.5,
            ..gap.clone()
        };
        let alone = MarkObject {
            gap_cuts_objects: false,
            ..gap
        };
        for gap in [faint, alone] {
            let whole = made(&line, marks(gap));
            assert!(covers(&whole.drawn[0].0, 20.0, 4.5) && covers(&whole.fused, 20.0, 0.0));
        }
    }

    #[test]
    fn a_gap_cuts_the_end_of_another_and_its_caps_cut_as_they_open() {
        // Two that overlap, 10 to 16 and 14 to 20: the first's end circle, at 16, goes.
        let first = MarkObject {
            gap_objects: [Vec::new(), vec![circle(StampMode::Blend, 1.0)]],
            ..cutting(6.0)
        };
        let marks = vec![
            marked(13.0 / 40.0, vec![first]),
            marked(17.0 / 40.0, vec![cutting(6.0)]),
        ];
        assert_eq!(made(&straight(40.0), marks).drawn.len(), 0);
        // A round cap opens the line 1 past the gap's end, at 23: an object there goes with it.
        let round = MarkObject {
            gap_caps: [GapCap::Butt, GapCap::Round],
            ..cutting(6.0)
        };
        let beside = |at: f64| marked(at / 40.0, vec![circle(StampMode::Blend, 0.2)]);
        let marks = vec![marked(0.5, vec![round]), beside(16.5), beside(23.5)];
        let cut = made(&straight(40.0), marks);
        assert_eq!(cut.drawn.len(), 1);
        assert!(covers(&cut.drawn[0].0, 16.5, 0.0));
    }

    #[test]
    fn a_gap_cuts_objects_about_it_on_the_line_not_across_a_bend() {
        // A hairpin, its legs 3 apart, 30 and 33 to 63 along: a gap at the middle of the first,
        // an object as tall as both on each.
        let mut hairpin = Contours::default();
        let points =
            [(0.0, 0.0), (30.0, 0.0), (30.0, 3.0), (0.0, 3.0)].map(|(x, y)| Point::new(x, y));
        hairpin.push(Contour::new(
            points
                .windows(2)
                .map(|pair| Segment::line(pair[0], pair[1]))
                .collect(),
            false,
        ));
        let tall = || vec![circle(StampMode::Blend, 4.0)];
        let marks = vec![
            marked(15.0 / 63.0, vec![cutting(4.0)]),
            marked(15.0 / 63.0, tall()),
            marked(48.0 / 63.0, tall()),
        ];
        let cut = made(&hairpin, marks);
        assert!(!covers(&cut.drawn[0].0, 15.0, 0.0) && covers(&cut.drawn[1].0, 15.0, 0.0));
        // One that bends along both: at the gap alone, whatever lies straight across from it.
        let marks = vec![
            marked(15.0 / 63.0, vec![cutting(4.0)]),
            marked(0.5, vec![bent(30.0)]),
        ];
        let cut = made(&hairpin, marks);
        assert!(!covers(&cut.drawn[0].0, 15.0, 0.0) && covers(&cut.drawn[0].0, 15.0, 3.0));
        // Round the start of a closed line: the gap there cuts what comes just before its end.
        let square = Path::rectangle(Rect::new(Point::ORIGIN, Point::new(10.0, 10.0))).contours();
        let marks = vec![
            marked(0.0, vec![cutting(4.0)]),
            marked(39.0 / 40.0, vec![circle(StampMode::Blend, 0.4)]),
            marked(37.0 / 40.0, vec![circle(StampMode::Blend, 0.4)]),
        ];
        let cut = made(&square, marks);
        assert_eq!(cut.drawn.len(), 1);
        assert!(covers(&cut.drawn[0].0, 0.0, 3.0));
        // As far along it as one that bends goes, though its ends come back near its middle.
        let marks = vec![
            marked(0.5, vec![cutting(1.0)]),
            marked(0.0, vec![bent(19.8)]),
        ];
        let cut = made(&square, marks);
        assert!(covers(&cut.drawn[0].0, 5.0, 0.0) && covers(&cut.drawn[0].0, 10.0, 9.0));
        assert!(!covers(&cut.drawn[0].0, 9.8, 10.0));
    }

    #[test]
    fn a_gap_cuts_the_objects_the_line_ends_under() {
        // Shifted past the start, an object stands at it: in the gap there, 1 long.
        let shifted = MarkObject {
            along: -5.0,
            ..circle(StampMode::Blend, 1.0)
        };
        let marks = vec![marked(0.0, vec![shifted, cutting(2.0)])];
        let cut = made(&straight(40.0), marks);
        assert!(!covers(&cut.drawn[0].0, 0.5, 0.0) && covers(&cut.drawn[0].0, -0.5, 0.0));
    }

    #[test]
    fn a_repeat_leaves_out_the_objects_off_an_open_line() {
        // Groups of five 2 apart centered on both ends: three of each on the line.
        let settings = StrokeSettings {
            repeats: vec![StrokeRepeat {
                object: circle(StampMode::Blend, 0.5),
                distribute: Distribute::Count(2),
                group_count: 5,
                group_pitch: 2.0,
                ..StrokeRepeat::default()
            }],
            ..StrokeSettings::default()
        };
        let drawn = decorate(&straight(40.0), &style(1.0), &settings, BLACK, 1e-3).drawn;
        let middles: Vec<f64> = drawn
            .iter()
            .map(|(outline, ..)| outline.bounds().center().x.round())
            .collect();
        assert_eq!(middles, [0.0, 2.0, 4.0, 36.0, 38.0, 40.0]);
    }

    #[test]
    fn objects_go_round_the_start_of_a_closed_line() {
        // Found while placing gaps on closed lines (#311): the opening stopped at the start.
        let line = Path::rectangle(Rect::new(Point::ORIGIN, Point::new(20.0, 10.0))).contours();
        let object = |shape: MarkShape, size: f64| MarkObject {
            shape,
            size,
            width: 1.0,
            percent: false,
            ..MarkObject::default()
        };
        let mark = |object: MarkObject| StrokeSettings {
            marks: vec![StrokeMark {
                objects: vec![object],
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        };
        // At the corner the line starts from: 1 along the top, and 1 up the left side.
        let sides = [Point::new(1.0, 0.0), Point::new(0.0, 1.0)];
        let gap = MarkObject {
            gap_objects: [
                vec![object(MarkShape::Circle, 0.5)],
                vec![object(MarkShape::Circle, 0.5)],
            ],
            ..object(MarkShape::Gap, 6.0)
        };
        let made = decorate(&line, &style(1.0), &mark(gap), BLACK, 1e-3);
        for at in sides {
            assert!(made.opened.contains(at, FillRule::NonZero), "{at:?}");
        }
        // Its start, 3 before the line's: up the left side.
        for at in [Point::new(0.0, 3.0), Point::new(3.0, 0.0)] {
            assert!(made.fused.contains(at, FillRule::NonZero), "{at:?}");
        }
        // A rectangle following the line, and one that spans a chord: across the corner.
        let bent = |bend: MarkBend| {
            let object = MarkObject {
                bend,
                ..object(MarkShape::Rectangle, 4.0)
            };
            decorate(&line, &style(1.0), &mark(object), BLACK, 1e-3).fused
        };
        let following = bent(MarkBend::Follow);
        for at in sides {
            assert!(following.contains(at, FillRule::NonZero), "{at:?}");
        }
        assert!(bent(MarkBend::Chord).contains(Point::new(2.0, 2.0), FillRule::NonZero));
        // Shifted back from the start: up the left side too.
        let shifted = MarkObject {
            along: -5.0,
            ..object(MarkShape::Circle, 1.0)
        };
        let shifted = decorate(&line, &style(1.0), &mark(shifted), BLACK, 1e-3);
        assert!(
            shifted
                .fused
                .bounds()
                .center()
                .distance(Point::new(0.0, 5.0))
                < 1e-6
        );
    }

    #[test]
    fn marks_pin_the_groups_of_the_repeats_of_their_subpath() {
        let mut lines = straight(40.0);
        lines.push(straight(40.0).contours()[0].clone());
        let anchor = |contour: usize, at: f64, repeat: RepeatPhase| StrokeMark {
            contour,
            at,
            repeat,
            ..StrokeMark::default()
        };
        let settings = StrokeSettings {
            repeats: vec![StrokeRepeat {
                distribute: Distribute::Pitch(10.0),
                object: MarkObject {
                    mode: StampMode::Blend,
                    size: 0.5,
                    percent: false,
                    ..MarkObject::default()
                },
                ..StrokeRepeat::default()
            }],
            marks: vec![
                anchor(0, 0.9, RepeatPhase::Group),
                anchor(0, 0.3, RepeatPhase::Group),
                anchor(0, 0.5, RepeatPhase::Neutral),
            ],
            ..StrokeSettings::default()
        };
        let made = decorate(&lines, &style(1.0), &settings, BLACK, 1e-3);
        let centers: Vec<f64> = made
            .drawn
            .iter()
            .map(|drawn| drawn.0.bounds().center().x)
            .collect();
        // The first line's groups from 12 to 36, two steps of 12, and the pitch beyond; the
        // second's follow their own cells.
        let expected = [2.0, 12.0, 24.0, 36.0, 5.0, 15.0, 25.0, 35.0];
        assert!(
            centers.len() == expected.len()
                && centers
                    .iter()
                    .zip(expected)
                    .all(|(center, expected)| (center - expected).abs() < 1e-6),
            "{centers:?}"
        );
    }

    #[test]
    fn a_following_rectangle_bends_with_the_line() {
        // A quarter circle of radius 20: a rectangle following it spans its stretch.
        let k = 0.552_284_749_830_793_6 * 20.0;
        let mut arc = Contours::default();
        arc.push(Contour::new(
            vec![Segment::cubic(
                Point::new(20.0, 0.0),
                Point::new(20.0, k),
                Point::new(k, 20.0),
                Point::new(0.0, 20.0),
            )],
            false,
        ));
        let settings = StrokeSettings {
            marks: vec![StrokeMark {
                at: 0.5,
                objects: vec![MarkObject {
                    shape: MarkShape::Rectangle,
                    bend: MarkBend::Follow,
                    size: 8.0,
                    width: 1.0,
                    percent: false,
                    ..MarkObject::default()
                }],
                ..StrokeMark::default()
            }],
            ..StrokeSettings::default()
        };
        let made = decorate(&arc, &style(1.0), &settings, BLACK, 1e-3);
        // Every point of the band lies within 1 of the circle of radius 20, give or take the
        // cubic's own departure from the circle (0.03%).
        for contour in made.fused.contours() {
            for segment in contour.segments() {
                for t in [0.0, 0.5, 1.0] {
                    let radius = (segment.eval(t) - Point::ORIGIN).length();
                    assert!((radius - 20.0).abs() <= 1.01, "{radius}");
                }
            }
        }
    }

    #[test]
    fn a_mark_counted_the_other_way_draws_the_same() {
        let line = straight(40.0);
        // A rectangle shifted along and its own way across, then a gap with an object at its
        // start, in shares of a stroke 4 wide; the mark 50 % of the width from the line.
        let gap_end = MarkObject {
            size: 50.0,
            ..MarkObject::default()
        };
        let counted = StrokeMark {
            at: 0.5,
            side: MarkSide::Left,
            offset: 50.0,
            objects: vec![
                MarkObject {
                    shape: MarkShape::Rectangle,
                    size: 75.0,
                    width: 25.0,
                    along: 100.0,
                    ..MarkObject::default()
                },
                MarkObject {
                    shape: MarkShape::Gap,
                    size: 200.0,
                    gap_objects: [vec![gap_end], Vec::new()],
                    ..MarkObject::default()
                },
                MarkObject {
                    side: Some((MarkSide::Right, 150.0)),
                    ..MarkObject::default()
                },
            ],
            ..StrokeMark::default()
        };
        let drawn = |mark: &StrokeMark| {
            let settings = StrokeSettings {
                marks: vec![mark.clone()],
                ..StrokeSettings::default()
            };
            let made = decorate(&line, &style(4.0), &settings, BLACK, 1e-3);
            (made.fused.bounds(), made.opened.bounds())
        };
        let before = drawn(&counted);
        let mut units = counted.clone();
        units.count_in(false, 4.0);
        assert!(!units.in_percent());
        assert_eq!(
            (units.offset, units.objects[0].size, units.objects[0].along),
            (2.0, 3.0, 4.0)
        );
        assert_eq!(units.objects[1].gap_objects[0][0].size, 2.0);
        assert_eq!(units.objects[2].side, Some((MarkSide::Right, 6.0)));
        let near =
            |a: Rect, b: Rect| (a.min - b.min).length() < 1e-6 && (a.max - b.max).length() < 1e-6;
        let after = drawn(&units);
        assert!(
            near(before.0, after.0) && near(before.1, after.1),
            "{before:?} {after:?}"
        );
        // Back in shares: as it was.
        units.count_in(true, 4.0);
        assert_eq!(units, counted);
        // Counted as it is already, or on a stroke without width: nothing moves.
        let mut same = counted.clone();
        same.count_in(true, 4.0);
        assert_eq!(same, counted);
        let mut flat = counted.clone();
        flat.count_in(false, 0.0);
        assert_eq!((flat.offset, flat.objects[0].size), (50.0, 75.0));
        assert!(!flat.in_percent());
    }

    /// A mark on the side `side`, 50 from the line, holding a rectangle in shares of the
    /// width and a gap 4 long in lengths: each reads the mark's distance in its own unit.
    pub(super) fn counted_apart(side: MarkSide) -> StrokeMark {
        StrokeMark {
            at: 0.5,
            side,
            offset: 50.0,
            objects: vec![
                MarkObject {
                    shape: MarkShape::Rectangle,
                    size: 50.0,
                    width: 25.0,
                    ..MarkObject::default()
                },
                MarkObject {
                    shape: MarkShape::Gap,
                    size: 4.0,
                    percent: false,
                    ..MarkObject::default()
                },
            ],
            ..StrokeMark::default()
        }
    }

    /// The bounds of what `mark` fuses with a straight stroke 4 wide, and of what it opens.
    pub(super) fn drawn(mark: &StrokeMark) -> (Rect, Rect) {
        let settings = StrokeSettings {
            marks: vec![mark.clone()],
            ..StrokeSettings::default()
        };
        let made = decorate(&straight(40.0), &style(4.0), &settings, BLACK, 1e-3);
        (made.fused.bounds(), made.opened.bounds())
    }

    #[track_caller]
    pub(super) fn assert_drawn_alike(before: (Rect, Rect), after: (Rect, Rect)) {
        let near =
            |a: Rect, b: Rect| (a.min - b.min).length() < 1e-6 && (a.max - b.max).length() < 1e-6;
        assert!(
            near(before.0, after.0) && near(before.1, after.1),
            "{before:?} != {after:?}"
        );
    }

    #[test]
    fn a_mark_without_objects_has_no_unit_to_convert() {
        let empty = StrokeMark {
            side: MarkSide::Left,
            offset: 50.0,
            ..StrokeMark::default()
        };
        for percent in [false, true] {
            let mut counted = empty.clone();
            counted.count_in(percent, 4.0);
            assert_eq!(counted, empty);
        }
    }

    #[test]
    fn objects_counting_apart_keep_their_distance_when_their_mark_converts() {
        // Across the line too: a gap opens as wide as its distance asks.
        for side in [MarkSide::Left, MarkSide::Center] {
            let mark = counted_apart(side);
            for percent in [false, true] {
                let mut counted = mark.clone();
                counted.count_in(percent, 4.0);
                assert!(
                    counted
                        .objects
                        .iter()
                        .all(|object| object.percent == percent)
                );
                assert_drawn_alike(drawn(&mark), drawn(&counted));
            }
        }
    }
}
