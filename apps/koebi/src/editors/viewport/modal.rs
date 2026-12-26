//! G, R and S over a Viewport's canvas: modal Move, Rotate and Scale of the selection, as in
//! Blender ([ADR 0032]).
//!
//! - **G, R, S** start the operation where the pointer is, over the selected objects or, in
//!   Edit mode, the selected points and handles; the selection follows the pointer live, in
//!   every editor, while only this viewport receives the operation's keys and draws its
//!   guides.
//! - **E**, in Edit mode, extrudes the active point and moves the point it adds, as G does
//!   ([`Extrude`]): beyond an open end, into a segment, or on a branch, the way that suits the
//!   pointer first. E pressed again meanwhile takes the next way, the point still under the
//!   pointer. One undo step, *Extrude*; the redo panel adjusts its move.
//! - **Shift+D and Alt+D**, in Object mode, duplicate the selected objects, whole or linked to
//!   them, and move the copies as G does: one undo step; cancelled, no copy stays.
//! - **X, Y** constrain a move or a scale to an axis of the session's orientation, pressed again
//!   to free it.
//! - **Shift** slows the pointer's motion to a tenth while held: precision. The Shift of
//!   Shift+D means nothing more until it is released.
//! - **The left button or Enter** confirm, as one undo step; **Escape or the right button**
//!   cancel, everything back exactly.
//! - **Typed values** replace the pointer's, as Blender's numeric input: digits, signs,
//!   operators and units (`koebi_core::expr`), a move's in millimeters and a turn's in degrees;
//!   Tab goes from x to y; Backspace takes a character back. A label at the canvas's bottom
//!   left shows what is typed.
//! - **Snapping** (#302): with the session's magnet on, or Ctrl held (which inverts it), a move
//!   lands the selection's base point on the nearest target or rounds to increments, a turn
//!   rounds to degrees, a scale to tenths (finer under Shift); the target engaged and the
//!   candidates near the pointer are marked.
//! - **The pointer** wraps in the canvas (#299) and shows the move, rotate or scale glyph; a
//!   cross marks the pivot, the constraint's axis crosses the canvas through it, and rotations
//!   and scales draw a dashed guide from it to the pointer.
//! - **In Line Mark mode**, G, R and S slide the selected marks and turn and scale their objects
//!   ([`marks`]).
//!
//! Both kinds read the pointer and the values typed alike ([`input`]) and draw the same guides
//! ([`guides`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_core::expr::DEGREE;
use koebi_core::input::{Key, ModifierKey};
use koebi_core::{Color, Rect, Vec2};
use koebi_doc::Session;
use koebi_doc::eval::Program;
use koebi_doc::session::Owner;
use koebi_geom::{Point, Vector};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, Shortcut};
use koebi_render::LinePrimitive;
use koebi_ui::{CursorGlyph, OperationEnd, PointerButton, Ui};

use super::{EDIT_MODE, OBJECT_MODE};
use crate::editors::lengths::Lengths;
use crate::editors::pointer::Follow;
use crate::line_marks::LineMarkStyle;
use crate::snap::{Bases, SnapStyle, SnapView, Snapper};
use crate::transform::{Added, Change, Extrude, Gesture};

mod guides;
mod input;
mod marks;

use guides::{cross, dashed, draw_typed};
use input::{Turn, Typed, scaled, snapped_increments, typed_change};
pub(crate) use marks::{KINDS as MARK_KINDS, MarkModal};

/// A modal transform in progress: its keys apply wherever the pointer is.
pub(crate) const TRANSFORM: Context = Context::new("transform");

/// Moves the selection with the pointer.
pub(crate) static MOVE: ActionDef = ActionDef {
    id: "object.move",
    label: n_!("Move"),
    description: n_!("Moves the selected objects with the pointer, until a click confirms."),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::G)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// Turns the selection about the pivot with the pointer.
pub(crate) static ROTATE: ActionDef = ActionDef {
    id: "object.rotate",
    label: n_!("Rotate"),
    description: n_!("Turns the selected objects about the pivot point with the pointer."),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::R)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 4)),
};

