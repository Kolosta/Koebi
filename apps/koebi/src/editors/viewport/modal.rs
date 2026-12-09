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
//! - **X, Y** constrain a move or a scale to an axis of the session's orientation, pressed again
//!   to free it.
//! - **Shift** slows the pointer's motion to a tenth while held: precision.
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
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_core::expr::{self, DEGREE, MILLIMETER, Unit};
use koebi_core::input::Key;
use koebi_core::{Color, Rect, Vec2};
use koebi_doc::Session;
use koebi_doc::eval::Program;
use koebi_doc::session::{Owner, SnapAffect, SnapTargets};
use koebi_geom::{Point, Vector};
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionGroup, ActionKind, Context, Hint, Shortcut};
use koebi_render::{LinePrimitive, Scene};
use koebi_ui::{Align, CursorGlyph, OperationEnd, PanelLevel, PointerButton, Ui, VirtualCursor};

use super::{EDIT_MODE, OBJECT_MODE};
use crate::snap::{self, Bases, SnapStyle, SnapView, Snapper};
use crate::transform::{Change, Extrude, Gesture};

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
        &EDIT_MOVE,
        &EDIT_ROTATE,
        &EDIT_SCALE,
        &EXTRUDE,
        &AXIS_X,
        &AXIS_Y,
        &EXTRUDE_NEXT,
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
    /// The values typed, which replace the pointer's.
    typed: Typed,
    /// The last change applied: kept while a typed value does not read.
    last_change: Change,
    /// The center of the selection's bounds when it began, for a pivot there.
    bounds: Option<Point>,
    /// What the transform snaps with, and what it engaged.
    snapper: Snapper,
    /// The extrusion that added the point moved, if it did.
    extrude: Option<Extrude>,
}

/// How a transform ended.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum End {
    /// It was confirmed: one undo step, made of this change.
    Done(Done),
    /// It was cancelled: everything is back.
    Cancelled,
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
    /// The extrusion that added the point moved, if it did.
    pub(crate) extrude: Option<Extrude>,
}

impl Done {
    /// The undo step's name, which the redo panel shows.
    pub(crate) const fn label(&self) -> &'static str {
        match self.extrude {
            Some(_) => n_!("Extrude"),
            None => self.kind.label(),
        }
    }
}

/// Values typed during a transform, as Blender's numeric input: x then y (a turn has one).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Typed {
    texts: [String; 2],
    field: usize,
}

impl Typed {
    /// Whether anything was typed.
    pub(crate) fn is_active(&self) -> bool {
        self.texts.iter().any(|text| !text.is_empty())
    }

    /// Takes `text` typed: digits, signs, operators, parentheses and decimal marks, and once
    /// a value is started, the letters of units, but x and y, which stay the axes' keys.
    pub(crate) fn take(&mut self, text: &str) {
        for character in text.chars() {
            let current = &mut self.texts[self.field];
            let numeric = character.is_ascii_digit() || "+-*/^().,".contains(character);
            let unit = character.is_alphabetic()
                && !matches!(character, 'x' | 'X' | 'y' | 'Y')
                && !current.is_empty();
            if numeric || unit || (character == '°' && !current.is_empty()) {
                current.push(character);
            }
        }
    }

    /// Takes the last character of the value being typed back.
    pub(crate) fn backspace(&mut self) {
        self.texts[self.field].pop();
    }

    /// Goes to the next of `fields` values.
    pub(crate) fn next(&mut self, fields: usize) {
        self.field = (self.field + 1) % fields.max(1);
    }

    /// Each value typed, in `unit` (plain numbers without one); `None` where nothing was typed
    /// or it does not read.
    pub(crate) fn values(&self, unit: Option<&Unit>) -> [Option<f64>; 2] {
        let context = expr::Context {
            unit,
            ..expr::Context::default()
        };
        self.texts
            .each_ref()
            .map(|text| expr::evaluate(text, &context).ok())
    }

    /// The text of value `index`, and whether it is the one being typed.
    fn text(&self, index: usize) -> (&str, bool) {
        (&self.texts[index], self.field == index)
    }
}

