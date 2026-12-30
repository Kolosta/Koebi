//! The modifier kinds as the Modifiers tab ([`super`]) shows them: each one's name, icon and
//! fields, laid out as a panel shows a node's inputs ([`crate::editors::inputs`]).
//!
//! - **Transform:** its translation, rotation, scale and pivot; below, the transform it applies
//!   after them while one is set, in its location, rotation and scale.
//! - **Translate:** its translation; **Rotate:** its angle and its pivot; **Scale:** its scale and
//!   its pivot.
//! - **Boolean:** below its operand, its operation, then the fill rule both regions are read
//!   with.
//! - **Offset:** its distance, its joins and, for mitered ones, their limit; then its fill rule.
//! - **Array:** its layout and its count, then what that layout reads: a Transform's step; a
//!   line's spacing and the offset, the distance or the endpoint it reads, then how much more
//!   each copy turns and scales; a circle's radius, how its copies spread and over what, and
//!   whether they turn to face out.
//! - **Along Path:** below its content, how its groups spread, the count, spacing, gap or
//!   density that says it and the phase that moves them (none for one on each point); how each
//!   copy turns, scales and lies across the path; its groups' copies and their spacing and the
//!   trims; then how the copies composite.

use koebi_doc::kinds::{
    along_path, array, boolean, offset, rotate_geometry, scale_geometry, transform_geometry,
    translate_geometry,
};
use koebi_doc::{Document, NodeId, NodeKind, ops};
use koebi_i18n::{n_, nc_, trc};
use koebi_icons::IconId;

use super::super::picker::{self, Picked};
use crate::editors::inputs::{self, Field};

/// Mitered joins: an offset's miter limit shows for them.
const MITER: u32 = 0;

/// A Transform's fields: its own values, then the transform it applies after them, while one
/// is set.
const TRANSFORM: [Field; 5] = [
    Field::new(transform_geometry::TRANSLATION.index(), n_!("Translation")),
    Field::new(transform_geometry::ROTATION.index(), n_!("Rotation")),
    Field::new(transform_geometry::SCALE.index(), n_!("Scale")),
    Field::new(transform_geometry::PIVOT.index(), n_!("Pivot")),
    Field::new(transform_geometry::TRANSFORM.index(), n_!("Transform"))
        .when_set()
        .group(),
];

/// A Translate's field.
const TRANSLATE: [Field; 1] = [Field::new(
    translate_geometry::TRANSLATION.index(),
    n_!("Translation"),
)];

/// A Rotate's fields.
const ROTATE: [Field; 2] = [
    Field::new(rotate_geometry::ANGLE.index(), n_!("Angle")),
    Field::new(rotate_geometry::PIVOT.index(), n_!("Pivot")),
];

/// A Scale's fields.
const SCALE: [Field; 2] = [
    Field::new(scale_geometry::SCALE.index(), n_!("Scale")),
    Field::new(scale_geometry::PIVOT.index(), n_!("Pivot")),
];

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

/// An Array's layouts ([`koebi_doc::ArrayMode`]), a line's spacings ([`koebi_doc::ArrayLine`])
/// and a circle's spreads ([`koebi_doc::ArraySpread`]): what their fields show for.
const BY_STEP: u32 = 0;
const ON_A_LINE: u32 = 1;
const ON_A_CIRCLE: u32 = 2;
const RELATIVE: u32 = 0;
const BY_OFFSET: u32 = 1;
const TO_AN_END: u32 = 2;
const OVER_AN_ARC: u32 = 1;
const BY_ANGLE: u32 = 2;

/// An Array's fields: its layout and count, then each layout's own.
const ARRAY: [Field; 14] = {
    let (mode, line, spread) = (
        array::MODE.index(),
        array::LINE.index(),
        array::SPREAD.index(),
    );
    [
        Field::new(mode, n_!("Layout")),
        Field::new(array::COUNT.index(), n_!("Count")).min(1.0),
        // By a step.
        Field::new(array::STEP.index(), n_!("Step"))
            .when(mode, BY_STEP)
            .group(),
        // On a line.
        Field::new(line, n_!("Spacing"))
            .when(mode, ON_A_LINE)
            .group(),
        Field::new(array::FACTORS.index(), n_!("Relative Offset"))
            .when(mode, ON_A_LINE)
            .when(line, RELATIVE),
        Field::new(array::OFFSET.index(), n_!("Offset"))
            .when(mode, ON_A_LINE)
            .when(line, BY_OFFSET),
        Field::new(array::END.index(), nc_!("array", "Endpoint"))
            .context("array")
            .when(mode, ON_A_LINE)
            .when(line, TO_AN_END),
        Field::new(array::SPIN.index(), n_!("Rotation"))
            .when(mode, ON_A_LINE)
            .group(),
        Field::new(array::GROWTH.index(), n_!("Scale")).when(mode, ON_A_LINE),
        // On a circle.
        Field::new(array::RADIUS.index(), n_!("Radius"))
            .when(mode, ON_A_CIRCLE)
            .group(),
        Field::new(spread, n_!("Spread")).when(mode, ON_A_CIRCLE),
        Field::new(array::SWEEP.index(), n_!("Sweep"))
            .when(mode, ON_A_CIRCLE)
            .when(spread, OVER_AN_ARC),
        Field::new(array::ANGLE.index(), n_!("Angle"))
            .when(mode, ON_A_CIRCLE)
            .when(spread, BY_ANGLE),
        Field::new(array::ALIGN.index(), n_!("Align to Circle"))
            .when(mode, ON_A_CIRCLE)
            .group(),
    ]
};

