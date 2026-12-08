//! The pen ([ADR 0032]): curves drawn point by point over a Viewport's canvas, as in Carto and
//! OpenOrienteering Mapper. The Curve tool's Bézier, NURBS Path and Poly Line draw with it, and
//! the Shape tool's Free: a Bézier area, closed from its second point on and filled as new
//! objects are.
//!
//! - **The curve is the document's geometry** from the first press on: a path object on the
//!   active page, added as the gesture of the viewport drawing it ([`Session::begin`]), its
//!   path changed within that gesture by every point placed, so that every editor shows it as
//!   it grows. What only guides the drawing lies over the canvas of that viewport alone: the
//!   rubber band from the last point to the pointer, the points placed, the handles pulled, the
//!   snapping marks.
//! - **A click places a point** where the pointer is, snapped as the session says, Ctrl
//!   inverting the magnet. On a Bézier curve, a drag from the press pulls the point's handles:
//!   symmetric, or, with the Curve tool's *Asymmetric Handles*, as OpenOrienteering Mapper
//!   pulls them ([`pull_handles`]).
//! - **Backspace** takes the last point away, and the curve once none is left. **Enter** or a
//!   **double click** keeps the curve. A click within reach of the first point
//!   (`component.viewport.pen.close-reach`), on a curve of three points or more and without
//!   Ctrl, closes it and keeps it. **Escape** or the right button take it away. Choosing
//!   another tool keeps it.
//! - **Kept**, a curve of two points or more moves its origin to the middle of its bounds and
//!   is selected alone and active: one undo step with its drawing (*Draw Bézier curve*...).
//!   Curves drawn by hand ([`super::freehand`]) are added and kept the same way ([`add_curve`],
//!   [`keep`]).
//! - **Holding Shift**, the pen of a Bézier path or a free shape traces along the drawing's
//!   curves ([`follow`]): a click on a curve locks onto it, the next keeps the part traced.
//! - **Between clicks** the canvas still pans and zooms: the pen holds the pointer only while a
//!   handle is pulled, the operation's keys applying meanwhile. Its own keys ([`PEN`]) apply
//!   over the canvas while it draws.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use core::time::Duration;

use koebi_core::input::{CursorShape, Key, MouseButton};
use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::DefaultStyle;
use koebi_doc::{NodeId, Session};
use koebi_geom::{Anchor, HandleKind, NurbsKnots, Path, Point, Segment, Spline, Subpath, Vector};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, Shortcut};
use koebi_render::{LinePrimitive, RectPrimitive, Scene};
use koebi_tokens::component;
use koebi_ui::{OperationEnd, PointerButton, Ui};
use koebi_workspace::EditorId;

use super::follow::{self, Hit, Trace};
use super::{CanvasInput, Drag, owner, stroked};
use crate::snap::Snapper;

/// The pen while it draws: its keys apply over the canvas of the viewport drawing.
pub(crate) const PEN: Context = Context::new("pen");

/// Takes the last point of the curve being drawn away.
pub(crate) static REMOVE_POINT: ActionDef = ActionDef {
    id: "pen.remove-point",
    label: n_!("Remove Last Point"),
    description: n_!(
        "Takes the last point of the curve being drawn away, and the curve once none is left."
    ),
    context: PEN,
    defaults: &[Shortcut::key(Key::Backspace)],
    repeats: true,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// Keeps the curve being drawn.
pub(crate) static FINISH: ActionDef = ActionDef {
    id: "pen.finish",
    label: n_!("Finish Curve"),
    description: n_!("Keeps the curve being drawn, as a double click does."),
    context: PEN,
    defaults: &[Shortcut::key(Key::Enter), Shortcut::key(Key::KeypadEnter)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 9)),
};

/// Takes the curve being drawn away.
pub(crate) static CANCEL: ActionDef = ActionDef {
    id: "pen.cancel",
    label: n_!("Cancel Curve"),
    description: n_!("Takes the curve being drawn away."),
    context: PEN,
    defaults: &[
        Shortcut::key(Key::Escape),
        Shortcut::button(MouseButton::Right, ButtonTrigger::Press),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// The pen's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Pen"),
    actions: &[&REMOVE_POINT, &FINISH, &CANCEL],
};

/// The spline of a NURBS path: cubic, through its ends.
pub(crate) const NURBS_PATH: Spline = Spline::Nurbs {
    order: 4,
    knots: NurbsKnots {
        endpoint: true,
        bezier: false,
    },
};

/// How far the rubber band strays from the curve it shows, in pixels.
const BAND_TOLERANCE: f64 = 0.2;

/// How far a rational piece of a curve traced (an exact conic, a NURBS span) strays from it
/// once kept as Béziers, in pixels.
const TRACE_TOLERANCE: f64 = 0.1;

/// How the pen draws, from the `component.viewport.pen.*` and `component.edit-handle.*`
/// tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PenStyle {
    /// The rubber band.
    pub(crate) band: Color,
    /// Its width.
    pub(crate) band_width: f32,
    /// How near the first point a click closes the curve, in logical pixels.
    pub(crate) close_reach: f32,
    /// The side of the points, and of the handles' ends.
    pub(crate) point: f32,
    /// The inside of the points.
    pub(crate) vertex: Color,
    /// Their ring.
    pub(crate) ring: Color,
    /// The handles of a corner, a smooth and a symmetric point.
    pub(crate) handles: [Color; 3],
    /// The lines between the control points of a NURBS curve.
    pub(crate) hull: Color,
    /// How far a curve drawn by hand may stray from the pointer's path, in logical pixels.
    pub(crate) freehand_tolerance: f32,
    /// How near a curve of the drawing Shift aims the pen at it, in logical pixels.
    pub(crate) follow_reach: f32,
    /// The part of a curve traced, and the diamond on the point aimed at.
    pub(crate) trace: Color,
    /// The width of the part traced.
    pub(crate) trace_width: f32,
    /// The side of the diamond.
    pub(crate) diamond: f32,
}

