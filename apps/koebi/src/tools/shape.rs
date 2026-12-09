//! The Shape tool (B): drags draw rectangles, ellipses and triangles, and the pen draws free
//! shapes: its four variants, as Carto's shape tools did.
//!
//! - **A drag** draws the shape across the box from the press to the pointer: a path object on
//!   the active page, in the style new objects take ([`DefaultStyle`]), selected and active once
//!   the button is released. A rectangle or an ellipse stays a node of its kind, its size in
//!   its properties; a triangle is a path of three corners, its tip in the middle of the top.
//! - **Shift** makes the box a square, **Alt** draws it from the press as its center, both
//!   for as long as they are held.
//! - **Snapping:** the press and the pointer snap as the session says, the magnet inverted by
//!   Ctrl: onto the corners, middles and edges of what the canvas draws, the grid's dots, or
//!   increments of the world.
//! - **A click** adds the shape at its preset size ([`PRESET`]), from the point to the right
//!   and down, around it with Alt.
//! - **Escape**, Delete or the right button take the shape away; Enter or the release keep
//!   it. The whole drawing is one undo step (*Add rectangle*...).
//! - **Free** draws an area point by point with the pen ([`super::pen`]): a Bézier path, closed
//!   from its second point on, filled and stroked as new objects are. Its handles are pulled
//!   as the Curve tool's option *Asymmetric Handles* says.
//! - **Variants:** the palette's button shows the variant in use and lists the others on a
//!   right click; the pointer over the canvas shows it beside a crosshair.
//!
//! The Curve tool draws its circles the same way ([`Drawing`]): a Bézier circle or an exact
//! NURBS circle across the box, stroked and not filled.
//!
//! [`DefaultStyle`]: koebi_doc::session::DefaultStyle

use koebi_core::Vec2;
use koebi_core::input::{CursorShape, DrawGlyph, Key, MouseButton};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::DefaultStyle;
use koebi_doc::{Mode, NodeId, Session};
use koebi_geom::{Anchor, Path, Point, Spline, Subpath, Vector};
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, ModifierRule, Shortcut,
};
use koebi_ui::{IconId, OperationEnd, PointerButton, Ui};

use super::follow;
use super::host::Host;
use super::pen::{self, Line, Pen};
use super::{
    CanvasInput, Drag, Tool, ToolOption, Variant, curve, option, owner, stroked, variant_of,
};
use crate::editors::viewport::OBJECT_MODE;
use crate::snap::Snapper;

/// The Shape tool's canvas: its keys apply while it is the tool.
pub(crate) const SHAPE_CONTEXT: Context = Context::new("tool.shape");

/// The side of a shape a click adds: 160 pixels at 96 per inch, in millimeters.
pub(crate) const PRESET: f64 = 160.0 * 25.4 / 96.0;

/// Makes Shape the tool in use.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.shape",
    label: n_!("Shape Tool"),
    description: n_!(
        "Drags draw rectangles, ellipses or triangles, and clicks the points of free shapes: \
        the Shape tool."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::B)],
    repeats: false,
    when: None,
    hint: None,
};

/// Draws the shape from the press; a click adds it at its preset size, or places a point of a
/// free shape.
pub(crate) static DRAW: ActionDef = ActionDef {
    id: "tool.shape.draw",
    label: n_!("Draw Shape"),
    description: n_!(
        "Draws the shape across the box from the press to the pointer: Shift makes it a square, \
        Alt draws it from its center. A click adds it at its preset size, or places a point of \
        a free shape."
    ),
    context: SHAPE_CONTEXT,
    // Shift, Alt and Ctrl change the drawing: they may be held from the press on.
    defaults: &[
        Shortcut::button(MouseButton::Left, ButtonTrigger::Press).modifiers(ModifierRule::ANY)
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// The Shape tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Shape Tool"),
    actions: &[&CHOOSE, &DRAW],
};

/// What a drag across a box draws: the Shape tool's variants in palette order, then the Curve
/// tool's circles.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A rectangle node.
    Rectangle,
    /// An ellipse node.
    Ellipse,
    /// A path of three corners.
    Triangle,
    /// A path of four Bézier quarters, stroked.
    BezierCircle,
    /// An exact NURBS circle, stroked.
    NurbsCircle,
}

