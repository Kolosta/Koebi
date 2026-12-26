//! The fields of the inputs no link enters, as the Node Graph's nodes show them: each input's
//! own value in the field of its type, as the Properties editor shows it ([`super::super::inputs`]).
//! They are read-only for now: editing them in the graph comes with linking (#405, part 3).
//!
//! - **By type:** a number in a number field, its label inside, read as its quantity (a length
//!   in the document's unit, an angle in degrees, a share on a bar from 0 to 1); a whole number;
//!   a switch in a checkbox beside its label; a color in a color field and a choice in a dropdown,
//!   each right of its label; a vector in two number fields, X and Y, on the lines below its
//!   label. Other types (geometry, paints, layers, coverage, transforms, text) have no field in a
//!   node: their sockets take links.
//! - **Widths** do not follow the values, so that a node keeps its width as they change: a number
//!   field takes room for the widest value its quantity expects ([`widest`]), a dropdown for its
//!   widest choice.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::{EnumKind, Node, Quantity, SocketType, Value};
use koebi_i18n::trc;
use koebi_ui::{
    Align, Checkbox, ColorField, ColorFieldState, Dropdown, MenuState, NumberField, Ui, WidgetId,
};

use super::style::Style;
use crate::editors::choices;
use crate::editors::inputs::{as_quantity, per_shown};
use crate::editors::lengths::Lengths;

/// The field an input with no link shows its value in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    /// A number in a number field, its label inside, read as `quantity`.
    Number(Quantity),
    /// A whole number in a number field, its label inside.
    Whole,
    /// A switch in a checkbox beside its label.
    Switch,
    /// A color in a color field, right of its label.
    Color,
    /// A choice of `EnumKind` in a dropdown, right of its label.
    Choice(EnumKind),
    /// A vector in two number fields, X and Y, read as `quantity`, on the lines below its label.
    Vector(Quantity),
}

impl Field {
    /// The field of an input of type `ty`, taking several links or not, read as `quantity`;
    /// `None` for a type a node shows no field of.
    pub(super) const fn of(ty: SocketType, is_multi: bool, quantity: Quantity) -> Option<Self> {
        if is_multi {
            return None;
        }
        match ty {
            SocketType::Float => Some(Self::Number(quantity)),
            SocketType::Int => Some(Self::Whole),
            SocketType::Bool => Some(Self::Switch),
            SocketType::Color => Some(Self::Color),
            SocketType::Enum(kind) => Some(Self::Choice(kind)),
            SocketType::Vector => Some(Self::Vector(quantity)),
            SocketType::Transform
            | SocketType::Geometry
            | SocketType::Paint
            | SocketType::Layer
            | SocketType::Coverage
            | SocketType::Text
            | SocketType::Any => None,
        }
    }

    /// How many lines its row takes: a vector's label, then its two parts.
    pub(super) const fn lines(self) -> usize {
        match self {
            Self::Vector(_) => 3,
            _ => 1,
        }
    }
}

/// What the fields keep between frames. Read-only, their menus and pickers never open: one
/// state serves them all.
#[derive(Clone, Debug, Default)]
pub(super) struct States {
    menu: MenuState,
    color: ColorFieldState,
}

/// The widest value a number field of `quantity` expects, as it shows it (in the document's
/// unit, in degrees): what its room is measured with.
const fn widest(quantity: Quantity) -> f64 {
    match quantity {
        Quantity::Length => -1000.0,
        Quantity::Angle => -360.0,
        Quantity::Percent => 1.0,
        Quantity::Scalar => -100.0,
    }
}

/// The labels of a vector's parts, in order.
const PARTS: [&str; 2] = ["X", "Y"];

/// The whole number a whole number field expects at widest.
const WHOLE_SAMPLE: f64 = -1000.0;