impl PenStyle {
    /// Reads the style from the design's tokens.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            band: design.get(component::VIEWPORT_PEN_BAND),
            band_width: design.get(component::VIEWPORT_PEN_BAND_WIDTH),
            close_reach: design.get(component::VIEWPORT_PEN_CLOSE_REACH),
            point: design.get(component::VIEWPORT_PEN_POINT),
            vertex: design.get(component::EDIT_HANDLE_VERTEX),
            ring: design.get(component::EDIT_HANDLE_VERTEX_RING),
            handles: [
                design.get(component::EDIT_HANDLE_FREE),
                design.get(component::EDIT_HANDLE_ALIGNED),
                design.get(component::EDIT_HANDLE_MIRRORED),
            ],
            hull: design.get(component::EDIT_HANDLE_NURBS_HULL),
            freehand_tolerance: design.get(component::VIEWPORT_FREEHAND_TOLERANCE),
            follow_reach: design.get(component::VIEWPORT_PEN_FOLLOW_REACH),
            trace: design.get(component::VIEWPORT_PEN_TRACE),
            trace_width: design.get(component::VIEWPORT_PEN_TRACE_WIDTH),
            diamond: design.get(component::VIEWPORT_PEN_DIAMOND),
        }
    }

    /// The color of the handles of a point of `kind`.
    const fn handle(&self, kind: HandleKind) -> Color {
        match kind {
            HandleKind::Corner => self.handles[0],
            HandleKind::Smooth => self.handles[1],
            HandleKind::Symmetric => self.handles[2],
        }
    }
}

/// The curve the pen draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Line {
    /// Cubic Béziers, shaped by the handles pulled.
    Bezier,
    /// A cubic NURBS curve, its points the control points.
    Nurbs,
    /// Straight lines.
    Poly,
    /// A Bézier area, closed and filled: the Shape tool's Free.
    Area,
}

impl Line {
    /// The spline of its subpath.
    const fn spline(self) -> Spline {
        match self {
            Self::Bezier | Self::Area => Spline::Bezier,
            Self::Nurbs => NURBS_PATH,
            Self::Poly => Spline::Poly,
        }
    }

    /// The name of the step that draws it.
    const fn label(self) -> &'static str {
        match self {
            Self::Bezier => n_!("Draw Bézier curve"),
            Self::Nurbs => n_!("Draw NURBS path"),
            Self::Poly => n_!("Draw poly line"),
            Self::Area => n_!("Draw free shape"),
        }
    }

    /// Whether a drag from a press pulls the point's handles.
    const fn pulls(self) -> bool {
        matches!(self, Self::Bezier | Self::Area)
    }

    /// Whether Shift traces along the drawing's curves ([`follow`]): a Bézier path keeps
    /// their pieces exactly.
    pub(crate) const fn follows(self) -> bool {
        matches!(self, Self::Bezier | Self::Area)
    }

    /// How it is painted, from the style new objects take: an area as they are, a curve
    /// stroked alone.
    fn style(self, style: DefaultStyle) -> DefaultStyle {
        match self {
            Self::Area => style,
            Self::Bezier | Self::Nurbs | Self::Poly => stroked(style),
        }
    }
}

/// A press pulling the last point's handles, until the button is released.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pull {
    /// Where the press was (local units).
    at: Vec2,
    /// Whether the pointer went past the drag threshold.
    dragged: bool,
    /// The point before, as it was: an asymmetric pull may give it a handle.
    previous: Option<Anchor>,
    /// Where the handle was last pulled to.
    tip: Option<Point>,
}

/// What the rubber band was worked out for: the point it ends on, whether it closes the curve,
/// and the view's pixels per document unit.
type Banded = (Point, bool, f64);

