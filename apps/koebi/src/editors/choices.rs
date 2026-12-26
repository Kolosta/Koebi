//! The choices of the enumerations a node's inputs hold, as the editors name them, in the order
//! they list them ([`super::inputs`]): each variant's index ([`koebi_doc::SocketEnum::index`])
//! and its name, a message to translate in its enumeration's context; and what a dropdown of
//! one shows ([`Menu`]), the Properties editor's and the Node Graph's alike.

use koebi_doc::EnumKind;
use koebi_i18n::{nc_, trc};
use koebi_ui::MenuItem;

use super::blend_modes::{BLEND, BLENDS};

/// The choices of an enumeration: its names' context, then each variant's index and name.
pub(crate) type Choices = (&'static str, &'static [(u32, &'static str)]);

/// The most choices an enumeration has: the blend modes'.
pub(crate) const MAX: usize = BLENDS.len();

/// The blend modes, in [`BLENDS`]' order, by their indexes.
const BLEND_CHOICES: [(u32, &str); MAX] = {
    let mut choices = [(0, ""); MAX];
    let mut at = 0;
    while at < MAX {
        let (mode, name) = BLENDS[at];
        choices[at] = (mode as u32, name);
        at += 1;
    }
    choices
};

/// The choices of `kind`.
pub(crate) const fn of(kind: EnumKind) -> Choices {
    match kind {
        EnumKind::BlendMode => (BLEND, &BLEND_CHOICES),
        EnumKind::FillRule => (
            "fill rule",
            &[
                (0, nc_!("fill rule", "Non-Zero")),
                (1, nc_!("fill rule", "Even-Odd")),
            ],
        ),
        EnumKind::StrokeAlign => (
            "stroke align",
            &[
                (0, nc_!("stroke align", "Center")),
                (1, nc_!("stroke align", "Inside")),
                (2, nc_!("stroke align", "Outside")),
                (3, nc_!("stroke align", "Left")),
                (4, nc_!("stroke align", "Right")),
            ],
        ),
        EnumKind::StrokeCap => (
            "stroke cap",
            &[
                (0, nc_!("stroke cap", "Butt")),
                (1, nc_!("stroke cap", "Round")),
                (2, nc_!("stroke cap", "Square")),
                (3, nc_!("stroke cap", "Taper")),
            ],
        ),
        EnumKind::StrokeJoin => (
            "stroke join",
            &[
                (0, nc_!("stroke join", "Miter")),
                (1, nc_!("stroke join", "Round")),
                (2, nc_!("stroke join", "Bevel")),
            ],
        ),
        EnumKind::StrokeUnits => (
            "stroke units",
            &[
                (0, nc_!("stroke units", "Document")),
                (1, nc_!("stroke units", "View Pixels")),
            ],
        ),
        EnumKind::PatternClip => (
            "pattern clip",
            &[
                (0, nc_!("pattern clip", "Bounds")),
                (1, nc_!("pattern clip", "Outline")),
                (2, nc_!("pattern clip", "Stroke Inner Edge")),
                (3, nc_!("pattern clip", "Stroke Outer Edge")),
            ],
        ),
        EnumKind::PatternAnchor => (
            "pattern anchor",
            &[
                (0, nc_!("pattern anchor", "Object")),
                (1, nc_!("pattern anchor", "Document")),
            ],
        ),
        EnumKind::InstancedLayout => (
            "instanced layout",
            &[
                (0, nc_!("instanced layout", "Grid")),
                (1, nc_!("instanced layout", "Scatter")),
            ],
        ),
        EnumKind::ScatterMode => (
            "scatter mode",
            &[
                (0, nc_!("scatter mode", "By Distance")),
                (1, nc_!("scatter mode", "By Count")),
            ],
        ),
        // As drawing applications list them: what adds, what cuts, what keeps.
        EnumKind::BooleanOp => (
            "boolean operation",
            &[
                (0, nc_!("boolean operation", "Union")),
                (2, nc_!("boolean operation", "Difference")),
                (1, nc_!("boolean operation", "Intersection")),
                (3, nc_!("boolean operation", "Exclusion")),
            ],
        ),
        EnumKind::ArrayMode => (
            "array layout",
            &[
                (0, nc_!("array layout", "By Step")),
                (1, nc_!("array layout", "Line")),
                (2, nc_!("array layout", "Circle")),
            ],
        ),
        EnumKind::ArrayLine => (
            "array spacing",
            &[
                (0, nc_!("array spacing", "Relative")),
                (1, nc_!("array spacing", "Offset")),
                (2, nc_!("array spacing", "Endpoint")),
            ],
        ),
        EnumKind::ArraySpread => (
            "array spread",
            &[
                (0, nc_!("array spread", "Full Circle")),
                (1, nc_!("array spread", "Arc")),
                (2, nc_!("array spread", "By Angle")),
            ],
        ),
        EnumKind::AlongDistribution => (
            "along distribution",
            &[
                (0, nc_!("along distribution", "Count")),
                (1, nc_!("along distribution", "Spacing")),
                (2, nc_!("along distribution", "Gap")),
                (3, nc_!("along distribution", "Density")),
                (4, nc_!("along distribution", "Points")),
            ],
        ),
        EnumKind::AlongSide => (
            "along side",
            &[
                (0, nc_!("along side", "Center")),
                (1, nc_!("along side", "Left")),
                (2, nc_!("along side", "Right")),
            ],
        ),
    }
}

/// The name of `variant` of `kind`, translated: empty for one the enumeration does not list.
pub(crate) fn name(kind: EnumKind, variant: u32) -> &'static str {
    let (context, listed) = of(kind);
    (listed.iter())
        .find(|(index, _)| *index == variant)
        .map_or("", |(_, name)| trc(context, name))
}

/// What a dropdown of a choice shows: the choices translated, the chosen one marked, and the
/// chosen one's name. Built on the stack each frame it shows.
pub(crate) struct Menu {
    items: [MenuItem<'static>; MAX],
    listed: &'static [(u32, &'static str)],
    /// The name of the variant chosen, translated: empty for one the enumeration does not list.
    pub(crate) label: &'static str,
}

impl Menu {
    /// The dropdown of a choice of `kind`, `variant` chosen, marked as such unless the choice is
    /// mixed (`is_mixed`: the objects shown differ).
    pub(crate) fn of(kind: EnumKind, variant: u32, is_mixed: bool) -> Self {
        let (context, listed) = of(kind);
        let items = core::array::from_fn(|at| {
            listed
                .get(at)
                .map_or(MenuItem::action(""), |&(index, name)| {
                    let is_chosen = index == variant && !is_mixed;
                    MenuItem::action(trc(context, name)).selected(is_chosen)
                })
        });
        Self {
            items,
            listed,
            label: name(kind, variant),
        }
    }

    /// Its items, in the order of the choices.
    pub(crate) fn items(&self) -> &[MenuItem<'static>] {
        &self.items[..self.listed.len().min(MAX)]
    }

    /// The variant item `index` chooses, if any.
    pub(crate) fn variant(&self, index: usize) -> Option<u32> {
        self.listed.get(index).map(|&(variant, _)| variant)
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::{
        AlongDistribution, AlongSide, ArrayLine, ArrayMode, ArraySpread, BlendMode,
        InstancedLayout, PatternAnchor, PatternClip, ScatterMode, SocketEnum, StrokeAlign,
        StrokeCap, StrokeJoin, StrokeUnits,
    };
    use koebi_geom::{BooleanOp, FillRule};

    use super::*;

    /// Whether `kind`'s choices name each of `all`'s indexes once.
    fn names_every<T: SocketEnum>(all: &[T]) -> bool {
        let (_, choices) = of(T::KIND);
        assert!(
            choices.len() <= MAX,
            "{:?} has more choices than a menu",
            T::KIND
        );
        let mut named: Vec<u32> = choices.iter().map(|(index, _)| *index).collect();
        let mut indexes: Vec<u32> = all.iter().map(|variant| variant.index()).collect();
        named.sort_unstable();
        indexes.sort_unstable();
        named == indexes
    }

    #[test]
    fn every_enumeration_names_each_of_its_variants_once() {
        assert!(names_every(BlendMode::ALL));
        assert!(names_every(FillRule::ALL));
        assert!(names_every(StrokeAlign::ALL));
        assert!(names_every(StrokeCap::ALL));
        assert!(names_every(StrokeJoin::ALL));
        assert!(names_every(StrokeUnits::ALL));
        assert!(names_every(PatternClip::ALL));
        assert!(names_every(PatternAnchor::ALL));
        assert!(names_every(InstancedLayout::ALL));
        assert!(names_every(ScatterMode::ALL));
        assert!(names_every(BooleanOp::ALL));
        assert!(names_every(ArrayMode::ALL));
        assert!(names_every(ArrayLine::ALL));
        assert!(names_every(ArraySpread::ALL));
        assert!(names_every(AlongDistribution::ALL));
        assert!(names_every(AlongSide::ALL));
        assert_eq!(of(EnumKind::BlendMode).1[1].0, BlendMode::Multiply.index());
    }
}
