//! What the Node Graph's shapes are made from ([`super::node::Shapes`]), as fingerprints: the
//! context (language, fonts, metrics, the fields' styles), what decides the nodes' sizes and what
//! decides their places. Names are typed by the user: the standard hasher takes them, not
//! [`koebi_core::hash::IdHasher`], which is for the program's own keys.

use core::hash::{Hash, Hasher};
use std::hash::DefaultHasher;

use koebi_core::Vec2;
use koebi_doc::{Graph, KindRef, Node};
use koebi_ui::{FontStyle, Ui};

use super::rows::Row;
use super::style::Style;
use crate::editors::lengths::Lengths;

/// What, besides the document, decides the nodes' sizes and places: the language, the fonts
/// (more come at run time: the system's, their fallbacks), the labels' and the fields' fonts, the
/// metrics, and the metrics of the fields measured (number fields, checkboxes, dropdowns).
pub(super) fn context(ui: &Ui<'_>, style: &Style) -> u64 {
    let styles = ui.styles();
    let fonts = ui.fonts();
    let mut hasher = DefaultHasher::new();
    koebi_i18n::language().code().hash(&mut hasher);
    (fonts.len(), fonts.fallbacks().len()).hash(&mut hasher);
    for font in [&styles.text.label, &styles.text.body] {
        font_key(font, &mut hasher);
    }
    let (field, checkbox, dropdown) = (&styles.number_field, &styles.checkbox, &styles.dropdown);
    for metric in [
        style.header_height,
        style.row_height,
        style.row_gap,
        style.padding,
        style.padding_vertical,
        style.label_gap,
        style.min_width,
        style.field_min_width,
        style.object_min_width,
        style.preview.size,
        style.preview.padding,
        style.socket_size,
        style.multi_gap,
        style.link_width,
        style.gaps[0],
        style.gaps[1],
        field.min_width,
        field.padding,
        field.step_width,
        checkbox.box_size,
        checkbox.gap,
        dropdown.min_width,
        dropdown.padding,
        dropdown.gap,
        dropdown.icon_size,
        dropdown.chevron_size,
        dropdown.border_width,
    ] {
        metric.to_bits().hash(&mut hasher);
    }
    hasher.finish()
}

/// Hashes what of `font` decides how wide a text is.
fn font_key(font: &FontStyle, hasher: &mut DefaultHasher) {
    font.family.hash(hasher);
    font.weight.hash(hasher);
    (font.features.kerning, font.features.ligatures).hash(hasher);
    (font.size.to_bits(), font.tracking.to_bits()).hash(hasher);
}

/// What, besides its graph, decides the sizes of a document's nodes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Basis {
    /// The language, the fonts and the metrics ([`context`]).
    pub(super) context: u64,
    /// The document shown.
    pub(super) generation: u64,
    /// Whether the editor's switch hides every node's unused sockets.
    pub(super) is_hiding_unused: bool,
    /// How its lengths read: their unit, in the fields.
    pub(super) lengths: Lengths,
}

/// What decides the sizes of the nodes of `graph`, besides `basis`: its structure (the links,
/// which leave fields and unused sockets out and say how a Preview node shows what enters it),
/// the nodes, their names, whether they hide their unused sockets and show their live previews,
/// and the interfaces of node groups (their sockets' names, types and quantities).
pub(super) fn sizes(graph: &Graph, basis: Basis) -> u64 {
    let Basis {
        context,
        generation,
        is_hiding_unused,
        lengths,
    } = basis;
    let mut hasher = DefaultHasher::new();
    (context, generation, graph.structure(), is_hiding_unused).hash(&mut hasher);
    (lengths.per_unit.to_bits(), lengths.decimals).hash(&mut hasher);
    for node in graph.nodes() {
        node.id().0.hash(&mut hasher);
        node.name.hash(&mut hasher);
        (node.is_hiding_unused, node.is_showing_preview).hash(&mut hasher);
        if let KindRef::Group { interface, .. }
        | KindRef::GroupInput(interface)
        | KindRef::GroupOutput(interface) = node.kind()
        {
            for socket in interface.inputs.iter().chain(&interface.outputs) {
                (&socket.name, socket.ty, socket.quantity).hash(&mut hasher);
            }
        }
    }
    hasher.finish()
}

/// What a node's picture lays out ([`super::node::Pictures`]), besides the basis its graph was
/// measured on, its revision and its title: its rows, its size, the column its fields start
/// at, and the names a node group gives its sockets, which its rows' labels show.
pub(super) fn shape(node: &Node, rows: &[Row], (size, column): (Vec2, f32)) -> u64 {
    let mut hasher = DefaultHasher::new();
    rows.hash(&mut hasher);
    (size.x.to_bits(), size.y.to_bits(), column.to_bits()).hash(&mut hasher);
    if let KindRef::Group { interface, .. }
    | KindRef::GroupInput(interface)
    | KindRef::GroupOutput(interface) = node.kind()
    {
        for socket in interface.inputs.iter().chain(&interface.outputs) {
            socket.name.hash(&mut hasher);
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
    use koebi_doc::{UnitSystem, ops};
    use koebi_geom::Point;

    use super::*;

    #[test]
    fn a_name_the_unused_sockets_hidden_and_a_preview_change_the_sizes_a_place_the_places_only() {
        let (mut document, _) = ops::new_document().expect("a document");
        let number = document.add_node(float::KIND).expect("a node");
        let shown = |context, generation, is_hiding_unused| Basis {
            context,
            generation,
            is_hiding_unused,
            lengths: Lengths::system(UnitSystem::Metric),
        };
        let keys = |document: &koebi_doc::Document| {
            (
                sizes(document.graph(), shown(1, 1, false)),
                places(document.graph()),
            )
        };
        let (first, placed) = keys(&document);
        ops::rename(&mut document, number, "Speed").expect("renamed");
        let (renamed, still) = keys(&document);
        assert_ne!(renamed, first);
        assert_eq!(still, placed);
        ops::place_nodes(
            &mut document,
            &[],
            &[(number, Some(Point::new(10.0, 20.0)))],
        )
        .expect("placed");
        assert_eq!(keys(&document).0, renamed);
        assert_ne!(keys(&document).1, placed);
        // Another document, another context, the unused sockets hidden, another unit: other sizes.
        assert_ne!(sizes(document.graph(), shown(1, 2, false)), renamed);
        assert_ne!(sizes(document.graph(), shown(2, 1, false)), renamed);
        assert_ne!(sizes(document.graph(), shown(1, 1, true)), renamed);
        let inches = Basis {
            lengths: Lengths::system(UnitSystem::Imperial),
            ..shown(1, 1, false)
        };
        assert_ne!(sizes(document.graph(), inches), renamed);
        // A node hiding its unused sockets: other sizes, the places as they were.
        let moved = keys(&document).1;
        ops::hide_unused(&mut document, &[], &[number], true).expect("hidden");
        let unused = keys(&document).0;
        assert_ne!(unused, renamed);
        assert_eq!(keys(&document).1, moved);
        // A node showing its live preview: other sizes again.
        let page = document
            .graph()
            .nodes()
            .find(|node| node.kind().preview_output().is_some());
        let page = page.expect("a page has a layer").id();
        ops::show_previews(&mut document, &[], &[page], true).expect("shown");
        assert_ne!(keys(&document).0, unused);
        assert_eq!(keys(&document).1, moved);
    }
}
