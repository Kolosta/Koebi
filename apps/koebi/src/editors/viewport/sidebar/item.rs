//! The Item tab of a Viewport's sidebar: the active object's location, rotation and scale, in
//! fields that edit it ([`placement`](crate::editors::placement): drags as gestures, padlocks),
//! and its dimensions, read-only. Lengths count in the rulers' unit.
//!
//! - **The dimensions** are what the object draws along its own axes, without its strokes'
//!   widths, at its world scale ([`selection::dimensions`]), worked out again only when the
//!   document or the pages change.

use koebi_core::Rect;
use koebi_doc::NodeId;
use koebi_doc::transforms;
use koebi_geom::Vector;
use koebi_i18n::tr;
use koebi_ui::{NumberField, PropertyGroup, Ui, WidgetId};

use super::super::Shown;
use super::super::rulers::Scale;
use crate::editors::fields::Edits;
use crate::editors::placement::{self, Editing, FIELDS};
use crate::selection;

/// What the Item tab remembers between frames.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct Item {
    /// The dimensions worked out last, and what from.
    measured: Option<Measured>,
}

/// An object's dimensions, and the document and pages they were worked out from.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Measured {
    object: NodeId,
    revision: u64,
    pages: u64,
    dimensions: Option<Vector>,
}

impl Item {
    /// Shows the tab in `rect`, editing the active object of `shown`'s session through `edits`.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        scale: Scale,
        shown: &mut Shown<'_>,
        edits: &mut Edits,
    ) {
        let document = shown.session.document();
        let active = shown.session.selection().active().and_then(|object| {
            transforms::local(document.graph(), object).map(|local| (object, local))
        });
        let Some((object, local)) = active else {
            let style = ui.styles();
            let (font, color) = (style.text.label.clone(), style.text.secondary);
            ui.paragraph(tr("No active object"), rect, &font, color);
            return;
        };
        let dimensions = self.dimensions(shown, object);
        let mut group = PropertyGroup::new(ui, rect).decorated();
        let lengths = scale.lengths();
        let mut editing = Editing {
            session: shown.session,
            owner: super::owner(shown.editor),
            edits,
        };
        // Another gesture holds the document: the fields wait for it, drawn as they are.
        let is_waiting = !editing.session.may_edit(editing.owner);
        ui.inert_while(is_waiting, |ui| {
            placement::show(ui, id, &mut group, &mut editing, (object, local), lengths);
        });
        // The dimensions follow the transform; they are not edited.
        group.set_enabled(false);
        let rows = group.vector(ui, tr("Dimensions"), ["X", "Y"]);
        let size = dimensions.unwrap_or(Vector::ZERO);
        let length = lengths.per_unit;
        for (index, (mut value, rect)) in [size.x / length, size.y / length]
            .into_iter()
            .zip(rows)
            .enumerate()
        {
            NumberField::new(id.with((FIELDS + index) as u64), &mut value)
                .unit(scale.unit)
                .decimals(lengths.decimals)
                .enabled(false)
                .show(ui, rect);
        }
    }

    /// The dimensions of `object`, worked out again when the document or the pages changed.
    fn dimensions(&mut self, shown: &Shown<'_>, object: NodeId) -> Option<Vector> {
        let document = shown.session.document();
        let pages = shown
            .pages
            .iter()
            .fold(0_u64, |key, page| key.rotate_left(7) ^ page.revision());
        let revision = document.revision();
        match self.measured {
            Some(measured)
                if measured.object == object
                    && measured.revision == revision
                    && measured.pages == pages =>
            {
                measured.dimensions
            }
            _ => {
                let dimensions = selection::dimensions(document, shown.pages, object);
                self.measured = Some(Measured {
                    object,
                    revision,
                    pages,
                    dimensions,
                });
                dimensions
            }
        }
    }
}
