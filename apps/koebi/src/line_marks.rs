//! Line Mark mode's lines and marks over a viewport (#310, [ADR 0032]): the stroked lines marks
//! go on, the marks along them, what the pointer aims at, and how they are drawn.
//!
//! - **The lines** ([`Lines`]) are the lines the canvas strokes, in document units, for the
//!   path objects one can select. A mark's place is a share of its contour's length measured as
//!   evaluation measures it, in its object's own space: a scale unequal along x and y, or a
//!   skew, changes lengths in the world but not there. An affine map keeps each segment's
//!   parameter, so a line is measured in its object's space and shown in the world.
//! - **They are kept** until the canvas's programs change, and a line whose geometry stayed
//!   is not measured again when they do, as marks slide; the marks' handles are kept until the
//!   document changes. A steady frame allocates nothing.
//! - **New marks go on the top stroke** of the object aimed at
//!   ([`koebi_doc::ops::mark_strokes`]); every stroke's marks show.
//! - **Aiming** ([`Lines::aimed`]) takes the mark whose handle is nearest within
//!   `line-mark.pick` pixels, or else the nearest point of the lines within `line-mark.reach`
//!   pixels: that line shows highlighted under the handles, and a ghost of the mark a click
//!   places sits there, see-through.
//! - **Handles** tell a mark's phase by their shape and color: a diamond centers a dash, a
//!   square a gap, a dot leaves the dashes be. A selected mark shows a ring of the selection's
//!   color; the mark under the pointer, a ring of its own.
//! - **A box** ([`Lines::boxed`]) holds the marks whose handles lie inside it; **a slide**
//!   ([`Slide`]) moves the selected ones along their lines.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::eval::{Program, Step};
use koebi_doc::marks::{MarkPhase, StrokeMark};
use koebi_doc::session::MarkRef;
use koebi_doc::{Document, Mode, NodeId, Selection, Session, ops, transforms};
use koebi_geom::{Affine, Contour, Contours, Point, Segment, Vector};
use koebi_tokens::component;

mod draw;
mod paste;
mod slide;
mod track;

pub(crate) use draw::draw_ghost;
pub(crate) use paste::Paste;
pub(crate) use slide::Slide;

/// How Line Mark mode draws and aims, from the design tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct LineMarkStyle {
    /// A mark centering a dash.
    pub(crate) dash: Color,
    /// A mark centering a gap.
    pub(crate) gap: Color,
    /// A mark leaving the dashes be.
    pub(crate) neutral: Color,
    /// The ring around a selected mark.
    pub(crate) selected: Color,
    /// The edge of a handle.
    pub(crate) edge: Color,
    /// The side of a handle, in logical pixels.
    pub(crate) handle: f32,
    /// The diameter of the ring around a mark selected or under the pointer.
    pub(crate) ring: f32,
    /// Its width.
    pub(crate) ring_width: f32,
    /// How near the pointer a line is aimed at.
    pub(crate) reach: f32,
    /// How near the pointer a handle is picked.
    pub(crate) pick: f32,
    /// The line aimed at.
    pub(crate) line: Color,
    /// Its width.
    pub(crate) line_width: f32,
    /// The opacity of the ghost of the mark a click places.
    pub(crate) ghost: f32,
}

impl LineMarkStyle {
    /// The style `design` gives.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            dash: design.get(component::LINE_MARK_DASH),
            gap: design.get(component::LINE_MARK_GAP),
            neutral: design.get(component::LINE_MARK_NEUTRAL),
            selected: design.get(component::LINE_MARK_SELECTED),
            edge: design.get(component::LINE_MARK_EDGE),
            handle: design.get(component::LINE_MARK_HANDLE),
            ring: design.get(component::LINE_MARK_RING),
            ring_width: design.get(component::LINE_MARK_RING_WIDTH),
            reach: design.get(component::LINE_MARK_REACH),
            pick: design.get(component::LINE_MARK_PICK),
            line: design.get(component::LINE_MARK_LINE),
            line_width: design.get(component::LINE_MARK_LINE_WIDTH),
            ghost: design.get(component::LINE_MARK_GHOST).clamp(0.0, 1.0),
        }
    }

    /// The color of a mark of `phase`.
    const fn color(&self, phase: MarkPhase) -> Color {
        match phase {
            MarkPhase::Neutral => self.neutral,
            MarkPhase::Dash => self.dash,
            MarkPhase::Gap => self.gap,
        }
    }
}

