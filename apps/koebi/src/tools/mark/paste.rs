//! Copy and paste with the Mark tool (#310): Ctrl+C copies the selected marks into the
//! session's clipboard, with how far apart they lay along their lines; Ctrl+V pastes them where
//! a click goes ([`Paste`]).
//!
//! - **While pasting**, the line nearest the pointer shows highlighted, with see-through marks
//!   where they would go: the first where the line passes nearest the pointer, the others after
//!   it as far as they were. Its own keys ([`PASTING`]) apply over the canvas meanwhile.
//! - **A click** or Enter pastes them there, selected alone, as one undo step; Escape or the
//!   right button stop pasting. Choosing another tool or mode stops it too.

use koebi_core::input::{Key, MouseButton};
use koebi_doc::ops;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionKind, ButtonTrigger, Context, Hint, ModifierRule, Shortcut};
use koebi_ui::Ui;

use super::{MARK_CONTEXT, run};
use crate::line_marks::{Aimed, Paste};
use crate::tools::{CanvasInput, Drag};

/// Over the canvas while marks are pasted: its keys apply.
pub(crate) const PASTING: Context = Context::new("tool.mark.pasting");

/// Copies the selected marks.
pub(crate) static COPY: ActionDef = ActionDef {
    id: "tool.mark.copy",
    label: n_!("Copy Marks"),
    description: n_!(
        "Copies the selected marks, with how far apart they lie along their lines, to paste them \
        on any line."
    ),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::key(Key::C).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 6)),
};

/// Pastes the marks copied where a click goes.
pub(crate) static PASTE: ActionDef = ActionDef {
    id: "tool.mark.paste",
    label: n_!("Paste Marks"),
    description: n_!(
        "Shows the marks copied on the line nearest the pointer, keeping their spacing, until a \
        click pastes them there."
    ),
    context: MARK_CONTEXT,
    defaults: &[Shortcut::key(Key::V).primary()],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 7)),
};

/// Pastes the marks where they show, at a click over the canvas.
pub(crate) static PLACE: ActionDef = ActionDef {
    id: "tool.mark.pasting.place",
    label: n_!("Paste Here"),
    description: n_!("Pastes the marks where they show, on the line nearest the pointer."),
    context: PASTING,
    defaults: &[
        Shortcut::button(MouseButton::Left, ButtonTrigger::Click).modifiers(ModifierRule::ANY)
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 10)),
};

/// Pastes the marks where they show, from the keyboard.
pub(crate) static CONFIRM: ActionDef = ActionDef {
    id: "tool.mark.pasting.confirm",
    label: n_!("Confirm Paste"),
    description: n_!("Pastes the marks where they show, as a click does."),
    context: PASTING,
    defaults: &[
        Shortcut::key(Key::Enter).modifiers(ModifierRule::ANY),
        Shortcut::key(Key::KeypadEnter).modifiers(ModifierRule::ANY),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 9)),
};

/// Stops pasting.
pub(crate) static CANCEL: ActionDef = ActionDef {
    id: "tool.mark.pasting.cancel",
    label: n_!("Cancel Paste"),
    description: n_!("Stops pasting the marks copied, pasting none."),
    context: PASTING,
    defaults: &[
        Shortcut::key(Key::Escape).modifiers(ModifierRule::ANY),
        Shortcut::button(MouseButton::Right, ButtonTrigger::Press).modifiers(ModifierRule::ANY),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Confirm, 8)),
};

/// Ctrl+C and Ctrl+V: copies the selected marks; starts pasting what was copied, which then
/// takes the canvas's input. Whether a paste started.
pub(super) fn keys(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) -> bool {
    if ui.triggered(&COPY) {
        let copied = canvas
            .lines
            .copied(canvas.session.selection(), canvas.session.document());
        canvas.session.clipboard_mut().copy_marks(copied);
    }
    if !ui.triggered(&PASTE) {
        return false;
    }
    let Some(paste) = Paste::new(canvas.session.clipboard().marks()) else {
        return false;
    };
    canvas.memory.press = None;
    canvas.memory.drag = pasting(ui, canvas, Box::new(paste), true);
    true
}

/// Keeps `paste` going this frame: its marks follow the pointer; a click or Enter pastes them,
/// Escape or the right button stop. `None` once it ended. In the frame Ctrl+V `started` it,
/// nothing ends it.
pub(super) fn pasting(
    ui: &mut Ui<'_>,
    canvas: &mut CanvasInput<'_>,
    mut paste: Box<Paste>,
    started: bool,
) -> Option<Drag> {
    // Its keys, over the canvas, until it ends.
    ui.zone(canvas.area, PASTING, |_| ());
    if !started && ui.triggered(&CANCEL) {
        ui.consume(&CANCEL);
        canvas.memory.aimed_mark = None;
        return None;
    }
    let (area, blocked) = (canvas.area, canvas.blocked);
    let pointer = ui
        .pointer()
        .filter(|at| area.contains(*at) && !blocked.contains(*at) && ui.pointer_is_free());
    if let Some(at) = pointer {
        paste.aim(canvas.lines, (canvas.to_document)(at));
    }
    // What the marks go on shows highlighted.
    canvas.memory.aimed_mark = paste.aimed().map(Aimed::Line);
    let clicked = pointer.is_some() && ui.triggered(&PLACE);
    let confirmed = !started && ui.triggered(&CONFIRM);
    if !(clicked || confirmed) {
        return Some(Drag::Paste(paste));
    }
    let Some((stroke, marks)) = paste.marks(canvas.lines) else {
        // No line to paste on: the paste goes on.
        return Some(Drag::Paste(paste));
    };
    let pasted = run(canvas, n_!("Paste Marks"), |document| {
        let added = ops::add_marks(document, stroke, marks)?;
        let mut selection = document.selection().clone();
        selection.clear_marks();
        for mark in added {
            selection.select_mark(mark);
        }
        document.select(selection, "Select");
        Ok(())
    });
    if pasted.is_none() {
        // While another editor's gesture runs, or the line went: the paste goes on.
        return Some(Drag::Paste(paste));
    }
    // What the paste changed is aimed at again next frame.
    canvas.memory.aimed_mark = None;
    None
}