impl Kind {
    /// The Shape tool's kinds, in the order of [`VARIANTS`].
    const ALL: [Self; 3] = [Self::Rectangle, Self::Ellipse, Self::Triangle];

    /// The name of the step that adds it.
    const fn label(self) -> &'static str {
        match self {
            Self::Rectangle => n_!("Add rectangle"),
            Self::Ellipse => n_!("Add ellipse"),
            Self::Triangle => n_!("Add triangle"),
            Self::BezierCircle => n_!("Add Bézier circle"),
            Self::NurbsCircle => n_!("Add NURBS circle"),
        }
    }

    /// The glyph beside the crosshair of the pointer drawing it.
    pub(crate) const fn glyph(self) -> DrawGlyph {
        match self {
            Self::Rectangle => DrawGlyph::Rectangle,
            Self::Ellipse | Self::BezierCircle | Self::NurbsCircle => DrawGlyph::Ellipse,
            Self::Triangle => DrawGlyph::Triangle,
        }
    }

    /// How it is painted, from the style new objects take: circles are curves, stroked alone.
    fn style(self, style: DefaultStyle) -> DefaultStyle {
        match self {
            Self::Rectangle | Self::Ellipse | Self::Triangle => style,
            Self::BezierCircle | Self::NurbsCircle => stroked(style),
        }
    }

    /// The kind of the session's variant of the tool; `None` for a free shape, drawn with the
    /// pen.
    fn of(session: &Session) -> Option<Self> {
        let chosen = variant_of(&SHAPE_TOOL, session);
        let index = VARIANTS
            .iter()
            .position(|variant| Some(variant) == chosen)
            .unwrap_or(0);
        Self::ALL.get(index).copied()
    }

    /// The shape of this kind filling a box of `size` centered at `center`, as a path in
    /// document units; `None` for a shape that is no path.
    fn drawn(self, center: Point, size: Vector) -> Option<Path> {
        let Shape::Path(mut path) = self.shape(size) else {
            return None;
        };
        for anchor in path
            .subpaths
            .iter_mut()
            .flat_map(|subpath| &mut subpath.anchors)
        {
            anchor.position += center - Point::ORIGIN;
        }
        Some(path)
    }

    /// The shape of this kind filling a box of `size`, centered on its origin.
    fn shape(self, size: Vector) -> Shape {
        match self {
            Self::Rectangle => Shape::Rectangle(size),
            Self::Ellipse => Shape::Ellipse(size * 0.5),
            Self::Triangle => Shape::Path(triangle(size)),
            Self::BezierCircle => Shape::Path(Path::ellipse(Point::ORIGIN, size * 0.5)),
            Self::NurbsCircle => Shape::Path(Path::exact_ellipse(Point::ORIGIN, size * 0.5)),
        }
    }
}

/// The Shape tool's variants: its kinds, then free shapes.
static VARIANTS: [Variant; 4] = [
    Variant {
        id: "rectangle",
        name: n_!("Rectangle"),
        icon: koebi_icons::shapes::RECTANGLE,
    },
    Variant {
        id: "ellipse",
        name: n_!("Ellipse"),
        icon: koebi_icons::shapes::ELLIPSE,
    },
    Variant {
        id: "triangle",
        name: n_!("Triangle"),
        icon: koebi_icons::shapes::TRIANGLE,
    },
    Variant {
        id: "free",
        name: n_!("Free"),
        icon: koebi_icons::shapes::FREE,
    },
];

/// The variant drawing free shapes, as the Add menu chooses it.
pub(crate) const FREE: usize = 3;

/// The Shape tool.
#[derive(Debug)]
pub(crate) struct ShapeTool;

/// The Shape tool, as the registry lists it.
pub(crate) static SHAPE_TOOL: ShapeTool = ShapeTool;