/// An Along Path's distributions ([`koebi_doc::AlongDistribution`]) and sides
/// ([`koebi_doc::AlongSide`]): what their fields show for.
const BY_COUNT: u32 = 0;
const BY_SPACING: u32 = 1;
const BY_GAP: u32 = 2;
const BY_DENSITY: u32 = 3;
const ON_EACH_POINT: u32 = 4;
const ON_THE_PATH: u32 = 0;

/// An Along Path's fields, below its content: how its groups spread, how each copy lies, its
/// groups and trims, then how the copies composite. Its lengths are never negative: their
/// direction is the side's.
const ALONG_PATH: [Field; 17] = {
    let (distribution, side) = (along_path::DISTRIBUTION.index(), along_path::SIDE.index());
    [
        Field::new(distribution, n_!("Distribution")),
        Field::new(along_path::COUNT.index(), n_!("Count"))
            .when(distribution, BY_COUNT)
            .min(1.0),
        Field::new(along_path::SPACING.index(), n_!("Spacing"))
            .when(distribution, BY_SPACING)
            .min(0.0),
        Field::new(along_path::GAP.index(), n_!("Gap"))
            .when(distribution, BY_GAP)
            .min(0.0),
        Field::new(along_path::DENSITY.index(), n_!("Density"))
            .when(distribution, BY_DENSITY)
            .min(0.0),
        Field::new(along_path::PHASE.index(), n_!("Phase")).unless(distribution, ON_EACH_POINT),
        // Each copy.
        Field::new(along_path::ALIGN.index(), n_!("Align to Path")).group(),
        Field::new(along_path::ROTATION.index(), n_!("Rotation")),
        Field::new(along_path::SCALE.index(), n_!("Scale")),
        Field::new(side, n_!("Side")).group(),
        Field::new(along_path::OFFSET.index(), n_!("Offset"))
            .unless(side, ON_THE_PATH)
            .min(0.0),
        // Groups and trims.
        Field::new(along_path::GROUP_COUNT.index(), n_!("Copies per Group"))
            .group()
            .min(1.0),
        Field::new(along_path::GROUP_PITCH.index(), n_!("Spacing in Group")).min(0.0),
        Field::new(along_path::START_TRIM.index(), n_!("Start Trim")).min(0.0),
        Field::new(along_path::END_TRIM.index(), n_!("End Trim")).min(0.0),
        // Compositing.
        Field::new(along_path::BLEND.index(), n_!("Blend Mode")).group(),
        Field::new(along_path::OPACITY.index(), n_!("Opacity")),
    ]
};

/// A modifier kind as the tab shows it.
pub(super) struct Kind {
    /// Its nodes' kind.
    pub(super) node: &'static NodeKind,
    /// Its name, to translate in the context of modifiers' names ([`Self::name`]).
    name: &'static str,
    /// Its icon.
    pub(super) icon: IconId,
    /// Its fields.
    pub(super) fields: &'static [Field],
    /// The object it reads, shown above its fields.
    pub(super) picked: Option<&'static Picked>,
}

impl Kind {
    /// Its name in the interface's language: its panel's title and its entry in Add Modifier.
    pub(super) fn name(&self) -> &'static str {
        trc("modifier", self.name)
    }
}

