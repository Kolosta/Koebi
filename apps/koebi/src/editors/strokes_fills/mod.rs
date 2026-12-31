//! The Strokes & Fills editor (#399): the paints of a path object as the one stack they paint
//! in, top first, a stroke under a fill as well, and the panel of the one chosen.
//!
//! - **The lead** is the Fill and Stroke editors' ([`super::fill_stroke`]): the active object
//!   when it is a path object, else the first path object selected. Its paints alone are
//!   edited, as an order means nothing across objects.
//! - **The stack** ([`Rail::Stack`]) lists every paint. A drag moves one among all of them
//!   ([`koebi_doc::ops::order_paints`]); the eye at a row's end mutes it; the buttons beside it
//!   add a fill, an instanced fill or a stroke on top, from a menu, and remove the one chosen.
//! - **The chosen paint's panel** shows below it ([`settings`]), as the stack settled it.
//! - **Without a path object**, selected or not, a line says so.
//! - **Fields edit** as the Properties editor's do ([`super::fields`]): a drag is a gesture of
//!   the editor ([`fill_stroke::owner`]), kept as one undo step; while another editor's gesture
//!   runs, they wait. The editor keeps its panels' folds, its scroll position, its stack's
//!   chosen row and its menus.

use koebi_core::Rect;
use koebi_design::DesignSystem;
use koebi_doc::NodeId;
use koebi_doc::ops::PaintTargets;
use koebi_i18n::tr;
use koebi_tokens::component;
use koebi_ui::{CollapsiblePanel, CollapsiblePanelState, Ui, WidgetId};

use super::fields::Edits;
use super::fill_stroke::{self, Shown, lead_of};
use super::inputs::{self, Target};
use super::paint::rail::{self, Drawn, Rail, Rails};
use super::paint::settings;
use super::panels::{Column, Stack};
use super::placement::Editing;

/// The ids of the parts of a Strokes & Fills editor, under its own.
mod ids {
    /// The scroll area.
    pub(super) const SCROLL: u64 = 0;
    /// The stack's panel; the stack is under it.
    pub(super) const STACK: u64 = 1;
    /// The chosen paint's panel; its fields are under it.
    pub(super) const CHOSEN: u64 = 2;
}

/// One Strokes & Fills editor's own state: its column, its panels' folds (the stack's, the
/// chosen paint's), its stack, its fields' menus and gesture, and the selection's objects it
/// copies each frame, their allocation kept.
#[derive(Clone, Debug)]
pub(crate) struct View {
    column: Column,
    panels: [CollapsiblePanelState; 2],
    rails: Rails,
    fields: inputs::States,
    edits: Edits,
    objects: Vec<NodeId>,
}

impl Default for View {
    fn default() -> Self {
        Self {
            column: Column::default(),
            panels: [CollapsiblePanelState::new(true); 2],
            rails: Rails::default(),
            fields: inputs::States::default(),
            edits: Edits::default(),
            objects: Vec::new(),
        }
    }
}

/// Draws a Strokes & Fills editor of `view` in `rect`, editing the paints of the lead of
/// `shown`'s session's selection.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    (id, rect): (WidgetId, Rect),
    design: &DesignSystem,
    view: &mut View,
    shown: Shown<'_>,
) {
    let Shown {
        editor,
        session,
        window,
        items,
        previews,
    } = shown;
    let owner = fill_stroke::owner(editor);
    view.edits.begin_frame(session, owner);
    let margin = ui.whole_pixels(design.get(component::SIDE_PANEL_MARGIN_DEFAULT));
    let document = session.document();
    // What the graph no longer holds is no selection.
    view.objects.clear();
    let selected = session.selection().objects().iter().copied();
    (view.objects).extend(selected.filter(|&object| document.graph().node(object).is_some()));
    let Some(lead) = lead_of(document, session.selection().active(), &view.objects) else {
        let style = ui.styles();
        let (font, color) = (style.text.label.clone(), style.text.secondary);
        let text = tr("No path object selected");
        ui.paragraph(text, rect.inset(margin), &font, color);
        // The stack not shown, its menu closes with it, not to open again later.
        view.rails.close_menu();
        view.edits.end_frame(session, owner);
        return;
    };
    let View {
        column,
        panels: [stack_panel, chosen_panel],
        rails,
        fields,
        edits,
        objects: _,
    } = view;
    let mut editing = Editing {
        session,
        owner,
        edits,
    };
    // Another gesture holds the document: the editor waits for it, drawn as it is.
    let is_waiting = !editing.session.may_edit(owner);
    let place = (id.with(ids::SCROLL), rect, margin);
    let mut content = |ui: &mut Ui<'_>, stack: &mut Stack| {
        let stack_id = id.with(ids::STACK);
        stack.panel(
            ui,
            CollapsiblePanel::new(stack_id, stack_panel, tr("Paint Order")),
            |ui, rect| {
                let drawn = Drawn {
                    style: rail::Style::resolve(design),
                    items: &mut *items,
                    previews: &mut *previews,
                    window,
                };
                let targets = PaintTargets { lead, objects: &[] };
                let kept = (&mut *rails, Rail::Stack, targets);
                rail::rail(ui, (stack_id, rect), &mut editing, drawn, kept)
            },
        );
        // The paint chosen, as the stack settled it.
        if let Some(paint) = rails.chosen(Rail::Stack, editing.session.document(), lead) {
            let at = (id.with(ids::CHOSEN), window);
            let kept = (&mut *chosen_panel, &mut *fields);
            settings::panel(ui, at, stack, &mut editing, kept, Target::Node(paint));
        }
    };
    column.show(ui, place, |ui, stack| {
        ui.inert_while(is_waiting, |ui| content(ui, stack));
    });
    view.edits.end_frame(session, owner);
}

#[cfg(test)]
mod tests;
