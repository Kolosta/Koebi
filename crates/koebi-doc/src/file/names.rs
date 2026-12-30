//! The names a `.koebi` file writes for types and enumerations: stable ids that never change
//! with the order of variants in the code. A name this version does not know reads as nothing,
//! and the field takes its default.

use crate::value::{EnumKind, Quantity, SocketType};

/// The enumerations, their ids, and their variants' ids in index order.
const ENUMS: [(EnumKind, &str, &[&str]); 27] = [
    (
        EnumKind::BlendMode,
        "blend-mode",
        &[
            "normal",
            "multiply",
            "screen",
            "overlay",
            "darken",
            "lighten",
            "color-dodge",
            "color-burn",
            "hard-light",
            "soft-light",
            "difference",
            "exclusion",
            "hue",
            "saturation",
            "color",
            "luminosity",
            "erase",
        ],
    ),
    (EnumKind::FillRule, "fill-rule", &["non-zero", "even-odd"]),
    (
        EnumKind::StrokeAlign,
        "stroke-align",
        &["center", "inside", "outside", "left", "right"],
    ),
    (
        EnumKind::StrokeCap,
        "stroke-cap",
        &["butt", "round", "square", "taper"],
    ),
    (
        EnumKind::StrokeJoin,
        "stroke-join",
        &["miter", "round", "bevel"],
    ),
    (
        EnumKind::StrokeUnits,
        "stroke-units",
        &["document", "viewport"],
    ),
    (
        EnumKind::PatternClip,
        "pattern-clip",
        &["bounds", "contour", "stroke-inner", "stroke-outer"],
    ),
    (
        EnumKind::PatternAnchor,
        "pattern-anchor",
        &["object", "document"],
    ),
    (
        EnumKind::InstancedLayout,
        "instanced-layout",
        &["grid", "scatter"],
    ),
    (
        EnumKind::ScatterMode,
        "scatter-mode",
        &["distance", "count"],
    ),
    (
        EnumKind::BooleanOp,
        "boolean-op",
        &["union", "intersect", "subtract", "xor"],
    ),
    (
        EnumKind::ArrayMode,
        "array-mode",
        &["transform", "line", "circle"],
    ),
    (
        EnumKind::ArrayLine,
        "array-line",
        &["relative", "offset", "endpoint"],
    ),
    (
        EnumKind::ArraySpread,
        "array-spread",
        &["full", "arc", "step"],
    ),
    (
        EnumKind::AlongDistribution,
        "along-distribution",
        &["count", "spacing", "gap", "density", "points"],
    ),
    (
        EnumKind::AlongSide,
        "along-side",
        &["center", "left", "right"],
    ),
    (
        EnumKind::MathOp,
        "math-operation",
        &[
            "add",
            "subtract",
            "multiply",
            "divide",
            "power",
            "logarithm",
            "square-root",
            "absolute",
            "minimum",
            "maximum",
            "compare",
            "smooth-minimum",
            "smooth-maximum",
            "sign",
            "round",
            "floor",
            "ceil",
            "truncate",
            "fraction",
            "modulo",
            "wrap",
            "snap",
            "ping-pong",
            "sine",
            "cosine",
            "tangent",
            "arcsine",
            "arccosine",
            "arctangent",
            "arctan2",
            "to-radians",
            "to-degrees",
        ],
    ),
    (
        EnumKind::VectorMathOp,
        "vector-math-operation",
        &[
            "add",
            "subtract",
            "multiply",
            "divide",
            "scale",
            "absolute",
            "minimum",
            "maximum",
            "floor",
            "ceil",
            "round",
            "snap",
            "length",
            "distance",
            "dot-product",
            "cross-product",
            "normalize",
            "rotate",
            "project",
            "reflect",
        ],
    ),
    (
        EnumKind::BooleanMathOp,
        "boolean-math-operation",
        &["and", "or", "not", "nand", "nor", "xor", "xnor", "imply"],
    ),
    (
        EnumKind::CompareOp,
        "compare-operation",
        &[
            "less-than",
            "less-equal",
            "greater-than",
            "greater-equal",
            "equal",
            "not-equal",
        ],
    ),
    (
        EnumKind::VectorCompareMode,
        "vector-compare-mode",
        &[
            "element-wise",
            "length",
            "average",
            "dot-product",
            "direction",
        ],
    ),
    (
        EnumKind::ColorCompareOp,
        "color-compare-operation",
        &["equal", "not-equal", "brighter", "darker"],
    ),
    (
        EnumKind::MapRangeMode,
        "map-range-mode",
        &["linear", "stepped", "smooth-step", "smoother-step"],
    ),
    (EnumKind::ClampMode, "clamp-mode", &["min-max", "range"]),
    (
        EnumKind::Rounding,
        "rounding",
        &["round", "floor", "ceil", "truncate"],
    ),
    (EnumKind::ObjectSpace, "object-space", &["local", "world"]),
    (
        EnumKind::ObjectPaints,
        "object-paints",
        &["strokes", "fills", "all"],
    ),
];