/// A contour of a stroked line, measured: where its segments start along it, in its object's
/// space, and their bounds in the world.
#[derive(Clone, Debug, PartialEq)]
struct Measured {
    /// The length along the contour, in its object's space, where each segment starts, then
    /// its whole length.
    starts: Vec<f64>,
    /// Each segment's bounds, in the world.
    bounds: Vec<koebi_geom::Rect>,
}

/// A stroked line: its object, the stroke new marks go on, and its contours in the world,
/// measured in its object's space.
#[derive(Clone, Debug, PartialEq)]
struct Line {
    object: NodeId,
    /// The stroke new marks go on: the object's top stroke drawing marks, if it has one.
    stroke: Option<NodeId>,
    /// Its contours, in the world.
    curves: Arc<Contours>,
    /// The map from the world into the object's own space.
    local: Affine,
    contours: Vec<Measured>,
    /// The bounds of every contour, in the world.
    bounds: koebi_geom::Rect,
}

impl Line {
    /// The line of `object` drawn as `curves` in the world, where `world` places the object;
    /// `None` when that placement flattens it.
    fn new(object: NodeId, curves: Arc<Contours>, world: Affine) -> Option<Self> {
        let local = world.inverse()?;
        let contours = curves
            .contours()
            .iter()
            .map(|contour| {
                let segments = contour.segments();
                let mut length = 0.0;
                let mut starts = Vec::with_capacity(segments.len() + 1);
                starts.push(0.0);
                for segment in segments {
                    length += segment.transformed(local).arc_length();
                    starts.push(length);
                }
                let bounds = segments.iter().map(Segment::bounds).collect();
                Measured { starts, bounds }
            })
            .collect();
        Some(Self {
            object,
            stroke: None,
            bounds: curves.bounds(),
            curves,
            local,
            contours,
        })
    }

    /// The length of contour `contour`, in the object's space.
    fn length(&self, contour: usize) -> f64 {
        self.contours
            .get(contour)
            .and_then(|measured| measured.starts.last())
            .copied()
            .unwrap_or(0.0)
    }

    /// The point and the unit tangent in the world at `at`, a share of contour `contour`'s
    /// length: where evaluation places a mark ([`koebi_geom::Contour::point_at_length`], in the
    /// object's space).
    fn place(&self, contour: usize, at: f64) -> Option<(Point, Vector)> {
        let starts = &self.contours.get(contour)?.starts;
        let segments = self.curves.contours().get(contour)?.segments();
        let (index, t) = locate(starts, segments, self.local, at)?;
        let segment = segments.get(index)?;
        let tangent = segment.derivative(t).normalized().unwrap_or_else(|| {
            (segment.end() - segment.start())
                .normalized()
                .unwrap_or(Vector::new(1.0, 0.0))
        });
        Some((segment.eval(t), tangent))
    }
}

/// The segment of `segments` (a contour in the world) and its parameter at `share` of the
/// contour's length measured in its object's space, where `starts` are its segments' starts and
/// `local` maps the world there: as evaluation walks them, the first segment ending at or past
/// that length.
fn locate(starts: &[f64], segments: &[Segment], local: Affine, share: f64) -> Option<(usize, f64)> {
    let last = segments.len().checked_sub(1)?;
    let length = share.clamp(0.0, 1.0) * starts.last()?;
    let index = starts
        .get(1..)?
        .partition_point(|end| *end < length)
        .min(last);
    let (segment, start, end) = (
        segments.get(index)?,
        starts.get(index)?,
        starts.get(index + 1)?,
    );
    let own = segment.transformed(local);
    Some((
        index,
        own.param_at_length(length - start, (end - start).max(1.0) * 1e-12),
    ))
}

