//! The toggles at the ends of the Outliner's rows: the eye of an object or a collection, and
//! whether a collection's members can be selected. Each click is one undo step. What the list
//! asks of the rows dragged goes to the rules of the mode shown ([`super::drag`],
//! [`super::stacks`]), what a folded row holds to its [`super::summary`], the previews of
//! objects to the window's ([`crate::canvas::Previews`]).

use koebi_core::{Extent, Rect, Vec2};
use koebi_doc::{Document, Session, ops};
use koebi_i18n::n_;
use koebi_ui::{DropPlace, ItemPreview, Landing, ListDelegate, ListItem, RowSummary, Ui, WidgetId};

use crate::canvas::Previews;
use crate::editors::picking::Picking;

use super::rows::{Layout, Row, Rows, Target};
use super::summary::Summaries;
use super::{Style, drag, stacks};

/// The toggles at the rows' ends, under the list's id: a number the list's own parts do not
/// use ("ends").
pub(super) const ENDS: u64 = u64::from_le_bytes(*b"ends\0\0\0\0");

/// A toggle at the end of a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Toggle {
    /// Its eye.
    Visible,
    /// Whether a collection's members can be selected.
    Selectable,
}

/// Draws the toggles at the rows' ends, and keeps the one clicked; tells the list which rows
/// drag and where they go.
pub(super) struct Ends<'a> {
    pub(super) rows: &'a Rows,
    pub(super) document: &'a Document,
    pub(super) style: Style,
    pub(super) id: WidgetId,
    pub(super) clicked: Option<(Target, Toggle)>,
    /// How the rows are built: what dragging them does. Without collections, they do not drag.
    pub(super) layout: Layout,
    /// Whether dropped objects are linked instead of moved.
    pub(super) link: bool,
    /// Whether objects dropped on a group clip inside it instead of going in its stack.
    pub(super) inside: bool,
    /// Scratch space for the pill's count, kept from frame to frame.
    pub(super) carried: &'a mut drag::Carried,
    /// What the rows dragged in Layers mode move, kept from frame to frame.
    pub(super) moving: &'a mut stacks::Moving,
    /// What each row listed holds, by kind, for the folded ones.
    pub(super) summaries: &'a Summaries,
    /// The previews of the objects whose rows show them, the window's.
    pub(super) previews: &'a mut Previews,
    /// The eyedropper's session: the rows of the objects that may stand in it may be picked.
    pub(super) picking: &'a Picking,
}

impl Ends<'_> {
    /// The toggle `toggle` of `row` in the slot `slot`, `on` or off, drawn and clicked. A
    /// toggle a link drives (`driven`) shows it, and takes clicks without changing.
    #[allow(clippy::too_many_arguments, reason = "a toggle's state and place")]
    fn toggle(
        &mut self,
        ui: &mut Ui<'_>,
        row: &Row,
        toggle: Toggle,
        on: bool,
        driven: bool,
        slot: Rect,
    ) {
        let id = self.id.with(row.key).with(toggle as u64);
        let response = ui.interact(id, slot);
        let clicked = response.clicked && !driven;
        // Drawn as the click leaves it: the switch applies after the frame.
        let on = on != clicked;
        let icon = match (toggle, on) {
            (Toggle::Visible, true) => koebi_icons::actions::EYE,
            (Toggle::Visible, false) => koebi_icons::actions::EYE_CLOSED,
            (Toggle::Selectable, _) => koebi_icons::tools::SELECT,
        };
        let color = match (on, response.hovered && !driven) {
            _ if driven => self.style.toggle_off,
            (_, true) => self.style.toggle_hover,
            (true, false) => self.style.toggle,
            (false, false) => self.style.toggle_off,
        };
        let size = ui.styles().icon.size;
        let half = Vec2::splat(size * 0.5);
        let center = slot.center();
        ui.icon(
            Rect::from_min_max(center - half, center + half),
            icon,
            color,
        );
        if clicked {
            self.clicked = Some((row.target, toggle));
        }
    }
}