/// Scales the selection about the pivot with the pointer.
pub(crate) static SCALE: ActionDef = ActionDef {
    id: "object.scale",
    label: n_!("Scale"),
    description: n_!(
        "Scales the selected objects about the pivot point, by the pointer's distance to it."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::S)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// Moves the selected points and handles with the pointer, in Edit mode.
pub(crate) static EDIT_MOVE: ActionDef = ActionDef {
    id: "edit.move",
    label: n_!("Move"),
    description: n_!(
        "Moves the selected points and handles with the pointer, until a click confirms."
    ),
    context: EDIT_MODE,
    defaults: &[Shortcut::key(Key::G)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// Turns the selected points and handles about the pivot with the pointer, in Edit mode.
pub(crate) static EDIT_ROTATE: ActionDef = ActionDef {
    id: "edit.rotate",
    label: n_!("Rotate"),
    description: n_!(
        "Turns the selected points and handles about the pivot point with the pointer."
    ),
    context: EDIT_MODE,
    defaults: &[Shortcut::key(Key::R)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 4)),
};

/// Scales the selected points and handles about the pivot with the pointer, in Edit mode.
pub(crate) static EDIT_SCALE: ActionDef = ActionDef {
    id: "edit.scale",
    label: n_!("Scale"),
    description: n_!(
        "Scales the selected points and handles about the pivot point, by the pointer's \
        distance to it."
    ),
    context: EDIT_MODE,
    defaults: &[Shortcut::key(Key::S)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// Extrudes the active point and moves the point added with the pointer, in Edit mode.
pub(crate) static EXTRUDE: ActionDef = ActionDef {
    id: "edit.extrude",
    label: n_!("Extrude"),
    description: n_!(
        "Adds a point from the active point that follows the pointer, until a click confirms: \
        beyond an end, into a segment, or on a new branch."
    ),
    context: EDIT_MODE,
    defaults: &[Shortcut::key(Key::E)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// Extrudes the other way, while an extrusion follows the pointer.
pub(crate) static EXTRUDE_NEXT: ActionDef = ActionDef {
    id: "transform.extrude-next",
    label: n_!("Next Extrusion"),
    description: n_!(
        "Adds the point another way while it follows the pointer: beyond the end or into its \
        segment, into a segment or on a new branch."
    ),
    context: TRANSFORM,
    defaults: &[Shortcut::key(Key::E)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 3)),
};

/// Duplicates the selected objects and moves the copies with the pointer.
pub(crate) static DUPLICATE_MOVE: ActionDef = ActionDef {
    id: "object.duplicate-move",
    label: n_!("Duplicate & Move"),
    description: n_!(
        "Copies the selected objects and moves the copies with the pointer, until a click confirms."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::D).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 7)),
};

/// Duplicates the selected objects linked to them, and moves the copies with the pointer.
pub(crate) static DUPLICATE_LINKED_MOVE: ActionDef = ActionDef {
    id: "object.duplicate-linked-move",
    label: n_!("Duplicate Linked & Move"),
    description: n_!(
        "Copies the selected objects and moves the copies with the pointer, until a click \
        confirms. The copies show what becomes of their originals."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::D).with(ModifierKey::Alt)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 8)),
};

/// Constrains the transform to the orientation's x axis, or frees it.
pub(crate) static AXIS_X: ActionDef = ActionDef {
    id: "transform.axis-x",
    label: n_!("Constrain to X"),
    description: n_!("Keeps the transform along the x axis of the orientation, or frees it."),
    context: TRANSFORM,
    defaults: &[Shortcut::key(Key::X)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// Constrains the transform to the orientation's y axis, or frees it.
pub(crate) static AXIS_Y: ActionDef = ActionDef {
    id: "transform.axis-y",
    label: n_!("Constrain to Y"),
    description: n_!("Keeps the transform along the y axis of the orientation, or frees it."),
    context: TRANSFORM,
    defaults: &[Shortcut::key(Key::Y)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// The modal transforms' actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Transform"),
    actions: &[
        &MOVE,
        &ROTATE,
        &SCALE,
        &DUPLICATE_MOVE,
        &DUPLICATE_LINKED_MOVE,
        &EDIT_MOVE,
        &EDIT_ROTATE,
        &EDIT_SCALE,
        &EXTRUDE,
        &AXIS_X,
        &AXIS_Y,
        &EXTRUDE_NEXT,
        &marks::SLIDE,
        &marks::ROTATE,
        &marks::SCALE,
    ],
};

/// Which transform.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// G.
    Move,
    /// R.
    Rotate,
    /// S.
    Scale,
}

impl Kind {
    /// The undo step's name.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Move => n_!("Move"),
            Self::Rotate => n_!("Rotate"),
            Self::Scale => n_!("Scale"),
        }
    }
}

/// How a transform of the selection starts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Start {
    /// Over the selection.
    Selection(Kind),
    /// Moving the point extruded from the active one toward the pointer.
    Extruding,
    /// Moving what it adds.
    Adding(Added),
}

