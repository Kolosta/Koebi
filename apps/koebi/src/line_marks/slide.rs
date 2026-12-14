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

use koebi_core::Vec2;
use koebi_doc::marks::MarkPhase;
use koebi_doc::ops::{self, OpError};
use koebi_doc::session::MarkRef;
use koebi_doc::{Document, Selection};
use koebi_geom::{Point, Vector};
use koebi_render::Scene;

use super::track::Track;
use super::{LineMarkStyle, Lines, draw_ghost};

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
            mark.share = track.share(track.kept(mark.from + went));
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
