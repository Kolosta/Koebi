//! The Mark tool (#310): in Line Mark mode, clicks place marks on the stroked lines and pick
//! them ([`crate::line_marks`]).
//!
//! - **Aiming:** the mark under the pointer shows a ring; else the line nearest the pointer
//!   within `line-mark.reach` shows highlighted, with a ghost of the mark a click places there.
//! - **A click on a line** places a mark of the header's shape ([`NewMark`]) on the object's top
//!   stroke, selected alone; **Shift+click** adds it to the selected marks; **Ctrl+click**
//!   places a dash tick, a mark centering a dash without objects.
//! - **A click on a mark** selects it alone; **Shift+click** selects or deselects it;
//!   **Ctrl+click** cycles its phase (neutral, dash, gap); **Alt+click** deletes it.
//! - **A click on nothing** deselects every mark; Shift+click there changes nothing.
//!
//! Each click is one step of the history, the selection with it.

use koebi_core::Vec2;
use koebi_core::input::{ModifierKey, MouseButton};
use koebi_doc::marks::{MarkPhase, StrokeMark};
use koebi_doc::ops::{self, OpError};
use koebi_doc::session::{MarkRef, NewMark, RunError};
use koebi_doc::{Mode, NodeId, Selection};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, Shortcut};
use koebi_ui::{IconId, Ui};

use super::{CanvasInput, Tool, owner};
use crate::editors::viewport::LINE_MARK_MODE;
use crate::line_marks::{self, Aim, Aimed};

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

/// The Mark tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Mark Tool"),
    actions: &[&CHOOSE, &CLICK, &EXTEND, &CYCLE, &DELETE],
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
        let (area, blocked) = (canvas.area, canvas.blocked);
        let pointer = ui
            .pointer()
            .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free());
        let aimed = pointer.and_then(|at| aimed(canvas, at));
        canvas.memory.aimed_mark = aimed;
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
        if pointer.is_some() {
            clicked(canvas, aimed, click);
            // What the click changed is aimed at again next frame.
            canvas.memory.aimed_mark = None;
        }
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        let Some(Aimed::Line(aim)) = canvas.memory.aimed_mark else {
            return;
        };
        // Ctrl places a dash tick.
        let phase = if ui.input().modifiers().ctrl() {
            MarkPhase::Dash
        } else {
            MarkPhase::Neutral
        };
        let to_screen = |point| (canvas.to_screen)(point);
        line_marks::draw_ghost(
            ui.scene(),
            &aim,
            phase,
            &to_screen,
            &canvas.style.line_marks,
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
            edit(canvas, n_!("Cycle Mark Phase"), mark.stroke, |marks, _| {
                cycled(marks, mark);
            });
        }
        (Some(Aimed::Mark(mark)), Click::Delete) => {
            edit(
                canvas,
                n_!("Delete Mark"),
                mark.stroke,
                |marks, selection| {
                    deleted(marks, selection, mark);
                },
            );
        }
        (Some(Aimed::Line(aim)), Click::Plain | Click::Extend | Click::Cycle) => {
            let new = if click == Click::Cycle {
                NewMark::tick(aim.contour, aim.at)
            } else {
                canvas.session.context().mark.mark(aim.contour, aim.at)
            };
            let extend = click == Click::Extend;
            edit(canvas, n_!("Add Mark"), aim.stroke, |marks, selection| {
                placed(marks, selection, &aim, new, extend);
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

/// Changes the marks of `stroke` and the selection with `change`, as one step named `label`.
fn edit(
    canvas: &mut CanvasInput<'_>,
    label: &'static str,
    stroke: NodeId,
    change: impl FnOnce(&mut Vec<StrokeMark>, &mut Selection),
) {
    let Some(settings) = ops::stroke_settings(canvas.session.document(), stroke) else {
        return;
    };
    let mut marks = settings.marks.clone();
    let mut selection = canvas.session.selection().clone();
    change(&mut marks, &mut selection);
    let ran = canvas.session.run(label, |document| {
        ops::set_marks(document, stroke, marks)?;
        document.select(selection, label);
        Ok::<(), OpError>(())
    });
    match ran {
        Ok(()) => {}
        Err(RunError::Busy(_)) => {
            koebi_core::debug!("a change of marks waits for another editor's gesture");
        }
        Err(RunError::Failed(error)) => koebi_core::warn!("the marks could not change: {error:?}"),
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

/// Places `new` on the stroke of `aim`, whose marks are `marks`: selected alone, or added to
/// the selected marks when `extend`.
fn placed(
    marks: &mut Vec<StrokeMark>,
    selection: &mut Selection,
    aim: &Aim,
    new: StrokeMark,
    extend: bool,
) {
    let Ok(index) = u32::try_from(marks.len()) else {
        return;
    };
    marks.push(new);
    picked(
        selection,
        Some(MarkRef {
            stroke: aim.stroke,
            index,
        }),
        extend,
    );
}

/// Cycles the phase of `mark` among `marks`: neutral, dash, gap, neutral.
fn cycled(marks: &mut [StrokeMark], mark: MarkRef) {
    if let Some(mark) = usize::try_from(mark.index)
        .ok()
        .and_then(|index| marks.get_mut(index))
    {
        mark.phase = mark.phase.next();
    }
}

/// Deletes `mark` from `marks`: the selected marks after it move down one place.
fn deleted(marks: &mut Vec<StrokeMark>, selection: &mut Selection, mark: MarkRef) {
    let Some(index) = usize::try_from(mark.index)
        .ok()
        .filter(|index| *index < marks.len())
    else {
        return;
    };
    marks.remove(index);
    selection.remap_marks(mark.stroke, |at| match at.cmp(&mark.index) {
        core::cmp::Ordering::Less => Some(at),
        core::cmp::Ordering::Equal => None,
        core::cmp::Ordering::Greater => Some(at - 1),
    });
}

#[cfg(test)]
mod tests;