/// A mark shown: which, on which line and contour and where along it, where in the world, the
/// line's tangent there, and its phase.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Handle {
    mark: MarkRef,
    /// Its line, an index among the lines.
    line: usize,
    contour: usize,
    /// Where along the contour, as a share of its length in its object's space.
    share: f64,
    at: Point,
    tangent: Vector,
    phase: MarkPhase,
}

/// The point of a line the pointer aims at: where a click places a mark.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Aim {
    /// The object stroking the line.
    pub(crate) object: NodeId,
    /// The stroke a mark placed there goes on.
    pub(crate) stroke: NodeId,
    /// The contour.
    pub(crate) contour: usize,
    /// Where on it, as a share of its length.
    pub(crate) at: f64,
    /// The point, in the world.
    pub(crate) point: Point,
    /// The line's unit tangent there.
    pub(crate) tangent: Vector,
}

/// What the pointer aims at in Line Mark mode: a mark, by its handle, or a point of a line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Aimed {
    /// A mark.
    Mark(MarkRef),
    /// A point of a line, where a click places a mark.
    Line(Aim),
}

/// The stroked lines and the marks Line Mark mode shows in a viewport: the lines kept until
/// the canvas's programs change, the marks until the document does. Its storage stays: a
/// steady frame allocates nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Lines {
    /// The document's generation and revision the marks were read at; `None` outside Line
    /// Mark mode.
    made: Option<(u64, u64)>,
    /// The revisions of the programs the lines were read from.
    programs: Vec<u64>,
    /// How many times the lines or the marks were gathered again.
    changes: u64,
    stroked: Vec<Line>,
    handles: Vec<Handle>,
}

impl Lines {
    /// Gathers the lines of `pages` again when they changed, and the marks of `session`'s
    /// document when it did; none outside Line Mark mode. `generation` tells documents apart.
    pub(crate) fn refresh(&mut self, session: &Session, generation: u64, pages: &[Arc<Program>]) {
        let document = session.document();
        let made = (session.mode() == Mode::LineMark).then(|| (generation, document.revision()));
        let same_programs = self.programs.len() == pages.len()
            && self
                .programs
                .iter()
                .zip(pages)
                .all(|(revision, page)| *revision == page.revision());
        if made == self.made && same_programs {
            return;
        }
        self.changes = self.changes.wrapping_add(1);
        self.made = made;
        if made.is_none() {
            self.programs.clear();
            self.stroked.clear();
            self.handles.clear();
            return;
        }
        if !same_programs {
            self.programs.clear();
            self.programs
                .extend(pages.iter().map(|page| page.revision()));
            self.gather(document, pages);
        }
        self.mark(document);
    }

    /// How many times the lines or the marks were gathered again: what was read from them
    /// stays true while it stays the same.
    pub(crate) fn changes(&self) -> u64 {
        self.changes
    }

    /// Gathers the lines `pages` stroke in document units, of the objects one can select, each
    /// once. A line whose geometry and placement stayed is kept as it was measured: sliding
    /// marks changes the programs, not the lines.
    fn gather(&mut self, document: &Document, pages: &[Arc<Program>]) {
        let mut old: Vec<Option<Line>> = self.stroked.drain(..).map(Some).collect();
        // Lines come in the order they came in last: the next old one is usually the object's.
        // Where the order changed, the old lines' places by object, found once.
        let mut next = 0;
        let mut places: Option<BTreeMap<NodeId, usize>> = None;
        let mut seen = BTreeSet::new();
        for step in pages.iter().flat_map(|page| page.steps()) {
            // Strokes in pixels draw no marks: the canvas outlines them for each view.
            let Step::Draw(draw) = step else {
                continue;
            };
            let (Some(object), Some(curves)) = (draw.object, draw.line.as_ref()) else {
                continue;
            };
            if !seen.insert(object) || !ops::selectable(document, object) {
                continue;
            }
            let at = if old
                .get(next)
                .and_then(Option::as_ref)
                .is_some_and(|line| line.object == object)
            {
                Some(next)
            } else {
                let places = places.get_or_insert_with(|| {
                    (0..)
                        .zip(&old)
                        .filter_map(|(at, line)| Some((line.as_ref()?.object, at)))
                        .collect()
                });
                places.get(&object).copied()
            };
            let world = transforms::world(document.graph(), object);
            let local = world.inverse();
            let kept = at.and_then(|at| {
                next = at + 1;
                old.get_mut(at)?.take()
            });
            match kept {
                Some(line) if Arc::ptr_eq(&line.curves, curves) && Some(line.local) == local => {
                    self.stroked.push(line);
                }
                _ => self
                    .stroked
                    .extend(Line::new(object, Arc::clone(curves), world)),
            }
        }
    }