impl ListDelegate for Ends<'_> {
    fn can_pick(&self, row: u64) -> bool {
        (self.rows.of(row))
            .and_then(|row| row.target.object())
            .is_some_and(|object| self.picking.allows(object))
    }

    fn can_drag(&self, row: u64) -> bool {
        match self.layout {
            Layout::Collections => drag::can_drag(self.rows, row),
            Layout::Objects => false,
            Layout::Layers => stacks::can_drag(self.rows, row),
        }
    }

    fn drop_at(&mut self, dragged: &[u64], place: DropPlace) -> Option<DropPlace> {
        match self.layout {
            Layout::Collections => drag::place(self.rows, self.document, self.link, dragged, place),
            Layout::Objects => None,
            Layout::Layers => stacks::place(
                (self.rows, self.document),
                self.moving,
                dragged,
                place,
                self.inside,
            ),
        }
    }

    fn lands(&self, dragged: u64, place: DropPlace) -> Landing {
        match self.layout {
            Layout::Layers => stacks::landing(self.rows, self.document, place, self.inside),
            Layout::Collections | Layout::Objects => {
                drag::landing(self.rows, self.document, self.link, dragged, place)
            }
        }
    }

    fn summarize(&mut self, dragged: &[u64], summary: &mut RowSummary) {
        let style = &self.style;
        drag::summarize(
            self.rows,
            dragged,
            |kind| super::icon_of(kind, style).0,
            (self.carried, summary),
        );
    }

    fn summarize_folded(&mut self, item: &ListItem<'_>, summary: &mut RowSummary) {
        let style = &self.style;
        self.summaries.summarize(
            self.rows,
            item.id,
            |kind| super::icon_of(kind, style).0,
            summary,
        );
    }

    fn row_end(&mut self, ui: &mut Ui<'_>, item: &ListItem<'_>, rect: Rect) -> f32 {
        let Some(&row) = self.rows.of(item.id) else {
            return 0.0;
        };
        // One square slot per toggle, one unit wide in taller rows too, from the end: the eye
        // last, so that eyes line up.
        let side = ui.styles().list.row_height.min(rect.height());
        let slot = |index: f32| {
            Rect::from_min_max(
                Vec2::new(rect.max.x - side * (index + 1.0), rect.min.y),
                Vec2::new(rect.max.x - side * index, rect.max.y),
            )
        };
        match row.target {
            Target::Object(object) => {
                let Some(shown) = ops::visibility(self.document, object) else {
                    return 0.0;
                };
                // A link drives it: the eye shows it open and dimmed, and changes nothing.
                let visible = shown.visible || shown.linked;
                self.toggle(ui, &row, Toggle::Visible, visible, shown.linked, slot(0.0));
                side * 2.0
            }
            Target::Collection(id) => {
                let Some(collection) = self.document.collections().get(id) else {
                    return 0.0;
                };
                let (visible, selectable) = (collection.visible, collection.selectable);
                self.toggle(ui, &row, Toggle::Visible, visible, false, slot(0.0));
                self.toggle(ui, &row, Toggle::Selectable, selectable, false, slot(1.0));
                side * 2.0
            }
            Target::Project
            | Target::Page(_)
            | Target::Paint { .. }
            | Target::Mark { .. }
            | Target::Linked { .. }
            | Target::Layer(_) => 0.0,
        }
    }

    fn preview(&mut self, item: &ListItem<'_>, extent: Extent) -> Option<ItemPreview> {
        match self.rows.of(item.id)?.target {
            Target::Object(object) => self.previews.show(object, extent),
            _ => None,
        }
    }
}

/// Switches `toggle` of `target`, in one undo step.
pub(super) fn switch(session: &mut Session, target: Target, toggle: Toggle) {
    let document = session.document();
    let switched = match (target, toggle) {
        (Target::Object(object), Toggle::Visible) => {
            let Some(shown) = ops::visibility(document, object) else {
                return;
            };
            if shown.linked {
                return;
            }
            let label = if shown.visible {
                n_!("Hide")
            } else {
                n_!("Show")
            };
            session.run(label, |document| {
                ops::set_visible(document, object, !shown.visible)
            })
        }
        (Target::Collection(id), toggle) => {
            let Some(collection) = document.collections().get(id) else {
                return;
            };
            let (visible, selectable) = (collection.visible, collection.selectable);
            match toggle {
                Toggle::Visible => {
                    let label = if visible {
                        n_!("Hide Collection")
                    } else {
                        n_!("Show Collection")
                    };
                    session.run(label, |document| {
                        ops::set_collection_visible(document, id, !visible)
                    })
                }
                Toggle::Selectable => {
                    let label = if selectable {
                        n_!("Make Collection Unselectable")
                    } else {
                        n_!("Make Collection Selectable")
                    };
                    session.run(label, |document| {
                        ops::set_collection_selectable(document, id, !selectable)
                    })
                }
            }
        }
        (
            Target::Object(_)
            | Target::Project
            | Target::Page(_)
            | Target::Paint { .. }
            | Target::Mark { .. }
            | Target::Linked { .. }
            | Target::Layer(_),
            _,
        ) => return,
    };
    if let Err(error) = switched {
        koebi_core::warn!("the toggle could not switch: {error:?}");
    }
}
