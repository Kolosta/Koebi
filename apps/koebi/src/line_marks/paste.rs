//! Copies and pastes of marks (#310): the selected marks copied with how far apart they lay
//! along their lines, and pasted on the line nearest the pointer, keeping that spacing.
//!
//! - **A copy** measures each selected mark along its contour in the world, as the eye sees
//!   the lines, from the first mark of that contour: the one lying least far along an open
//!   contour; around a closed one, the one after the widest gap between two marks, so marks on
//!   either side of its start stay together. The marks of several contours each keep their
//!   spacing from their own first, all pasted from the same point.
//! - **A paste** lays the first mark copied on the line nearest the pointer, at any distance,
//!   where that line passes nearest it, and the others after it as far along as they were;
//!   stopped at the ends of an open contour and around a closed one, past its start. Each keeps
//!   its phase, side and objects.

use koebi_core::Vec2;
use koebi_doc::clipboard::CopiedMark;
use koebi_doc::marks::StrokeMark;
use koebi_doc::session::MarkRef;
use koebi_doc::{Document, NodeId, Selection, ops};
use koebi_geom::{Point, Vector};
use koebi_render::Scene;

use super::track::Track;
use super::{Aim, Handle, Line, LineMarkStyle, Lines, draw_ghost};

impl Lines {
    /// The selected marks shown, as `document` holds them, each with how far after the first
    /// of its contour it lies in the world: what a copy keeps.
    pub(crate) fn copied(&self, selection: &Selection, document: &Document) -> Vec<CopiedMark> {
        let mut chosen: Vec<&Handle> = self
            .handles
            .iter()
            .filter(|handle| selection.contains_mark(handle.mark))
            .collect();
        // Each mark once, then by contour.
        chosen.sort_by_key(|handle| handle.mark);
        chosen.dedup_by_key(|handle| handle.mark);
        chosen.sort_by_key(|handle| (handle.line, handle.contour));
        let mut copied = Vec::with_capacity(chosen.len());
        let mut measured: Vec<(f64, MarkRef)> = Vec::new();
        for group in chosen.chunk_by(|a, b| (a.line, a.contour) == (b.line, b.contour)) {
            let track = group
                .first()
                .and_then(|first| Track::new(self.stroked.get(first.line)?, first.contour));
            let Some(track) = track else {
                continue;
            };
            measured.clear();
            measured.extend(
                group
                    .iter()
                    .filter_map(|handle| Some((track.along(handle.share)?, handle.mark))),
            );
            measured.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
            let Some(first) = first_along(&track, &measured) else {
                continue;
            };
            for &(along, mark) in &measured {
                let settings = usize::try_from(mark.index).ok().and_then(|index| {
                    ops::stroke_settings(document, mark.stroke)?
                        .marks
                        .get(index)
                });
                if let Some(settings) = settings {
                    copied.push(CopiedMark {
                        mark: settings.clone(),
                        after: track.kept(along - first),
                    });
                }
            }
        }
        copied
    }
}

/// Where the marks lying at `measured` (sorted, how far along `track` in the world) start: the
/// least far along an open contour; around a closed one, the mark after the widest gap between
/// two, the gap across its start first, so that marks evenly spread start where it does.
fn first_along(track: &Track, measured: &[(f64, MarkRef)]) -> Option<f64> {
    let (&(least, _), &(most, _)) = (measured.first()?, measured.last()?);
    if !track.closed {
        return Some(least);
    }
    let mut widest = (track.length() - most + least, least);
    for pair in measured.windows(2) {
        if let [(before, _), (after, _)] = pair
            && after - before > widest.0
        {
            widest = (after - before, *after);
        }
    }
    Some(widest.1)
}

/// A paste of copied marks in progress: where they would go on the line nearest the pointer.
/// Its storage stays: a frame whose pointer stays allocates nothing, nor one on the same line.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Paste {
    /// The marks copied, by how far after the first they lie.
    copied: Vec<CopiedMark>,
    /// The line aimed at, and its contour measured.
    target: Option<(Aim, Track)>,
    /// Where each mark copied would lie there, in the same order; all of them or none.
    laid: Vec<Laid>,
    /// The pointer they were laid for, in the world, and the lines' changes then.
    laid_for: Option<(Point, u64)>,
}

