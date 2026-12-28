//! The row under an input a link drives (ADR 0028: a linked input shows its source, with a
//! button to follow or unlink it), across the label and input columns below the input's own
//! row: room for the names it shows; and the row of an object's space above its placement.
//!
//! - **The source** shows on a button whose link icon says the value comes from there:
//!   "*Shape 2* › Fill › Color", the object holding the node the link comes from, that node (its
//!   kind's name, translated, unless it was renamed) and its output. An object's own output
//!   leaves the node out ("*Shape 2* › World transform"); a node no object holds shows alone
//!   ("Offset › Vector"), and an output named as its node is not named again ("Vector"). The
//!   text is written in place each frame, never allocated, and a name too long for the button
//!   is cut.
//! - **Following** the source, a click on it, selects that object alone and makes it active, as
//!   a step of the history. A node no object holds has nothing to follow: its button is dimmed,
//!   and its tooltip says so.
//! - **Unlinking**, the square button at the row's end after the columns' gap, gives the input
//!   the value it showed as its own, in one step ([`ops::unlink_input`]); across the selection,
//!   every paint's input a link drives at the place ([`ops::unlink_inputs_at`]).
//! - **An object's space** a link gives (its Parent input: a parent's world transform, or any
//!   transform) shows on a row of its own above its placement, "Parent: *Shape 2*"
//!   ([`parent_row`]): its location, rotation and scale apply in that space, after the parent
//!   inverse parenting keeps, so two objects in equal spaces with equal parent inverses differ
//!   by their own placements (#515). Its square clears the parent, the object keeping its place
//!   in the world.
//! - While a gesture runs, the buttons wait for it.

use core::fmt::{self, Display, Write as _};

use koebi_core::{Rect, Vec2};
use koebi_doc::ops::{self, ClearParent, LinkSource, OpError};
use koebi_doc::{Document, KindRef, Node, NodeId, SocketRef};
use koebi_i18n::{n_, tr};
use koebi_ui::{Align, Button, PropertyGroup, Ui, WidgetId};

use crate::editors::fields::Edits;
use crate::editors::node_names;
use crate::editors::placement::Editing;

/// The undo step unlinking an input.
const UNLINK: &str = n_!("Unlink");

/// The undo step clearing an object's parent, the object keeping its place: the Object menu's.
const CLEAR_KEEPING: &str = n_!("Clear and Keep Transformation");

/// The key of the source's button under the input's field.
const SOURCE_KEY: u64 = 40;

/// The key of the unlink button under the input's field.
const UNLINK_KEY: u64 = 41;

/// The square at the end of `at`, after the gap of the rows' columns, and what is left before
/// it.
pub(super) fn split(ui: &Ui<'_>, at: Rect) -> (Rect, Rect) {
    let side = at.height();
    let gap = ui.styles().property_group.column_gap;
    let square = Rect::from_min_max(Vec2::new(at.max.x - side, at.min.y), at.max);
    let end = (square.min.x - gap).max(at.min.x);
    (Rect::from_min_max(at.min, Vec2::new(end, at.max.y)), square)
}

/// Shows the row of input `input` (the field `key`'s) when a valid link drives it: where its
/// value comes from, and the button unlinking it, in a row of `rows` of its own.
pub(crate) fn source_row(
    ui: &mut Ui<'_>,
    rows: &mut PropertyGroup<'_>,
    editing: &mut Editing<'_>,
    (key, input): (WidgetId, SocketRef),
) {
    let unlink = |document: &mut Document| ops::unlink_input(document, input.node, input.index);
    source_row_with(ui, rows, editing, (key, input), unlink);
}

/// [`source_row`], whose button unlinks with `unlink`: the inputs of every paint edited with
/// `input`'s node.
pub(super) fn source_row_with<R>(
    ui: &mut Ui<'_>,
    rows: &mut PropertyGroup<'_>,
    editing: &mut Editing<'_>,
    (key, input): (WidgetId, SocketRef),
    unlink: impl FnOnce(&mut Document) -> Result<R, OpError>,
) {
    let document = editing.session.document();
    let Some(source) = ops::link_source(document, input) else {
        return;
    };
    let mut text = Line::new();
    // A text past the buffer keeps what fits, which the button cuts anyway.
    let _ = write!(text, "{}", Path::of(document, source));
    let row = (rows.spanning_row(), text.as_str());
    let unlinking = (tr("Unlink, keeping the value"), UNLINK);
    show_source(ui, editing, (key, source), row, unlinking, unlink);
}

