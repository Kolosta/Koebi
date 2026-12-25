//! The names of node kinds and of their outputs in the interface's language, which the row of
//! an input a link drives shows of where its value comes from ([`super::inputs::link`]).
//! `koebi-doc` names them in English; this table marks each one for translation, and a test
//! keeps it complete.

use koebi_doc::NodeKind;
use koebi_i18n::{nc_, trc};

/// Every name of a node kind or of one of its outputs, in English, in the context [`NODE`]:
/// the marks the catalogs take them from.
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "read by the catalogs' extraction; its test keeps it complete"
    )
)]
const NAMES: &[&str] = &[
    // Kinds.
    nc_!("node", "Document"),
    nc_!("node", "Page"),
    nc_!("node", "Path object"),
    nc_!("node", "Group object"),
    nc_!("node", "Instance object"),
    nc_!("node", "Path data"),
    nc_!("node", "Rectangle"),
    nc_!("node", "Ellipse"),
    nc_!("node", "Polygon"),
    nc_!("node", "Transform geometry"),
    nc_!("node", "Boolean"),
    nc_!("node", "Offset"),
    nc_!("node", "Fill"),
    nc_!("node", "Pattern Fill"),
    nc_!("node", "Instanced Fill"),
    nc_!("node", "Stroke"),
    nc_!("node", "Merge"),
    nc_!("node", "Blend"),
    nc_!("node", "Mask"),
    nc_!("node", "Coverage"),
    nc_!("node", "Layer coverage"),
    nc_!("node", "Color"),
    nc_!("node", "Swatch"),
    nc_!("node", "Float"),
    nc_!("node", "Vector"),
    nc_!("node", "Transform"),
    nc_!("node", "Preview"),
    nc_!("node", "Along Path"),
    nc_!("node", "Array"),
    // Outputs, and the inputs pass-through outputs give.
    nc_!("node", "Size"),
    nc_!("node", "Background"),
    nc_!("node", "Position"),
    nc_!("node", "Layer"),
    nc_!("node", "Local layer"),
    nc_!("node", "World geometry"),
    nc_!("node", "Local geometry"),
    nc_!("node", "World transform"),
    nc_!("node", "Drawing"),
    nc_!("node", "Location"),
    nc_!("node", "Rotation"),
    nc_!("node", "Scale"),
    nc_!("node", "Geometry"),
    nc_!("node", "Corner radius"),
    nc_!("node", "Radii"),
    nc_!("node", "Radius"),
    nc_!("node", "Sides"),
    nc_!("node", "Paint"),
    nc_!("node", "Opacity"),
    nc_!("node", "Width"),
    nc_!("node", "Value"),
];

/// The context of the names: a node's, apart from the same words elsewhere ("Merge", an
/// action; "Scale", a verb).
const NODE: &str = "node";

/// `name`, a node's or an output's, translated; as it is when the table misses it.
fn translated(name: &'static str) -> &'static str {
    trc(NODE, name)
}

/// The name of `kind`, translated.
pub(crate) fn kind_name(kind: &NodeKind) -> &'static str {
    translated(kind.name)
}

/// The name of output `index` of `kind`, translated: a declared output's, or the name of the
/// input a pass-through output gives.
pub(crate) fn output_name(kind: &NodeKind, index: usize) -> Option<&'static str> {
    kind.output(index).map(|(name, _)| translated(name))
}

#[cfg(test)]
mod tests {
    use koebi_doc::kinds;

    use super::*;

    #[test]
    fn every_kind_and_output_name_is_marked_for_translation() {
        let mut missing = Vec::new();
        for kind in kinds::ALL {
            let outputs = (0..).map_while(|index| kind.output(index).map(|(name, _)| name));
            for name in core::iter::once(kind.name).chain(outputs) {
                if !NAMES.contains(&name) && !missing.contains(&name) {
                    missing.push(name);
                }
            }
        }
        assert_eq!(missing, Vec::<&str>::new());
    }
}
