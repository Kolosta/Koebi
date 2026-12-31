//! The names of node kinds, of their inputs and outputs, and of socket types in the interface's
//! language: what the row of an input a link drives shows of where its value comes from
//! ([`super::inputs::link`]), and what the Node Graph's nodes and links say
//! ([`super::node_graph`]). `koebi-doc` names them in English; this table marks each one for
//! translation, and a test keeps it complete.

use koebi_doc::{NodeKind, SocketType};
use koebi_i18n::{nc_, trc};

use crate::operations::STEP_CONTEXT;

/// Every name of a node kind or of one of its inputs and outputs, in English, in the context
/// [`NODE`]: the marks the catalogs take them from.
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
    nc_!("node", "Translate geometry"),
    nc_!("node", "Rotate geometry"),
    nc_!("node", "Scale geometry"),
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
    nc_!("node", "Math"),
    nc_!("node", "Vector Math"),
    nc_!("node", "Boolean Math"),
    nc_!("node", "Compare"),
    nc_!("node", "Switch"),
    nc_!("node", "Map Range"),
    nc_!("node", "Mix"),
    nc_!("node", "Random Value"),
    nc_!("node", "Integer"),
    nc_!("node", "Length"),
    nc_!("node", "String"),
    nc_!("node", "Combine XY"),
    nc_!("node", "Separate XY"),
    nc_!("node", "Float to Integer"),
    nc_!("node", "Combine RGB"),
    nc_!("node", "Separate RGB"),
    nc_!("node", "Combine HSV"),
    nc_!("node", "Separate HSV"),
    nc_!("node", "Combine OKLCH"),
    nc_!("node", "Separate OKLCH"),
    nc_!("node", "Object Info"),
    nc_!("node", "Paint to Geometry"),
    nc_!("node", "Object to Geometry"),
    nc_!("node", "Geometry Info"),
    // Outputs, and the inputs pass-through outputs give, and the other inputs.
    nc_!("node", "A"),
    nc_!("node", "B"),
    nc_!("node", "C"),
    nc_!("node", "Clamp"),
    nc_!("node", "Epsilon"),
    nc_!("node", "False"),
    nc_!("node", "True"),
    nc_!("node", "Result"),
    nc_!("node", "Output"),
    nc_!("node", "Min"),
    nc_!("node", "Max"),
    nc_!("node", "Probability"),
    nc_!("node", "From min"),
    nc_!("node", "From max"),
    nc_!("node", "To min"),
    nc_!("node", "To max"),
    nc_!("node", "Steps"),
    nc_!("node", "X"),
    nc_!("node", "Y"),
    nc_!("node", "Rounding"),
    nc_!("node", "Red"),
    nc_!("node", "Green"),
    nc_!("node", "Blue"),
    nc_!("node", "Hue"),
    nc_!("node", "Saturation"),
    nc_!("node", "Brightness"),
    nc_!("node", "Lightness"),
    nc_!("node", "Chroma"),
    nc_!("node", "Factor"),
    nc_!("node", "Clamp factor"),
    nc_!("node", "Clamp result"),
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
    nc_!("node", "Translation"),
    nc_!("node", "Pivot"),
    nc_!("node", "Geometry"),
    nc_!("node", "Corner radius"),
    nc_!("node", "Radii"),
    nc_!("node", "Radius"),
    nc_!("node", "Sides"),
    nc_!("node", "Paint"),
    nc_!("node", "Opacity"),
    nc_!("node", "Width"),
    nc_!("node", "Value"),
    nc_!("node", "Pages"),
    nc_!("node", "Content"),
    nc_!("node", "Clip"),
    nc_!("node", "Paints"),
    nc_!("node", "Parent"),
    nc_!("node", "Visible"),
    nc_!("node", "Clipped"),
    nc_!("node", "Masks"),
    nc_!("node", "Arranged"),
    nc_!("node", "Source"),
    nc_!("node", "Object"),
    nc_!("node", "Exact"),
    nc_!("node", "Operand"),
    nc_!("node", "Operation"),
    nc_!("node", "Fill rule"),
    nc_!("node", "Space"),
    nc_!("node", "Distance"),
    nc_!("node", "Join"),
    nc_!("node", "Miter limit"),
    nc_!("node", "Mode"),
    nc_!("node", "Count"),
    nc_!("node", "Step"),
    nc_!("node", "Line"),
    nc_!("node", "Relative offset"),
    nc_!("node", "End"),
    nc_!("node", "Spin"),
    nc_!("node", "Growth"),
    nc_!("node", "Spread"),
    nc_!("node", "Sweep"),
    nc_!("node", "Angle"),
    nc_!("node", "Align"),
    nc_!("node", "Path"),
    nc_!("node", "Distribution"),
    nc_!("node", "Spacing"),
    nc_!("node", "Gap"),
    nc_!("node", "Density"),
    nc_!("node", "Side"),
    nc_!("node", "Group count"),
    nc_!("node", "Group pitch"),
    nc_!("node", "Phase"),
    nc_!("node", "Start trim"),
    nc_!("node", "End trim"),
    nc_!("node", "Blend mode"),
    nc_!("node", "Motif"),
    nc_!("node", "Motif rotation"),
    nc_!("node", "Anchor"),
    nc_!("node", "Layout"),
    nc_!("node", "Triangular"),
    nc_!("node", "Axis angles"),
    nc_!("node", "Scatter"),
    nc_!("node", "Least distance"),
    nc_!("node", "Most distance"),
    nc_!("node", "Avoid collisions"),
    nc_!("node", "Position jitter"),
    nc_!("node", "Rotation jitter"),
    nc_!("node", "Seed"),
    nc_!("node", "Cap"),
    nc_!("node", "Cap tilt"),
    nc_!("node", "Taper length"),
    nc_!("node", "Units"),
    nc_!("node", "Layers"),
    nc_!("node", "Backdrop"),
    nc_!("node", "Isolate"),
    nc_!("node", "Invert"),
    nc_!("node", "Center"),
    nc_!("node", "Area"),
    nc_!("node", "Points"),
    nc_!("node", "Subpaths"),
    // The names a node group gives: its own ([`GROUP`]), its Group Input's and Group Output's.
    nc_!("node", "Group"),
    nc_!("node", "Group input"),
    nc_!("node", "Group output"),
    // The Type row of a node of a family of kinds, which names its steps ([`TYPE`]).
    nc_!("node", "Type"),
];