/// The actions starting a transform of the selection, each as it does.
pub(crate) static STARTS: [(&ActionDef, Start); 9] = [
    (&MOVE, Start::Selection(Kind::Move)),
    (&ROTATE, Start::Selection(Kind::Rotate)),
    (&SCALE, Start::Selection(Kind::Scale)),
    (&DUPLICATE_MOVE, Start::Adding(Added::Copies)),
    (&DUPLICATE_LINKED_MOVE, Start::Adding(Added::LinkedCopies)),
    (&EDIT_MOVE, Start::Selection(Kind::Move)),
    (&EDIT_ROTATE, Start::Selection(Kind::Rotate)),
    (&EDIT_SCALE, Start::Selection(Kind::Scale)),
    (&EXTRUDE, Start::Extruding),
];

/// How the transform's guides look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ModalStyle {
    /// The pivot's cross and the dashed guide.
    pub(crate) guide: Color,
    /// Their outline, which keeps them visible on light pages.
    pub(crate) outline: Color,
    /// The x axis's line, and the y axis's.
    pub(crate) axes: [Color; 2],
    /// The dashes of the guide.
    pub(crate) dash: f32,
}

impl ModalStyle {
    /// How snapping's marks look: as the guides, a dash wide.
    pub(crate) const fn snap(self) -> SnapStyle {
        SnapStyle {
            mark: self.guide,
            outline: self.outline,
            size: self.dash,
        }
    }
}

/// A modal transform in progress, in one viewport.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Modal {
    kind: Kind,
    gesture: Gesture,
    /// The pointer it follows.
    pointer: Follow,
    /// The axis of the orientation it keeps to, if any.
    axis: Option<usize>,
    /// The turn so far (rotations).
    turn: Turn,
    /// The values typed, which replace the pointer's.
    typed: Typed,
    /// The last change applied: kept while a typed value does not read.
    last_change: Change,
    /// The center of the selection's bounds when it began, for a pivot there.
    bounds: Option<Point>,
    /// What the transform snaps with, and what it engaged.
    snapper: Snapper,
    /// What it added to move, if it did.
    added: Option<Added>,
}

/// How a transform ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// It was confirmed: one undo step, made of this change.
    Done(Done),
    /// It was confirmed, as one undo step that the redo panel does not adjust.
    Kept,
    /// It was cancelled, or confirmed without changing anything: no step.
    Cancelled,
}

/// The maps between a canvas's area and the document.
#[derive(Clone, Copy)]
pub(crate) struct Maps<'a> {
    /// The document point at a point of the area.
    pub(crate) to_document: &'a dyn Fn(Vec2) -> Point,
    /// The point of the area at a document point.
    pub(crate) to_screen: &'a dyn Fn(Point) -> Vec2,
}

/// A modal transform in progress: of the selection, or of Line Mark mode's marks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Transform {
    /// Of the selected objects, or points and handles.
    Selection(Box<Modal>),
    /// Of the selected marks.
    Marks(Box<MarkModal>),
}

impl Transform {
    /// Keeps the transform going this frame in the canvas `area`, which `maps` map to the
    /// document; how it ended, once it did. `view` is what snapping reads of it.
    pub(crate) fn update(
        &mut self,
        ui: &mut Ui<'_>,
        session: &mut Session,
        area: Rect,
        maps: Maps<'_>,
        view: SnapView,
    ) -> Option<End> {
        match self {
            Self::Selection(modal) => modal.update(ui, session, area, maps, view),
            Self::Marks(modal) => modal.update(ui, session, area, maps),
        }
    }

    /// Draws the transform's guides in `style` and its pointer over the canvas `area` of its
    /// viewport, the marks a slide moves in `marks`; `to_screen` maps the document into the
    /// area.
    pub(crate) fn draw(
        &self,
        ui: &mut Ui<'_>,
        area: Rect,
        style: ModalStyle,
        marks: &LineMarkStyle,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) {
        match self {
            Self::Selection(modal) => modal.draw(ui, area, style, to_screen),
            Self::Marks(modal) => modal.draw(ui, area, style, marks, to_screen),
        }
    }
}