/// A curve being drawn with the pen.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pen {
    /// The tool drawing.
    tool: &'static str,
    /// The tool's action placing points.
    place: &'static ActionDef,
    /// What it draws.
    line: Line,
    /// Whether handles are pulled as OpenOrienteering Mapper pulls them.
    asymmetric: bool,
    /// The path object drawn.
    object: NodeId,
    /// Its location while it is drawn: the first point placed.
    origin: Point,
    /// The points placed, in document units.
    anchors: Vec<Anchor>,
    /// Whether the curve is closed.
    closed: bool,
    /// The press pulling the last point's handles.
    pull: Option<Pull>,
    /// Where the next point would go: the pointer, snapped, while it is over the canvas.
    next: Option<Point>,
    /// Whether a click would close the curve.
    closing: bool,
    /// When and where (local units) the last press was, to tell a double click.
    press: (Duration, Vec2),
    /// What points snap to: the drawing as it was at the first press.
    snapper: Box<Snapper>,
    /// The rubber band, as points from its start (document units), kept from frame to frame.
    band: Vec<Point>,
    /// What the band was worked out for.
    banded: Option<Banded>,
    /// The segments of the band, kept from frame to frame.
    segments: Vec<Segment>,
    /// The curve with the next point, for a NURBS band, kept from frame to frame.
    scratch: Subpath,
    /// The point of a curve of the drawing aimed at, while Shift is held and none is locked.
    aimed: Option<Hit>,
    /// The curve locked onto, and the part of it traced from the last point.
    trace: Option<Trace>,
    /// The part traced, as points from its start (document units), kept from frame to frame.
    traced: Vec<Point>,
}

impl Pen {
    /// Starts drawing a `line` for `tool`, whose `place` action places points, with a press
    /// at `at`, at the time `now`, the magnet inverted when `invert`: the first point, and the
    /// path object holding it, added on the active page as the gesture of the viewport. `None`
    /// when another editor's gesture keeps the document as it is, or the document has no page.
    pub(crate) fn start(
        canvas: &mut CanvasInput<'_>,
        (tool, place): (&'static str, &'static ActionDef),
        line: Line,
        (at, now): (Vec2, Duration),
        asymmetric: bool,
        invert: bool,
    ) -> Option<Self> {
        let mut snapper = Box::new(Snapper::new(canvas.pages, &|_| false));
        // Aimed at a curve with Shift: the first point lies on it, and the pen locks onto it.
        let aimed = canvas.memory.aimed.take().filter(|_| line.follows());
        let trace = aimed.as_ref().and_then(Trace::lock);
        let point = match &aimed {
            Some(hit) => hit.point,
            None => snap(&mut snapper, canvas, (canvas.to_document)(at), invert),
        };
        let style = line.style(canvas.session.context().style);
        let object = add_curve(canvas, line.label(), point, &style, line.spline())?;
        Some(Self {
            tool,
            place,
            line,
            asymmetric,
            object,
            origin: point,
            anchors: vec![Anchor::corner(point)],
            closed: line == Line::Area,
            pull: (line.pulls() && trace.is_none()).then_some(Pull {
                at,
                dragged: false,
                previous: None,
                tip: None,
            }),
            next: None,
            closing: false,
            press: (now, at),
            snapper,
            band: Vec::new(),
            banded: None,
            segments: Vec::new(),
            scratch: Subpath {
                anchors: Vec::new(),
                closed: false,
                spline: line.spline(),
            },
            aimed: None,
            trace,
            traced: Vec::new(),
        })
    }