    /// Reads the strokes of the lines and the handles of their marks from `document`.
    fn mark(&mut self, document: &Document) {
        let Self {
            stroked, handles, ..
        } = self;
        handles.clear();
        for (at_line, line) in stroked.iter_mut().enumerate() {
            line.stroke = ops::mark_strokes(document, line.object).last();
            for stroke in ops::mark_strokes(document, line.object) {
                let Some(settings) = ops::stroke_settings(document, stroke) else {
                    continue;
                };
                for (index, mark) in (0..).zip(&settings.marks) {
                    if let Some((at, tangent)) = line.place(mark.contour, mark.at) {
                        handles.push(Handle {
                            mark: MarkRef { stroke, index },
                            line: at_line,
                            contour: mark.contour,
                            share: mark.at,
                            at,
                            tangent,
                            phase: mark.phase,
                        });
                    }
                }
            }
        }
    }

    /// The point of the lines nearest to `pointer` (a point of the area) within `reach`
    /// pixels. `to_world` maps the area into the world.
    fn aim(&self, to_world: &dyn Fn(Vec2) -> Point, pointer: Vec2, reach: f32) -> Option<Aim> {
        let point = to_world(pointer);
        let reach = (to_world(pointer + Vec2::new(reach, 0.0)) - point).length();
        self.nearest(point, reach).map(|(_, aim)| aim)
    }

    /// The point of the stroked lines nearest to `point` (in the world) within `reach`, at any
    /// distance when it is infinite, and its line, an index among the lines.
    fn nearest(&self, point: Point, reach: f64) -> Option<(usize, Aim)> {
        let mut nearest = reach;
        let mut best = None;
        for (number, line) in self.stroked.iter().enumerate() {
            // Farther than the nearest so far: none of it can be nearer.
            if line.stroke.is_none() || !line.bounds.inflated(nearest).contains(point) {
                continue;
            }
            let contours = line.curves.contours().iter().zip(&line.contours);
            for (contour, (curve, measured)) in contours.enumerate() {
                let segments = curve.segments().iter().zip(&measured.bounds);
                for (index, (segment, bounds)) in segments.enumerate() {
                    if !bounds.inflated(nearest).contains(point) {
                        continue;
                    }
                    let (t, squared) = segment.nearest(point);
                    let distance = squared.sqrt();
                    if distance <= nearest {
                        nearest = distance;
                        best = Some((number, line, contour, index, t));
                    }
                }
            }
        }
        let (number, line, contour, index, t) = best?;
        let segment = line.curves.contours().get(contour)?.segments().get(index)?;
        let start = line.contours.get(contour)?.starts.get(index)?;
        // Measured in the object's space, as evaluation places marks.
        let own = segment.transformed(line.local);
        let along = start + own.arc_length_between(0.0, t, own.hull_length() * 1e-9);
        let length = line.length(contour);
        let tangent = segment
            .derivative(t)
            .normalized()
            .unwrap_or(Vector::new(1.0, 0.0));
        let aim = Aim {
            object: line.object,
            stroke: line.stroke?,
            contour,
            at: if length > 0.0 {
                (along / length).clamp(0.0, 1.0)
            } else {
                0.0
            },
            point: segment.eval(t),
            tangent,
        };
        Some((number, aim))
    }

