//! Line Mark mode's lines and marks over a viewport (#310, [ADR 0032]): the stroked lines marks
//! go on, the marks along them, what the pointer aims at, and how they are drawn.
//!
//! - **The lines** ([`Lines`]) are the lines the canvas strokes, in document units, for the
//!   path objects one can select. A mark's place is a share of its contour's length measured as
//!   evaluation measures it, in its object's own space: a scale unequal along x and y, or a
//!   skew, changes lengths in the world but not there. An affine map keeps each segment's
//!   parameter, so a line is measured in its object's space and shown in the world.
//! - **They are kept** until the canvas's programs change; the marks' handles, until the
//!   document does. A steady frame allocates nothing.
//! - **New marks go on the top stroke** of the object aimed at
//!   ([`koebi_doc::ops::mark_strokes`]); every stroke's marks show.
//! - **Aiming** ([`Lines::aimed`]) takes the mark whose handle is nearest within
//!   `line-mark.pick` pixels, or else the nearest point of the lines within `line-mark.reach`
//!   pixels: that line shows highlighted under the handles, and a ghost of the mark a click
//!   places sits there, see-through.
//! - **Handles** tell a mark's phase by their shape and color: a diamond centers a dash, a
//!   square a gap, a dot leaves the dashes be. A selected mark shows a ring of the selection's
//!   color; the mark under the pointer, a ring of its own.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::eval::{Program, Step};
use koebi_doc::marks::MarkPhase;
use koebi_doc::session::MarkRef;
use koebi_doc::{Document, Mode, NodeId, Selection, Session, ops, transforms};
use koebi_geom::{Affine, Contours, Point, Segment, Vector};
use koebi_render::{IconColors, IconPrimitive, RectPrimitive, Scene};
use koebi_tokens::component;

use crate::elements::polyline;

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
        let last = segments.len().checked_sub(1)?;
        let length = at.clamp(0.0, 1.0) * starts.last()?;
        // The first segment ending at or past it, as evaluation walks them.
        let index = starts
            .get(1..)?
            .partition_point(|end| *end < length)
            .min(last);
        let (segment, start, end) = (
            segments.get(index)?,
            starts.get(index)?,
            starts.get(index + 1)?,
        );
        let own = segment.transformed(self.local);
        let t = own.param_at_length(length - start, (end - start).max(1.0) * 1e-12);
        let tangent = segment.derivative(t).normalized().unwrap_or_else(|| {
            (segment.end() - segment.start())
                .normalized()
                .unwrap_or(Vector::new(1.0, 0.0))
        });
        Some((segment.eval(t), tangent))
    }
}