    /// The id of the tool drawing.
    pub(crate) const fn tool(&self) -> &'static str {
        self.tool
    }

    /// Where the next point would go and whether a click would close the curve, from the
    /// pointer over the canvas.
    fn aim(&mut self, ui: &Ui<'_>, canvas: &CanvasInput<'_>) {
        let modifiers = ui.input().modifiers();
        let (ctrl, shift) = (modifiers.ctrl(), modifiers.shift() && self.line.follows());
        // Released, Shift lets the curve locked onto go.
        if !shift {
            self.trace = None;
        }
        self.aimed = None;
        let (area, blocked) = (canvas.area, canvas.blocked);
        let pointer = ui
            .pointer()
            .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free());
        self.next = pointer.map(|at| self.point_at(canvas, (canvas.to_document)(at), ctrl, shift));
        if pointer.is_none() {
            self.snapper.unmark();
        }
        let first = self
            .anchors
            .first()
            .map(|anchor| (canvas.to_screen)(anchor.position));
        self.closing = !ctrl
            && self.trace.is_none()
            && self.aimed.is_none()
            && self.anchors.len() >= 3
            && pointer
                .zip(first)
                .is_some_and(|(at, first)| (at - first).length() <= canvas.style.pen.close_reach);
    }

    /// Where the next point would go with the pointer at `point`: where the part traced ends
    /// on the curve locked onto; with `shift`, on the curve aimed at; else `point` snapped, the
    /// magnet inverted when `invert`.
    fn point_at(
        &mut self,
        canvas: &CanvasInput<'_>,
        point: Point,
        invert: bool,
        shift: bool,
    ) -> Point {
        if let Some(trace) = &mut self.trace {
            if trace.follow(point) {
                self.banded = None;
            }
            self.snapper.unmark();
            return trace.end();
        }
        if shift {
            let reach = follow::reach(canvas, point);
            self.aimed = follow::aim(canvas.pages, point, reach, Some(self.object));
            if let Some(hit) = &self.aimed {
                self.snapper.unmark();
                return hit.point;
            }
        }
        snap(&mut self.snapper, canvas, point, invert)
    }

    /// Places a point where the pointer aims with Shift, from a press at `at` at the time
    /// `now`: a click while locked onto a curve keeps the part traced, a click on a curve aimed
    /// at places a point on it and locks onto it. `false` when Shift aims at nothing.
    fn place_on_curve(
        &mut self,
        canvas: &mut CanvasInput<'_>,
        (at, now): (Vec2, Duration),
    ) -> bool {
        if let Some(trace) = &mut self.trace {
            if trace.traced() {
                let tolerance = TRACE_TOLERANCE / pixels_per_unit(canvas, trace.end());
                self.segments.clear();
                trace.pieces(&mut self.segments);
                follow::extend(&mut self.anchors, &self.segments, tolerance);
                trace.restart();
            }
        } else if let Some(hit) = self.aimed.take() {
            self.anchors.push(Anchor::corner(hit.point));
            self.trace = Trace::lock(&hit);
        } else {
            return false;
        }
        self.press = (now, at);
        self.update(canvas.session, canvas.editor);
        true
    }

    /// Gives the path object the points placed, within the viewport's gesture.
    fn update(&mut self, session: &mut Session, editor: EditorId) {
        self.banded = None;
        let Some(document) = session.gesture(owner(editor)) else {
            return;
        };
        let shape = Shape::Path(self.path(self.origin));
        if let Err(error) = ops::reshape(document, self.object, shape) {
            koebi_core::warn!("the pen could not change its curve: {error:?}");
        }
    }

    /// The path of the points placed, relative to `origin`.
    fn path(&self, origin: Point) -> Path {
        placed(self.subpath(), origin)
    }

    /// The subpath of the points placed, in document units.
    fn subpath(&self) -> Subpath {
        Subpath {
            anchors: self.anchors.clone(),
            closed: self.closed,
            spline: self.line.spline(),
        }
    }

    /// Pulls the last point's handles toward `tip`, from what they were at the press.
    fn pull_to(&mut self, tip: Point) {
        let Some(pull) = self.pull else {
            return;
        };
        let count = self.anchors.len();
        if let Some(previous) = pull.previous
            && count >= 2
        {
            self.anchors[count - 2] = previous;
        }
        if let Some((last, before)) = self.anchors.split_last_mut() {
            let out = tip - last.position;
            pull_handles(last, before.last_mut(), out, self.asymmetric);
        }
    }

    /// Places a point at `point` from a press at `at`, at the time `now`; a Bézier curve's
    /// press goes on pulling its handles.
    fn place(&mut self, point: Point, (at, now): (Vec2, Duration)) {
        let previous = self.anchors.last().copied();
        self.anchors.push(Anchor::corner(point));
        self.press = (now, at);
        if self.line.pulls() {
            self.pull = Some(Pull {
                at,
                dragged: false,
                previous,
                tip: None,
            });
        }
    }

    /// Takes the last point away; `false` once none is left, the curve taken away with it.
    fn remove(&mut self, session: &mut Session, editor: EditorId) -> bool {
        self.anchors.pop();
        // The part traced started from it: Shift aims again.
        self.trace = None;
        if self.anchors.is_empty() {
            session.cancel(owner(editor));
            return false;
        }
        self.update(session, editor);
        true
    }

    /// Keeps the curve ([`keep`]); a curve of fewer than two points is taken away.
    pub(crate) fn finish(&self, session: &mut Session, editor: EditorId) {
        if self.anchors.len() < 2 {
            session.cancel(owner(editor));
            return;
        }
        keep(session, editor, self.object, self.subpath());
    }

    /// Works the rubber band out again when what it shows changed: from the last point to
    /// where the next one would go, or back to the first while a click would close the curve;
    /// along the curve locked onto, the part traced; for a NURBS curve, the whole curve the
    /// next point would make. `scale` is the view's pixels per document unit.
    fn band(&mut self, scale: f64) {
        let Some(next) = self.next.filter(|_| self.pull.is_none()) else {
            self.band.clear();
            self.traced.clear();
            self.banded = None;
            return;
        };
        let key = (next, self.closing, scale);
        if self.banded == Some(key) {
            return;
        }
        self.banded = Some(key);
        self.band.clear();
        self.traced.clear();
        self.segments.clear();
        let tolerance = BAND_TOLERANCE / scale;
        let (Some(first), Some(last)) = (self.anchors.first(), self.anchors.last()) else {
            return;
        };
        let joint =
            |from: Point, out: Option<Vector>, to: Point, back: Option<Vector>| match (out, back) {
                (None, None) => Segment::line(from, to),
                (out, back) => Segment::cubic(
                    from,
                    from + out.unwrap_or(Vector::ZERO),
                    to + back.unwrap_or(Vector::ZERO),
                    to,
                ),
            };
        match self.line {
            Line::Bezier | Line::Poly | Line::Area => {
                if let Some(trace) = &self.trace {
                    // Along the curve locked onto, apart from the band.
                    trace.pieces(&mut self.segments);
                    self.traced.push(last.position);
                    for piece in &self.segments {
                        piece.flatten(tolerance, &mut self.traced);
                    }
                    self.segments.clear();
                    self.band.push(next);
                } else {
                    let (end, end_in) = if self.closing {
                        (first.position, first.handle_in)
                    } else {
                        (next, None)
                    };
                    let out = last.handle_out.filter(|_| self.line.pulls());
                    self.band.push(last.position);
                    self.segments.push(joint(last.position, out, end, end_in));
                }
                // An area closes: on from the next point back to the first.
                if self.line == Line::Area && !self.closing {
                    let segment = joint(next, None, first.position, first.handle_in);
                    self.segments.push(segment);
                }
            }
            Line::Nurbs => {
                self.scratch.anchors.clear();
                self.scratch.anchors.extend_from_slice(&self.anchors);
                if !self.closing {
                    self.scratch.anchors.push(Anchor::corner(next));
                }
                self.scratch.closed = self.closing;
                self.scratch.segments_into(&mut self.segments);
                if let Some(segment) = self.segments.first() {
                    self.band.push(segment.start());
                }
            }
        }
        for segment in &self.segments {
            segment.flatten(tolerance, &mut self.band);
        }
    }

    /// Draws what guides the drawing over the canvas: the control lines of a NURBS curve, the
    /// rubber band and the part traced, the handles shaping the last segment, the points, the
    /// ring of the first point while a click would close the curve, the diamond on the point of
    /// a curve aimed at, and the snapping marks.
    pub(crate) fn draw(&self, scene: &mut Scene, canvas: &CanvasInput<'_>) {
        let style = canvas.style.pen;
        let to_screen = canvas.to_screen;
        if self.line == Line::Nurbs {
            // On to where the next point would go, or back to the first one.
            let next = self.next.filter(|_| self.pull.is_none()).map(|next| {
                match self.anchors.first().filter(|_| self.closing) {
                    Some(first) => first.position,
                    None => next,
                }
            });
            let hull = self
                .anchors
                .iter()
                .map(|anchor| anchor.position)
                .chain(next);
            polyline(scene, hull.map(to_screen), 1.0, style.hull);
        }
        polyline(
            scene,
            self.band.iter().map(|point| to_screen(*point)),
            style.band_width,
            style.band,
        );
        polyline(
            scene,
            self.traced.iter().map(|point| to_screen(*point)),
            style.trace_width,
            style.trace,
        );
        if self.line.pulls() {
            let count = self.anchors.len();
            for (index, anchor) in self
                .anchors
                .iter()
                .enumerate()
                .skip(count.saturating_sub(2))
            {
                let last = index + 1 == count;
                let handles = [anchor.handle_in.filter(|_| last), anchor.handle_out];
                for handle in handles.into_iter().flatten() {
                    let (from, to) = (
                        to_screen(anchor.position),
                        to_screen(anchor.position + handle),
                    );
                    let color = style.handle(anchor.kind);
                    scene.push_line(&LinePrimitive::new(from, to, 1.0, color));
                    let end = Rect::from_center_size(to, Vec2::splat(style.point * 0.75));
                    scene.push_rect(
                        &RectPrimitive::new(end, color).with_corner_radius(style.point * 0.375),
                    );
                }
            }
        }
        for anchor in &self.anchors {
            let at = Rect::from_center_size(to_screen(anchor.position), Vec2::splat(style.point));
            scene.push_rect(&RectPrimitive::new(at, style.vertex).with_border(1.0, style.ring));
        }
        if self.closing
            && let Some(first) = self.anchors.first()
        {
            ring(scene, to_screen(first.position), &style);
        }
        // Where Shift aims: the point of a curve, or the end of the part traced.
        let aimed = self.aimed.as_ref().map(|hit| hit.point);
        let aimed = aimed.or_else(|| self.trace.as_ref().map(Trace::end));
        if let Some(point) = aimed {
            follow::diamond(scene, to_screen(point), &style);
        }
        self.snapper.draw(scene, canvas.style.snap, to_screen);
    }
}

