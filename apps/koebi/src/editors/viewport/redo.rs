//! The redo panel at the canvas's bottom left, after a transform: its values, which a change does
//! again in place of the transform, as the same step.
//!
//! It stays while the transform is the last step of the history: a gesture cancelled leaves it,
//! and any other step (a deselection is one), or undoing the transform, puts it away. It takes the
//! pointer: the canvas leaves alone what the panel covers ([`RedoPanel::covered`]). While a gesture
//! is in progress it does not show.

use koebi_core::expr::{DEGREE, Unit};
use koebi_core::{Rect, Vec2};
use koebi_doc::Session;
use koebi_doc::session::Owner;
use koebi_geom::Vector;
use koebi_i18n::tr;
use koebi_ui::{Align, NumberField, PanelLevel, Ui, WidgetId};

use super::modal::Done;
use crate::editors::lengths::Lengths;
use crate::transform::{self, Change};

/// The last transform a viewport confirmed, and the panel adjusting it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct RedoPanel {
    /// The transform and the number of its step ([`koebi_doc::Document::last_step`]), while it
    /// is the last one.
    last: Option<(Done, Option<u64>)>,
    /// Where the panel showed on the last frame; empty when it did not.
    covered: Rect,
}

impl RedoPanel {
    /// Keeps `done`, just confirmed as the last step of `session`.
    pub(super) fn keep(&mut self, done: Done, session: &Session) {
        self.last = Some((done, session.document().last_step()));
    }

    /// What the panel covered on the last frame: what the canvas leaves alone on this one.
    pub(super) const fn covered(&self) -> Rect {
        self.covered
    }

    /// The transform the panel adjusts.
    #[cfg(test)]
    pub(super) fn last(&self) -> Option<Done> {
        self.last.map(|(done, _)| done)
    }

    /// Leaves the panel out of this frame: something else holds the canvas.
    pub(super) const fn hide(&mut self) {
        self.covered = Rect::ZERO;
    }

    /// Draws the panel at the bottom left of the canvas `area`, while its transform is the last
    /// step of `session`; a value changed does the transform again, as a gesture of `owner`.
    pub(super) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        area: Rect,
        session: &mut Session,
        owner: Owner,
    ) {
        self.hide();
        self.last = (self.last).filter(|(_, step)| *step == session.document().last_step());
        let Some((done, _)) = self.last else {
            return;
        };
        // A gesture in progress (a curve between two clicks) lets nothing be adjusted: the canvas
        // is all its own, and the panel comes back if it is cancelled.
        if session.owner().is_some() {
            return;
        }
        let (row, gap, inset) = (
            ui.styles().button.height,
            ui.styles().property_group.row_gap,
            ui.styles().panel.padding,
        );
        // The values, in the document's unit of length, degrees or factors.
        let lengths = Lengths::of_document(session.document());
        let (mut values, (unit, decimals), count) = match done.change {
            Change::Move(motion) => (
                [lengths.shown(motion.x), lengths.shown(motion.y)],
                (Some(lengths.unit), lengths.decimals),
                2,
            ),
            Change::Rotate(angle) => ([angle.to_degrees(), 0.0], (Some(&DEGREE), 2), 1),
            Change::Scale(factors) => ([factors.x, factors.y], (None, 2), 2),
        };
        let names = if count == 1 {
            [tr("Angle"), ""]
        } else {
            ["X", "Y"]
        };
        let field = |index: usize, value| {
            redo_field(id.with(index as u64), value, names[index], (unit, decimals))
        };
        let title_font = ui.styles().text.label.clone();
        // Wide enough for a value of a few thousand millimeters or degrees, its name and unit.
        let field_font = ui.styles().text.label.clone();
        let width = (ui.text_width("Angle  -00000.00 mm", &field_font) + 2.0 * inset)
            .max(ui.text_width(tr(done.label()), &title_font));
        #[allow(clippy::cast_precision_loss, reason = "one or two rows")]
        let rows = count as f32;
        let height = row * (rows + 1.0) + gap * rows;
        let panel = Rect::from_min_max(
            Vec2::new(area.min.x + inset, area.max.y - 3.0 * inset - height),
            Vec2::new(area.min.x + 3.0 * inset + width, area.max.y - inset),
        );
        self.covered = panel;
        // The pages' names under it receive nothing.
        ui.block(panel);
        let inside = ui.panel(panel, PanelLevel::Second);
        let title = Rect::from_origin_size(inside.min, Vec2::new(inside.width(), row));
        let color = ui.styles().text.primary;
        ui.label(tr(done.label()), title, &title_font, color, Align::Start);
        let mut changed = [false; 2];
        for (index, value) in values.iter_mut().enumerate().take(count) {
            #[allow(clippy::cast_precision_loss, reason = "two rows")]
            let y = title.max.y + gap + (row + gap) * index as f32;
            let rect =
                Rect::from_origin_size(Vec2::new(inside.min.x, y), Vec2::new(inside.width(), row));
            changed[index] = field(index, value).show(ui, rect).changed;
        }
        if !changed.contains(&true) {
            return;
        }
        let change = match done.change {
            // An axis not edited keeps its length exactly.
            Change::Move(motion) => Change::Move(Vector::new(
                if changed[0] {
                    lengths.stored(values[0])
                } else {
                    motion.x
                },
                if changed[1] {
                    lengths.stored(values[1])
                } else {
                    motion.y
                },
            )),
            Change::Rotate(_) => Change::Rotate(values[0].to_radians()),
            Change::Scale(_) => Change::Scale(Vector::new(values[0], values[1])),
        };
        let (label, bounds) = (done.label(), done.bounds);
        if transform::redo(session, owner, label, bounds, done.added, change) {
            self.keep(Done { change, ..done }, session);
        }
    }
}

/// A field of the redo panel: `value`, named `name`, in `unit` with `decimals`.
fn redo_field<'a>(
    id: WidgetId,
    value: &'a mut f64,
    name: &'a str,
    (unit, decimals): (Option<&'a Unit>, usize),
) -> NumberField<'a, f64> {
    let field = NumberField::new(id, value).decimals(decimals).label(name);
    match unit {
        Some(unit) => field.unit(unit),
        None => field,
    }
}