/// Where a mark pasted would lie: as a share of its contour's length, at a point of the world,
/// the line's unit tangent there.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Laid {
    share: f64,
    point: Point,
    tangent: Vector,
}

impl Paste {
    /// A paste of `copied`; `None` when nothing was copied.
    pub(crate) fn new(copied: &[CopiedMark]) -> Option<Self> {
        (!copied.is_empty()).then(|| Self {
            copied: copied.to_vec(),
            target: None,
            laid: Vec::with_capacity(copied.len()),
            laid_for: None,
        })
    }

    /// Lays the marks on the line of `lines` nearest to `pointer` (in the world), or on none
    /// when no line shows; whether it looked again: a pointer that stayed over the same lines,
    /// or lies nowhere, changes nothing.
    pub(crate) fn aim(&mut self, lines: &Lines, pointer: Point) -> bool {
        let laid_for = (pointer, lines.changes());
        if self.laid_for == Some(laid_for) || !(pointer.x.is_finite() && pointer.y.is_finite()) {
            return false;
        }
        // Over the same lines, the nearest lies no farther than the point aimed at last.
        let same_lines = self
            .laid_for
            .is_some_and(|(_, changes)| changes == laid_for.1);
        let reach = self
            .target
            .as_ref()
            .filter(|_| same_lines)
            .map(|(aim, _)| (aim.point - pointer).length());
        self.laid_for = Some(laid_for);
        let target = self.target.take();
        self.laid.clear();
        let found = reach
            .and_then(|reach| lines.nearest(pointer, reach))
            .or_else(|| lines.nearest(pointer, f64::INFINITY));
        let Some((line, aim)) =
            found.and_then(|(number, aim)| Some((lines.stroked.get(number)?, aim)))
        else {
            return true;
        };
        // The same contour keeps its measures.
        let track = match target {
            Some((_, track)) if track.follows(line, aim.contour) => Some(track),
            _ => Track::new(line, aim.contour),
        };
        if let Some(track) = track {
            if self.lay(line, &track, aim) {
                self.target = Some((aim, track));
            } else {
                self.laid.clear();
            }
        }
        true
    }

    /// Lays every mark copied on `line`'s contour measured as `track`, the first at `aim`;
    /// whether all of them found their place.
    fn lay(&mut self, line: &Line, track: &Track, aim: Aim) -> bool {
        let Some(first) = track.along(aim.at) else {
            return false;
        };
        for copied in &self.copied {
            let share = track.share(track.kept(first + copied.after));
            let Some((point, tangent)) = line.place(aim.contour, share) else {
                return false;
            };
            self.laid.push(Laid {
                share,
                point,
                tangent,
            });
        }
        true
    }

    /// The point of the line the marks would go on, when one is aimed at.
    pub(crate) fn aimed(&self) -> Option<Aim> {
        self.target.as_ref().map(|(aim, _)| *aim)
    }

    /// The stroke the marks would go on, and the marks as they would be added to it; `None`
    /// while no line is aimed at, or once `lines` changed since they were laid.
    pub(crate) fn marks(&self, lines: &Lines) -> Option<(NodeId, Vec<StrokeMark>)> {
        let (aim, _) = self.target.as_ref()?;
        let current = self.laid_for.map(|(_, changes)| changes) == Some(lines.changes());
        if !current || self.laid.len() != self.copied.len() {
            return None;
        }
        let marks = self
            .copied
            .iter()
            .zip(&self.laid)
            .map(|(copied, laid)| StrokeMark {
                contour: aim.contour,
                at: laid.share,
                ..copied.mark.clone()
            });
        Some((aim.stroke, marks.collect()))
    }

    /// Draws where the marks would go: see-through handles. `to_screen` maps the world into the
    /// area.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &LineMarkStyle,
    ) {
        for (copied, laid) in self.copied.iter().zip(&self.laid) {
            let place = (laid.point, laid.tangent);
            draw_ghost(scene, place, copied.mark.phase, to_screen, style);
        }
    }
}