/// A mark shown: which, where in the world, the line's tangent there, and its phase.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Handle {
    mark: MarkRef,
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

    /// Gathers the lines `pages` stroke in document units, of the objects one can select, each
    /// once.
    fn gather(&mut self, document: &Document, pages: &[Arc<Program>]) {
        self.stroked.clear();
        let mut seen = std::collections::BTreeSet::new();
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
            let world = transforms::world(document.graph(), object);
            self.stroked
                .extend(Line::new(object, Arc::clone(curves), world));
        }
    }

    /// Reads the strokes of the lines and the handles of their marks from `document`.
    fn mark(&mut self, document: &Document) {
        let Self {
            stroked, handles, ..
        } = self;
        handles.clear();
        for line in stroked {
            line.stroke = ops::mark_strokes(document, line.object).last();
            for stroke in ops::mark_strokes(document, line.object) {
                let Some(settings) = ops::stroke_settings(document, stroke) else {
                    continue;
                };
                for (index, mark) in (0..).zip(&settings.marks) {
                    if let Some((at, tangent)) = line.place(mark.contour, mark.at) {
                        handles.push(Handle {
                            mark: MarkRef { stroke, index },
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
        let mut nearest = (to_world(pointer + Vec2::new(reach, 0.0)) - point).length();
        let mut best = None;
        for line in &self.stroked {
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
                        best = Some((line, contour, index, t));
                    }
                }
            }
        }
        let (line, contour, index, t) = best?;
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
        Some(Aim {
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
        })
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

    /// Draws the line `aimed` at, highlighted, then the handles of the marks, the selected ones
    /// and the one `aimed` at ringed.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        aimed: Option<&Aimed>,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &LineMarkStyle,
    ) {
        let hovered = match aimed {
            Some(Aimed::Line(aim)) => {
                self.draw_line(scene, aim, to_screen, style);
                None
            }
            Some(Aimed::Mark(mark)) => Some(*mark),
            None => None,
        };
        for handle in &self.handles {
            let at = to_screen(handle.at);
            let color = style.color(handle.phase);
            let turn = to_screen(handle.at + handle.tangent) - at;
            draw_handle(
                scene,
                at,
                turn.y.atan2(turn.x),
                handle.phase,
                color,
                1.0,
                style,
            );
            let ring = if selection.contains_mark(handle.mark) {
                Some(style.selected)
            } else {
                (hovered == Some(handle.mark)).then_some(color)
            };
            if let Some(ring) = ring {
                let rect = Rect::from_center_size(at, Vec2::splat(style.ring));
                scene.push_rect(
                    &RectPrimitive::new(rect, Color::TRANSPARENT)
                        .with_border(style.ring_width, ring)
                        .with_corner_radius(style.ring / 2.0),
                );
            }
        }
    }

    /// Draws the contour of `aim`, highlighted: one line through its segments, a straight one
    /// in one piece, so that its see-through color does not darken where pieces meet.
    fn draw_line(
        &self,
        scene: &mut Scene,
        aim: &Aim,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &LineMarkStyle,
    ) {
        let Some(curve) = self
            .stroked
            .iter()
            .find(|line| line.object == aim.object)
            .and_then(|line| line.curves.contours().get(aim.contour))
        else {
            return;
        };
        let segments = curve.segments();
        let Some(first) = segments.first() else {
            return;
        };
        let points = segments.iter().flat_map(|segment| {
            let steps: u16 = if matches!(segment, Segment::Line(_)) {
                1
            } else {
                CURVE_STEPS
            };
            (1..=steps).map(move |step| to_screen(segment.eval(f64::from(step) / f64::from(steps))))
        });
        let start = to_screen(first.eval(0.0));
        polyline(
            scene,
            core::iter::once(start).chain(points),
            style.line_width,
            style.line,
        );
    }
}

/// The pieces a curved segment of the line aimed at is drawn with.
const CURVE_STEPS: u16 = 16;

/// Draws the ghost of the mark of `phase` a click places at `aim`: its handle, see-through.
pub(crate) fn draw_ghost(
    scene: &mut Scene,
    aim: &Aim,
    phase: MarkPhase,
    to_screen: &dyn Fn(Point) -> Vec2,
    style: &LineMarkStyle,
) {
    let at = to_screen(aim.point);
    let turn = to_screen(aim.point + aim.tangent) - at;
    let color = style.color(phase);
    draw_handle(
        scene,
        at,
        turn.y.atan2(turn.x),
        phase,
        color,
        style.ghost,
        style,
    );
}

/// Draws a handle of `phase` at `at` on screen, turned by `rotation` (radians) along the line,
/// in `color`, of `opacity`.
fn draw_handle(
    scene: &mut Scene,
    at: Vec2,
    rotation: f32,
    phase: MarkPhase,
    color: Color,
    opacity: f32,
    style: &LineMarkStyle,
) {
    let icon = match phase {
        MarkPhase::Neutral => koebi_icons::marks::HANDLE_NEUTRAL,
        MarkPhase::Dash => koebi_icons::marks::HANDLE_DASH,
        MarkPhase::Gap => koebi_icons::marks::HANDLE_GAP,
    };
    scene.push_icon(&IconPrimitive {
        rect: Rect::from_center_size(at, Vec2::splat(style.handle)),
        icon: icon.index(),
        colors: IconColors::zones(&[color, style.edge]),
        opacity,
        rotation,
    });
}

#[cfg(test)]
mod tests;
