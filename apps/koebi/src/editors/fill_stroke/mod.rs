//! The Fill and Stroke editors (#399): the fills, or the strokes, of the selected path objects,
//! edited together, as the Properties editor edits the active object's.
//!
//! - **The lead** is the active object when it is a path object, else the first path object
//!   selected. The rail lists its fills, or its strokes, top first ([`rail`]); the panel of the
//!   one chosen shows below it ([`settings`]).
//! - **Across the selection**, the other path objects' paints at the chosen one's place, of its
//!   kind, are edited with it ([`koebi_doc::ops::paints_at`]): each field shows the lead's
//!   value, mixed when they differ, and a change goes to each; adding, removing, muting and
//!   moving apply to every selected path object at that place. A line above the rail says how
//!   many path objects are edited, when they are several.
//! - **Nothing selected**: the *New Objects* panel edits what new objects are painted with
//!   ([`new_objects`]).
//! - **A selection without a path object** says so.
//! - **Fields edit** as the Properties editor's do ([`super::fields`]): a drag is a gesture of
//!   the editor ([`owner`]), kept as one undo step; while another editor's gesture runs, they
//!   wait. Each editor keeps its panels' folds, its scroll position, its rail's chosen row and
//!   its menus.

mod new_objects;

use koebi_core::Rect;
use koebi_design::DesignSystem;
use koebi_doc::kinds::path_object;
use koebi_doc::ops::{self, PaintFamily, PaintTargets};
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, Session};
use koebi_i18n::{fill_into, tr, trn};
use koebi_tokens::component;
use koebi_ui::{Align, CollapsiblePanel, CollapsiblePanelState, ListItem, Ui, WidgetId};
use koebi_workspace::EditorId;

use super::fields::Edits;
use super::inputs::{self, Across, Target};
use super::paint::rail::{self, Drawn, Rail, Rails};
use super::paint::settings;
use super::panels::{Column, Stack};
use super::placement::Editing;
use crate::canvas::Previews;

/// The owner of the gestures a Fill, Stroke or Strokes & Fills editor runs for `editor`: its
/// fields' drags.
pub(crate) fn owner(editor: EditorId) -> Owner {
    Owner((5 << 32) | u64::from(editor.get()))
}

/// The ids of the parts of a Fill or Stroke editor, under its own.
mod ids {
    /// The scroll area.
    pub(super) const SCROLL: u64 = 0;
    /// The rail's panel; the rail is under it.
    pub(super) const RAIL: u64 = 1;
    /// The chosen paint's panel; its fields are under it.
    pub(super) const CHOSEN: u64 = 2;
    /// The New Objects panel; its fields are under it.
    pub(super) const NEW_OBJECTS: u64 = 3;
}

/// What a Fill, Stroke or Strokes & Fills editor shows and edits for one frame.
pub(crate) struct Shown<'a> {
    /// The editor showing it: whose gestures its fields run ([`owner`]).
    pub(crate) editor: EditorId,
    /// The session of the document shown.
    pub(crate) session: &'a mut Session,
    /// The window, which its menus open inside.
    pub(crate) window: Rect,
    /// The rows of its rail, the window's, kept from frame to frame for their allocation.
    pub(crate) items: &'a mut Vec<ListItem<'static>>,
    /// The previews the window's rows ask for: its rail's vignettes.
    pub(crate) previews: &'a mut Previews,
}

/// One Fill or Stroke editor's own state: its column, its panels' folds (the rail's, the chosen
/// paint's, New Objects'), its rail, its fields' menus and gesture, and what it copies of the
/// selection each frame, its allocation kept.
#[derive(Clone, Debug)]
pub(crate) struct View {
    column: Column,
    panels: [CollapsiblePanelState; 3],
    rails: Rails,
    fields: inputs::States,
    edits: Edits,
    new_objects: new_objects::Kept,
    /// The selection's objects, kept apart from the session to edit it.
    objects: Vec<NodeId>,
    /// The paints at the chosen place across them, the lead's first.
    paints: Vec<NodeId>,
    /// The line saying how many path objects it edits.
    count: String,
}

impl Default for View {
    fn default() -> Self {
        Self {
            column: Column::default(),
            panels: [CollapsiblePanelState::new(true); 3],
            rails: Rails::default(),
            fields: inputs::States::default(),
            edits: Edits::default(),
            new_objects: new_objects::Kept::default(),
            objects: Vec::new(),
            paints: Vec::new(),
            count: String::new(),
        }
    }
}

/// The rail of `family`.
const fn rail_of(family: PaintFamily) -> Rail {
    match family {
        PaintFamily::Fills => Rail::Fills,
        PaintFamily::Strokes => Rail::Strokes,
    }
}