    /// What lies under `pointer` (a point of the area): the mark whose handle is nearest within
    /// `style.pick`, or else the point of the lines nearest within `style.reach`. `to_screen`
    /// maps the world into the area, `to_world` the area into the world.
    pub(crate) fn aimed(
        &self,
        (to_screen, to_world): (&dyn Fn(Point) -> Vec2, &dyn Fn(Vec2) -> Point),
        pointer: Vec2,
        style: &LineMarkStyle,
    ) -> Option<Aimed> {
        self.pick(to_screen, pointer, style.pick)
            .map(Aimed::Mark)
            .or_else(|| self.aim(to_world, pointer, style.reach).map(Aimed::Line))
    }

    /// The mark whose handle is nearest to `pointer` (a point of the area) within `reach`.
    fn pick(
        &self,
        to_screen: &dyn Fn(Point) -> Vec2,
        pointer: Vec2,
        reach: f32,
    ) -> Option<MarkRef> {
        let mut nearest = reach;
        let mut found = None;
        for handle in &self.handles {
            let distance = (to_screen(handle.at) - pointer).length();
            if distance <= nearest {
                nearest = distance;
                found = Some(handle.mark);
            }
        }
        found
    }

    /// The selected mark whose handle lies nearest `pointer` (a point of the area), and the
    /// middle of the selected marks' handles in the world; `None` when none shows. `to_screen`
    /// maps the world into the area.
    pub(crate) fn selected_near(
        &self,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        pointer: Vec2,
    ) -> Option<(MarkRef, Point)> {
        let mut nearest: Option<(f32, MarkRef)> = None;
        let (mut sum, mut count) = (Vector::ZERO, 0_u32);
        for handle in &self.handles {
            if !selection.contains_mark(handle.mark) {
                continue;
            }
            sum += handle.at - Point::ORIGIN;
            count += 1;
            let distance = (to_screen(handle.at) - pointer).length();
            if nearest.is_none_or(|(best, _)| distance < best) {
                nearest = Some((distance, handle.mark));
            }
        }
        let (_, mark) = nearest?;
        Some((mark, Point::ORIGIN + sum / f64::from(count)))
    }

    /// The selected marks shown, in the order of their handles.
    pub(crate) fn selected<'a>(
        &'a self,
        selection: &'a Selection,
    ) -> impl Iterator<Item = MarkRef> + 'a {
        self.handles
            .iter()
            .map(|handle| handle.mark)
            .filter(|mark| selection.contains_mark(*mark))
    }

    /// Whether each object of `mark` shows mirrored in the world, as `settings` (the mark)
    /// holds them, pushed on `out` depth first ([`StrokeMark::mirrored`]): mirrored by its
    /// side, or by the placement of its line's object in the world, not both. False, nothing
    /// pushed, when the mark does not show.
    pub(crate) fn mirrored(
        &self,
        mark: MarkRef,
        settings: &StrokeMark,
        out: &mut Vec<bool>,
    ) -> bool {
        let Some((line, handle)) = self
            .handles
            .iter()
            .find(|handle| handle.mark == mark)
            .and_then(|handle| Some((self.stroked.get(handle.line)?, handle)))
        else {
            return false;
        };
        let Some(curve) = line.curves.contours().get(handle.contour) else {
            return false;
        };
        // The subpath in its object's space, where evaluation places the objects.
        let segments = curve.segments().iter();
        let own = Contour::new(
            segments
                .map(|segment| segment.transformed(line.local))
                .collect(),
            curve.is_closed(),
        );
        let from = out.len();
        settings.mirrored(&own, out);
        if line.local.determinant() < 0.0 {
            for flag in out.iter_mut().skip(from) {
                *flag = !*flag;
            }
        }
        true
    }

    /// Puts in `inside` the marks whose handles lie inside `rect` (a rect of the area), each
    /// once. `to_screen` maps the world into the area.
    pub(crate) fn boxed(
        &self,
        to_screen: &dyn Fn(Point) -> Vec2,
        rect: Rect,
        inside: &mut Vec<MarkRef>,
    ) {
        inside.extend(
            self.handles
                .iter()
                .filter(|handle| rect.contains(to_screen(handle.at)))
                .map(|handle| handle.mark),
        );
    }
}

#[cfg(test)]
mod tests;