/// The name of the steps a node's Type row makes, in English, in the context [`NODE`].
pub(crate) const TYPE: &str = "Type";

/// The name of a node group *Make Group* makes, in English as the kinds' names are: the
/// document keeps it, the interface translates it while it is kept.
pub(crate) const GROUP: &str = "Group";

/// The context of the names: a node's, apart from the same words elsewhere ("Merge", an
/// action; "Scale", a verb).
pub(crate) const NODE: &str = "node";

/// `name`, a node's or a socket's, translated; as it is when the table misses it.
fn translated(name: &'static str) -> &'static str {
    trc(NODE, name)
}

/// `name`, one the application gave a node group, its uses or the sockets of its interface,
/// translated: as it is when the user gave it, unless the table has it.
pub(crate) fn given_name(name: &str) -> &str {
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

/// Writes into `step` the name of a step setting an input named `name` (in English): the
/// input's name, which the undo and redo messages translate as the nodes' ([`step_name`]).
///
/// [`step_name`]: crate::operations::step_name
pub(crate) fn input_step(name: &str, step: &mut String) {
    step.clear();
    step.push_str(NODE);
    step.push(STEP_CONTEXT);
    step.push_str(name);
}

/// The name of input `index` of `kind`, translated.
pub(crate) fn input_name(kind: &NodeKind, index: usize) -> Option<&'static str> {
    kind.inputs.get(index).map(|input| translated(input.name))
}

/// The name of the socket type `ty`, translated, in lowercase: what a link that cannot carry a
/// value says it links ([`super::node_graph`]).
pub(crate) fn type_name(ty: SocketType) -> &'static str {
    match ty {
        SocketType::Bool => trc("socket type", "switch"),
        SocketType::Int => trc("socket type", "whole number"),
        SocketType::Float => trc("socket type", "number"),
        SocketType::Vector => trc("socket type", "vector"),
        SocketType::Color => trc("socket type", "color"),
        SocketType::Transform => trc("socket type", "transform"),
        SocketType::Geometry => trc("socket type", "geometry"),
        SocketType::Paint => trc("socket type", "paint"),
        SocketType::Layer => trc("socket type", "layer"),
        SocketType::Coverage => trc("socket type", "coverage"),
        SocketType::Text => trc("socket type", "text"),
        SocketType::Enum(_) => trc("socket type", "choice"),
        SocketType::Object => trc("socket type", "object"),
        SocketType::Any => trc("socket type", "unknown"),
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::kinds;

    use super::*;

    #[test]
    fn every_kind_input_and_output_name_is_marked_for_translation() {
        let mut missing = Vec::new();
        for kind in kinds::ALL {
            let outputs = (0..).map_while(|index| kind.output(index).map(|(name, _)| name));
            let inputs = kind.inputs.iter().map(|input| input.name);
            for name in core::iter::once(kind.name).chain(outputs).chain(inputs) {
                if !NAMES.contains(&name) && !missing.contains(&name) {
                    missing.push(name);
                }
            }
        }
        assert_eq!(missing, Vec::<&str>::new());
    }
}
