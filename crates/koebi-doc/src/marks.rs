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
//! - **Placement** ([`decorate()`]): at a point of the line, turned to its tangent, rigid,
//!   on a chord or following the line, on the side asked.
//!
//! This module holds the model: what the settings say, how their lengths scale and convert.
//! Sizes and offsets are shares of the stroke's width unless told in document units. [`edit`]
//! names an object's place in a mark, to change it there.

mod decorate;
pub mod edit;
mod repeat;

pub use decorate::{Decorations, decorate, mirrored};

use koebi_core::LinearRgba;
use koebi_geom::{Contour, DashAnchor, DashCenter, Dashes};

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

/// A length in units: `value` as is, or a share of a stroke's `width` in percent.
fn units(value: f64, percent: bool, width: f64) -> f64 {
    if percent { value * 0.01 * width } else { value }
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
}
