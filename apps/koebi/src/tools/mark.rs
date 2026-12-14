//! The Mark tool (#310): in Line Mark mode, clicks place marks on the stroked lines and pick
//! them; drags slide them along the lines, or box them ([`crate::line_marks`]).
//!
//! - **Aiming:** the mark under the pointer shows a ring; else the line nearest the pointer
//!   within `line-mark.reach` shows highlighted, with a ghost of the mark a click places there.
//! - **A click on a line** places a mark of the header's shape ([`NewMark`]) on the object's top
//!   stroke, selected alone; **Shift+click** adds it to the selected marks; **Ctrl+click**
//!   places a dash tick, a mark centering a dash without objects.
//! - **A click on a mark** selects it alone; **Shift+click** selects or deselects it;
//!   **Ctrl+click** cycles its phase (neutral, dash, gap); **Alt+click** deletes it.
//! - **A click on nothing** deselects every mark; Shift+click there changes nothing.
//! - **A drag from a mark** slides the selected marks along their lines ([`Slide`]), that mark
//!   selected alone first when it was not; where they began shows see-through, and Escape or
//!   the right button puts them back.
//! - **A drag from elsewhere** draws a box selecting the marks whose handles lie inside it,
//!   alone; with Shift, added to the selected marks.
//! - **Ctrl+C and Ctrl+V** copy the selected marks and paste them on any line, keeping their
//!   spacing, where a click goes ([`paste`]).
//!
//! Each click, box, slide and paste is one step of the history, the selection with it.

use koebi_core::Vec2;
use koebi_core::input::{ModifierKey, MouseButton};
use koebi_doc::marks::MarkPhase;
use koebi_doc::ops::{self, OpError};
use koebi_doc::session::{MarkRef, NewMark, RunError};
use koebi_doc::{Document, Mode, Selection};
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Drag as DragTrigger, Hint, Shortcut,
};
use koebi_ui::{IconId, OperationEnd, PointerButton, Ui};

use super::{CanvasInput, Drag, Press, Tool, draw_box, owner};
use crate::editors::viewport::LINE_MARK_MODE;
use crate::line_marks::{self, Aimed, Slide};

mod paste;

pub(crate) use paste::PASTING;

/// The Mark tool's canvas: its keys apply while it is the tool.
pub(crate) const MARK_CONTEXT: Context = Context::new("tool.mark");

/// Makes Mark the tool in use. Line Mark mode has no other: it needs no key.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.mark",
    label: n_!("Mark Tool"),
    description: n_!("Clicks place marks on the stroked lines and pick them: the Mark tool."),
    context: LINE_MARK_MODE,
    defaults: &[],
    repeats: false,
    when: None,
    hint: None,
};

/// Places a mark on the line under the pointer, or selects the mark there.
pub(crate) static CLICK: ActionDef = ActionDef {
    id: "tool.mark.click",
    label: n_!("Place or Select Mark"),
    description: n_!(
        "Places a mark of the header's shape on the line under the pointer, or selects the mark \
        there alone; over nothing, deselects every mark."
    ),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 1)),
};

/// Places a mark and adds it to the selected marks, or selects or deselects the mark there.
pub(crate) static EXTEND: ActionDef = ActionDef {
    id: "tool.mark.extend",
    label: n_!("Add Mark to Selection"),
    description: n_!(
        "Places a mark on the line under the pointer and adds it to the selected marks, or \
        selects or deselects the mark there."
    ),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 2)),
};

/// Places a dash tick, or cycles the phase of the mark there.
pub(crate) static CYCLE: ActionDef = ActionDef {
    id: "tool.mark.cycle",
    label: n_!("Dash Tick or Cycle Phase"),
    description: n_!(
        "Places a mark centering a dash, without objects, on the line under the pointer; on a \
        mark, cycles what it makes of the dashes: nothing, a dash, a gap."
    ),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click).with(ModifierKey::Ctrl)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 1)),
};

/// Deletes the mark under the pointer.
pub(crate) static DELETE: ActionDef = ActionDef {
    id: "tool.mark.delete",
    label: n_!("Delete Mark"),
    description: n_!("Deletes the mark under the pointer."),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click).with(ModifierKey::Alt)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 2)),
};