/// Shows the row of `object`'s space when a link gives its Parent input `input`, as
/// [`source_row`] shows a source:
/// "Parent: *Shape 2*", a parent object by its name alone, any other source by its path; and a
/// square clearing the parent, the object keeping its place in the world. Nothing for an
/// object whose space no link gives.
pub(crate) fn parent_row(
    ui: &mut Ui<'_>,
    rows: &mut PropertyGroup<'_>,
    editing: &mut Editing<'_>,
    (key, object, input): (WidgetId, NodeId, Option<SocketRef>),
) {
    let document = editing.session.document();
    let Some(source) = input.and_then(|input| ops::link_source(document, input)) else {
        return;
    };
    let path = Path::of_space(document, source);
    let mut text = Line::new();
    // TRANSLATORS: {source} is the parent object's name, or the path of the node giving the
    // object's space ("Transform").
    let _ = koebi_i18n::write_filled(&mut text, tr("Parent: {source}"), &[("source", &path)]);
    let row = (rows.spanning_row(), text.as_str());
    let clearing = (
        tr("Clear the parent, keeping the object where it is"),
        CLEAR_KEEPING,
    );
    let clear =
        |document: &mut Document| ops::clear_parent(document, object, ClearParent::KeepTransform);
    show_source(ui, editing, (key, source), row, clearing, clear);
}

/// Shows `source` in `row`, as `text`: on a button following it, then a square undoing the
/// link with `unlink` as the step `step`, its tooltip `hint`.
fn show_source<R>(
    ui: &mut Ui<'_>,
    editing: &mut Editing<'_>,
    (key, source): (WidgetId, LinkSource),
    (row, text): (Rect, &str),
    (hint, step): (&str, &'static str),
    unlink: impl FnOnce(&mut Document) -> Result<R, OpError>,
) {
    let (path, square) = split(ui, row);
    let is_idle = editing.session.owner().is_none();
    let follow = key.with(SOURCE_KEY);
    let clicked = Button::new(follow)
        .leading_icon(koebi_icons::actions::LINK)
        .label(text)
        .align(Align::Start)
        .enabled(is_idle && source.object.is_some())
        .show(ui, path)
        .clicked;
    let follows = if source.object.is_some() {
        tr("Select the object the value comes from")
    } else {
        tr("The value comes from a node no object holds")
    };
    ui.tooltip(follow, follows, path);
    if clicked && let Some(object) = source.object {
        let mut selection = editing.session.selection().clone();
        selection.clear();
        selection.select(object);
        // Refused while another editor's gesture holds the session, which the button waits for.
        let _ = editing.session.select(editing.owner, selection);
    }
    let button = key.with(UNLINK_KEY);
    let clicked = Button::new(button)
        .icon(koebi_icons::actions::LINK_OFF)
        .enabled(is_idle)
        .show(ui, square)
        .clicked;
    ui.tooltip(button, hint, square);
    if clicked {
        Edits::once(editing.session, step, unlink);
    }
}

/// Where a value comes from, as its row names it: the object, the node and its output, joined
/// by `›`.
struct Path<'a> {
    parts: [Option<&'a str>; 3],
}

impl<'a> Path<'a> {
    /// The path of `source` in `document`.
    fn of(document: &'a Document, source: LinkSource) -> Self {
        let graph = document.graph();
        let node = graph.node(source.output.node);
        let object = source.object.and_then(|object| graph.node(object));
        let is_object = source.object == Some(source.output.node);
        let label = node.filter(|_| !is_object).map(node_label);
        let output = node.and_then(|node| output_label(node, source.output.index));
        Self {
            parts: [
                object.map(|object| object.name.as_str()),
                label,
                output.filter(|&output| label != Some(output)),
            ],
        }
    }

    /// The path of `source` giving an object's space: a parent object by its name alone, its
    /// world transform being what a parent gives.
    fn of_space(document: &'a Document, source: LinkSource) -> Self {
        let mut path = Self::of(document, source);
        if source.object == Some(source.output.node) {
            path.parts[2] = None;
        }
        path
    }
}

impl Display for Path<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for (index, part) in self.parts.iter().flatten().enumerate() {
            if index > 0 {
                f.write_str(" › ")?;
            }
            f.write_str(part)?;
        }
        Ok(())
    }
}

/// The name of `node`: its kind's, translated, unless it was renamed.
fn node_label(node: &Node) -> &str {
    match node.kind() {
        KindRef::Static(kind) if node.name == kind.name => node_names::kind_name(kind),
        _ => &node.name,
    }
}

/// The name of output `index` of `node`: its kind's, translated, or its group's as named.
fn output_label(node: &Node, index: usize) -> Option<&str> {
    match node.kind() {
        KindRef::Static(kind) => node_names::output_name(kind, index),
        KindRef::Group { interface, .. } => interface.outputs.get(index).map(|s| s.name.as_str()),
        KindRef::GroupInput(interface) => interface.inputs.get(index).map(|s| s.name.as_str()),
        KindRef::Opaque(opaque) => opaque.outputs.get(index).map(|s| s.name.as_str()),
        KindRef::GroupOutput(_) => None,
    }
}

/// A line of text written in place: whole characters, the rest dropped past its capacity.
struct Line {
    bytes: [u8; Self::CAPACITY],
    len: usize,
}

