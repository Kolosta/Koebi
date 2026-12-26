//! The fields of numbers and choices ([`super`]): a number in a number field, read as its
//! quantity (a length in the document's unit, an angle in degrees, a share on a bar from 0 to
//! 1), and a choice in a dropdown of its names ([`super::choices`]). Either shows mixed when the
//! nodes edited differ in it.

use koebi_core::Rect;
use koebi_core::expr::{DEGREE, Unit};
use koebi_doc::{EnumKind, Quantity, Value};
use koebi_ui::{BarMapping, Dropdown, MenuState, NumberField, Ui, WidgetId};

use super::Shown;
use crate::editors::choices;
use crate::editors::lengths::Lengths;
use crate::editors::placement::Editing;

/// How many of an input's own units one of a field of `quantity` counts: a length in the
/// document's unit, an angle in degrees.
pub(crate) fn per_shown(quantity: Quantity, lengths: Lengths) -> f64 {
    match quantity {
        Quantity::Length => lengths.per_unit,
        Quantity::Angle => 1.0_f64.to_radians(),
        Quantity::Percent | Quantity::Scalar => 1.0,
    }
}

/// The decimals and the unit a number of `quantity` shows with, counted as [`per_shown`] says:
/// a length's in the document's unit, an angle's in degrees.
pub(crate) const fn notation(
    quantity: Quantity,
    lengths: Lengths,
) -> (usize, Option<&'static Unit>) {
    match quantity {
        Quantity::Length => (lengths.decimals, Some(lengths.unit)),
        Quantity::Angle => (2, Some(&DEGREE)),
        Quantity::Percent | Quantity::Scalar => (3, None),
    }
}

/// `field` set up to show a number of `quantity`: its unit, its decimals ([`notation`]), a bar
/// for a share.
pub(crate) fn as_quantity(
    field: NumberField<'_, f64>,
    quantity: Quantity,
    lengths: Lengths,
) -> NumberField<'_, f64> {
    let (decimals, unit) = notation(quantity, lengths);
    let field = field.decimals(decimals);
    let field = match unit {
        Some(unit) => field.unit(unit),
        None => field,
    };
    if quantity == Quantity::Percent {
        field.range(0.0, 1.0).bar(BarMapping::Linear)
    } else {
        field
    }
}

/// The number field of a number input in `rect`, holding `number` (in the input's own units),
/// shown as its `quantity` reads.
pub(super) fn number_field(
    ui: &mut Ui<'_>,
    measured: (Rect, Quantity, Lengths),
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    number: f64,
) {
    let value = |number, _: &Value| Some(Value::Float(number));
    number_part(ui, measured, editing, shown, (number, value));
}

/// The number field of `number` (in the input's own units) in `rect`, shown as `quantity`
/// reads; `value` makes a node's value of the input from the number set and the value the node
/// shows: a vector's other part kept.
pub(super) fn number_part(
    ui: &mut Ui<'_>,
    (rect, quantity, lengths): (Rect, Quantity, Lengths),
    editing: &mut Editing<'_>,
    shown: Shown<'_>,
    (number, value): (f64, impl Fn(f64, &Value) -> Option<Value>),
) {
    let per = per_shown(quantity, lengths);
    let mut shown_value = number / per;
    let enabled = editing.session.may_edit(editing.owner) && !shown.is_fixed;
    let built = NumberField::new(shown.key, &mut shown_value)
        .enabled(enabled)
        .mixed(shown.is_mixed);
    let built = as_quantity(built, quantity, lengths);
    let built = match shown.field.min {
        Some(min) => built.min(min / per),
        None => built,
    };
    let response = built.show(ui, rect);
    let set = shown_value * per;
    let (target, input) = (shown.target, shown.field.input);
    editing.edits.answer(
        editing.session,
        editing.owner,
        shown.key,
        shown.field.label,
        response,
        |document| target.edit(document, input, |current| value(set, current)),
    );
}

/// The dropdown of an input holding the choice `variant` of `enumeration` in `rect`, its menu
/// kept in `menu`, mixed when the nodes edited differ: the choice made, if any.
pub(super) fn dropdown(
    ui: &mut Ui<'_>,
    (key, rect, window): (WidgetId, Rect, Rect),
    editing: &Editing<'_>,
    menu: &mut MenuState,
    (enumeration, variant, shown): (EnumKind, u32, &Shown<'_>),
) -> Option<u32> {
    let choices = choices::Menu::of(enumeration, variant, shown.is_mixed);
    let idle = editing.session.owner().is_none();
    let choice = Dropdown::new(key, menu, choices.items())
        .label(choices.label)
        .mixed(shown.is_mixed)
        .enabled(idle && !shown.is_fixed)
        .show(ui, rect, window)?;
    choices.variant(choice.index())
}
