//! G, R and S over a Viewport's canvas: modal Move, Rotate and Scale of the selection, as in
//! Blender ([ADR 0032]).
//!
//! - **G, R, S** start the operation where the pointer is; the selection follows the pointer
//!   live, in every editor, while only this viewport receives the operation's keys and draws its
//!   guides.
//! - **X, Y** constrain a move or a scale to an axis of the session's orientation, pressed again
//!   to free it.
//! - **Shift** slows the pointer's motion to a tenth while held: precision.
//! - **The left button or Enter** confirm, as one undo step; **Escape or the right button**
//!   cancel, everything back exactly.
//! - **The pointer** wraps in the canvas (#299) and shows the move, rotate or scale glyph; a
//!   cross marks the pivot, the constraint's axis crosses the canvas through it, and rotations
//!   and scales draw a dashed guide from it to the pointer.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::input::Key;
use koebi_core::{Color, Rect, Vec2};
use koebi_doc::Session;
use koebi_doc::session::Owner;
use koebi_geom::{Point, Vector};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, Shortcut};
use koebi_render::{LinePrimitive, Scene};
use koebi_ui::{CursorGlyph, OperationEnd, PointerButton, Ui, VirtualCursor};

use super::OBJECT_MODE;
use crate::transform::{Change, Gesture};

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
    actions: &[&MOVE, &ROTATE, &SCALE, &AXIS_X, &AXIS_Y],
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
    const fn label(self) -> &'static str {
        match self {
            Self::Move => n_!("Move"),
            Self::Rotate => n_!("Rotate"),
            Self::Scale => n_!("Scale"),
        }
    }
}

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

/// A modal transform in progress, in one viewport.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Modal {
    kind: Kind,
    gesture: Gesture,
    /// Where the pointer was when it began (local units).
    start: Vec2,
    /// The cursor drawn, wrapped in the canvas.
    cursor: VirtualCursor,
    /// The motion that counts since it began: the cursor's, slowed under Shift.
    effective: Vec2,
    /// The axis of the orientation it keeps to, if any.
    axis: Option<usize>,
    /// The turn so far, unwrapped (rotations).
    angle: f64,
    /// The last direction from the pivot, for unwrapping turns.
    last: f64,
    /// Whether a frame ran it already: the motion of the frame it starts in came before it.
    running: bool,
}

impl Modal {
    /// Starts `kind` with the pointer at `at`, as `owner`'s gesture over the selection; `None`
    /// when nothing selected can move or another editor's gesture is in progress.
    pub(crate) fn begin(
        kind: Kind,
        session: &mut Session,
        owner: Owner,
        at: Vec2,
        bounds: Option<Point>,
    ) -> Option<Self> {
        let gesture = Gesture::begin(session, owner, kind.label(), bounds)?;
        Some(Self {
            kind,
            gesture,
            start: at,
            cursor: VirtualCursor::new(at),
            effective: Vec2::ZERO,
            axis: None,
            angle: 0.0,
            last: 0.0,
            running: false,
        })
    }

    /// Keeps the transform going this frame in the canvas `area`; `None` once it ended,
    /// committed or cancelled. `to_document` and `to_screen` map between the area and the
    /// document.
    pub(crate) fn update(
        mut self,
        ui: &mut Ui<'_>,
        session: &mut Session,
        area: Rect,
        to_document: &dyn Fn(Vec2) -> Point,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) -> Option<Self> {
        let mut end = ui.operation();
        if end.is_none() && ui.button_press_position(PointerButton::Primary).is_some() {
            end = Some(OperationEnd::Confirmed);
        }
        match end {
            Some(OperationEnd::Cancelled) => {
                self.gesture.cancel(session);
                return None;
            }
            Some(OperationEnd::Confirmed) => {
                self.gesture.commit(session);
                return None;
            }
            None => {}
        }
        // Going on: its keys apply wherever the pointer is, until the next frame.
        ui.grab(TRANSFORM);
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
        let motion = ui.wrap_pointer(&mut self.cursor, area);
        if self.running {
            let slow = if ui.input().modifiers().shift() {
                0.1
            } else {
                1.0
            };
            self.effective += motion * slow;
        } else {
            // The pointer was where the transform starts: what it did before does not count.
            self.cursor = VirtualCursor::new(self.start);
            self.running = true;
        }
        ui.hold_pointer();
        let change = self.change(to_document, to_screen);
        self.gesture.update(session, change);
        Some(self)
    }

    /// The change the pointer asks for now.
    fn change(
        &mut self,
        to_document: &dyn Fn(Vec2) -> Point,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) -> Change {
        let now = self.start + self.effective;
        let along = |vector: Vector, axis: Vector| axis * (vector.x * axis.x + vector.y * axis.y);
        match self.kind {
            Kind::Move => {
                let motion = to_document(now) - to_document(self.start);
                Change::Move(match self.axis {
                    Some(index) => along(motion, self.gesture.axis(index)),
                    None => motion,
                })
            }
            Kind::Rotate => {
                let pivot = to_screen(self.gesture.reference());
                let direction = |point: Vec2| {
                    let line = point - pivot;
                    f64::from(line.y).atan2(f64::from(line.x))
                };
                let current = direction(now) - direction(self.start);
                // Unwrapped: a turn past a half turn keeps going.
                let mut step = current - self.last;
                step -= core::f64::consts::TAU * (step / core::f64::consts::TAU).round();
                self.angle += step;
                self.last = current;
                Change::Rotate(self.angle)
            }
            Kind::Scale => {
                let pivot = to_screen(self.gesture.reference());
                let from = (self.start - pivot).length();
                let factor = if from > f32::EPSILON {
                    f64::from((now - pivot).length() / from)
                } else {
                    1.0
                };
                Change::Scale(match self.axis {
                    Some(0) => Vector::new(factor, 1.0),
                    Some(_) => Vector::new(1.0, factor),
                    None => Vector::new(factor, factor),
                })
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
        let arm = style.dash * 2.0;
        for (from, to) in [
            (pivot - Vec2::new(arm, 0.0), pivot + Vec2::new(arm, 0.0)),
            (pivot - Vec2::new(0.0, arm), pivot + Vec2::new(0.0, arm)),
        ] {
            outlined(scene, from, to, style);
        }
        let shown = self.cursor.folded(area);
        if self.kind != Kind::Move {
            dashed(scene, pivot, shown, style);
        }
        let glyph = match self.kind {
            Kind::Move => CursorGlyph::Move,
            Kind::Rotate => CursorGlyph::Rotate { pivot },
            Kind::Scale => CursorGlyph::Scale { pivot },
        };
        ui.cursor_glyph(glyph, self.cursor, area);
    }
}

/// A line in the guide's color over its outline.
fn outlined(scene: &mut Scene, from: Vec2, to: Vec2, style: ModalStyle) {
    scene.push_line(&LinePrimitive::new(from, to, 3.0, style.outline));
    scene.push_line(&LinePrimitive::new(from, to, 1.0, style.guide));
}

/// A dashed guide from `from` to `to`, dashes and gaps of the style's length, outlined, its
/// first dash at `from`.
fn dashed(scene: &mut Scene, from: Vec2, to: Vec2, style: ModalStyle) {
    let line = to - from;
    let length = line.length();
    let dash = style.dash;
    if length <= 0.0 || dash <= 0.0 {
        return;
    }
    let along = line / length;
    let mut at = 0.0;
    while at < length {
        let end = (at + dash).min(length);
        outlined(scene, from + along * at, from + along * end, style);
        at += 2.0 * dash;
    }
}