/// Whether `object` is a path object of `document`.
fn is_path_object(document: &Document, object: NodeId) -> bool {
    (document.graph().node(object)).is_some_and(|node| node.kind().id() == path_object::KIND.id)
}

/// The path object whose paints the editor lists among `objects`, the selection's: the active
/// object `active` when it is one, else the first one selected.
pub(super) fn lead_of(
    document: &Document,
    active: Option<NodeId>,
    objects: &[NodeId],
) -> Option<NodeId> {
    (active.filter(|&object| is_path_object(document, object)))
        .or_else(|| (objects.iter().copied()).find(|&object| is_path_object(document, object)))
}

/// Draws a Fill (`family` the fills) or Stroke editor of `view` in `rect`, editing the paints
/// of `shown`'s session's selected path objects, or what new objects are painted with while
/// nothing is selected.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    (id, rect): (WidgetId, Rect),
    design: &DesignSystem,
    view: &mut View,
    (shown, family): (Shown<'_>, PaintFamily),
) {
    let Shown {
        editor,
        session,
        window,
        items,
        previews,
    } = shown;
    let owner = owner(editor);
    view.edits.begin_frame(session, owner);
    let margin = ui.whole_pixels(design.get(component::SIDE_PANEL_MARGIN_DEFAULT));
    let document = session.document();
    // What the graph no longer holds is no selection.
    view.objects.clear();
    let selected = session.selection().objects().iter().copied();
    (view.objects).extend(selected.filter(|&object| document.graph().node(object).is_some()));
    let lead = lead_of(document, session.selection().active(), &view.objects);
    if lead.is_none() && !view.objects.is_empty() {
        let style = ui.styles();
        let (font, color) = (style.text.label.clone(), style.text.secondary);
        let text = tr("No path object selected");
        ui.paragraph(text, rect.inset(margin), &font, color);
        view.edits.end_frame(session, owner);
        return;
    }
    let path_objects = (view.objects.iter())
        .filter(|&&object| is_path_object(document, object))
        .count();
    let View {
        column,
        panels: [rail_panel, chosen_panel, new_panel],
        rails,
        fields,
        edits,
        new_objects,
        objects,
        paints,
        count,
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
        let Some(lead) = lead else {
            let title = tr("New Objects");
            stack.panel(
                ui,
                CollapsiblePanel::new(id.with(ids::NEW_OBJECTS), new_panel, title),
                |ui, rect| {
                    let at = (id.with(ids::NEW_OBJECTS), rect, window);
                    // The session's, not the document's: no gesture holds it.
                    ui.live(|ui| new_objects::panel(ui, at, editing.session, new_objects, family))
                },
            );
            return;
        };
        if path_objects > 1 {
            // How many it edits, over the rail.
            let row = ui.styles().property_group.row_height;
            let at = stack.take(row);
            let number = u64::try_from(path_objects).unwrap_or(u64::MAX);
            let text = trn(
                "Editing {count} path object",
                "Editing {count} path objects",
                number,
            );
            count.clear();
            fill_into(count, text, &[("count", &path_objects)]);
            let style = ui.styles();
            let (font, color) = (style.text.label.clone(), style.text.secondary);
            ui.label(count, at, &font, color, Align::Start);
        }
        let targets = PaintTargets {
            lead,
            objects: objects.as_slice(),
        };
        let rail = rail_of(family);
        let title = match family {
            PaintFamily::Fills => tr("Fills"),
            PaintFamily::Strokes => tr("Strokes"),
        };
        let rail_id = id.with(ids::RAIL);
        stack.panel(
            ui,
            CollapsiblePanel::new(rail_id, rail_panel, title),
            |ui, rect| {
                let drawn = Drawn {
                    style: rail::Style::resolve(design),
                    items: &mut *items,
                    previews: &mut *previews,
                    window,
                };
                rail::rail(
                    ui,
                    (rail_id, rect),
                    &mut editing,
                    drawn,
                    (&mut *rails, rail, targets),
                )
            },
        );
        // The paints at the chosen one's place, as the rail settled it.
        let document = editing.session.document();
        let Some(place) = (rails.chosen(rail, document, lead))
            .and_then(|paint| ops::place_of(document, lead, paint))
        else {
            return;
        };
        paints.clear();
        paints.extend(ops::paints_at(document, &targets, place).map(|(_, paint)| paint));
        if let Some(across) = Across::new(targets, place, paints) {
            let at = (id.with(ids::CHOSEN), window);
            let kept = (&mut *chosen_panel, &mut *fields);
            settings::panel(ui, at, stack, &mut editing, kept, Target::Across(across));
        }
    };
    column.show(ui, place, |ui, stack| {
        ui.wait_while(is_waiting, |ui| content(ui, stack));
    });
    view.edits.end_frame(session, owner);
}

#[cfg(test)]
mod tests;
