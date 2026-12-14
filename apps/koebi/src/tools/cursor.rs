//! The 2D Cursor tool (E): a press over the canvas places the 2D cursor, which follows the
//! pointer until the button is released; R turns it about itself ([`crate::cursor_2d`]).
//!
//! - **Placing** snaps as the session says, the magnet inverted by Ctrl and finer under Shift:
//!   onto the corners, middles and edges of what the canvas draws, the grid's dots, or
//!   increments of the world.
//! - **R** turns the cursor with the pointer's direction about it, by the rotation increments
//!   with the magnet; a click or Enter confirm, Escape or the right button put it back.
//!
//! Shift and the right button place the cursor under any tool, from the viewport itself.

use koebi_core::input::{Key, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::Mode;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, Shortcut};
use koebi_ui::{CursorGlyph, IconId, OperationEnd, PointerButton, Ui};

use super::{Blocked, CanvasInput, Drag, Tool};
use crate::cursor_2d::{Placing, Turning};
use crate::editors::viewport::OBJECT_MODE;

/// The 2D Cursor tool's canvas: its keys apply while it is the tool.
pub(crate) const CURSOR_CONTEXT: Context = Context::new("tool.cursor");

/// Makes the 2D Cursor the tool in use.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.cursor",
    label: n_!("2D Cursor Tool"),
    description: n_!("Presses place the 2D cursor: the 2D Cursor tool."),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::E)],
    repeats: false,
    when: None,
    hint: None,
};

/// Places the 2D cursor under the pointer; it follows until the button is released.
pub(crate) static PLACE: ActionDef = ActionDef {
    id: "tool.cursor.place",
    label: n_!("Place 2D Cursor"),
    description: n_!(
        "Places the 2D cursor under the pointer; it follows the pointer until the button is \
        released, snapped with the magnet."
    ),
    context: CURSOR_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Press)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// Turns the 2D cursor with the pointer's direction about it.
pub(crate) static ROTATE: ActionDef = ActionDef {
    id: "tool.cursor.rotate",
    label: n_!("Rotate 2D Cursor"),
    description: n_!(
        "Turns the 2D cursor with the pointer's direction about it; a click confirms, Escape \
        puts it back."
    ),
    context: CURSOR_CONTEXT,
    defaults: &[Shortcut::key(Key::R)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// The 2D Cursor tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("2D Cursor Tool"),
    actions: &[&CHOOSE, &PLACE, &ROTATE],
};

/// The 2D Cursor tool.
#[derive(Debug)]
pub(crate) struct CursorTool;

/// The registered 2D Cursor tool.
pub(crate) static CURSOR_TOOL: CursorTool = CursorTool;

impl Tool for CursorTool {
    fn id(&self) -> &'static str {
        "cursor"
    }

    fn name(&self) -> &'static str {
        n_!("2D Cursor")
    }

    fn icon(&self) -> IconId {
        koebi_icons::tools::CURSOR_2D
    }

    fn action(&self) -> &'static ActionDef {
        &CHOOSE
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Object, Mode::Edit]
    }

    fn context(&self) -> Context {
        CURSOR_CONTEXT
    }

    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) {
        // A placement or a turn in progress takes the pointer until it ends.
        if let Some(drag) = canvas.memory.drag.take() {
            canvas.memory.drag = dragged(ui, canvas, drag);
            return;
        }
        let over = over(canvas.area, canvas.blocked);
        if ui.triggered(&ROTATE)
            && let Some(pointer) = ui.pointer().filter(|point| over(*point))
        {
            // It takes its keys from this frame on.
            let turning = Turning::new(canvas.session, pointer);
            canvas.memory.drag = dragged(ui, canvas, Drag::Turn(turning));
            return;
        }
        if ui.triggered(&PLACE)
            && let Some(at) = ui
                .press_position()
                .filter(|at| over(*at) && ui.pointer_is_free())
        {
            let placing = Placing::new(canvas.pages);
            canvas.memory.drag = dragged(ui, canvas, Drag::Place { placing, at });
        }
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        match &canvas.memory.drag {
            Some(Drag::Place { placing, .. }) => {
                let to_screen = |point| (canvas.to_screen)(point);
                placing.draw(ui.scene(), canvas.style.snap, &to_screen);
            }
            Some(Drag::Turn(turning)) => {
                let pivot = (canvas.to_screen)(canvas.session.context().cursor.position);
                ui.cursor_glyph(
                    CursorGlyph::Rotate { pivot },
                    turning.pointer(),
                    canvas.area,
                );
            }
            _ => {}
        }
    }
}

/// Whether a point lies over the canvas, not over what blocks it (the palette, a page's name).
fn over(area: Rect, blocked: Blocked<'_>) -> impl Fn(Vec2) -> bool + '_ {
    move |point| area.contains(point) && !blocked.contains(point)
}

/// Keeps `drag` going this frame; `None` once it ended.
fn dragged(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, drag: Drag) -> Option<Drag> {
    let modifiers = ui.input().modifiers();
    match drag {
        Drag::Place { mut placing, at } => {
            if !ui.input().is_button_down(PointerButton::Primary) {
                return None;
            }
            let pointer = ui.pointer().unwrap_or(at);
            placing.follow(
                canvas.session,
                (canvas.to_document)(pointer),
                canvas.snap,
                modifiers.ctrl(),
                modifiers.shift(),
            );
            ui.hold_pointer();
            Some(Drag::Place { placing, at })
        }
        Drag::Turn(mut turning) => {
            match ui.operation() {
                Some(OperationEnd::Cancelled) => {
                    turning.cancel(canvas.session);
                    return None;
                }
                Some(OperationEnd::Confirmed) => return None,
                None => {}
            }
            if ui.button_press_position(PointerButton::Primary).is_some() {
                return None;
            }
            ui.wrap_pointer(turning.cursor(), canvas.area);
            ui.hold_pointer();
            let center = (canvas.to_screen)(canvas.session.context().cursor.position);
            let snapped = canvas.session.context().snapping.enabled != modifiers.ctrl();
            turning.follow(canvas.session, center, snapped, modifiers.shift());
            Some(Drag::Turn(turning))
        }
        Drag::Box { .. }
        | Drag::Move { .. }
        | Drag::Shape(_)
        | Drag::Pen(_)
        | Drag::Freehand(_)
        | Drag::Slide(_)
        | Drag::Paste(_) => None,
    }
}
