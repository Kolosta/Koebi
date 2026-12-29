//! How much room a node's field asks for. Widths do not follow the values, so that a node keeps
//! its width as they change: a number field takes room for the widest value its quantity
//! expects ([`widest`]), a dropdown for its widest choice, an object field for its narrowest
//! dropdown and its buttons, and fields right of their labels line up in one column
//! ([`Width::Beside`]).

use koebi_doc::Quantity;
use koebi_i18n::trc;
use koebi_ui::{Checkbox, Dropdown, NumberField, Ui, WidgetId};

use super::{Field, PARTS};
use crate::editors::choices;
use crate::editors::inputs::as_quantity;
use crate::editors::lengths::Lengths;
use crate::editors::node_graph::style::Style;
use crate::editors::object_field;

/// The widest value a number field of `quantity` expects, as it shows it (in the document's
/// unit, in degrees): what its room is measured with.
pub(in super::super) const fn widest(quantity: Quantity) -> f64 {
    match quantity {
        Quantity::Length => -1000.0,
        Quantity::Angle => -360.0,
        Quantity::Percent => 1.0,
        Quantity::Scalar => -100.0,
    }
}

/// The whole number a whole number field expects at widest.
const WHOLE_SAMPLE: f64 = -1000.0;

/// How many buttons an object field shows after its dropdown: it clears.
const OBJECT_BUTTONS: usize = object_field::buttons(true);

/// The room a row asks for inside a node's padding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in super::super) enum Width {
    /// The whole row's width.
    Row(f32),
    /// A label, then the label gap, then a field right of it: the node lines such fields up in
    /// one column, past the widest of their labels.
    Beside {
        /// The label's width.
        label: f32,
        /// The field's width.
        field: f32,
    },
}

/// The room the row of `field` asks for, its label `label`, inside a node's padding.
pub(in super::super) fn width(
    ui: &mut Ui<'_>,
    field: Field,
    label: &str,
    lengths: Lengths,
    style: &Style,
) -> Width {
    let font = &ui.styles().text.label;
    let id = WidgetId::new("node-field-measure");
    let whole = match field {
        Field::Number(quantity) => {
            let mut shown = 0.0;
            as_quantity(
                NumberField::new(id, &mut shown).label(label),
                quantity,
                lengths,
            )
            .width_for(ui, widest(quantity))
        }
        Field::Whole => {
            let mut shown = 0_i64;
            NumberField::new(id, &mut shown)
                .label(label)
                .width_for(ui, WHOLE_SAMPLE)
        }
        Field::Switch => {
            let mut checked = false;
            Checkbox::new(id, &mut checked).label(label).size(ui).x
        }
        Field::Color | Field::Text => {
            return Width::Beside {
                label: ui.text_width(label, font),
                field: style.field_min_width,
            };
        }
        // Its buttons, squares as high as the row, after the dropdown.
        Field::Object => {
            return Width::Beside {
                label: ui.text_width(label, font),
                field: style.object_min_width + OBJECT_BUTTONS as f32 * style.row_height,
            };
        }
        Field::Choice(kind) => {
            let (context, listed) = choices::of(kind);
            // Headings show in the open menu alone.
            let widest = (listed.iter())
                .filter(|&&(index, _)| index != choices::HEADING)
                .map(|&(_, name)| Dropdown::measure(ui, trc(context, name)).x)
                .fold(style.field_min_width, f32::max);
            return Width::Beside {
                label: ui.text_width(label, font),
                field: widest,
            };
        }
        Field::Vector(quantity) => {
            let mut widest_part = ui.text_width(label, font);
            for part in PARTS {
                let mut shown = 0.0;
                let field = NumberField::new(id, &mut shown).label(part);
                let width = as_quantity(field, quantity, lengths).width_for(ui, widest(quantity));
                widest_part = widest_part.max(width);
            }
            widest_part
        }
    };
    Width::Row(whole)
}