impl Tool for ShapeTool {
    fn id(&self) -> &'static str {
        "shape"
    }

    fn name(&self) -> &'static str {
        n_!("Shape")
    }

    fn icon(&self) -> IconId {
        koebi_icons::shapes::RECTANGLE
    }

    fn action(&self) -> &'static ActionDef {
        &CHOOSE
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Object]
    }

    fn context(&self) -> Context {
        SHAPE_CONTEXT
    }

    fn group(&self) -> u8 {
        1
    }

    fn variants(&self) -> &'static [Variant] {
        &VARIANTS
    }

    fn options(&self) -> &'static [ToolOption] {
        &curve::OPTIONS
    }

    fn cursor(&self, session: &Session) -> Option<CursorShape> {
        Some(CursorShape::Draw(
            Kind::of(session).map_or(DrawGlyph::Curve, Kind::glyph),
        ))
    }

    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) {
        // A drawing in progress takes the canvas's input until it ends.
        match canvas.memory.drag.take() {
            Some(Drag::Pen(pen)) => {
                let cursor = self
                    .cursor(canvas.session)
                    .unwrap_or(CursorShape::Crosshair);
                canvas.memory.drag = pen::going(ui, canvas, pen, cursor, false);
                return;
            }
            Some(drag) => {
                canvas.memory.drag = dragged(ui, canvas, drag);
                return;
            }
            None => {}
        }
        // Shift aims the free shape's pen at the drawing's curves from its first point on.
        canvas.memory.aimed = match Kind::of(canvas.session) {
            Some(_) => None,
            None => follow::aimed(ui, canvas, None),
        };
        let (area, blocked) = (canvas.area, canvas.blocked);
        let Some(at) = ui
            .press_position()
            .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free())
            .filter(|_| ui.triggered(&DRAW))
        else {
            return;
        };
        let invert = ui.input().modifiers().ctrl();
        canvas.memory.drag = if let Some(kind) = Kind::of(canvas.session) {
            let drawing = Drawing::new(canvas, at, invert, kind);
            dragged(ui, canvas, Drag::Shape(Box::new(drawing)))
        } else {
            let cursor = CursorShape::Draw(DrawGlyph::Curve);
            let asymmetric = option(canvas.session, &curve::ASYMMETRIC);
            let press = (at, ui.input().time(), None);
            Pen::start(
                canvas,
                (self.id(), &DRAW),
                Line::Area,
                press,
                asymmetric,
                invert,
            )
            .and_then(|pen| pen::going(ui, canvas, Box::new(pen), cursor, true))
        };
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        match &canvas.memory.drag {
            Some(Drag::Shape(drawing)) => drawing.draw(ui, canvas),
            Some(Drag::Pen(pen)) => pen.draw(ui.scene(), canvas),
            Some(_) => {}
            None => {
                if let Some(hit) = &canvas.memory.aimed {
                    let at = (canvas.to_screen)(hit.point);
                    follow::diamond(ui.scene(), at, &canvas.style.pen);
                }
            }
        }
    }
}

/// A shape being drawn, from the press until the button is released.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Drawing {
    /// What it draws.
    kind: Kind,
    /// Where the press was (local units).
    at: Vec2,
    /// Where the press was in the document, snapped.
    from: Point,
    /// Whether the pointer went past the drag threshold: a drag, not a click.
    dragged: bool,
    /// The object drawn, once the box has an area.
    object: Option<NodeId>,
    /// In Edit mode, where the shape goes instead: the path edited, once the box has an area.
    host: Option<Host>,
    /// The box the object was last given: its center and size.
    shown: Option<(Point, Vector)>,
    /// What the press and the pointer snap to: the drawing as it was at the press.
    snapper: Box<Snapper>,
}

impl Drawing {
    /// A drawing of `kind` from a press at `at`, the magnet inverted when `invert`.
    pub(crate) fn new(canvas: &CanvasInput<'_>, at: Vec2, invert: bool, kind: Kind) -> Self {
        let mut drawing = Self {
            kind,
            at,
            from: Point::ORIGIN,
            dragged: false,
            object: None,
            host: None,
            shown: None,
            snapper: Box::new(Snapper::new(canvas.pages, &|_| false)),
        };
        drawing.from = drawing.snap(canvas, (canvas.to_document)(at), invert);
        drawing
    }

