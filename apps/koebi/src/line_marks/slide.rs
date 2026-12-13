//! A slide of the selected marks along their lines (#310): the mark dragged goes to the point of
//! its own contour nearest the pointer, and the others go as far along theirs: stopped at the
//! ends of an open contour, around a closed one, past its start.
//!
//! - **How far** is measured in the world, as the eye sees the lines; where a mark lies is told
//!   back as a share of its contour's length in its object's space, as evaluation places it
//!   ([`super::Line::place`]).
//! - **A slide keeps what it measured** when it began: the lines stay as they are while their
//!   marks move, and each mark slides from where it began, never from where the last frame left
//!   it.

use std::sync::Arc;

use koebi_core::Vec2;
use koebi_doc::marks::MarkPhase;
use koebi_doc::ops::{self, OpError};
use koebi_doc::session::MarkRef;
use koebi_doc::{Document, Selection};
use koebi_geom::{Affine, Contour, Contours, Point, Segment, Vector};
use koebi_render::Scene;

use super::{Line, LineMarkStyle, Lines, draw_ghost, locate};

/// A contour marks slide along, measured in its object's space and in the world.
#[derive(Clone, Debug, PartialEq)]
struct Track {
    /// The line's contours, in the world.
    curves: Arc<Contours>,
    contour: usize,
    /// The map from the world into the object's space.
    local: Affine,
    /// Where each segment starts along the contour in the object's space, then its length.
    own: Vec<f64>,
    /// The same, in the world.
    world: Vec<f64>,
    closed: bool,
}