impl Line {
    const CAPACITY: usize = 256;

    const fn new() -> Self {
        Self {
            bytes: [0; Self::CAPACITY],
            len: 0,
        }
    }

    fn as_str(&self) -> &str {
        // Whole characters copied from `&str`s.
        core::str::from_utf8(&self.bytes[..self.len]).unwrap_or_default()
    }
}

impl fmt::Write for Line {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        for character in text.chars() {
            let end = self.len + character.len_utf8();
            let slot = self.bytes.get_mut(self.len..end).ok_or(fmt::Error)?;
            character.encode_utf8(slot);
            self.len = end;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_keeps_whole_characters_and_drops_the_rest() {
        let mut line = Line::new();
        let long = "形".repeat(Line::CAPACITY);
        assert!(line.write_str(&long).is_err());
        // Three bytes a character: as many whole ones as fit.
        assert_eq!(line.as_str().len(), Line::CAPACITY / 3 * 3);
        assert!(line.as_str().chars().all(|c| c == '形'));
    }

    /// The path of the link into `input` of `doc`, as its row writes it.
    fn path_into(doc: &Document, input: SocketRef) -> String {
        Path::of(doc, ops::link_source(doc, input).expect("driven")).to_string()
    }

    #[test]
    fn a_path_names_the_object_the_node_and_its_output() {
        use koebi_doc::kinds::{fill, path_object, transform_geometry, vector};
        use koebi_geom::Vector;

        let (mut doc, page) = ops::new_document().unwrap();
        let shape = || ops::Shape::Rectangle(Vector::new(20.0, 20.0));
        let [first, second] =
            [0, 1].map(|_| ops::add_shape(&mut doc, page.stack, shape()).unwrap());
        ops::rename(&mut doc, second, "Shape 2").unwrap();
        let [paint, theirs] =
            [first, second].map(|object| ops::paints(&doc, object).next().unwrap());
        let color = SocketRef::new(paint, fill::COLOR.index());
        // A fill's color passed through, of a fill of its kind's name.
        doc.link(SocketRef::new(theirs, 1), color).unwrap();
        assert_eq!(path_into(&doc, color), "Shape 2 › Fill › Color");
        // Renamed, the node shows its name.
        ops::rename(&mut doc, theirs, "Glow").unwrap();
        assert_eq!(path_into(&doc, color), "Shape 2 › Glow › Color");
        // An object's own output leaves the node out.
        let node = doc.add_node(transform_geometry::KIND).unwrap();
        let transform = SocketRef::new(node, transform_geometry::TRANSFORM.index());
        doc.link(
            SocketRef::new(second, path_object::WORLD.index()),
            transform,
        )
        .unwrap();
        assert_eq!(path_into(&doc, transform), "Shape 2 › World transform");
        // A node no object holds shows alone, its output named as it is not named again.
        let free = doc.add_node(vector::KIND).unwrap();
        let location = SocketRef::new(first, path_object::LOCATION.index());
        doc.link(SocketRef::new(free, 0), location).unwrap();
        assert_eq!(path_into(&doc, location), "Vector");
        ops::rename(&mut doc, free, "Offset").unwrap();
        assert_eq!(path_into(&doc, location), "Offset › Vector");
    }

    #[test]
    fn a_space_names_a_parent_alone_and_any_other_source_by_its_path() {
        use koebi_doc::kinds::{path_object, transform};
        use koebi_geom::Vector;

        let (mut doc, page) = ops::new_document().unwrap();
        let shape = || ops::Shape::Rectangle(Vector::new(20.0, 20.0));
        let [child, parent] =
            [0, 1].map(|_| ops::add_shape(&mut doc, page.stack, shape()).unwrap());
        ops::rename(&mut doc, parent, "Frame").unwrap();
        ops::parent(&mut doc, child, parent).unwrap();
        let space = |doc: &Document| {
            let input = ops::placement_inputs(doc, child).unwrap().parent;
            Path::of_space(doc, ops::link_source(doc, input).unwrap()).to_string()
        };
        assert_eq!(space(&doc), "Frame");
        ops::clear_parent(&mut doc, child, ClearParent::Clear).unwrap();
        let node = doc.add_node(transform::KIND).unwrap();
        let to = SocketRef::new(child, path_object::PARENT.index());
        doc.link(SocketRef::new(node, transform::TRANSFORM.index()), to)
            .unwrap();
        assert_eq!(space(&doc), "Transform");
    }

    #[test]
    fn a_path_joins_what_it_has() {
        let path = |parts| Path { parts }.to_string();
        assert_eq!(
            path([Some("Shape 2"), Some("Fill"), Some("Color")]),
            "Shape 2 › Fill › Color"
        );
        assert_eq!(
            path([Some("Shape 2"), None, Some("World transform")]),
            "Shape 2 › World transform"
        );
        assert_eq!(
            path([None, Some("Offset"), Some("Vector")]),
            "Offset › Vector"
        );
    }
}