    /// Draws its snapping marks over the canvas.
    pub(crate) fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        let to_screen = |point| (canvas.to_screen)(point);
        self.snapper.draw(ui.scene(), canvas.style.snap, &to_screen);
    }

    /// `point` snapped as the session says, the magnet inverted when `invert`.
    fn snap(&mut self, canvas: &CanvasInput<'_>, point: Point, invert: bool) -> Point {
        let settings = canvas.session.context().snapping;
        if settings.enabled == invert {
            self.snapper.unmark();
            point
        } else {
            self.snapper
                .snap_point(&settings, point, canvas.snap, false)
        }
    }

    /// Gives the object the box of `center` and `size`, adding it on the active page as a
    /// gesture of the viewport once the box has an area.
    fn update(&mut self, canvas: &mut CanvasInput<'_>, center: Point, size: Vector) {
        if self.shown == Some((center, size)) {
            return;
        }
        if canvas.session.mode() == Mode::Edit {
            self.update_edited(canvas, center, size);
            return;
        }
        let editor = owner(canvas.editor);
        let result = match self.object {
            Some(object) => match canvas.session.gesture(editor) {
                Some(document) => ops::reshape(document, object, self.kind.shape(size))
                    .and_then(|()| ops::set_location(document, object, center - Point::ORIGIN)),
                // The gesture ended elsewhere (the document was replaced): nothing to draw.
                None => return,
            },
            None if size.x > 0.0 && size.y > 0.0 => self.add(canvas, center, size),
            None => return,
        };
        match result {
            Ok(()) => self.shown = Some((center, size)),
            Err(error) => koebi_core::warn!("the Shape tool could not draw: {error:?}"),
        }
    }

    /// [`Self::update`] in Edit mode: the shape, a path, goes into the path edited
    /// ([`Host`]).
    fn update_edited(&mut self, canvas: &mut CanvasInput<'_>, center: Point, size: Vector) {
        let Some(drawn) = self.kind.drawn(center, size) else {
            return;
        };
        if self.host.is_none() && size.x > 0.0 && size.y > 0.0 {
            let style = self.kind.style(canvas.session.context().style);
            let spline = drawn
                .subpaths
                .first()
                .map_or(Spline::Bezier, |subpath| subpath.spline);
            let begun = Host::begin(canvas, self.kind.label(), (center, None), &style, spline);
            self.host = begun.map(|(host, _)| host);
        }
        if let Some(host) = &self.host {
            host.show(canvas.session, canvas.editor, &drawn);
            self.shown = Some((center, size));
        }
    }

    /// Adds the object, as the gesture this drawing starts.
    fn add(
        &mut self,
        canvas: &mut CanvasInput<'_>,
        center: Point,
        size: Vector,
    ) -> Result<(), OpError> {
        let editor = owner(canvas.editor);
        let style = self.kind.style(canvas.session.context().style);
        if canvas.session.begin(editor, self.kind.label()).is_err() {
            // Another editor's gesture keeps the document as it is.
            return Ok(());
        }
        let Some(document) = canvas.session.gesture(editor) else {
            return Ok(());
        };
        let added = ops::active_page(document)
            .and_then(|page| ops::page_stack(document, page))
            .ok_or(OpError::Customized("the document has no page"))
            .and_then(|stack| ops::add_styled_shape(document, stack, self.kind.shape(size), &style))
            .and_then(|object| {
                ops::set_location(document, object, center - Point::ORIGIN).map(|()| object)
            });
        match added {
            Ok(object) => {
                self.object = Some(object);
                Ok(())
            }
            Err(error) => {
                canvas.session.cancel(editor);
                Err(error)
            }
        }
    }

    /// Keeps the shape drawn: the preset one after a click, selected alone and active, as one
    /// step with its drawing.
    fn finish(mut self, canvas: &mut CanvasInput<'_>, centered: bool) {
        if !self.dragged {
            let (center, size) = preset(self.from, centered);
            self.update(canvas, center, size);
        }
        // A box brought back to a line or a point draws nothing.
        if self
            .shown
            .is_some_and(|(_, size)| size.x <= 0.0 || size.y <= 0.0)
        {
            self.cancel(canvas);
            return;
        }
        if let Some(host) = &self.host {
            let drawn = self
                .shown
                .and_then(|(center, size)| self.kind.drawn(center, size));
            if let Some(drawn) = drawn {
                host.keep(canvas.session, canvas.editor, &drawn);
            }
            return;
        }
        let Some(object) = self.object else {
            return;
        };
        let editor = owner(canvas.editor);
        let mut selection = canvas.session.selection().clone();
        selection.clear();
        selection.select(object);
        if canvas.session.select(editor, selection).is_err() {
            koebi_core::debug!("the shape drawn waits for another editor's change");
        }
        canvas.session.commit(editor);
    }

    /// Takes the shape away.
    fn cancel(self, canvas: &mut CanvasInput<'_>) {
        if self.object.is_some() || self.host.is_some() {
            canvas.session.cancel(owner(canvas.editor));
        }
    }
}