/// Keeps `pen` going this frame, its tool's pointer `cursor` over the canvas; `None` once the
/// curve was kept or taken away. `started` tells the frame of the press that started it, whose
/// press placed the first point.
pub(crate) fn going(
    ui: &mut Ui<'_>,
    canvas: &mut CanvasInput<'_>,
    mut pen: Box<Pen>,
    cursor: CursorShape,
    started: bool,
) -> Option<Drag> {
    // The gesture ended elsewhere (another document was opened): nothing is left to draw.
    canvas.session.gesture(owner(canvas.editor))?;
    let down = ui.input().is_button_down(PointerButton::Primary);
    if !down {
        // The release places the point, its handles as they were pulled.
        pen.pull = None;
    }
    if pen.pull.is_none() {
        // Its keys, over the canvas, until the curve ends.
        ui.zone_with_cursor(canvas.area, PEN, cursor, |_| ());
        pen.aim(ui, canvas);
        if !started && !between(ui, canvas, &mut pen) {
            return None;
        }
    }
    if pen.pull.is_some() && down {
        return pulling(ui, canvas, pen);
    }
    pen.pull = None;
    let scale = pen
        .anchors
        .last()
        .map_or(1.0, |last| pixels_per_unit(canvas, last.position));
    pen.band(scale);
    Some(Drag::Pen(pen))
}