/// The id of the enumeration `kind`.
pub(super) fn enum_id(kind: EnumKind) -> &'static str {
    ENUMS
        .iter()
        .find(|(known, _, _)| *known == kind)
        .map_or("", |(_, id, _)| id)
}

/// The id of variant `index` of `kind`.
pub(super) fn variant_id(kind: EnumKind, index: u32) -> Option<&'static str> {
    let (_, _, variants) = ENUMS.iter().find(|(known, _, _)| *known == kind)?;
    variants.get(usize::try_from(index).ok()?).copied()
}

/// The index of the variant `id` of `kind`.
pub(super) fn variant_index(kind: EnumKind, id: &str) -> Option<u32> {
    let (_, _, variants) = ENUMS.iter().find(|(known, _, _)| *known == kind)?;
    let at = variants.iter().position(|variant| *variant == id)?;
    u32::try_from(at).ok()
}

/// The types that are not enumerations, and their ids.
const TYPES: [(SocketType, &str); 13] = [
    (SocketType::Bool, "bool"),
    (SocketType::Int, "int"),
    (SocketType::Float, "float"),
    (SocketType::Vector, "vector"),
    (SocketType::Color, "color"),
    (SocketType::Transform, "transform"),
    (SocketType::Geometry, "geometry"),
    (SocketType::Paint, "paint"),
    (SocketType::Layer, "layer"),
    (SocketType::Coverage, "coverage"),
    (SocketType::Text, "text"),
    (SocketType::Object, "object"),
    (SocketType::Any, "any"),
];

/// The id of socket type `ty`: `enum:<id>` for an enumeration.
pub(super) fn type_id(ty: SocketType) -> String {
    match ty {
        SocketType::Enum(kind) => format!("enum:{}", enum_id(kind)),
        other => TYPES
            .iter()
            .find(|(known, _)| *known == other)
            .map_or_else(String::new, |(_, id)| (*id).to_owned()),
    }
}

/// The socket type of id `id`, if this version knows it.
pub(super) fn type_of(id: &str) -> Option<SocketType> {
    if let Some(kind) = id.strip_prefix("enum:") {
        return ENUMS
            .iter()
            .find(|(_, known, _)| *known == kind)
            .map(|(kind, _, _)| SocketType::Enum(*kind));
    }
    TYPES
        .iter()
        .find(|(_, known)| *known == id)
        .map(|(ty, _)| *ty)
}

/// The id of quantity `quantity`.
pub(super) fn quantity_id(quantity: Quantity) -> &'static str {
    match quantity {
        Quantity::Scalar => "scalar",
        Quantity::Length => "length",
        Quantity::Angle => "angle",
        Quantity::Percent => "percent",
    }
}

/// The quantity of id `id`; a plain number for an unknown one.
pub(super) fn quantity_of(id: &str) -> Quantity {
    match id {
        "length" => Quantity::Length,
        "angle" => Quantity::Angle,
        "percent" => Quantity::Percent,
        _ => Quantity::Scalar,
    }
}

