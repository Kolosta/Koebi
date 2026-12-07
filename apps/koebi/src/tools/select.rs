//! The Select tool (W): a click picks the object under the pointer, as Blender and Carto do.
//!
//! - **A click** on an object selects it alone, active; on an object already selected, it makes
//!   it active and keeps the others (Carto), so that the active object of a selection can be
//!   chosen. On nothing, it deselects everything.
//! - **Shift+click** toggles: selects an object, makes a selected one active, deselects the
//!   active one ([`Selection::toggle`]); on nothing, it changes nothing.
//! - **Reach:** an object's edge within `viewport.selection.reach` pixels is under the pointer.
//!
//! The canvas finds the object from what it drew ([`CanvasViews::pick`]): the click asks, and
//! the selection changes when the answer comes, the next frame.
//!
//! [`CanvasViews::pick`]: crate::canvas::CanvasViews::pick

use core::time::Duration;

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_doc::{Mode, NodeId, Selection};
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Hint, Shortcut};
use koebi_ui::{IconId, Ui};

use super::{CanvasInput, Tool, owner};
use crate::editors::viewport::OBJECT_MODE;

/// The Select tool's canvas: its keys apply while it is the tool.
pub(crate) const SELECT_CONTEXT: Context = Context::new("tool.select");

/// Makes Select the tool in use.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.select",
    label: n_!("Select Tool"),
    description: n_!("Clicks select objects: the Select tool."),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::W)],
    repeats: false,
    when: None,
    hint: None,
};

/// Selects the object under the pointer.
pub(crate) static CLICK: ActionDef = ActionDef {
    id: "tool.select.click",
    label: n_!("Select"),
    description: n_!(
        "Selects the object under the pointer alone, or makes it active when it is selected; \
        over nothing, deselects everything."
    ),
    context: SELECT_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 1)),
};

/// Adds the object under the pointer to the selection, or takes it away.
pub(crate) static EXTEND: ActionDef = ActionDef {
    id: "tool.select.extend",
    label: n_!("Extend Selection"),
    description: n_!(
        "Selects the object under the pointer too, makes it active when it is selected, or \
        deselects it when it is the active one."
    ),
    context: SELECT_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 2)),
};

/// The Select tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Select Tool"),
    actions: &[&CHOOSE, &CLICK, &EXTEND],
};

/// The Select tool.
#[derive(Debug)]
pub(crate) struct SelectTool;

/// The Select tool, as the registry lists it.
pub(crate) static SELECT_TOOL: SelectTool = SelectTool;

impl Tool for SelectTool {
    fn id(&self) -> &'static str {
        "select"
    }

    fn name(&self) -> &'static str {
        n_!("Select")
    }

    fn icon(&self) -> IconId {
        koebi_icons::tools::SELECT
    }

    fn action(&self) -> &'static ActionDef {
        &CHOOSE
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Object]
    }

    fn context(&self) -> Context {
        SELECT_CONTEXT
    }

    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) {
        // The answer to the last click, once the canvas gave it.
        if let Some(extend) = canvas.memory.pick
            && let Some(found) = canvas.views.picked(canvas.editor)
        {
            canvas.memory.pick = None;
            let mut selection = canvas.session.selection().clone();
            clicked(&mut selection, found.object(), extend);
            // Another editor's gesture keeps the selection as it is.
            if canvas
                .session
                .select(owner(canvas.editor), selection)
                .is_err()
            {
                koebi_core::debug!("a click waits for another editor's change");
            }
        }
        let extend = ui.triggered(&EXTEND);
        if !(extend || ui.triggered(&CLICK)) {
            return;
        }
        let Some(point) = ui
            .pointer()
            .filter(|point| canvas.area.contains(*point) && !canvas.blocked.contains(*point))
        else {
            return;
        };
        canvas
            .views
            .pick(canvas.editor, (canvas.pixel_at)(point), canvas.reach);
        canvas.memory.pick = Some(extend);
        // The answer comes before the next frame is drawn: draw one.
        ui.request_redraw_after(Duration::ZERO);
    }
}

/// What a click on `found` (or on nothing) does to `selection`, Shift held when `extend`.
pub(crate) fn clicked(selection: &mut Selection, found: Option<NodeId>, extend: bool) {
    match (found, extend) {
        (Some(object), true) => selection.toggle(object),
        (Some(object), false) if selection.contains(object) => {
            selection.set_active(Some(object));
        }
        (Some(object), false) => {
            selection.clear();
            selection.select(object);
        }
        (None, false) => selection.clear(),
        (None, true) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_select_alone_activate_or_deselect_as_blender_and_carto_do() {
        let (a, b) = (NodeId(10), NodeId(20));
        let mut selection = Selection::default();
        clicked(&mut selection, Some(a), false);
        assert_eq!(
            (selection.objects(), selection.active()),
            (&[a][..], Some(a))
        );
        // Shift adds b, active.
        clicked(&mut selection, Some(b), true);
        assert_eq!(
            (selection.objects(), selection.active()),
            (&[a, b][..], Some(b))
        );
        // A plain click on a selected object makes it active and keeps the others.
        clicked(&mut selection, Some(a), false);
        assert_eq!(
            (selection.objects(), selection.active()),
            (&[a, b][..], Some(a))
        );
        // Shift on the active one deselects it.
        clicked(&mut selection, Some(a), true);
        assert_eq!(selection.objects(), [b]);
        // Shift over nothing changes nothing; a plain click there deselects everything.
        clicked(&mut selection, None, true);
        assert_eq!(selection.objects(), [b]);
        clicked(&mut selection, None, false);
        assert!(selection.is_empty());
        // A plain click on an object not selected selects it alone.
        clicked(&mut selection, Some(a), false);
        clicked(&mut selection, Some(b), true);
        clicked(&mut selection, Some(NodeId(30)), false);
        assert_eq!(selection.objects(), [NodeId(30)]);
    }
}
