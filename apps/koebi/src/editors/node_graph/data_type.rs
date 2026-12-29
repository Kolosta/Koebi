//! The Type row of a node whose kind belongs to a family of kinds (ADR 0039): a dropdown of
//! the family's data types, below the node's outputs.
//!
//! - **Choosing a type** gives the node its family's kind of that type in one step, *Type*
//!   ([`ops::set_data_type`]): it stays the node it was, selected or not, its values and links
//!   kept on the sockets of the same names. The choice is applied once the nodes are drawn, as
//!   the fields' answers are ([`States::apply`]), and waits as they do while a gesture runs.
//! - **Its width** is its widest type's, so that it asks for the same room whatever the type
//!   chosen.
//!
//! [`ops::set_data_type`]: koebi_doc::ops::set_data_type
//! [`States::apply`]: super::fields::States::apply

use koebi_core::Rect;
use koebi_doc::{KindFamily, KindRef, Node, SocketType, kinds};
use koebi_i18n::trc;
use koebi_ui::{Dropdown, MenuItem, Ui, WidgetId};

use super::fields::{self, States};
use super::style::Style;
use crate::editors::node_names;

/// The most types a family has room for in its menu.
const MAX: usize = 12;

/// The family of a node of `kind`, if it belongs to one: the nodes that show a Type row.
pub(super) fn family_of(kind: &KindRef) -> Option<&'static KindFamily> {
    match kind {
        KindRef::Static(kind) => kinds::family_of(kind),
        _ => None,
    }
}

/// The name of data type `ty`, translated: what the Type row shows.
pub(super) fn name(ty: SocketType) -> &'static str {
    match ty {
        SocketType::Float => trc("data type", "Number"),
        SocketType::Int => trc("data type", "Whole Number"),
        SocketType::Bool => trc("data type", "Boolean"),
        SocketType::Vector => trc("data type", "Vector"),
        SocketType::Color => trc("data type", "Color"),
        SocketType::Transform => trc("data type", "Transform"),
        SocketType::Geometry => trc("data type", "Geometry"),
        SocketType::Paint => trc("data type", "Paint"),
        SocketType::Layer => trc("data type", "Layer"),
        SocketType::Coverage => trc("data type", "Coverage"),
        // No family has these types: their names as sockets'.
        SocketType::Text | SocketType::Enum(_) | SocketType::Object | SocketType::Any => {
            node_names::type_name(ty)
        }
    }
}

/// The room the Type row of `family` asks for inside a node's padding: its widest type's.
pub(super) fn width(ui: &mut Ui<'_>, family: &KindFamily, style: &Style) -> f32 {
    (family.kinds.iter())
        .map(|&(ty, _)| Dropdown::measure(ui, name(ty)).x)
        .fold(style.field_min_width, f32::max)
}

/// Draws the Type row of `node`, whose kind belongs to `family`, in `place` (its line inside
/// the node's padding), its menu kept inside `bounds` (in the window), its id `id`; the type
/// chosen goes to `states`, applied once the nodes are drawn.
pub(super) fn draw(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (node, family): (&Node, &KindFamily),
    (place, bounds): (Rect, Rect),
    states: &mut States,
) {
    let KindRef::Static(kind) = node.kind() else {
        return;
    };
    let Some(current) = family.type_of(kind) else {
        return;
    };
    let items: [MenuItem<'static>; MAX] = core::array::from_fn(|at| {
        (family.kinds.get(at)).map_or(MenuItem::action(""), |&(ty, _)| {
            MenuItem::action(name(ty)).selected(ty == current)
        })
    });
    let listed = &items[..family.kinds.len().min(MAX)];
    let chosen = fields::dropdown(ui, id, (listed, name(current)), (place, bounds), states);
    let chosen = chosen.and_then(|index| family.kinds.get(index));
    if let Some(&(ty, _)) = chosen.filter(|&&(ty, _)| ty != current) {
        states.retype(node.id(), ty);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_family_fits_its_menu_and_names_each_type_apart() {
        for family in kinds::FAMILIES {
            assert!(family.kinds.len() <= MAX, "{}", family.name);
            for (at, &(ty, _)) in family.kinds.iter().enumerate() {
                let others = &family.kinds[at + 1..];
                assert!(others.iter().all(|&(other, _)| name(other) != name(ty)));
            }
        }
    }
}