/// Between clicks: the pen's keys, and a press placing the next point (on a curve, with
/// Shift), closing the curve or ending it with a double click. `false` once the curve was kept
/// or taken away.
fn between(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, pen: &mut Pen) -> bool {
    let (session, editor) = (&mut *canvas.session, canvas.editor);
    if ui.triggered(&CANCEL) {
        ui.consume(&CANCEL);
        session.cancel(owner(editor));
        return false;
    }
    if ui.triggered(&FINISH) {
        ui.consume(&FINISH);
        pen.finish(session, editor);
        return false;
    }
    if ui.triggered(&REMOVE_POINT) {
        ui.consume(&REMOVE_POINT);
        if !pen.remove(session, editor) {
            return false;
        }
    }
    let (area, blocked) = (canvas.area, canvas.blocked);
    let Some(at) = ui
        .press_position()
        .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free())
        .filter(|_| ui.triggered(pen.place))
    else {
        return true;
    };
    let now = ui.input().time();
    let input = &ui.styles().input;
    let double = now.saturating_sub(pen.press.0) <= input.double_click
        && (at - pen.press.1).length() <= input.drag_threshold;
    if double || pen.closing {
        let closing = pen.closing && !double;
        if closing && !pen.closed {
            pen.closed = true;
            pen.update(canvas.session, editor);
        }
        pen.finish(canvas.session, editor);
        return false;
    }
    // With Shift, on the curve aimed at or locked onto.
    if pen.place_on_curve(canvas, (at, now)) {
        return true;
    }
    let ctrl = ui.input().modifiers().ctrl();
    let point = snap(&mut pen.snapper, canvas, (canvas.to_document)(at), ctrl);
    pen.place(point, (at, now));
    pen.update(canvas.session, editor);
    true
}

/// While the button that placed the last point is down: its handles follow the pointer, the
/// operation's keys applying.
fn pulling(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, mut pen: Box<Pen>) -> Option<Drag> {
    match ui.operation() {
        Some(OperationEnd::Cancelled) => {
            canvas.session.cancel(owner(canvas.editor));
            return None;
        }
        Some(OperationEnd::Confirmed) => {
            pen.finish(canvas.session, canvas.editor);
            return None;
        }
        None => {}
    }
    ui.hold_pointer();
    if let Some(mut pull) = pen.pull {
        let pointer = ui.pointer().unwrap_or(pull.at);
        pull.dragged |= (pointer - pull.at).length() > ui.styles().input.drag_threshold;
        let tip = (canvas.to_document)(pointer);
        // A handle held still changes nothing.
        if pull.dragged && pull.tip != Some(tip) {
            pull.tip = Some(tip);
            pen.pull = Some(pull);
            pen.pull_to(tip);
            pen.update(canvas.session, canvas.editor);
        }
        pen.pull = Some(pull);
    }
    Some(Drag::Pen(pen))
}

/// `point` snapped by `snapper` as the session says, the magnet inverted when `invert`.
fn snap(snapper: &mut Snapper, canvas: &CanvasInput<'_>, point: Point, invert: bool) -> Point {
    let settings = canvas.session.context().snapping;
    if settings.enabled == invert {
        snapper.unmark();
        point
    } else {
        snapper.snap_point(&settings, point, canvas.snap, false)
    }
}