/// A transform confirmed: what the redo panel adjusts.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Done {
    /// Which transform.
    pub(crate) kind: Kind,
    /// What it did.
    pub(crate) change: Change,
    /// The center of the selection's bounds when it began.
    pub(crate) bounds: Option<Point>,
    /// What it added to move, if it did.
    pub(crate) added: Option<Added>,
}

impl Done {
    /// The undo step's name, which the redo panel shows.
    pub(crate) const fn label(&self) -> &'static str {
        match self.added {
            Some(added) => added.label(),
            None => self.kind.label(),
        }
    }
}

impl Modal {
    /// Starts as `start` says with the pointer at `at`, as `owner`'s gesture; `None` when nothing
    /// selected can move, or be added so, or another editor's gesture is in progress.
    /// `to_document` maps the area into the document, `bounds` is the center of the selection's
    /// bounds.
    pub(crate) fn begin(
        start: Start,
        session: &mut Session,
        owner: Owner,
        at: Vec2,
        bounds: Option<Point>,
        to_document: &dyn Fn(Vec2) -> Point,
        pages: &[Arc<Program>],
    ) -> Option<Self> {
        let (kind, added) = match start {
            Start::Selection(kind) => (kind, None),
            Start::Adding(added) => (Kind::Move, Some(added)),
            Start::Extruding => {
                let extrude = Extrude::toward(session, to_document(at))?;
                (Kind::Move, Some(Added::Point(extrude)))
            }
        };
        let gesture = match added {
            Some(added) => Gesture::adding(session, owner, added, bounds),
            None => Gesture::begin(session, owner, kind.label(), bounds),
        }?;
        let snapper = gesture.snapper(pages, session.document().graph());
        Some(Self {
            kind,
            gesture,
            pointer: Follow::new(at),
            axis: None,
            turn: Turn::default(),
            typed: Typed::default(),
            last_change: Change::Move(Vector::ZERO),
            bounds,
            snapper,
            added,
        })
    }

    /// Keeps the transform going this frame in the canvas `area`, which `maps` map to the
    /// document; how it ended, once it did. `view` is what snapping reads of it.
    pub(crate) fn update(
        &mut self,
        ui: &mut Ui<'_>,
        session: &mut Session,
        area: Rect,
        maps: Maps<'_>,
        view: SnapView,
    ) -> Option<End> {
        let mut end = ui.operation();
        if end.is_none() && ui.button_press_position(PointerButton::Primary).is_some() {
            end = Some(OperationEnd::Confirmed);
        }
        match end {
            Some(OperationEnd::Cancelled) => {
                self.gesture.cancel(session);
                return Some(End::Cancelled);
            }
            Some(OperationEnd::Confirmed) => {
                // Confirmed without editing anything (what it holds is locked): no step, as if
                // cancelled.
                if !self.gesture.commit(session) {
                    return Some(End::Cancelled);
                }
                return Some(End::Done(Done {
                    kind: self.kind,
                    change: self.last_change,
                    bounds: self.bounds,
                    added: self.added,
                }));
            }
            None => {}
        }
        // Going on: its keys apply wherever the pointer is, until the next frame, and what is
        // typed comes as text.
        ui.grab(TRANSFORM);
        ui.text_input(area);
        // E again extrudes the next way, from scratch, the point still under the pointer: the
        // same snapping targets serve, the new point starting where the last did. Not in the
        // frame E started it.
        if let Some(Added::Point(extrude)) = self.added
            && self.pointer.is_running()
            && ui.triggered(&EXTRUDE_NEXT)
        {
            let owner = self.gesture.owner();
            self.gesture.cancel(session);
            let next = Added::Point(extrude.next());
            let Some(gesture) = Gesture::adding(session, owner, next, self.bounds) else {
                return Some(End::Cancelled);
            };
            self.gesture = gesture;
            self.added = Some(next);
        }
        for (action, index) in [(&AXIS_X, 0), (&AXIS_Y, 1)] {
            // A turn in the plane has no axis to keep to.
            if ui.triggered(action) && self.kind != Kind::Rotate {
                self.axis = if self.axis == Some(index) {
                    None
                } else {
                    Some(index)
                };
            }
        }
        self.typed.take(ui.input().text());
        for key in ui.input().keys_pressed() {
            match key {
                Key::Backspace => self.typed.backspace(),
                Key::Tab if self.kind != Kind::Rotate => self.typed.next(2),
                _ => {}
            }
        }
        self.pointer.follow(ui, area);
        let names: &[&str] = match self.kind {
            Kind::Rotate => &["\u{b0}"],
            Kind::Move | Kind::Scale => &["x", "y"],
        };
        self.typed.describe(tr(self.kind.label()), names);
        let change = if self.typed.is_active() {
            let values = match self.kind {
                // Distances count as the document is set up.
                Kind::Move => {
                    let lengths = Lengths::of_document(session.document());
                    self.typed.lengths(lengths)
                }
                Kind::Rotate => self.typed.values(Some(&DEGREE)),
                Kind::Scale => self.typed.values(None),
            };
            let axes = [self.gesture.axis(0), self.gesture.axis(1)];
            typed_change(self.kind, self.axis, values, axes).unwrap_or(self.last_change)
        } else {
            let change = self.change(maps);
            let invert = ui.input().modifiers().ctrl();
            self.snap(session, change, view, invert, self.pointer.is_precise())
        };
        self.last_change = change;
        self.gesture.update(session, change);
        None
    }

