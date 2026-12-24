//! The modifier kinds as the Modifiers tab ([`super`]) shows them: each one's name, icon and
//! fields, laid out as a panel shows a node's inputs ([`crate::editors::inputs`]).
//!
//! - **Transform:** its transform, in its location, rotation and scale.
//! - **Boolean:** below its operand, its operation, then the fill rule both regions are read
//!   with.
//! - **Offset:** its distance, its joins and, for mitered ones, their limit; then its fill rule.

use koebi_doc::kinds::{boolean, offset, transform_geometry};
use koebi_doc::{Document, NodeId, NodeKind, ops};
use koebi_i18n::{n_, nc_};
use koebi_icons::IconId;

use crate::editors::inputs::{self, Field};

/// Mitered joins: an offset's miter limit shows for them.
const MITER: u32 = 0;

/// A Transform's fields: its transform, in its location, rotation and scale.
const TRANSFORM: [Field; 1] = [Field::new(
    transform_geometry::TRANSFORM.index(),
    n_!("Transform"),
)];

/// A Boolean's fields, below its operand.
const BOOLEAN: [Field; 2] = [
    Field::new(boolean::OPERATION.index(), n_!("Operation")),
    Field::new(boolean::RULE.index(), n_!("Fill Rule")).group(),
];

/// An Offset's fields.
const OFFSET: [Field; 4] = {
    let join = offset::JOIN.index();
    [
        Field::new(offset::DISTANCE.index(), n_!("Distance")),
        Field::new(join, nc_!("stroke", "Join"))
            .context("stroke")
            .group(),
        Field::new(offset::MITER_LIMIT.index(), n_!("Miter Limit"))
            .when(join, MITER)
            .min(1.0),
        Field::new(offset::RULE.index(), n_!("Fill Rule")).group(),
    ]
};

/// A modifier kind as the tab shows it.
pub(super) struct Kind {
    /// Its nodes' kind.
    pub(super) node: &'static NodeKind,
    /// Its name, to translate: its panel's title and its entry in Add Modifier.
    pub(super) name: &'static str,
    /// Its icon.
    pub(super) icon: IconId,
    /// Its fields.
    pub(super) fields: &'static [Field],
}

/// The modifier kinds, in Add Modifier's order ([`ops::MODIFIERS`]).
pub(super) static KINDS: [Kind; ops::MODIFIERS.len()] = [
    Kind {
        node: transform_geometry::KIND,
        name: n_!("Transform"),
        icon: koebi_icons::modifiers::TRANSFORM,
        fields: &TRANSFORM,
    },
    Kind {
        node: boolean::KIND,
        name: n_!("Boolean"),
        icon: koebi_icons::modifiers::BOOLEAN,
        fields: &BOOLEAN,
    },
    Kind {
        node: offset::KIND,
        name: n_!("Offset"),
        icon: koebi_icons::modifiers::OFFSET,
        fields: &OFFSET,
    },
];

// Every layout fits a panel's states.
const _: () = assert!(
    TRANSFORM.len() <= inputs::MAX_FIELDS
        && BOOLEAN.len() <= inputs::MAX_FIELDS
        && OFFSET.len() <= inputs::MAX_FIELDS
);

/// How the tab shows modifier node `node` of `document`; `None` for a node that is none.
pub(super) fn of(document: &Document, node: NodeId) -> Option<&'static Kind> {
    let id = document.graph().node(node)?.kind().id();
    KINDS.iter().find(|kind| kind.node.id == id)
}

#[cfg(test)]
mod tests {
    use koebi_doc::{SocketEnum, SocketType, StrokeJoin};

    use super::*;

    #[test]
    fn the_tab_shows_every_modifier_kind_in_add_modifier_s_order() {
        for (kind, offered) in KINDS.iter().zip(ops::MODIFIERS) {
            assert_eq!(kind.node.id, offered.id);
        }
        assert_eq!(StrokeJoin::Miter.index(), MITER);
    }

    #[test]
    fn every_input_with_a_value_of_its_own_has_a_field_once() {
        // A Boolean's operand and space come by link: its operand row picks the one, its object
        // gives the other.
        for kind in &KINDS {
            let by_link: &[usize] = if kind.node.id == boolean::KIND.id {
                &[boolean::SPACE.index()]
            } else {
                &[]
            };
            let mut inputs: Vec<usize> = kind.fields.iter().map(Field::input).collect();
            inputs.sort_unstable();
            let wanted: Vec<usize> = (kind.node.inputs.iter())
                .filter(|decl| !by_link.contains(&decl.index))
                .filter(|decl| !matches!(decl.ty, SocketType::Geometry))
                .map(|decl| decl.index)
                .collect();
            assert_eq!(inputs, wanted, "{}", kind.node.id);
            for (at, field) in kind.fields.iter().enumerate() {
                for read in field.reads() {
                    let above = kind.fields[..at].iter().any(|other| other.input() == read);
                    assert!(
                        above,
                        "{}: field {at} reads input {read} below it",
                        kind.node.id
                    );
                }
            }
        }
    }
}