/// The modifier kinds, in Add Modifier's order ([`ops::MODIFIERS`]).
pub(super) static KINDS: [Kind; ops::MODIFIERS.len()] = [
    Kind {
        node: transform_geometry::KIND,
        name: nc_!("modifier", "Transform"),
        icon: koebi_icons::modifiers::TRANSFORM,
        fields: &TRANSFORM,
        picked: None,
    },
    Kind {
        node: translate_geometry::KIND,
        name: nc_!("modifier", "Translate"),
        icon: koebi_icons::modifiers::TRANSLATE,
        fields: &TRANSLATE,
        picked: None,
    },
    Kind {
        node: rotate_geometry::KIND,
        name: nc_!("modifier", "Rotate"),
        icon: koebi_icons::modifiers::ROTATE,
        fields: &ROTATE,
        picked: None,
    },
    Kind {
        node: scale_geometry::KIND,
        name: nc_!("modifier", "Scale"),
        icon: koebi_icons::modifiers::SCALE,
        fields: &SCALE,
        picked: None,
    },
    Kind {
        node: boolean::KIND,
        name: nc_!("modifier", "Boolean"),
        icon: koebi_icons::modifiers::BOOLEAN,
        fields: &BOOLEAN,
        picked: Some(&picker::OPERAND),
    },
    Kind {
        node: offset::KIND,
        name: nc_!("modifier", "Offset"),
        icon: koebi_icons::modifiers::OFFSET,
        fields: &OFFSET,
        picked: None,
    },
    Kind {
        node: array::KIND,
        name: nc_!("modifier", "Array"),
        icon: koebi_icons::modifiers::ARRAY,
        fields: &ARRAY,
        picked: None,
    },
    Kind {
        node: along_path::KIND,
        name: nc_!("modifier", "Along Path"),
        icon: koebi_icons::modifiers::ALONG_PATH,
        fields: &ALONG_PATH,
        picked: Some(&picker::CONTENT),
    },
];

// Every layout fits a panel's states.
const _: () = assert!(
    TRANSFORM.len() <= inputs::MAX_FIELDS
        && TRANSLATE.len() <= inputs::MAX_FIELDS
        && ROTATE.len() <= inputs::MAX_FIELDS
        && SCALE.len() <= inputs::MAX_FIELDS
        && BOOLEAN.len() <= inputs::MAX_FIELDS
        && OFFSET.len() <= inputs::MAX_FIELDS
        && ARRAY.len() <= inputs::MAX_FIELDS
        && ALONG_PATH.len() <= inputs::MAX_FIELDS
);

/// How the tab shows modifier node `node` of `document`; `None` for a node that is none.
pub(super) fn of(document: &Document, node: NodeId) -> Option<&'static Kind> {
    let id = document.graph().node(node)?.kind().id();
    KINDS.iter().find(|kind| kind.node.id == id)
}

#[cfg(test)]
mod tests {
    use koebi_doc::{
        AlongDistribution, AlongSide, ArrayLine, ArrayMode, ArraySpread, SocketEnum, SocketType,
        StrokeJoin,
    };

    use super::*;

    #[test]
    fn the_tab_shows_every_modifier_kind_in_add_modifier_s_order() {
        for (kind, offered) in KINDS.iter().zip(ops::MODIFIERS) {
            assert_eq!(kind.node.id, offered.id);
        }
        assert_eq!(StrokeJoin::Miter.index(), MITER);
        let modes = [ArrayMode::Transform, ArrayMode::Line, ArrayMode::Circle];
        assert_eq!(
            modes.map(ArrayMode::index),
            [BY_STEP, ON_A_LINE, ON_A_CIRCLE]
        );
        let lines = [ArrayLine::Relative, ArrayLine::Offset, ArrayLine::Endpoint];
        assert_eq!(
            lines.map(ArrayLine::index),
            [RELATIVE, BY_OFFSET, TO_AN_END]
        );
        let spreads = [ArraySpread::Arc, ArraySpread::Step];
        assert_eq!(spreads.map(ArraySpread::index), [OVER_AN_ARC, BY_ANGLE]);
        let distributions = [
            AlongDistribution::Count,
            AlongDistribution::Spacing,
            AlongDistribution::Gap,
            AlongDistribution::Density,
            AlongDistribution::Points,
        ];
        assert_eq!(
            distributions.map(AlongDistribution::index),
            [BY_COUNT, BY_SPACING, BY_GAP, BY_DENSITY, ON_EACH_POINT]
        );
        assert_eq!(AlongSide::Center.index(), ON_THE_PATH);
    }

    #[test]
    fn every_input_with_a_value_of_its_own_has_a_field_once() {
        // A Boolean's operand and space come by link: its operand row picks the one, its object
        // gives the other. What a modifier changes comes by link too: geometry, or a layer; so
        // do an Along Path's path, its object's, and content, which its content row picks.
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
                .filter(|decl| !matches!(decl.ty, SocketType::Geometry | SocketType::Layer))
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