/// Keeps `drag` going this frame; `None` once it ended.
pub(crate) fn dragged(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, drag: Drag) -> Option<Drag> {
    // Another tool's drags end when it is no longer the tool.
    let Drag::Shape(mut drawing) = drag else {
        return None;
    };
    let modifiers = ui.input().modifiers();
    // The release keeps it, without asking for the operation's keys: they would hold the
    // keyboard in the next frame.
    if !ui.input().is_button_down(PointerButton::Primary) {
        drawing.finish(canvas, modifiers.alt());
        return None;
    }
    match ui.operation() {
        Some(OperationEnd::Cancelled) => {
            drawing.cancel(canvas);
            return None;
        }
        Some(OperationEnd::Confirmed) => {
            drawing.finish(canvas, modifiers.alt());
            return None;
        }
        None => {}
    }
    ui.hold_pointer();
    let pointer = ui.pointer().unwrap_or(drawing.at);
    drawing.dragged |= (pointer - drawing.at).length() > ui.styles().input.drag_threshold;
    if drawing.dragged {
        let to = drawing.snap(canvas, (canvas.to_document)(pointer), modifiers.ctrl());
        let (center, size) = frame(drawing.from, to, modifiers.shift(), modifiers.alt());
        drawing.update(canvas, center, size);
    }
    Some(Drag::Shape(drawing))
}

/// The box a drag from `from` to `to` draws: its center and size. `square` makes it a square
/// as large as the drag's longer side, toward the pointer; `centered` puts its center at
/// `from`.
fn frame(from: Point, to: Point, square: bool, centered: bool) -> (Point, Vector) {
    let mut half = (to - from) * if centered { 1.0 } else { 0.5 };
    if square {
        let side = half.x.abs().max(half.y.abs());
        half = Vector::new(side.copysign(half.x), side.copysign(half.y));
    }
    let center = if centered { from } else { from + half };
    (center, Vector::new(half.x.abs() * 2.0, half.y.abs() * 2.0))
}

/// The box a click at `from` adds: [`PRESET`] wide and high, to the right and down from it, or
/// around it when `centered`.
fn preset(from: Point, centered: bool) -> (Point, Vector) {
    let size = Vector::new(PRESET, PRESET);
    let center = if centered { from } else { from + size * 0.5 };
    (center, size)
}