impl Track {
    /// Contour `contour` of `line`; `None` when it has no such contour.
    fn new(line: &Line, contour: usize) -> Option<Self> {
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

    /// Its segments, in the world.
    fn segments(&self) -> &[Segment] {
        self.curves
            .contours()
            .get(self.contour)
            .map_or(&[], Contour::segments)
    }

    /// Its length in the world.
    fn length(&self) -> f64 {
        self.world.last().copied().unwrap_or(0.0)
    }

    /// How far along it in the world `share` of its length in the object's space lies.
    fn along(&self, share: f64) -> Option<f64> {
        let segments = self.segments();
        let (index, t) = locate(&self.own, segments, self.local, share)?;
        let segment = segments.get(index)?;
        let within = segment.arc_length_between(0.0, t, segment.hull_length() * 1e-9);
        Some(self.world.get(index)? + within)
    }

    /// The share of its length in the object's space that lies `along` it in the world.
    fn share(&self, along: f64) -> f64 {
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
    fn nearest(&self, point: Point) -> Option<f64> {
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

/// A mark sliding: which, along which track, where it began, and where it lies now.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Sliding {
    mark: MarkRef,
    /// Its track, an index among the slide's.
    track: usize,
    /// Where it began, along its contour in the world.
    from: f64,
    /// Where it began, as a share of its contour's length in its object's space.
    start: f64,
    /// Where it lies, as that share.
    share: f64,
    /// Where it began in the world, the line's tangent there, and its phase: what shows there.
    point: Point,
    tangent: Vector,
    phase: MarkPhase,
}

/// A slide of the selected marks along their lines, from the press on one of them.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Slide {
    tracks: Vec<Track>,
    /// The marks sliding, sorted, each once.
    sliding: Vec<Sliding>,
    /// The same marks, for the document's operations.
    marks: Vec<MarkRef>,
    /// The one dragged, an index among them.
    grabbed: usize,
    /// How far the marks went along their lines in the world, kept continuous around a closed
    /// contour.
    went: f64,
    /// Where the pointer was when they last slid, in the world.
    pointer: Option<Point>,
}

impl Slide {
    /// A slide of the marks `selection` holds that `lines` show, `grabbed` dragged; `None`
    /// unless it is one of them.
    pub(crate) fn new(lines: &Lines, selection: &Selection, grabbed: MarkRef) -> Option<Self> {
        // Each track once, by its line and contour.
        let mut found: Vec<(usize, usize)> = Vec::new();
        let mut tracks = Vec::new();
        let mut sliding = Vec::new();
        for handle in &lines.handles {
            if !selection.contains_mark(handle.mark) {
                continue;
            }
            let key = (handle.line, handle.contour);
            let track = if let Some(track) = found.iter().position(|seen| *seen == key) {
                track
            } else {
                let Some(track) = lines
                    .stroked
                    .get(handle.line)
                    .and_then(|line| Track::new(line, handle.contour))
                else {
                    continue;
                };
                found.push(key);
                tracks.push(track);
                tracks.len() - 1
            };
            let Some(from) = tracks
                .get(track)
                .and_then(|track| track.along(handle.share))
            else {
                continue;
            };
            sliding.push(Sliding {
                mark: handle.mark,
                track,
                from,
                start: handle.share,
                share: handle.share,
                point: handle.at,
                tangent: handle.tangent,
                phase: handle.phase,
            });
        }
        sliding.sort_unstable_by_key(|mark| mark.mark);
        let grabbed = sliding.iter().position(|mark| mark.mark == grabbed)?;
        let marks = sliding.iter().map(|mark| mark.mark).collect();
        Some(Self {
            tracks,
            sliding,
            marks,
            grabbed,
            went: 0.0,
            pointer: None,
        })
    }

    /// Slides the marks so that the one dragged lies at the point of its contour nearest
    /// `pointer` (in the world). False when they stay where they were: the pointer did not
    /// move, or lies nowhere.
    pub(crate) fn to(&mut self, pointer: Point) -> bool {
        if self.pointer == Some(pointer) {
            return false;
        }
        let Some(grabbed) = self.sliding.get(self.grabbed) else {
            return false;
        };
        let Some(track) = self.tracks.get(grabbed.track) else {
            return false;
        };
        let Some(target) = track.nearest(pointer).filter(|target| target.is_finite()) else {
            return false;
        };
        self.pointer = Some(pointer);
        let mut went = target - grabbed.from;
        let length = track.length();
        if track.closed && length > 0.0 {
            // Around a closed contour, the turn nearest the last frame's: past its start, the
            // slide goes on.
            went -= ((went - self.went) / length).round() * length;
        }
        self.went_to(went);
        true
    }

    /// Slides the marks to `went` along their lines in the world from where they began, forward
    /// when positive, not from where they lie: a slide typed, or none, 0 putting them back
    /// exactly. The pointer counts again from the next [`Slide::to`].
    pub(crate) fn go_to(&mut self, went: f64) {
        self.pointer = None;
        self.went_to(went);
    }

    /// Slides the marks `went` along their lines in the world from where they began.
    fn went_to(&mut self, went: f64) {
        self.went = went;
        for mark in &mut self.sliding {
            let Some(track) = self.tracks.get(mark.track) else {
                continue;
            };
            // Back where they began, the marks keep their places exactly: measuring them again
            // would move them by its error, and the end of a closed contour to its start.
            if went == 0.0 {
                mark.share = mark.start;
                continue;
            }
            let length = track.length();
            let along = if track.closed && length > 0.0 {
                (mark.from + went).rem_euclid(length)
            } else {
                (mark.from + went).clamp(0.0, length)
            };
            mark.share = track.share(along);
        }
    }

    /// Where the mark dragged began, in the world.
    pub(crate) fn origin(&self) -> Option<Point> {
        self.sliding.get(self.grabbed).map(|mark| mark.point)
    }

    /// The marks sliding, sorted, each once.
    #[cfg(test)]
    pub(crate) fn marks(&self) -> &[MarkRef] {
        &self.marks
    }

    /// Where `mark` lies now, as a share of its contour's length; `None` unless it slides.
    pub(crate) fn share(&self, mark: MarkRef) -> Option<f64> {
        let at = self.marks.binary_search(&mark).ok()?;
        self.sliding.get(at).map(|mark| mark.share)
    }

    /// Writes where the marks lie now into `document`; how many moved.
    ///
    /// # Errors
    ///
    /// When the document refuses the edit ([`ops::update_marks`]).
    pub(crate) fn write(&self, document: &mut Document) -> Result<usize, OpError> {
        ops::update_marks(document, &self.marks, |mark, settings| {
            if let Some(share) = self.share(mark) {
                settings.at = share;
            }
        })
    }

    /// Draws where the marks began: their handles, see-through.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &LineMarkStyle,
    ) {
        for mark in &self.sliding {
            draw_ghost(
                scene,
                (mark.point, mark.tangent),
                mark.phase,
                to_screen,
                style,
            );
        }
    }
}