/// Slides the selected marks from the mark where the drag starts, or draws a selection box.
pub(crate) static DRAG: ActionDef = ActionDef {
    id: "tool.mark.drag",
    label: n_!("Slide or Box Select Marks"),
    description: n_!(
        "From a mark, slides the selected marks along their lines with it; from elsewhere, draws \
        a box that selects the marks inside it."
    ),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::button(
        MouseButton::Left,
        ButtonTrigger::Drag(DragTrigger::ANY),
    )],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 3)),
};

/// Draws a selection box that adds to the selected marks.
pub(crate) static DRAG_EXTEND: ActionDef = ActionDef {
    id: "tool.mark.drag-extend",
    label: n_!("Add Marks with a Box"),
    description: n_!("Draws a box that adds the marks inside it to the selected marks."),
    context: MARK_CONTEXT,
    defaults: &[
        Shortcut::button(MouseButton::Left, ButtonTrigger::Drag(DragTrigger::ANY))
            .with(ModifierKey::Shift),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 4)),
};

/// The Mark tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Mark Tool"),
    actions: &[
        &CHOOSE,
        &CLICK,
        &EXTEND,
        &CYCLE,
        &DELETE,
        &DRAG,
        &DRAG_EXTEND,
        &paste::COPY,
        &paste::PASTE,
        &paste::PLACE,
        &paste::CONFIRM,
        &paste::CANCEL,
    ],
};

/// The Mark tool.
#[derive(Debug)]
pub(crate) struct MarkTool;

/// The Mark tool, as the registry lists it.
pub(crate) static MARK_TOOL: MarkTool = MarkTool;

impl Tool for MarkTool {
    fn id(&self) -> &'static str {
        "mark"
    }

    fn name(&self) -> &'static str {
        n_!("Mark")
    }

    fn icon(&self) -> IconId {
        koebi_icons::tools::MARK
    }

    fn action(&self) -> &'static ActionDef {
        &CHOOSE
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::LineMark]
    }

    fn context(&self) -> Context {
        MARK_CONTEXT
    }

    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) {
        match canvas.memory.drag.take() {
            // A paste takes the canvas's input until it ends, aiming at the line it goes on.
            Some(Drag::Paste(paste)) => {
                canvas.memory.drag = paste::pasting(ui, canvas, paste, false);
                return;
            }
            // A drag in progress takes the pointer until it ends, aiming at nothing meanwhile.
            Some(drag) => {
                canvas.memory.aimed_mark = None;
                canvas.memory.drag = dragged(ui, canvas, drag);
                return;
            }
            None => {}
        }
        if paste::keys(ui, canvas) {
            return;
        }
        let (area, blocked) = (canvas.area, canvas.blocked);
        let over = move |at: Vec2| area.contains(at) && !blocked.contains(at);
        let pointer = ui.pointer().filter(|at| over(*at) && ui.pointer_is_free());
        let aimed = pointer.and_then(|at| aimed(canvas, at));
        canvas.memory.aimed_mark = aimed;
        // A press, for a drag to come.
        if let Some(at) = ui
            .press_position()
            .filter(|at| over(*at) && ui.pointer_is_free())
        {
            canvas.memory.press = Some(Press {
                at,
                found: None,
                target: None,
            });
        }
        let extend_box = ui.triggered(&DRAG_EXTEND);
        if (extend_box || ui.triggered(&DRAG))
            && let Some(press) = canvas.memory.press.take()
        {
            let to = ui.pointer().unwrap_or(press.at);
            canvas.memory.drag = start(canvas, press.at, to, extend_box);
            canvas.memory.aimed_mark = None;
            ui.hold_pointer();
            return;
        }
        let click = if ui.triggered(&DELETE) {
            Click::Delete
        } else if ui.triggered(&CYCLE) {
            Click::Cycle
        } else if ui.triggered(&EXTEND) {
            Click::Extend
        } else if ui.triggered(&CLICK) {
            Click::Plain
        } else {
            return;
        };
        canvas.memory.press = None;
        if pointer.is_some() {
            clicked(canvas, aimed, click);
            // What the click changed is aimed at again next frame.
            canvas.memory.aimed_mark = None;
        }
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        let to_screen = |point| (canvas.to_screen)(point);
        let style = &canvas.style.line_marks;
        match &canvas.memory.drag {
            Some(Drag::Box { from, to, .. }) => draw_box(ui, &canvas.style, *from, *to),
            Some(Drag::Slide(slide)) => slide.draw(ui.scene(), &to_screen, style),
            Some(Drag::Paste(paste)) => {
                paste.draw(ui.scene(), &to_screen, style);
                return;
            }
            _ => {}
        }
        let Some(Aimed::Line(aim)) = canvas.memory.aimed_mark else {
            return;
        };
        // Ctrl places a dash tick.
        let phase = if ui.input().modifiers().ctrl() {
            MarkPhase::Dash
        } else {
            MarkPhase::Neutral
        };
        line_marks::draw_ghost(
            ui.scene(),
            (aim.point, aim.tangent),
            phase,
            &to_screen,
            style,
        );
    }
}