/// Gives `anchor` the outgoing handle `out` and the incoming one: opposite and as long; or,
/// when `asymmetric`, as OpenOrienteering Mapper pulls them: on the same line, a third of the
/// way back to `previous`, which takes a handle a third of the way toward `anchor` if it had
/// none. A handle of no length leaves `anchor` a corner without handles.
pub(crate) fn pull_handles(
    anchor: &mut Anchor,
    previous: Option<&mut Anchor>,
    out: Vector,
    asymmetric: bool,
) {
    let Some(direction) = out.normalized() else {
        *anchor = Anchor::corner(anchor.position);
        return;
    };
    let chord = previous
        .as_ref()
        .map(|previous| previous.position - anchor.position)
        .filter(|chord| chord.length() > f64::EPSILON);
    match (asymmetric, previous, chord) {
        (true, Some(previous), Some(chord)) => {
            anchor.handle_out = Some(out);
            anchor.handle_in = Some(-direction * (chord.length() / 3.0));
            anchor.kind = HandleKind::Smooth;
            if previous.handle_out.is_none() {
                previous.handle_out = Some(-chord / 3.0);
            }
        }
        _ => *anchor = Anchor::symmetric(anchor.position, out),
    }
}

/// How many pixels of the view a document unit at `point` takes.
pub(crate) fn pixels_per_unit(canvas: &CanvasInput<'_>, point: Point) -> f64 {
    let from = (canvas.to_screen)(point);
    let to = (canvas.to_screen)(point + Vector::new(1.0, 0.0));
    f64::from((to - from).length()).max(f64::MIN_POSITIVE)
}

/// Draws the ring around the first point of a curve, at `at` on screen, while a click or a
/// release would close it.
pub(crate) fn ring(scene: &mut Scene, at: Vec2, style: &PenStyle) {
    let ring = Rect::from_center_size(at, Vec2::splat(style.point * 2.5));
    scene.push_rect(
        &RectPrimitive::new(ring, Color::TRANSPARENT)
            .with_corner_radius(style.point * 1.25)
            .with_border(2.0, style.band),
    );
}

/// The path of `subpath` (document units) relative to `origin`.
pub(crate) fn placed(mut subpath: Subpath, origin: Point) -> Path {
    for anchor in &mut subpath.anchors {
        anchor.position = Point::ORIGIN + (anchor.position - origin);
    }
    Path {
        subpaths: vec![subpath],
    }
}

/// Starts a curve as the gesture of the viewport, for the step `label`: a path object of one
/// point at `point`, drawn as `spline` says, in `style`, on the active page; its location is
/// `point`. `None` when another editor's gesture keeps the document as it is, or the document
/// has no page.
pub(crate) fn add_curve(
    canvas: &mut CanvasInput<'_>,
    label: &'static str,
    point: Point,
    style: &DefaultStyle,
    spline: Spline,
) -> Option<NodeId> {
    let editor = owner(canvas.editor);
    canvas.session.begin(editor, label).ok()?;
    let Some(document) = canvas.session.gesture(editor) else {
        canvas.session.cancel(editor);
        return None;
    };
    let first = Subpath {
        anchors: vec![Anchor::corner(point)],
        closed: false,
        spline,
    };
    let added = ops::active_page(document)
        .and_then(|page| ops::page_stack(document, page))
        .ok_or(OpError::Customized("the document has no page"))
        .and_then(|stack| {
            let shape = Shape::Path(placed(first, point));
            ops::add_styled_shape(document, stack, shape, style)
        })
        .and_then(|object| {
            ops::set_location(document, object, point - Point::ORIGIN).map(|()| object)
        });
    match added {
        Ok(object) => Some(object),
        Err(error) => {
            koebi_core::warn!("could not start a curve: {error:?}");
            canvas.session.cancel(editor);
            None
        }
    }
}

/// Keeps the curve `object`, drawn as `subpath` (document units), and ends the viewport's
/// gesture: the curve's origin moves to the middle of its bounds, and it is selected alone and
/// active, as one step with its drawing.
pub(crate) fn keep(session: &mut Session, editor: EditorId, object: NodeId, subpath: Subpath) {
    let gesture = owner(editor);
    let Some(document) = session.gesture(gesture) else {
        return;
    };
    let mut path = Path {
        subpaths: vec![subpath],
    };
    let middle = path.contours().bounds().center();
    for anchor in path
        .subpaths
        .iter_mut()
        .flat_map(|subpath| &mut subpath.anchors)
    {
        anchor.position = Point::ORIGIN + (anchor.position - middle);
    }
    let rebased = ops::reshape(document, object, Shape::Path(path))
        .and_then(|()| ops::set_location(document, object, middle - Point::ORIGIN));
    if let Err(error) = rebased {
        koebi_core::warn!("could not center the curve drawn: {error:?}");
    }
    let mut selection = session.selection().clone();
    selection.clear();
    selection.select(object);
    if session.select(gesture, selection).is_err() {
        koebi_core::debug!("the curve drawn waits for another editor's change");
    }
    session.commit(gesture);
}

