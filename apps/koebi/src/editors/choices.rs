//! The choices of the enumerations a node's inputs hold, as the editors name them, in the order
//! they list them ([`super::inputs`]): each variant's index ([`koebi_doc::SocketEnum::index`])
//! and its name, a message to translate in its enumeration's context, long lists under the
//! headings of their groups ([`HEADING`]); and what a dropdown of one shows ([`Menu`]), the
//! Properties editor's and the Node Graph's alike.

use koebi_doc::EnumKind;
use koebi_i18n::{nc_, trc};
use koebi_ui::MenuItem;

use super::blend_modes::{BLEND, BLENDS};

mod nodes;

/// The choices of an enumeration: its names' context, then each variant's index and name.
pub(crate) type Choices = (&'static str, &'static [(u32, &'static str)]);

/// The most entries an enumeration's choices hold, headings included: the math operations'.
pub(crate) const MAX: usize = nodes::MATH.len();
const _: () = assert!(BLENDS.len() <= MAX && nodes::VECTOR_MATH.len() <= MAX);

/// The index of a heading among an enumeration's choices: a title above the variants after it,
/// which no click chooses.
pub(crate) const HEADING: u32 = u32::MAX;

/// The context of the headings' names (`nc_!("choice heading", ..)`), whatever their
/// enumeration's: titles of groups, which translators tell from the variants' names.
const HEADINGS: &str = "choice heading";

/// The blend modes, in [`BLENDS`]' order, by their indexes.
const BLEND_CHOICES: [(u32, &str); BLENDS.len()] = {
    let mut choices = [(0, ""); BLENDS.len()];
    let mut at = 0;
    while at < BLENDS.len() {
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
        EnumKind::MathOp => ("math operation", &nodes::MATH),
        EnumKind::VectorMathOp => ("vector math operation", &nodes::VECTOR_MATH),
        EnumKind::BooleanMathOp => ("boolean math operation", nodes::BOOLEAN_MATH),
        EnumKind::CompareOp => ("compare operation", nodes::COMPARE),
        EnumKind::VectorCompareMode => ("vector compare mode", nodes::VECTOR_COMPARE),
        EnumKind::ColorCompareOp => ("color compare operation", nodes::COLOR_COMPARE),
        EnumKind::MapRangeMode => ("map range mode", nodes::MAP_RANGE),
        EnumKind::ClampMode => ("clamp mode", nodes::CLAMP),
        EnumKind::Rounding => ("rounding", nodes::ROUNDING),
        EnumKind::ObjectSpace => ("object space", nodes::OBJECT_SPACE),
        EnumKind::ObjectPaints => ("object paints", nodes::OBJECT_PAINTS),
    }
}

/// The name of `variant` of `kind`, translated: empty for one the enumeration does not list.
pub(crate) fn name(kind: EnumKind, variant: u32) -> &'static str {
    let (context, listed) = of(kind);
    (listed.iter())
        .find(|(index, _)| *index == variant && variant != HEADING)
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
                    if index == HEADING {
                        return MenuItem::Title(trc(HEADINGS, name));
                    }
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

    /// The variant item `index` chooses, if any: none for a heading.
    pub(crate) fn variant(&self, index: usize) -> Option<u32> {
        let variant = self.listed.get(index).map(|&(variant, _)| variant);
        variant.filter(|&variant| variant != HEADING)
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::{
        AlongDistribution, AlongSide, ArrayLine, ArrayMode, ArraySpread, BlendMode, BooleanMathOp,
        ClampMode, ColorCompareOp, CompareOp, InstancedLayout, MapRangeMode, MathOp, PatternAnchor,
        PatternClip, Rounding, ScatterMode, SocketEnum, StrokeAlign, StrokeCap, StrokeJoin,
        StrokeUnits, VectorCompareMode, VectorMathOp,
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
        let named = choices.iter().map(|(index, _)| *index);
        let mut named: Vec<u32> = named.filter(|&index| index != HEADING).collect();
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
        assert!(names_every(MathOp::ALL));
        assert!(names_every(VectorMathOp::ALL));
        assert!(names_every(BooleanMathOp::ALL));
        assert!(names_every(CompareOp::ALL));
        assert!(names_every(VectorCompareMode::ALL));
        assert!(names_every(ColorCompareOp::ALL));
        assert!(names_every(MapRangeMode::ALL));
        assert!(names_every(ClampMode::ALL));
        assert!(names_every(Rounding::ALL));
        assert_eq!(of(EnumKind::BlendMode).1[1].0, BlendMode::Multiply.index());
    }

    #[test]
    fn headings_stand_above_variants_and_choose_nothing() {
        for kind in [EnumKind::MathOp, EnumKind::VectorMathOp] {
            let (_, listed) = of(kind);
            assert_eq!(listed.first().map(|(index, _)| *index), Some(HEADING));
            for pair in listed.windows(2) {
                assert!(pair[0].0 != HEADING || pair[1].0 != HEADING, "{kind:?}");
            }
            assert_ne!(listed.last().map(|(index, _)| *index), Some(HEADING));
            let menu = Menu::of(kind, 0, false);
            assert_eq!(menu.items().len(), listed.len());
            assert!(matches!(menu.items()[0], MenuItem::Title(_)));
            assert_eq!((menu.variant(0), menu.variant(1)), (None, Some(0)));
            assert_eq!(name(kind, HEADING), "");
        }
        // The blend modes fill their menu, no item left over.
        let blends = Menu::of(EnumKind::BlendMode, 0, false);
        assert_eq!(blends.items().len(), BlendMode::ALL.len());
    }
}