/// What lies under `at` (a point of the area): a mark or a point of a line.
fn aimed(canvas: &CanvasInput<'_>, at: Vec2) -> Option<Aimed> {
    let ways = (canvas.to_screen, canvas.to_document);
    canvas.lines.aimed(ways, at, &canvas.style.line_marks)
}

/// A click of the Mark tool, by its modifiers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Click {
    /// Places or selects alone.
    Plain,
    /// Shift: places and adds, or toggles.
    Extend,
    /// Ctrl: places a dash tick, or cycles a mark's phase.
    Cycle,
    /// Alt: deletes a mark.
    Delete,
}

/// Applies `click` on what it `aimed` at, as one step of the history.
fn clicked(canvas: &mut CanvasInput<'_>, aimed: Option<Aimed>, click: Click) {
    match (aimed, click) {
        (Some(Aimed::Mark(mark)), Click::Plain | Click::Extend) => {
            let mut selection = canvas.session.selection().clone();
            picked(&mut selection, Some(mark), click == Click::Extend);
            select(canvas, selection);
        }
        (Some(Aimed::Mark(mark)), Click::Cycle) => {
            run(canvas, n_!("Cycle Mark Phase"), |document| {
                ops::update_marks(document, &[mark], |_, settings| {
                    settings.phase = settings.phase.next();
                })
            });
        }
        (Some(Aimed::Mark(mark)), Click::Delete) => {
            run(canvas, n_!("Delete Mark"), |document| {
                ops::delete_marks(document, &[mark])
            });
        }
        (Some(Aimed::Line(aim)), Click::Plain | Click::Extend | Click::Cycle) => {
            let new = if click == Click::Cycle {
                NewMark::tick(aim.contour, aim.at)
            } else {
                canvas.session.context().mark.mark(aim.contour, aim.at)
            };
            let extend = click == Click::Extend;
            run(canvas, n_!("Add Mark"), |document| {
                let added = ops::add_mark(document, aim.stroke, new)?;
                let mut selection = document.selection().clone();
                picked(&mut selection, Some(added), extend);
                document.select(selection, "Select");
                Ok(())
            });
        }
        (Some(Aimed::Line(_)), Click::Delete)
        | (None, Click::Extend | Click::Cycle | Click::Delete) => {}
        (None, Click::Plain) => {
            let mut selection = canvas.session.selection().clone();
            picked(&mut selection, None, false);
            select(canvas, selection);
        }
    }
}

/// Makes `selection` the session's, as the viewport's step.
fn select(canvas: &mut CanvasInput<'_>, selection: Selection) {
    if canvas
        .session
        .select(owner(canvas.editor), selection)
        .is_err()
    {
        koebi_core::debug!("a selection of marks waits for another editor's change");
    }
}

/// Runs `change` on the document as one step named `label`; what it gave, `None` when it
/// could not run or failed.
fn run<T>(
    canvas: &mut CanvasInput<'_>,
    label: &'static str,
    change: impl FnOnce(&mut Document) -> Result<T, OpError>,
) -> Option<T> {
    match canvas.session.run(label, change) {
        Ok(done) => Some(done),
        Err(RunError::Busy(_)) => {
            koebi_core::debug!("a change of marks waits for another editor's gesture");
            None
        }
        Err(RunError::Failed(error)) => {
            koebi_core::warn!("the marks could not change: {error:?}");
            None
        }
    }
}