    /// `change` snapped as the session's settings say, the magnet inverted when `invert`,
    /// finer when `precise`; the target engaged is kept for drawing.
    fn snap(
        &mut self,
        session: &Session,
        change: Change,
        view: SnapView,
        invert: bool,
        precise: bool,
    ) -> Change {
        self.snapper.unmark();
        let settings = session.context().snapping;
        if settings.enabled == invert {
            return change;
        }
        match change {
            Change::Move(motion) => {
                let bases = Bases {
                    pivot: self.gesture.reference(),
                    median: self.gesture.median(),
                    active: self.gesture.active(),
                };
                let axes = [self.gesture.axis(0), self.gesture.axis(1)];
                Change::Move(
                    self.snapper
                        .snap_move(&settings, bases, motion, view, precise, axes, self.axis),
                )
            }
            other => snapped_increments(session, other, invert, precise),
        }
    }

    /// The change the pointer asks for now, `maps` mapping the area to the document.
    fn change(&mut self, maps: Maps<'_>) -> Change {
        let Maps {
            to_document,
            to_screen,
        } = maps;
        let (start, now) = (self.pointer.start(), self.pointer.now());
        let along = |vector: Vector, axis: Vector| axis * (vector.x * axis.x + vector.y * axis.y);
        match self.kind {
            Kind::Move => {
                let motion = to_document(now) - to_document(start);
                Change::Move(match self.axis {
                    Some(index) => along(motion, self.gesture.axis(index)),
                    None => motion,
                })
            }
            Kind::Rotate => {
                let pivot = to_screen(self.gesture.reference());
                Change::Rotate(self.turn.about(pivot, start, now))
            }
            Kind::Scale => {
                let pivot = to_screen(self.gesture.reference());
                Change::Scale(scaled(pivot, start, now, self.axis))
            }
        }
    }

    /// Draws the transform's guides and pointer over the canvas `area` of its viewport.
    pub(crate) fn draw(
        &self,
        ui: &mut Ui<'_>,
        area: Rect,
        style: ModalStyle,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) {
        let reference = self.gesture.reference();
        let pivot = to_screen(reference);
        let scene = ui.scene();
        if let Some(index) = self.axis {
            // The axis crosses the whole canvas through the pivot.
            let axis = self.gesture.axis(index);
            let far = f64::from(area.width() + area.height());
            let reach = |sign: f64| to_screen(reference + axis * (sign * far));
            scene.push_line(&LinePrimitive::new(
                reach(-1.0),
                reach(1.0),
                1.0,
                style.axes[index],
            ));
        }
        cross(scene, pivot, style);
        let shown = self.pointer.cursor().folded(area);
        if self.kind != Kind::Move {
            dashed(scene, pivot, shown, style);
        }
        let glyph = match self.kind {
            Kind::Move => CursorGlyph::Move,
            Kind::Rotate => CursorGlyph::Rotate { pivot },
            Kind::Scale => CursorGlyph::Scale { pivot },
        };
        self.snapper.draw(ui.scene(), style.snap(), to_screen);
        ui.cursor_glyph(glyph, self.pointer.cursor(), area);
        if self.typed.is_active() {
            draw_typed(ui, area, &self.typed);
        }
    }
}
