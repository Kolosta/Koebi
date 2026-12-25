//! The New Objects panel of a Fill or Stroke editor ([`super`]), shown while nothing is
//! selected: what new objects are painted with, the session's default style
//! ([`koebi_doc::session::DefaultStyle`]), which the viewport header's chips set too.
//!
//! - **Fill:** its color, then *No fill*. **Stroke:** its color and its width, in the document's
//!   unit, then *No stroke*.
//! - **Painting nothing** keeps the color and the width the panel showed, for when it paints
//!   again: a color picked, or a width set, paints again.
//! - **The default style is the session's**, not the document's: a change is no undo step.

use koebi_core::{LinearRgba, Rect};
use koebi_doc::Session;
use koebi_doc::ops::PaintFamily;
use koebi_doc::session::{DefaultStroke, DefaultStyle};
use koebi_i18n::tr;
use koebi_ui::{Checkbox, ColorField, ColorFieldState, NumberField, Ui, WidgetId};

use crate::editors::lengths::Lengths;
use crate::editors::panels::group;

/// The ids of the panel's fields, under its own.
pub(super) mod ids {
    /// The color.
    pub(in super::super) const COLOR: u64 = 0;
    /// The stroke's width.
    pub(in super::super) const WIDTH: u64 = 1;
    /// *No fill* or *No stroke*.
    pub(in super::super) const NONE: u64 = 2;
}

/// What the panel keeps between frames: its picker, and the fill's color and the stroke it
/// shows while the style paints nothing, the default style's at first.
#[derive(Clone, Debug)]
pub(super) struct Kept {
    picker: ColorFieldState,
    fill: LinearRgba,
    stroke: DefaultStroke,
}

impl Default for Kept {
    fn default() -> Self {
        let style = DefaultStyle::default();
        Self {
            picker: ColorFieldState::new(),
            fill: style.fill.unwrap_or(LinearRgba::new(0.5, 0.5, 0.5, 1.0)),
            stroke: style.stroke.unwrap_or(DefaultStroke {
                color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
                width: 1.0,
            }),
        }
    }
}

impl Kept {
    /// The color it shows for the paint of `family`.
    fn color(&mut self, family: PaintFamily) -> &mut LinearRgba {
        match family {
            PaintFamily::Fills => &mut self.fill,
            PaintFamily::Strokes => &mut self.stroke.color,
        }
    }
}

/// The content of the New Objects panel in `rect`, under `id`, for the paint of `family`,
/// editing `session`'s default style; its picker opens inside `window`. Returns its height.
pub(super) fn panel(
    ui: &mut Ui<'_>,
    (id, rect, window): (WidgetId, Rect, Rect),
    session: &mut Session,
    kept: &mut Kept,
    family: PaintFamily,
) -> f32 {
    let style = session.context().style;
    // What new objects are painted with; the color and width kept while they are not.
    let is_painted = match family {
        PaintFamily::Fills => style.fill.inspect(|&color| kept.fill = color).is_some(),
        PaintFamily::Strokes => style
            .stroke
            .inspect(|&stroke| kept.stroke = stroke)
            .is_some(),
    };
    let mut rows = group(ui, rect);
    let mut is_changed = false;
    let mut is_unpainted = !is_painted;
    let at = rows.row(ui, tr("Color"));
    let mut picked = kept.color(family).to_srgb();
    let response =
        ColorField::new(id.with(ids::COLOR), &mut picked, &mut kept.picker).show(ui, at, window);
    if response.changed {
        // A color picked paints.
        *kept.color(family) = picked.to_linear();
        (is_changed, is_unpainted) = (true, false);
    }
    if family == PaintFamily::Strokes {
        let lengths = Lengths::of_document(session.document());
        let at = rows.row(ui, tr("Width"));
        let mut shown = lengths.shown(kept.stroke.width);
        let field = NumberField::new(id.with(ids::WIDTH), &mut shown).min(0.0);
        if lengths.field(field).show(ui, at).changed {
            kept.stroke.width = lengths.stored(shown);
            (is_changed, is_unpainted) = (true, false);
        }
    }
    rows.start_group();
    let label = match family {
        PaintFamily::Fills => tr("No fill"),
        PaintFamily::Strokes => tr("No stroke"),
    };
    is_changed |= Checkbox::new(id.with(ids::NONE), &mut is_unpainted)
        .label(label)
        .show(ui, rows.wide_row())
        .changed;
    if is_changed {
        let style = &mut session.context_mut().style;
        match family {
            PaintFamily::Fills => style.fill = (!is_unpainted).then_some(kept.fill),
            PaintFamily::Strokes => style.stroke = (!is_unpainted).then_some(kept.stroke),
        }
    }
    rows.height()
}
