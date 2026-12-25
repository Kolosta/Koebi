//! The Paint tab of a Properties editor ([`super`]): the paints of the active path object, in
//! three panels, each a rail of rows top first, as they paint ([`rail`]).
//!
//! - **Fills** lists its fills (solid, pattern, instanced), **Strokes** its strokes. A click
//!   chooses one; the buttons beside the rail add one on top and remove the one chosen; a drag
//!   moves one among its kind, the others keeping their places.
//! - **Paint Order** lists every paint: a drag moves one among all of them, a stroke under a
//!   fill as well.
//! - **Below Fills and Strokes**, the panel of the paint chosen in the rail ([`settings`]), as
//!   the rail settled it.
//! - **The active object alone** is edited, whatever else is selected: the Fill and Stroke
//!   editors edit the selection.

use koebi_core::Rect;
use koebi_doc::NodeId;
use koebi_doc::ops::PaintTargets;
use koebi_i18n::tr;
use koebi_ui::{CollapsiblePanel, CollapsiblePanelState, Ui, WidgetId};

use crate::editors::inputs;
use crate::editors::paint::rail::{self, Drawn, Rail, Rails};
use crate::editors::paint::settings;
use crate::editors::panels::Stack;
use crate::editors::placement::Editing;

/// The panels of a rail and of the paint chosen in it, as a Properties editor keeps them: their
/// folds, and the chosen paint's menus and pickers.
pub(super) type RailPanels<'a> = (
    &'a mut CollapsiblePanelState,
    Option<(&'a mut CollapsiblePanelState, &'a mut inputs::States)>,
);

/// What the Paint tab draws with, of a Properties editor's own: the panels of its rails (Fills,
/// Strokes, Paint Order), the first two with the chosen paint's below, the rails' states, and
/// how their rows are drawn.
pub(super) struct Panels<'a> {
    /// Fills', Strokes' and Paint Order's.
    pub(super) kept: [RailPanels<'a>; 3],
    /// The rails' states.
    pub(super) rails: &'a mut Rails,
    /// How their rows are drawn.
    pub(super) drawn: Drawn<'a>,
}

impl Panels<'_> {
    /// Shows the tab's panels down `stack` for the path object `object`, under `id`: each rail,
    /// then the panel of the paint chosen in it, as the rail settled it.
    pub(super) fn show(
        self,
        ui: &mut Ui<'_>,
        (id, window): (WidgetId, Rect),
        stack: &mut Stack,
        editing: &mut Editing<'_>,
        object: NodeId,
    ) {
        use super::ids::{FILL, FILLS, ORDER, STROKE, STROKES};
        let Self {
            kept: [fills, strokes, order],
            rails,
            drawn:
                Drawn {
                    style,
                    items,
                    previews,
                    window: _,
                },
        } = self;
        let titled = [
            ((FILLS, Some(FILL)), tr("Fills"), Rail::Fills, fills),
            (
                (STROKES, Some(STROKE)),
                tr("Strokes"),
                Rail::Strokes,
                strokes,
            ),
            ((ORDER, None), tr("Paint Order"), Rail::Order, order),
        ];
        for ((part, chosen_part), title, kind, (state, chosen)) in titled {
            let rail_id = id.with(part);
            stack.panel(
                ui,
                CollapsiblePanel::new(rail_id, state, title),
                |ui, rect| {
                    let drawn = Drawn {
                        style,
                        items: &mut *items,
                        previews: &mut *previews,
                        window,
                    };
                    let targets = PaintTargets {
                        lead: object,
                        objects: &[],
                    };
                    rail::rail(
                        ui,
                        (rail_id, rect),
                        editing,
                        drawn,
                        (&mut *rails, kind, targets),
                    )
                },
            );
            let Some((chosen_part, kept)) = chosen_part.zip(chosen) else {
                continue;
            };
            if let Some(paint) = rails.chosen(kind, editing.session.document(), object) {
                let at = (id.with(chosen_part), window);
                let target = inputs::Target::Node(paint);
                settings::panel(ui, at, stack, editing, kept, target);
            }
        }
    }
}
