//! The reference of the node kinds, `docs/development/node-kinds.md`: written from the kinds
//! and the ids files store for them, so that it cannot drift from the code. The test fails while
//! the page differs; `KOEBI_BLESS=1` (`cargo xtask bless`) writes it again.

use std::fmt::Write as _;

use super::names::{quantity_id, type_id, variant_id};
use crate::kind::{Family, Initial, InputDecl, NodeKind};
use crate::kinds;
use crate::value::Quantity;

/// The page, from the crate's directory.
const PAGE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../docs/development/node-kinds.md"
);

/// The families in the order the page lists them, with their headings.
const FAMILIES: [(Family, &str); 13] = [
    (Family::Document, "Document"),
    (Family::Page, "Pages"),
    (Family::Object, "Objects"),
    (Family::Geometry, "Geometry"),
    (Family::Instancing, "Instancing"),
    (Family::Paint, "Paints"),
    (Family::Composition, "Composition"),
    (Family::Value, "Values"),
    (Family::Math, "Math"),
    (Family::Conversion, "Conversions"),
    (Family::Logic, "Logic"),
    (Family::Inspection, "Inspection"),
    (Family::Group, "Node groups"),
];

/// The page's text before the kinds.
const HEAD: &str = "\
# Node kinds

Every node kind the document knows (ADR 0028), by family, with the ids a `.koebi` file stores
for it (ADR 0031): its kind id, its sockets' names and types, and the value each input takes
when a node is made. Inputs marked *several links* take an ordered list of links; inputs
*passed through* have an output of the same name that carries their resolved value. Numbers
are as files store them: lengths in millimetres, angles in radians, percentages as shares (1 is
100 %), colors in linear light with straight alpha.

This page is written from the code by `crates/koebi-doc/src/file/reference.rs`, whose test fails
while the two differ: after changing a kind, run `KOEBI_BLESS=1 cargo test -p koebi-doc
reference` (or `cargo xtask bless`) and commit the page.
";

/// The page the kinds give.
fn page() -> String {
    let mut page = String::from(HEAD);
    for (family, heading) in FAMILIES {
        let mut of_family = kinds::ALL
            .iter()
            .filter(|kind| kind.family == family)
            .peekable();
        if of_family.peek().is_none() {
            continue;
        }
        write!(page, "\n## {heading}\n").expect("writing to a string");
        for kind in of_family {
            write_kind(&mut page, kind);
        }
    }
    page
}

/// Writes `kind`'s section.
fn write_kind(page: &mut String, kind: &NodeKind) {
    write!(page, "\n### {} (`{}`)\n", kind.name, kind.id).expect("writing to a string");
    if !kind.inputs.is_empty() {
        page.push_str("\n| Input | Type | Initial value | Notes |\n| --- | --- | --- | --- |\n");
        for input in kind.inputs {
            writeln!(
                page,
                "| {} | `{}` | {} | {} |",
                input.name,
                type_id(input.ty),
                initial(input.initial),
                notes(input)
            )
            .expect("writing to a string");
        }
    }
    if !kind.outputs.is_empty() {
        page.push_str("\n| Output | Type |\n| --- | --- |\n");
        for output in kind.outputs {
            writeln!(page, "| {} | `{}` |", output.name, type_id(output.ty))
                .expect("writing to a string");
        }
    }
}

/// An input's value when a node is made, as the page shows it.
fn initial(initial: Initial) -> String {
    match initial {
        Initial::None => "none (links only)".to_owned(),
        Initial::Bool(value) => format!("`{value}`"),
        Initial::Int(value) => format!("`{value}`"),
        Initial::Float(value) => format!("`{value}`"),
        Initial::Vector(x, y) => format!("`({x}, {y})`"),
        Initial::Color([r, g, b, a]) => format!("linear `({r}, {g}, {b}, {a})`"),
        Initial::Identity => "identity".to_owned(),
        Initial::Translation(x, y) => format!("move by `({x}, {y})`"),
        Initial::Enum(kind, index) => {
            format!("`{}`", variant_id(kind, index).unwrap_or("?"))
        }
        Initial::Text(text) => format!("`{text:?}`"),
        Initial::NoObject => "no object".to_owned(),
    }
}

/// What else the page says of an input: its quantity, several links, passed through.
fn notes(input: &InputDecl) -> String {
    let mut notes = Vec::new();
    if input.quantity != Quantity::Scalar {
        notes.push(quantity_id(input.quantity));
    }
    if input.multi {
        notes.push("several links");
    }
    if input.pass_through {
        notes.push("passed through");
    }
    notes.join(", ")
}

#[test]
fn the_page_lists_every_node_kind_as_the_code_declares_it() {
    let page = page();
    if std::env::var_os("KOEBI_BLESS").is_some() {
        std::fs::write(PAGE, &page).expect("docs/development/node-kinds.md is writable");
        return;
    }
    let written = std::fs::read_to_string(PAGE)
        .expect("docs/development/node-kinds.md (KOEBI_BLESS=1 writes it)")
        .replace("\r\n", "\n");
    assert!(
        written == page,
        "docs/development/node-kinds.md differs from the kinds: run \
         `KOEBI_BLESS=1 cargo test -p koebi-doc reference` and review the page"
    );
}

#[test]
fn every_kind_is_under_a_heading_and_every_initial_variant_has_an_id() {
    for kind in kinds::ALL {
        assert!(
            FAMILIES.iter().any(|(family, _)| *family == kind.family),
            "{} has no heading",
            kind.id
        );
        for input in kind.inputs {
            assert!(
                !initial(input.initial).contains('?'),
                "{}: {}",
                kind.id,
                input.name
            );
        }
    }
}
