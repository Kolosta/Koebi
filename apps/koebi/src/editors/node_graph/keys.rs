//! What the Node Graph's shapes are made from ([`super::node::Shapes`]), as fingerprints: the
//! context (language, fonts, metrics), what decides the nodes' sizes and what decides their
//! places. Names are typed by the user: the standard hasher takes them, not
//! [`koebi_core::hash::IdHasher`], which is for the program's own keys.

use core::hash::{Hash, Hasher};
use std::hash::DefaultHasher;

use koebi_doc::{Graph, KindRef};
use koebi_ui::Ui;

use super::style::Style;

/// What, besides the document, decides the nodes' sizes and places: the language, the fonts
/// (more come at run time: the system's, their fallbacks), the labels' font and the metrics.
pub(super) fn context(ui: &Ui<'_>, style: &Style) -> u64 {
    let font = &ui.styles().text.label;
    let fonts = ui.fonts();
    let mut hasher = DefaultHasher::new();
    koebi_i18n::language().code().hash(&mut hasher);
    (fonts.len(), fonts.fallbacks().len()).hash(&mut hasher);
    font.family.hash(&mut hasher);
    font.weight.hash(&mut hasher);
    (font.features.kerning, font.features.ligatures).hash(&mut hasher);
    for metric in [
        font.size,
        font.tracking,
        style.header_height,
        style.row_height,
        style.padding,
        style.padding_vertical,
        style.min_width,
        style.socket_size,
        style.multi_gap,
        style.link_width,
        style.gaps[0],
        style.gaps[1],
    ] {
        metric.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

/// What decides the sizes of the nodes of `graph`, the document of `generation`, besides
/// `context`: its structure, the nodes and their names, and the interfaces of node groups.
pub(super) fn sizes(graph: &Graph, context: u64, generation: u64) -> u64 {
    let mut hasher = DefaultHasher::new();
    (context, generation, graph.structure()).hash(&mut hasher);
    for node in graph.nodes() {
        node.id().0.hash(&mut hasher);
        node.name.hash(&mut hasher);
        if let KindRef::Group { interface, .. }
        | KindRef::GroupInput(interface)
        | KindRef::GroupOutput(interface) = node.kind()
        {
            for socket in interface.inputs.iter().chain(&interface.outputs) {
                socket.name.hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// What decides the nodes' places in `graph`, their sizes besides: the places given them.
pub(super) fn places(graph: &Graph) -> u64 {
    let mut hasher = DefaultHasher::new();
    for node in graph.nodes() {
        node.id().0.hash(&mut hasher);
        node.position
            .map(|at| (at.x.to_bits(), at.y.to_bits()))
            .hash(&mut hasher);
    }
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use koebi_doc::kinds::float;
    use koebi_doc::ops;
    use koebi_geom::Point;

    use super::*;

    #[test]
    fn a_name_changes_the_sizes_and_a_place_the_places_only() {
        let (mut document, _) = ops::new_document().expect("a document");
        let number = document.add_node(float::KIND).expect("a node");
        let keys = |document: &koebi_doc::Document| {
            (sizes(document.graph(), 1, 1), places(document.graph()))
        };
        let (first, placed) = keys(&document);
        ops::rename(&mut document, number, "Speed").expect("renamed");
        let (renamed, still) = keys(&document);
        assert_ne!(renamed, first);
        assert_eq!(still, placed);
        ops::place_nodes(&mut document, &[(number, Some(Point::new(10.0, 20.0)))]).expect("placed");
        assert_eq!(keys(&document).0, renamed);
        assert_ne!(keys(&document).1, placed);
        // Another document, another context: other sizes.
        assert_ne!(sizes(document.graph(), 1, 2), renamed);
        assert_ne!(sizes(document.graph(), 2, 1), renamed);
    }
}
