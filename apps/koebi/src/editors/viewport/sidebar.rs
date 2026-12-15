//! The Viewport's sidebar (N): a [`Sidebar`] against the canvas's right side, the canvas
//! showing through it, with the tabs of what the viewport edits.
//!
//! - **Item** ([`item`]): the active object's location, rotation and scale, in fields that edit
//!   it, and its dimensions.
//!
//! What the sidebar covers is no longer the canvas's: tools, menus and navigation leave the
//! pointer alone there ([`Blocked`](crate::tools::Blocked)), from the frame after it showed, as
//! the components over the canvas do. Its own keys are the viewport's: N closes it from over it.

use koebi_core::Rect;
use koebi_core::input::Key;
use koebi_doc::session::Owner;
use koebi_i18n::{n_, tr};
use koebi_input::{ActionDef, ActionKind, Hint, Shortcut};
use koebi_ui::{Sidebar, SidebarResponse, SidebarState, SidebarTab, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::rulers::Scale;
use super::{Shown, VIEWPORT};

mod item;

/// Closes the sidebar, or opens it again as it was.
pub(crate) static TOGGLE_SIDEBAR: ActionDef = ActionDef {
    id: "viewport.toggle-sidebar",
    label: n_!("Toggle Sidebar"),
    description: n_!(
        "Closes the sidebar at the canvas's right side, or opens it again as it was: its tabs \
        alone, or the tab shown."
    ),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::N)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::View, 4)),
};

/// The Item tab's id.
const ITEM: &str = "item";

/// The owner of the gestures the sidebar runs for `editor`: another than its canvas's and its
/// header's, so that a field's drag never takes over a curve the pen is drawing, nor anything
/// of the canvas the field's.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((2 << 32) | u64::from(editor.get()))
}

/// A viewport's sidebar: its stage, width and tab, what it covered, what its tabs remember.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct SidebarView {
    state: SidebarState,
    /// What it covered on the last frame: what the canvas leaves alone on this one.
    covered: SidebarResponse,
    item: item::Item,
}

impl SidebarView {
    /// What the sidebar covered on the last frame.
    pub(super) const fn covered(&self) -> SidebarResponse {
        self.covered
    }

    /// Closes it, or opens it again as it was: the N key.
    pub(super) fn toggle(&mut self) {
        self.state.toggle();
    }

    /// How much of it shows.
    #[cfg(test)]
    pub(super) const fn stage(&self) -> koebi_ui::SidebarStage {
        self.state.stage()
    }
}

/// Shows the sidebar against the right side of the canvas's `area`; lengths count in the
/// rulers' unit at this zoom, `scale`.
pub(super) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    area: Rect,
    sidebar: &mut SidebarView,
    scale: Scale,
    shown: &mut Shown<'_>,
) {
    let tabs = [SidebarTab {
        id: ITEM,
        label: tr("Item"),
    }];
    let SidebarView {
        state,
        covered,
        item,
    } = sidebar;
    *covered = Sidebar::new(id.with(0), &tabs, state).show(ui, area, |ui, tab, rect| {
        if tab == ITEM {
            item.show(ui, id.with(1), rect, scale, shown);
        }
    });
    // A drag of a field whose tab no longer shows ends there, kept.
    if covered.shown != Some(ITEM) {
        item.settle(shown.session, owner(shown.editor));
    }
}