/// What a click on `mark` (or on nothing) does to the selected marks, Shift held when
/// `extend`: it alone selected, or toggled; nothing deselects every mark. The objects stay.
fn picked(selection: &mut Selection, mark: Option<MarkRef>, extend: bool) {
    match (mark, extend) {
        (Some(mark), true) if selection.contains_mark(mark) => selection.deselect_mark(mark),
        (Some(mark), true) => selection.select_mark(mark),
        (Some(mark), false) => {
            selection.clear_marks();
            selection.select_mark(mark);
        }
        (None, false) => selection.clear_marks(),
        (None, true) => {}
    }
}

/// What a box over the marks `inside` does to `selection`: those alone, or added to the
/// selected marks when `extend`. The objects stay.
fn boxed(selection: &mut Selection, inside: &[MarkRef], extend: bool) {
    if !extend {
        selection.clear_marks();
    }
    for &mark in inside {
        selection.select_mark(mark);
    }
}

/// What a drag from `from` to `to` (points of the area) starts: a slide of the selected marks
/// from the mark at `from`, selected alone first when it was not, in the same step; or a box,
/// which `extend` adds to the selected marks.
fn start(canvas: &mut CanvasInput<'_>, from: Vec2, to: Vec2, extend: bool) -> Option<Drag> {
    let boxed = Drag::Box { from, to, extend };
    let grabbed = match aimed(canvas, from) {
        Some(Aimed::Mark(mark)) if !extend => mark,
        _ => return Some(boxed),
    };
    let editor = owner(canvas.editor);
    if canvas.session.begin(editor, n_!("Slide Marks")).is_err() {
        koebi_core::debug!("a slide of marks waits for another editor's gesture");
        return None;
    }
    // Within the gesture, the selection is part of its step: undone or cancelled with it.
    if !canvas.session.selection().contains_mark(grabbed) {
        let mut selection = canvas.session.selection().clone();
        picked(&mut selection, Some(grabbed), false);
        select(canvas, selection);
    }
    let Some(slide) = Slide::new(canvas.lines, canvas.session.selection(), grabbed) else {
        canvas.session.cancel(editor);
        return None;
    };
    Some(Drag::Slide(Box::new(slide)))
}

/// Keeps `drag` going this frame; `None` once it ended.
fn dragged(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, drag: Drag) -> Option<Drag> {
    let held = ui.input().is_button_down(PointerButton::Primary);
    // The release ends a drag without asking for the operation's keys: they would hold the
    // keyboard in the next frame.
    let end = if held { ui.operation() } else { None };
    match drag {
        Drag::Box { from, to, extend } => {
            let to = ui.pointer().unwrap_or(to);
            if end == Some(OperationEnd::Cancelled) {
                return None;
            }
            if held && end.is_none() {
                ui.hold_pointer();
                return Some(Drag::Box { from, to, extend });
            }
            let rect = koebi_core::Rect::from_min_max(from.min(to), from.max(to));
            let mut inside = Vec::new();
            canvas.lines.boxed(canvas.to_screen, rect, &mut inside);
            let mut selection = canvas.session.selection().clone();
            boxed(&mut selection, &inside, extend);
            select(canvas, selection);
            None
        }
        Drag::Slide(mut slide) => {
            let editor = owner(canvas.editor);
            match end {
                Some(OperationEnd::Cancelled) => {
                    canvas.session.cancel(editor);
                    return None;
                }
                Some(OperationEnd::Confirmed) => {
                    canvas.session.commit(editor);
                    return None;
                }
                None if !held => {
                    canvas.session.commit(editor);
                    return None;
                }
                None => {}
            }
            ui.hold_pointer();
            // The gesture is the slide's until it ends: without it, there is nothing to slide.
            let document = canvas.session.gesture(editor)?;
            if let Some(pointer) = ui.pointer()
                && slide.to((canvas.to_document)(pointer))
                && let Err(error) = slide.write(document)
            {
                koebi_core::warn!("the marks could not slide: {error:?}");
            }
            Some(Drag::Slide(slide))
        }
        // A paste goes on as `canvas` keeps it.
        Drag::Paste(paste) => Some(Drag::Paste(paste)),
        // Another tool's drags end when it is no longer the tool.
        Drag::Move { .. }
        | Drag::Place { .. }
        | Drag::Turn(_)
        | Drag::Shape(_)
        | Drag::Pen(_)
        | Drag::Freehand(_) => None,
    }
}

#[cfg(test)]
mod tests;