/// A triangle filling a box of `size` centered on the origin: its tip in the middle of the
/// top side, its base the bottom side.
pub(crate) fn triangle(size: Vector) -> Path {
    let half = size * 0.5;
    Path {
        subpaths: vec![Subpath {
            anchors: vec![
                Anchor::corner(Point::new(0.0, -half.y)),
                Anchor::corner(Point::new(half.x, half.y)),
                Anchor::corner(Point::new(-half.x, half.y)),
            ],
            closed: true,
            spline: Spline::Poly,
        }],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tools::choose_variant;

    #[test]
    fn the_variants_draw_their_kind_or_a_free_shape_with_the_pen() {
        let (document, _) = ops::new_document().unwrap();
        let mut session = Session::new(document);
        let kinds: Vec<Option<Kind>> = (0..VARIANTS.len())
            .map(|index| {
                choose_variant(&mut session, &SHAPE_TOOL, index);
                Kind::of(&session)
            })
            .collect();
        assert_eq!(
            kinds,
            [
                Some(Kind::Rectangle),
                Some(Kind::Ellipse),
                Some(Kind::Triangle),
                None
            ]
        );
        assert_eq!(VARIANTS[FREE].id, "free");
        // A free shape is drawn as a curve is, with the Curve tool's option.
        assert_eq!(
            SHAPE_TOOL.cursor(&session),
            Some(CursorShape::Draw(DrawGlyph::Curve))
        );
        assert_eq!(SHAPE_TOOL.options(), [curve::ASYMMETRIC]);
    }

    #[test]
    fn a_drag_frames_its_box_square_with_shift_and_centered_with_alt() {
        let from = Point::new(10.0, 20.0);
        let to = Point::new(16.0, 18.0);
        // From the press to the pointer, whichever way it goes.
        assert_eq!(
            frame(from, to, false, false),
            (Point::new(13.0, 19.0), Vector::new(6.0, 2.0))
        );
        // Square: the longer side, toward the pointer.
        assert_eq!(
            frame(from, to, true, false),
            (Point::new(13.0, 17.0), Vector::new(6.0, 6.0))
        );
        // Centered on the press: twice as large.
        assert_eq!(frame(from, to, false, true), (from, Vector::new(12.0, 4.0)));
        assert_eq!(frame(from, to, true, true), (from, Vector::new(12.0, 12.0)));
        assert_eq!(
            frame(from, from, true, false),
            (from, Vector::new(0.0, 0.0))
        );
    }

    #[test]
    fn a_click_adds_the_preset_from_the_point_or_around_it() {
        let at = Point::new(5.0, 5.0);
        let (center, size) = preset(at, false);
        assert_eq!(size, Vector::new(PRESET, PRESET));
        assert_eq!(center - at, size * 0.5);
        assert_eq!(preset(at, true), (at, size));
        assert!((PRESET - 42.333_333).abs() < 1e-6);
    }

    #[test]
    fn a_triangle_fills_its_box_its_tip_at_the_top() {
        let path = triangle(Vector::new(4.0, 2.0));
        let corners: Vec<Point> = path.subpaths[0]
            .anchors
            .iter()
            .map(|anchor| anchor.position)
            .collect();
        assert_eq!(
            corners,
            [
                Point::new(0.0, -1.0),
                Point::new(2.0, 1.0),
                Point::new(-2.0, 1.0)
            ]
        );
        assert!(path.subpaths[0].closed);
        // Each kind of shape fills the box it is given.
        assert_eq!(
            Kind::Ellipse.shape(Vector::new(4.0, 2.0)),
            Shape::Ellipse(Vector::new(2.0, 1.0))
        );
        assert_eq!(
            Kind::Rectangle.shape(Vector::new(4.0, 2.0)),
            Shape::Rectangle(Vector::new(4.0, 2.0))
        );
        // The Curve tool's circles are paths, stroked alone.
        assert_eq!(
            Kind::BezierCircle.shape(Vector::new(4.0, 2.0)),
            Shape::Path(Path::ellipse(Point::ORIGIN, Vector::new(2.0, 1.0)))
        );
        assert_eq!(
            Kind::NurbsCircle.shape(Vector::new(4.0, 2.0)),
            Shape::Path(Path::exact_ellipse(Point::ORIGIN, Vector::new(2.0, 1.0)))
        );
        let style = DefaultStyle::default();
        assert_eq!(Kind::Triangle.style(style), style);
        assert_eq!(Kind::NurbsCircle.style(style), stroked(style));
        assert_eq!(stroked(style).fill, None);
    }
}