/// Strokes the line through `points`, `width` wide, in `color`: two segments a primitive.
fn polyline(scene: &mut Scene, mut points: impl Iterator<Item = Vec2>, width: f32, color: Color) {
    let Some(mut from) = points.next() else {
        return;
    };
    while let Some(to) = points.next() {
        let mut line = LinePrimitive::new(from, to, width, color);
        from = to;
        if let Some(next) = points.next() {
            line = line.then(next);
            from = next;
        }
        scene.push_line(&line);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn corner(x: f64, y: f64) -> Anchor {
        Anchor::corner(Point::new(x, y))
    }

    #[test]
    fn a_pull_gives_symmetric_handles_or_mappers() {
        // Symmetric: the handle behind is the one pulled, reversed.
        let mut previous = corner(0.0, 0.0);
        let mut anchor = corner(9.0, 0.0);
        pull_handles(
            &mut anchor,
            Some(&mut previous),
            Vector::new(0.0, 4.0),
            false,
        );
        assert_eq!(
            anchor,
            Anchor::symmetric(Point::new(9.0, 0.0), Vector::new(0.0, 4.0))
        );
        assert_eq!(previous, corner(0.0, 0.0));
        // Mapper's: on the same line, a third of the way back; the previous point takes a
        // handle a third of the way toward the new one.
        let mut anchor = corner(9.0, 0.0);
        pull_handles(
            &mut anchor,
            Some(&mut previous),
            Vector::new(0.0, 4.0),
            true,
        );
        assert_eq!(anchor.handle_out, Some(Vector::new(0.0, 4.0)));
        assert_eq!(anchor.handle_in, Some(Vector::new(0.0, -3.0)));
        assert_eq!(anchor.kind, HandleKind::Smooth);
        assert_eq!(previous.handle_out, Some(Vector::new(3.0, 0.0)));
        // A previous handle stays as it is; without a previous point, the handles are
        // symmetric; a pull back to the point leaves a corner.
        let mut anchor = corner(9.0, 0.0);
        previous.handle_out = Some(Vector::new(1.0, 1.0));
        pull_handles(
            &mut anchor,
            Some(&mut previous),
            Vector::new(2.0, 0.0),
            true,
        );
        assert_eq!(previous.handle_out, Some(Vector::new(1.0, 1.0)));
        let mut alone = corner(1.0, 1.0);
        pull_handles(&mut alone, None, Vector::new(2.0, 0.0), true);
        assert_eq!(alone.kind, HandleKind::Symmetric);
        pull_handles(&mut alone, None, Vector::ZERO, false);
        assert_eq!(alone, corner(1.0, 1.0));
    }

    #[test]
    fn each_line_draws_its_spline() {
        assert_eq!(Line::Bezier.spline(), Spline::Bezier);
        assert_eq!(Line::Poly.spline(), Spline::Poly);
        assert_eq!(Line::Area.spline(), Spline::Bezier);
        assert!(Line::Bezier.pulls() && Line::Area.pulls());
        assert!(!Line::Nurbs.pulls() && !Line::Poly.pulls());
        // An area is filled as new objects are; curves are stroked alone.
        let style = DefaultStyle {
            fill: Some(koebi_core::LinearRgba::new(1.0, 0.0, 0.0, 1.0)),
            stroke: None,
        };
        assert_eq!(Line::Area.style(style), style);
        assert_eq!(Line::Poly.style(style), stroked(style));
        assert!(matches!(
            Line::Nurbs.spline(),
            Spline::Nurbs {
                order: 4,
                knots: NurbsKnots { endpoint: true, .. }
            }
        ));
        let subpath = Subpath {
            anchors: vec![corner(0.0, 0.0), corner(1.0, 2.0)],
            closed: true,
            spline: Spline::Poly,
        };
        let drawn = placed(subpath, Point::new(1.0, 2.0));
        assert_eq!(drawn.subpaths.len(), 1);
        assert!(drawn.subpaths[0].closed);
        assert_eq!(
            drawn.subpaths[0].anchors,
            [corner(-1.0, -2.0), corner(0.0, 0.0)]
        );
    }

    #[test]
    fn a_polyline_joins_two_segments_a_primitive() {
        let mut scene = Scene::new();
        let points = (0..5_u8).map(|i| Vec2::new(f32::from(i), 0.0));
        polyline(&mut scene, points, 1.0, Color::WHITE);
        // Four segments: two primitives.
        assert_eq!(scene.line_count(), 2);
        let mut scene = Scene::new();
        polyline(
            &mut scene,
            [Vec2::ZERO, Vec2::new(1.0, 1.0)].into_iter(),
            1.0,
            Color::WHITE,
        );
        assert_eq!(scene.line_count(), 1);
        let mut scene = Scene::new();
        polyline(&mut scene, [Vec2::ZERO].into_iter(), 1.0, Color::WHITE);
        assert_eq!(scene.line_count(), 0);
    }
}