/// The width the row of `field` asks for, its label `label`, inside a node's padding.
pub(super) fn width(
    ui: &mut Ui<'_>,
    field: Field,
    label: &str,
    lengths: Lengths,
    style: &Style,
) -> f32 {
    let font = &ui.styles().text.label;
    let id = WidgetId::new("node-field-measure");
    match field {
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
        Field::Color => ui.text_width(label, font) + style.label_gap + style.field_min_width,
        Field::Choice(kind) => {
            let (context, listed) = choices::of(kind);
            let widest = listed
                .iter()
                .map(|&(_, name)| Dropdown::measure(ui, trc(context, name)).x)
                .fold(style.field_min_width, f32::max);
            ui.text_width(label, font) + style.label_gap + widest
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
    }
}

/// Draws the field of input `input` of `node`, `label` its label, in `rect` (its row inside the
/// node's padding, its lines [`Style::row_height`] high and a row gap apart), its menu or picker
/// kept inside `bounds` (in the window), its id `id`, read-only; lengths read as `lengths`.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (node, input, field): (&Node, usize, Field),
    label: &str,
    (rect, bounds): (Rect, Rect),
    style: &Style,
    (lengths, states): (Lengths, &mut States),
) {
    let line = |at: usize| {
        #[allow(clippy::cast_precision_loss, reason = "three lines at most")]
        let top = rect.min.y + at as f32 * (style.row_height + style.row_gap);
        Rect::from_min_max(
            Vec2::new(rect.min.x, top),
            Vec2::new(rect.max.x, top + style.row_height),
        )
    };
    let font = &ui.styles().text.label;
    let value = node.input(input);
    match (field, value) {
        (Field::Number(quantity), Some(&Value::Float(stored))) => {
            let mut shown = shown_number(stored, quantity, lengths);
            as_quantity(
                NumberField::new(id, &mut shown).label(label),
                quantity,
                lengths,
            )
            .enabled(false)
            .show(ui, line(0));
        }
        (Field::Whole, Some(&Value::Int(whole))) => {
            let mut shown = whole;
            NumberField::new(id, &mut shown)
                .label(label)
                .enabled(false)
                .show(ui, line(0));
        }
        (Field::Switch, Some(&Value::Bool(on))) => {
            let mut checked = on;
            Checkbox::new(id, &mut checked)
                .label(label)
                .enabled(false)
                .show(ui, line(0));
        }
        (Field::Color, Some(&Value::Color(linear))) => {
            let (text, at) = beside(ui, line(0), label, style);
            ui.label(label, text, font, style.text, Align::Start);
            let mut color: Color = linear.to_srgb();
            ColorField::new(id, &mut color, &mut states.color)
                .enabled(false)
                .show(ui, at, bounds);
        }
        (Field::Choice(kind), Some(&Value::Enum(_, variant))) => {
            let (text, at) = beside(ui, line(0), label, style);
            ui.label(label, text, font, style.text, Align::Start);
            let (context, listed) = choices::of(kind);
            let chosen = listed
                .iter()
                .find(|(index, _)| *index == variant)
                .map_or("", |(_, name)| trc(context, name));
            // Read-only, its menu never opens: no items until editing in the graph comes.
            Dropdown::new(id, &mut states.menu, &[])
                .label(chosen)
                .enabled(false)
                .show(ui, at, bounds);
        }
        (Field::Vector(quantity), Some(&Value::Vector(vector))) => {
            ui.label(label, line(0), font, style.text, Align::Start);
            for (part, (name, stored)) in PARTS.into_iter().zip([vector.x, vector.y]).enumerate() {
                let mut shown = shown_number(stored, quantity, lengths);
                as_quantity(
                    NumberField::new(id.with(part as u64), &mut shown).label(name),
                    quantity,
                    lengths,
                )
                .enabled(false)
                .show(ui, line(part + 1));
            }
        }
        // A value of another type than its socket's (a node of a newer version): no field.
        _ => {}
    }
}

/// `stored`, a number in the input's own units, as a field of `quantity` shows it.
fn shown_number(stored: f64, quantity: Quantity, lengths: Lengths) -> f64 {
    stored / per_shown(quantity, lengths)
}

/// Where a label and the field right of it lie in `line`: the label as wide as it is, the field
/// in the rest, at least as wide as fields beside labels are.
fn beside(ui: &mut Ui<'_>, line: Rect, label: &str, style: &Style) -> (Rect, Rect) {
    let font = &ui.styles().text.label;
    let start = (line.min.x + ui.text_width(label, font) + style.label_gap)
        .min(line.max.x - style.field_min_width)
        .max(line.min.x);
    (
        Rect::from_min_max(line.min, Vec2::new(start - style.label_gap, line.max.y)),
        Rect::from_min_max(Vec2::new(start, line.min.y), line.max),
    )
}

#[cfg(test)]
mod tests {
    use koebi_core::expr::MILLIMETER;
    use koebi_doc::EnumKind;

    use super::*;

    #[test]
    fn types_with_a_value_have_a_field_and_vectors_take_three_lines() {
        let field = |ty| Field::of(ty, false, Quantity::Scalar);
        assert_eq!(
            field(SocketType::Float),
            Some(Field::Number(Quantity::Scalar))
        );
        assert_eq!(field(SocketType::Bool), Some(Field::Switch));
        assert_eq!(field(SocketType::Geometry), None);
        assert_eq!(field(SocketType::Transform), None);
        assert_eq!(Field::of(SocketType::Float, true, Quantity::Scalar), None);
        assert_eq!(field(SocketType::Vector).map(Field::lines), Some(3));
        assert_eq!(field(SocketType::Color).map(Field::lines), Some(1));
        assert_eq!(
            field(SocketType::Enum(EnumKind::BlendMode)),
            Some(Field::Choice(EnumKind::BlendMode))
        );
        assert_eq!(field(SocketType::Int), Some(Field::Whole));
    }

    #[test]
    fn fields_show_numbers_in_their_quantitys_units() {
        let lengths = Lengths::of(&MILLIMETER);
        let half_turn = shown_number(core::f64::consts::PI, Quantity::Angle, lengths);
        assert!((half_turn - 180.0).abs() < 1e-9);
        assert!((shown_number(2.5, Quantity::Length, lengths) - 2.5).abs() < 1e-9);
        assert!((shown_number(0.25, Quantity::Percent, lengths) - 0.25).abs() < 1e-9);
    }
}