/// Ids for the variants of an enumeration of settings, in a table: `(variant, id)`.
pub(super) fn id_in<T: Copy + PartialEq>(table: &[(T, &'static str)], value: T) -> &'static str {
    table
        .iter()
        .find(|(known, _)| *known == value)
        .map_or("", |(_, id)| id)
}

/// The variant of id `id` in `table`, if any.
pub(super) fn of_id<T: Copy>(table: &[(T, &'static str)], id: &str) -> Option<T> {
    table
        .iter()
        .find(|(_, known)| *known == id)
        .map(|(value, _)| *value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::{
        AlongDistribution, AlongSide, ArrayLine, ArrayMode, ArraySpread, BlendMode, BooleanMathOp,
        ClampMode, ColorCompareOp, CompareOp, InstancedLayout, MapRangeMode, MathOp, ObjectPaints,
        ObjectSpace, PatternAnchor, PatternClip, Rounding, ScatterMode, SocketEnum, StrokeAlign,
        StrokeCap, StrokeJoin, StrokeUnits, VectorCompareMode, VectorMathOp,
    };

    #[test]
    fn every_variant_has_one_id_that_reads_back() {
        let counts = [
            (EnumKind::BlendMode, BlendMode::ALL.len()),
            (
                EnumKind::FillRule,
                <koebi_geom::FillRule as SocketEnum>::ALL.len(),
            ),
            (EnumKind::StrokeAlign, StrokeAlign::ALL.len()),
            (EnumKind::StrokeCap, StrokeCap::ALL.len()),
            (EnumKind::StrokeJoin, StrokeJoin::ALL.len()),
            (EnumKind::StrokeUnits, StrokeUnits::ALL.len()),
            (EnumKind::PatternClip, PatternClip::ALL.len()),
            (EnumKind::PatternAnchor, PatternAnchor::ALL.len()),
            (EnumKind::InstancedLayout, InstancedLayout::ALL.len()),
            (EnumKind::ScatterMode, ScatterMode::ALL.len()),
            (
                EnumKind::BooleanOp,
                <koebi_geom::BooleanOp as SocketEnum>::ALL.len(),
            ),
            (EnumKind::ArrayMode, ArrayMode::ALL.len()),
            (EnumKind::ArrayLine, ArrayLine::ALL.len()),
            (EnumKind::ArraySpread, ArraySpread::ALL.len()),
            (EnumKind::AlongDistribution, AlongDistribution::ALL.len()),
            (EnumKind::AlongSide, AlongSide::ALL.len()),
            (EnumKind::MathOp, MathOp::ALL.len()),
            (EnumKind::VectorMathOp, VectorMathOp::ALL.len()),
            (EnumKind::BooleanMathOp, BooleanMathOp::ALL.len()),
            (EnumKind::CompareOp, CompareOp::ALL.len()),
            (EnumKind::VectorCompareMode, VectorCompareMode::ALL.len()),
            (EnumKind::ColorCompareOp, ColorCompareOp::ALL.len()),
            (EnumKind::MapRangeMode, MapRangeMode::ALL.len()),
            (EnumKind::ClampMode, ClampMode::ALL.len()),
            (EnumKind::Rounding, Rounding::ALL.len()),
            (EnumKind::ObjectSpace, ObjectSpace::ALL.len()),
            (EnumKind::ObjectPaints, ObjectPaints::ALL.len()),
        ];
        // Every enumeration a socket can hold, listed once.
        assert_eq!(counts.len(), ENUMS.len());
        for (kind, count) in counts {
            let (_, _, variants) = ENUMS.iter().find(|(known, _, _)| *known == kind).unwrap();
            assert_eq!(variants.len(), count, "{kind:?}");
            for index in 0..u32::try_from(count).unwrap() {
                let id = variant_id(kind, index).unwrap();
                assert_eq!(variant_index(kind, id), Some(index));
            }
            let ty = SocketType::Enum(kind);
            assert_eq!(type_of(&type_id(ty)), Some(ty));
        }
        for (ty, _) in TYPES {
            assert_eq!(type_of(&type_id(ty)), Some(ty));
        }
        assert_eq!(type_of("enum:future"), None);
        assert_eq!(type_of("image"), None);
        for quantity in [
            Quantity::Scalar,
            Quantity::Length,
            Quantity::Angle,
            Quantity::Percent,
        ] {
            assert_eq!(quantity_of(quantity_id(quantity)), quantity);
        }
    }

    /// The id of variant `name` of the code: its words in lower case, joined by hyphens.
    fn id_of_name(name: &str) -> String {
        let mut id = String::new();
        for c in name.chars() {
            if c.is_ascii_uppercase() && !id.is_empty() {
                id.push('-');
            }
            id.push(c.to_ascii_lowercase());
        }
        id
    }

    /// Checks that every variant of `T` is stored by the id its name gives.
    fn stored_by_name<T: SocketEnum + core::fmt::Debug>() {
        for &variant in T::ALL {
            let name = id_of_name(&format!("{variant:?}"));
            assert_eq!(variant_id(T::KIND, variant.index()), Some(name.as_str()));
        }
    }

    #[test]
    fn variants_are_stored_by_their_names_whatever_their_order_in_the_code() {
        // Reordering the variants in the code without their ids would open files with others.
        stored_by_name::<BlendMode>();
        stored_by_name::<koebi_geom::FillRule>();
        stored_by_name::<StrokeAlign>();
        stored_by_name::<StrokeCap>();
        stored_by_name::<StrokeJoin>();
        stored_by_name::<StrokeUnits>();
        stored_by_name::<PatternClip>();
        stored_by_name::<PatternAnchor>();
        stored_by_name::<InstancedLayout>();
        stored_by_name::<ScatterMode>();
        stored_by_name::<koebi_geom::BooleanOp>();
        stored_by_name::<ArrayMode>();
        stored_by_name::<ArrayLine>();
        stored_by_name::<ArraySpread>();
        stored_by_name::<AlongDistribution>();
        stored_by_name::<AlongSide>();
        stored_by_name::<MathOp>();
        stored_by_name::<VectorMathOp>();
        stored_by_name::<BooleanMathOp>();
        stored_by_name::<CompareOp>();
        stored_by_name::<VectorCompareMode>();
        stored_by_name::<ColorCompareOp>();
        stored_by_name::<MapRangeMode>();
        stored_by_name::<ClampMode>();
        stored_by_name::<Rounding>();
        stored_by_name::<ObjectSpace>();
        stored_by_name::<ObjectPaints>();
    }
}