/// The change typed `values` ask for in a transform of `kind` constrained to `axis`, along
/// `axes` (the orientation's, in the world); `None` while nothing typed reads.
pub(crate) fn typed_change(
    kind: Kind,
    axis: Option<usize>,
    values: [Option<f64>; 2],
    axes: [Vector; 2],
) -> Option<Change> {
    if values.iter().all(Option::is_none) {
        return None;
    }
    let [first, second] = values;
    Some(match kind {
        Kind::Move => match axis {
            Some(index) => Change::Move(axes[index] * first.unwrap_or(0.0)),
            None => Change::Move(axes[0] * first.unwrap_or(0.0) + axes[1] * second.unwrap_or(0.0)),
        },
        Kind::Rotate => Change::Rotate(first.unwrap_or(0.0).to_radians()),
        Kind::Scale => {
            let factor = first.unwrap_or(1.0);
            match (axis, second) {
                (Some(0), _) => Change::Scale(Vector::new(factor, 1.0)),
                (Some(_), _) => Change::Scale(Vector::new(1.0, factor)),
                (None, Some(y)) => Change::Scale(Vector::new(factor, y)),
                (None, None) => Change::Scale(Vector::new(factor, factor)),
            }
        }
    })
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
        pages: &[Arc<Program>],
    ) -> Option<Self> {
        let gesture = Gesture::begin(session, owner, kind.label(), bounds)?;
        Some(Self::holding(
            kind, gesture, session, at, bounds, pages, None,
        ))
    }

    /// Extrudes the active point toward the pointer at `at` ([`Gesture::extrude`]), as `owner`'s
    /// gesture, and moves the point added; `None` when it cannot extrude or another editor's
    /// gesture is in progress. `to_document` maps the area into the document.
    pub(crate) fn extrude(
        session: &mut Session,
        owner: Owner,
        at: Vec2,
        to_document: &dyn Fn(Vec2) -> Point,
        pages: &[Arc<Program>],
    ) -> Option<Self> {
        let extrude = Extrude::toward(session, to_document(at))?;
        let gesture = Gesture::extrude(session, owner, extrude)?;
        Some(Self::holding(
            Kind::Move,
            gesture,
            session,
            at,
            None,
            pages,
            Some(extrude),
        ))
    }

    /// `kind` of what `gesture` holds, the pointer at `at`.
    fn holding(
        kind: Kind,
        gesture: Gesture,
        session: &Session,
        at: Vec2,
        bounds: Option<Point>,
        pages: &[Arc<Program>],
        extrude: Option<Extrude>,
    ) -> Self {
        let snapper = gesture.snapper(pages, session.document().graph());
        Self {
            kind,
            gesture,
            start: at,
            cursor: VirtualCursor::new(at),
            effective: Vec2::ZERO,
            axis: None,
            angle: 0.0,
            last: 0.0,
            running: false,
            typed: Typed::default(),
            last_change: Change::Move(Vector::ZERO),
            bounds,
            snapper,
            extrude,
        }
    }

    /// Keeps the transform going this frame in the canvas `area`; how it ended, once it did.
    /// `to_document` and `to_screen` map between the area and the document.
    pub(crate) fn update(
        &mut self,
        ui: &mut Ui<'_>,
        session: &mut Session,
        area: Rect,
        to_document: &dyn Fn(Vec2) -> Point,
        to_screen: &dyn Fn(Point) -> Vec2,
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
                self.gesture.commit(session);
                return Some(End::Done(Done {
                    kind: self.kind,
                    change: self.last_change,
                    bounds: self.bounds,
                    extrude: self.extrude,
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
        if let Some(extrude) = self
            .extrude
            .filter(|_| self.running && ui.triggered(&EXTRUDE_NEXT))
        {
            let owner = self.gesture.owner();
            self.gesture.cancel(session);
            let next = extrude.next();
            let Some(gesture) = Gesture::extrude(session, owner, next) else {
                return Some(End::Cancelled);
            };
            self.gesture = gesture;
            self.extrude = Some(next);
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
        let change = if self.typed.is_active() {
            let unit = match self.kind {
                Kind::Move => Some(&MILLIMETER),
                Kind::Rotate => Some(&DEGREE),
                Kind::Scale => None,
            };
            let axes = [self.gesture.axis(0), self.gesture.axis(1)];
            typed_change(self.kind, self.axis, self.typed.values(unit), axes)
                .unwrap_or(self.last_change)
        } else {
            let change = self.change(to_document, to_screen);
            let modifiers = ui.input().modifiers();
            self.snap(session, change, view, modifiers.ctrl(), modifiers.shift())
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
        let increments = settings.targets.contains(SnapTargets::INCREMENT);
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
            Change::Rotate(angle) if increments && settings.affect.contains(SnapAffect::ROTATE) => {
                let step = if precise {
                    settings.rotate_precision
                } else {
                    settings.rotate_increment
                };
                Change::Rotate(snap::increment(angle.to_degrees(), step).to_radians())
            }
            Change::Scale(factors) if increments && settings.affect.contains(SnapAffect::SCALE) => {
                let step = if precise { 0.01 } else { 0.1 };
                Change::Scale(Vector::new(
                    snap::increment(factors.x, step),
                    snap::increment(factors.y, step),
                ))
            }
            other => other,
        }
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
        self.snapper.draw(ui.scene(), style.snap(), to_screen);
        ui.cursor_glyph(glyph, self.cursor, area);
        if self.typed.is_active() {
            self.draw_typed(ui, area);
        }
    }

    /// The values typed, at the canvas's bottom left: `Move  x: 12mm|  y: 0`.
    fn draw_typed(&self, ui: &mut Ui<'_>, area: Rect) {
        let names: &[&str] = match self.kind {
            Kind::Rotate => &["\u{b0}"],
            Kind::Move | Kind::Scale => &["x", "y"],
        };
        let mut text = String::from(tr(self.kind.label()));
        for (index, name) in names.iter().enumerate() {
            let (typed, current) = self.typed.text(index);
            text.push_str("   ");
            text.push_str(name);
            text.push_str(": ");
            text.push_str(typed);
            if current {
                text.push('|');
            }
        }
        let font = ui.styles().text.label.clone();
        let color = ui.styles().text.primary;
        let height = ui.styles().button.height;
        let inset = ui.styles().panel.padding;
        let width = ui.text_width(&text, &font) + 2.0 * inset;
        let rect = Rect::from_min_max(
            Vec2::new(area.min.x + inset, area.max.y - inset - height),
            Vec2::new(area.min.x + inset + width, area.max.y - inset),
        );
        let inside = ui.panel(rect, PanelLevel::Second);
        ui.label(&text, inside, &font, color, Align::Start);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typing_keeps_numbers_operators_and_units_but_the_axes_keys() {
        let mut typed = Typed::default();
        assert!(!typed.is_active());
        // A letter before a number is not a unit; x and y stay the axes' keys.
        typed.take("mx12.5+yx2,5 mm");
        assert_eq!(typed.text(0), ("12.5+2,5mm", true));
        typed.backspace();
        typed.backspace();
        typed.next(2);
        typed.take("-3cm");
        assert_eq!(typed.text(1), ("-3cm", true));
        let [x, y] = typed.values(Some(&MILLIMETER));
        assert!((x.unwrap() - 15.0).abs() < 1e-9);
        assert!((y.unwrap() + 30.0).abs() < 1e-9);
        // What does not read yet gives nothing.
        typed.take("+");
        assert_eq!(typed.values(Some(&MILLIMETER))[1], None);
        typed.next(2);
        assert!(typed.text(0).1);
    }

    #[test]
    fn typed_values_become_moves_turns_and_scales_along_the_axes() {
        let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
        assert_eq!(typed_change(Kind::Move, None, [None, None], axes), None);
        assert_eq!(
            typed_change(Kind::Move, None, [Some(12.0), Some(5.0)], axes),
            Some(Change::Move(Vector::new(12.0, 5.0)))
        );
        // Constrained, the first value goes along the axis.
        assert_eq!(
            typed_change(Kind::Move, Some(1), [Some(7.0), None], axes),
            Some(Change::Move(Vector::new(0.0, 7.0)))
        );
        assert_eq!(
            typed_change(Kind::Rotate, None, [Some(90.0), None], axes),
            Some(Change::Rotate(core::f64::consts::FRAC_PI_2))
        );
        // One factor scales evenly; two, each axis; constrained, one axis.
        assert_eq!(
            typed_change(Kind::Scale, None, [Some(2.0), None], axes),
            Some(Change::Scale(Vector::new(2.0, 2.0)))
        );
        assert_eq!(
            typed_change(Kind::Scale, None, [Some(2.0), Some(3.0)], axes),
            Some(Change::Scale(Vector::new(2.0, 3.0)))
        );
        assert_eq!(
            typed_change(Kind::Scale, Some(0), [Some(2.0), None], axes),
            Some(Change::Scale(Vector::new(2.0, 1.0)))
        );
        // Along turned axes, a move goes their way.
        let turned = [Vector::new(0.0, 1.0), Vector::new(-1.0, 0.0)];
        assert_eq!(
            typed_change(Kind::Move, None, [Some(4.0), None], turned),
            Some(Change::Move(Vector::new(0.0, 4.0)))
        );
    }
}
