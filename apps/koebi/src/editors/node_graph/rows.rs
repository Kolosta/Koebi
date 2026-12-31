//! A node's rows in the Node Graph: a row per declared output, then what it shows of a socket,
//! then a row per input, from the node's kind and the links of the graph; how tall each is,
//! where its sockets lie, how wide it asks to be, and how it draws.
//!
//! - **Sockets** are dots of their type's color on the node's edges: outputs on the right,
//!   inputs on the left, and on the right as well the output passing an input through. A socket
//!   that takes several links shows their ends one below the other, in their order.
//! - **Fields:** an input no link enters shows its value in the field of its type
//!   ([`super::fields`]), which may take more than a line (a vector).
//! - **Unused sockets** are shown unless the node hides them or the editor's switch hides
//!   every node's (ADR 0040): an output nothing reads, a pass-through output nothing reads, and
//!   an input nothing enters that has no field and passes nothing read through.
//! - **Types** (ADR 0039, [`super::data_type`]): a node whose kind belongs to a family of kinds
//!   shows its data type in a dropdown, on a row below its outputs.
//! - **Previews** (ADR 0037, [`super::preview`]): a Preview node shows what enters it, in a
//!   square for a picture (a layer, a geometry, a paint, a coverage), on lines for a value; a
//!   node showing its live preview ([`Node::is_showing_preview`]) shows what its first output
//!   of a picture gives, in a square. Between the outputs and the inputs.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::eval::Inspected;
use koebi_doc::kinds::preview;
use koebi_doc::{
    Family, Graph, GroupSocket, KindRef, Node, NodeGroup, Quantity, SocketRef, SocketType,
};
use koebi_render::{Corners, RectPrimitive};
use koebi_ui::{Align, FontStyle, Ui, WidgetId};

use super::data_type;
use super::fields::{self, Field, Objects, States};
use super::style::Style;
use crate::editors::lengths::Lengths;
use crate::editors::node_names;

mod widths;

pub(super) use widths::Widths;

/// The index the id of a node's Type row is made with, apart from its inputs' fields'.
pub(super) const TYPE_ROW: u64 = u64::MAX;

/// A row of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Row {
    /// Declared output `index`: its label at the right, its socket on the right edge.
    Output(usize),
    /// The node's data type, in a dropdown of its family's types ([`super::data_type`]): no
    /// socket.
    Type,
    /// Input `input`: its label at the left, its socket on the left edge, and on the right
    /// edge the socket of the output `through` passing it through. `ends` links enter it; with
    /// none, its value shows in `field`, if its type has one.
    Input {
        input: usize,
        through: Option<usize>,
        ends: usize,
        field: Option<Field>,
    },
    /// What `socket` of the node gives, as `look` says ([`super::preview`]): no socket of its
    /// own.
    Preview { socket: Inspected, look: Look },
}

/// How a node shows what a socket gives: as its type does, which the link entering it says
/// for a Preview node.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Look {
    /// In a square: a layer, a geometry, a paint, a coverage.
    Picture,
    /// On `lines`, its numbers read as `quantity`.
    Value { quantity: Quantity, lines: Lines },
}

/// The lines a value shows on.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum Lines {
    /// One: a boolean, a whole number, a number, a color, a text, a choice, or nothing.
    One,
    /// Two: a vector's parts.
    Vector,
    /// Three: a transform's location, rotation and scale.
    Transform,
}

impl Lines {
    /// How many.
    pub(super) const fn count(self) -> usize {
        match self {
            Self::One => 1,
            Self::Vector => 2,
            Self::Transform => 3,
        }
    }
}

/// What a row draws besides its sockets: the labels' font, how lengths read, the fields'
/// states, where their menus and pickers stay (the editor, in the window), and whether the
/// fields are inert, too small to edit (ADR 0041).
pub(super) struct Detail<'a> {
    pub(super) font: &'a FontStyle,
    pub(super) lengths: Lengths,
    pub(super) states: &'a mut States,
    /// What the object fields list and pick with.
    pub(super) objects: Objects<'a>,
    pub(super) bounds: Rect,
    pub(super) is_inert: bool,
}

/// Pushes the rows of `node` of `graph` on `rows`, the unused sockets left out when the node
/// hides them ([`Node::is_hiding_unused`], ADR 0040) or the editor's switch hides every node's,
/// `is_hiding_all`. Inside a node group (`is_top` false), an object input shows no field: it
/// refers to nothing, the group taking an object through its interface (ADR 0042).
pub(super) fn rows_of(
    (graph, is_top): (&Graph, bool),
    node: &Node,
    is_hiding_all: bool,
    rows: &mut Vec<Row>,
) {
    let is_showing_unused = !is_hiding_all && !node.is_hiding_unused;
    let id = node.id();
    let kind = node.kind();
    let is_read = |output: usize| {
        is_showing_unused
            || graph
                .links_from(SocketRef::new(id, output))
                .next()
                .is_some()
    };
    let (outputs, inputs) = counts(kind);
    rows.extend(
        (0..outputs)
            .filter(|&output| is_read(output))
            .map(Row::Output),
    );
    if data_type::family_of(kind).is_some() {
        rows.push(Row::Type);
    }
    rows.extend(preview_row(graph, node));
    for input in 0..inputs {
        let ends = graph.links_into(SocketRef::new(id, input)).len();
        let field = kind
            .input(input)
            .filter(|_| ends == 0)
            .and_then(|(ty, multi)| Field::of(ty, multi, quantity_of(kind, input)))
            .filter(|&field| is_top || field != Field::Object);
        let through = match kind {
            KindRef::Static(kind) => kind
                .pass_through_of(input)
                .filter(|&output| is_read(output)),
            _ => None,
        };
        if !is_showing_unused && !is_used(ends, field, through) {
            continue;
        }
        rows.push(Row::Input {
            input,
            through,
            ends,
            field,
        });
    }
}

/// What `node` of `graph` shows of a socket (ADR 0037), if anything: a Preview node what enters
/// it, a node showing its live preview what its first output of a picture gives.
fn preview_row(graph: &Graph, node: &Node) -> Option<Row> {
    let kind = node.kind();
    if let KindRef::Static(of) = kind
        && of.id == preview::KIND.id
    {
        let input = preview::VALUE.index();
        let from = (graph.links_into(SocketRef::new(node.id(), input)).first())
            .and_then(|&id| graph.link_of(id))
            .map(|link| link.from);
        let look = from
            .and_then(|from| Some(look_of(graph.node(from.node)?.kind(), from.index)))
            .unwrap_or(Look::Value {
                quantity: Quantity::Scalar,
                lines: Lines::One,
            });
        return Some(Row::Preview {
            socket: Inspected::Input(input),
            look,
        });
    }
    let output = kind.preview_output().filter(|_| node.is_showing_preview)?;
    Some(Row::Preview {
        socket: Inspected::Output(output),
        look: Look::Picture,
    })
}

/// How what output `output` of a node of `kind` gives shows.
fn look_of(kind: &KindRef, output: usize) -> Look {
    let lines = match kind.output(output) {
        Some(
            SocketType::Layer | SocketType::Geometry | SocketType::Paint | SocketType::Coverage,
        ) => {
            return Look::Picture;
        }
        Some(SocketType::Vector) => Lines::Vector,
        Some(SocketType::Transform) => Lines::Transform,
        _ => Lines::One,
    };
    Look::Value {
        quantity: output_quantity(kind, output),
        lines,
    }
}

/// How output `output` of a node of `kind` reads: as the input it passes through, or its node
/// group's interface; a plain number otherwise (outputs declare no quantity).
fn output_quantity(kind: &KindRef, output: usize) -> Quantity {
    let quantity = match kind {
        KindRef::Static(of) => (of.passed_through(output))
            .and_then(|input| of.inputs.get(input))
            .map(|decl| decl.quantity),
        KindRef::Group { interface, .. } => interface.outputs.get(output).map(|s| s.quantity),
        KindRef::GroupInput(interface) => interface.inputs.get(output).map(|s| s.quantity),
        KindRef::GroupOutput(_) | KindRef::Opaque(_) => None,
    };
    quantity.unwrap_or(Quantity::Scalar)
}

/// Whether an input `ends` links enter, showing `field` and passing through the output `through`
/// something reads, is used: a link enters it, it shows a field, or what it passes is read.
const fn is_used(ends: usize, field: Option<Field>, through: Option<usize>) -> bool {
    ends > 0 || field.is_some() || through.is_some()
}

/// How many declared outputs and inputs a node of `kind` has.
fn counts(kind: &KindRef) -> (usize, usize) {
    match kind {
        KindRef::Static(kind) => (kind.outputs.len(), kind.inputs.len()),
        KindRef::Group { interface, .. } => (interface.outputs.len(), interface.inputs.len()),
        KindRef::GroupInput(interface) => (interface.inputs.len(), 0),
        KindRef::GroupOutput(interface) => (0, interface.outputs.len()),
        KindRef::Opaque(opaque) => (opaque.outputs.len(), opaque.inputs.len()),
    }
}

/// How input `input` of a node of `kind` reads: as its declaration or its node group's interface
/// says; a plain number when nothing does.
fn quantity_of(kind: &KindRef, input: usize) -> Quantity {
    let quantity = match kind {
        KindRef::Static(kind) => kind.inputs.get(input).map(|decl| decl.quantity),
        KindRef::Group { interface, .. } => interface.inputs.get(input).map(|s| s.quantity),
        KindRef::GroupOutput(interface) => interface.outputs.get(input).map(|s| s.quantity),
        KindRef::GroupInput(_) | KindRef::Opaque(_) => None,
    };
    quantity.unwrap_or(Quantity::Scalar)
}

/// The height of `row`: its lines, a row gap apart; a socket that takes several links grows
/// with them, a gap above and below; a picture is a square.
pub(super) fn row_height(row: &Row, style: &Style) -> f32 {
    match *row {
        Row::Input { ends, .. } if ends > 1 => style
            .row_height
            .max(socket_height(ends, style) + 2.0 * style.multi_gap),
        Row::Input {
            field: Some(field), ..
        } => {
            #[allow(clippy::cast_precision_loss, reason = "three lines at most")]
            let lines = field.lines() as f32;
            lines * style.row_height + (lines - 1.0) * style.row_gap
        }
        Row::Preview {
            look: Look::Picture,
            ..
        } => style.preview.size,
        Row::Preview {
            look: Look::Value { lines, .. },
            ..
        } => {
            #[allow(clippy::cast_precision_loss, reason = "three lines at most")]
            let lines = lines.count() as f32;
            lines * style.row_height + (lines - 1.0) * style.row_gap
        }
        _ => style.row_height,
    }
}

/// The band of `row` its sockets lie in the middle of: its first line, or the whole row of a
/// socket that takes several links.
pub(super) fn band(row: &Row, style: &Style) -> f32 {
    match *row {
        Row::Input { ends, .. } if ends > 1 => row_height(row, style),
        _ => style.row_height,
    }
}

/// Where the end `order` of a socket taking `ends` links lies, on a band from `top`, `band`
/// high: the socket sits in the middle of the band, its ends one below the other.
pub(super) fn slot(top: f32, band: f32, ends: usize, order: usize, style: &Style) -> f32 {
    let spare = band - socket_height(ends, style);
    let first = top + spare * 0.5 + style.socket_size * 0.5;
    #[allow(clippy::cast_precision_loss, reason = "a few links")]
    let order = order.min(ends.saturating_sub(1)) as f32;
    first + order * (style.socket_size + style.multi_gap)
}

/// The height of a socket taking `ends` links' ends: a dot for one or none, a pill for more.
fn socket_height(ends: usize, style: &Style) -> f32 {
    #[allow(clippy::cast_precision_loss, reason = "a few links")]
    let ends = ends.max(1) as f32;
    ends * (style.socket_size + style.multi_gap) - style.multi_gap
}

/// The node's frame: its body, its header in `header`, and its border over both, `border` its
/// color and width.
pub(super) fn draw_box(
    ui: &mut Ui<'_>,
    rect: Rect,
    style: &Style,
    (header, border): (Color, (Color, f32)),
) {
    let scene = ui.scene();
    scene.push_rect(&RectPrimitive::new(rect, style.body).with_corner_radius(style.radius));
    let top = Rect::from_min_max(
        rect.min,
        Vec2::new(rect.max.x, rect.min.y + style.header_height),
    );
    let corners = Corners {
        top_left: style.radius,
        top_right: style.radius,
        bottom_right: 0.0,
        bottom_left: 0.0,
    };
    scene.push_rect(&RectPrimitive::new(top, header).with_corner_radii(corners));
    let (color, width) = border;
    if width > 0.0 {
        let frame = RectPrimitive::new(rect, Color::TRANSPARENT)
            .with_corner_radius(style.radius)
            .with_border(width, color);
        scene.push_rect(&frame);
    }
}

/// Draws `row` of `node` in `rect` (the whole row, from the node's left edge to its right): its
/// sockets on the edges, and its label or field as `detail` says, under `id`; a field right of
/// its label in the node's `column` ([`Width::Beside`]), inert when `detail` says so.
pub(super) fn draw_row(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (node, row): (&Node, &Row),
    (rect, column): (Rect, f32),
    style: &Style,
    detail: Detail<'_>,
) {
    let line = Rect::from_min_max(
        rect.min,
        Vec2::new(rect.max.x, rect.min.y + style.row_height),
    );
    let inner = |rect: Rect| {
        Rect::from_min_max(
            Vec2::new(rect.min.x + style.padding, rect.min.y),
            Vec2::new(rect.max.x - style.padding, rect.max.y),
        )
    };
    let kind = node.kind();
    // A muted node's labels dimmed, as its title.
    let text = style.text_of(node);
    match *row {
        Row::Output(index) => {
            let name = output_name(kind, index).unwrap_or_default();
            ui.label(name, inner(line), detail.font, text, Align::End);
            if let Some(ty) = kind.output(index) {
                socket(ui, Vec2::new(line.max.x, line.center().y), ty, 1, style);
            }
        }
        Row::Input {
            input,
            through,
            ends,
            field,
        } => {
            let name = input_name(kind, input).unwrap_or_default();
            match field {
                Some(field) => {
                    let shown = (node, input, field);
                    let Detail {
                        lengths,
                        states,
                        mut objects,
                        bounds,
                        is_inert,
                        ..
                    } = detail;
                    let is_waiting = states.is_waiting();
                    let id = id.with(input as u64);
                    let at = (inner(rect), bounds);
                    let label = (name, column);
                    let mut draw = |ui: &mut Ui<'_>| {
                        let read = (lengths, &mut *states, objects.reborrow());
                        fields::draw(ui, id, shown, label, at, style, read);
                    };
                    ui.wait_while(is_waiting, |ui| {
                        if is_inert {
                            ui.inert(draw);
                        } else {
                            draw(ui);
                        }
                    });
                }
                None => {
                    ui.label(name, inner(line), detail.font, text, Align::Start);
                }
            }
            if let Some((ty, multi)) = kind.input(input) {
                let center = rect.min.y + band(row, style) * 0.5;
                socket(
                    ui,
                    Vec2::new(line.min.x, center),
                    ty,
                    if multi { ends } else { 1 },
                    style,
                );
            }
            if let Some(ty) = through.and_then(|output| kind.output(output)) {
                socket(ui, Vec2::new(line.max.x, line.center().y), ty, 1, style);
            }
        }
        Row::Type => {
            if let Some(family) = data_type::family_of(kind) {
                let at = (inner(line), detail.bounds);
                let is_waiting = detail.states.is_waiting();
                let mut draw = |ui: &mut Ui<'_>| {
                    data_type::draw(ui, id.with(TYPE_ROW), (node, family), at, detail.states);
                };
                ui.wait_while(is_waiting, |ui| {
                    if detail.is_inert {
                        ui.inert(draw);
                    } else {
                        draw(ui);
                    }
                });
            }
        }
        // Drawn with what the socket gives ([`super::preview`]).
        Row::Preview { .. } => {}
    }
}

/// A socket of type `ty` centred on `center`, tall enough for `ends` links' ends.
fn socket(ui: &mut Ui<'_>, center: Vec2, ty: SocketType, ends: usize, style: &Style) {
    let size = Vec2::new(style.socket_size, socket_height(ends, style));
    let mut dot = RectPrimitive::new(Rect::from_center_size(center, size), style.socket(ty))
        .with_corner_radius(style.socket_size * 0.5);
    if style.socket_border_width > 0.0 {
        dot = dot.with_border(style.socket_border_width, style.socket_border);
    }
    ui.scene().push_rect(&dot);
}

/// The name a node's header shows: the kind's, translated, unless the node has one of its own;
/// the names a node group gives its uses (*Make Group*'s), its Group Input and its Group
/// Output, translated while they are kept.
pub(super) fn title(node: &Node) -> &str {
    let given = match node.kind() {
        KindRef::Static(kind) if node.name == kind.name => return node_names::kind_name(kind),
        KindRef::Group { .. } => node_names::GROUP,
        KindRef::GroupInput(_) => NodeGroup::INPUT_NAME,
        KindRef::GroupOutput(_) => NodeGroup::OUTPUT_NAME,
        KindRef::Static(_) | KindRef::Opaque(_) => return &node.name,
    };
    if node.name == given {
        node_names::given_name(given)
    } else {
        &node.name
    }
}

/// The family whose color tints a node of `kind`.
pub(super) fn family_of(kind: &KindRef) -> Option<Family> {
    match kind {
        KindRef::Static(kind) => Some(kind.family),
        KindRef::Group { .. } | KindRef::GroupInput(_) | KindRef::GroupOutput(_) => {
            Some(Family::Group)
        }
        KindRef::Opaque(_) => None,
    }
}

/// The name of output `index` of a node of `kind`.
fn output_name(kind: &KindRef, index: usize) -> Option<&str> {
    match kind {
        KindRef::Static(kind) => node_names::output_name(kind, index),
        KindRef::Group { interface, .. } => interface.outputs.get(index).map(socket_name),
        KindRef::GroupInput(interface) => interface.inputs.get(index).map(socket_name),
        KindRef::GroupOutput(_) => None,
        KindRef::Opaque(opaque) => opaque.outputs.get(index).map(|s| &*s.name),
    }
}

/// The name of a socket of a node group's interface: the name of the socket it was made from,
/// translated, or the user's.
fn socket_name(socket: &GroupSocket) -> &str {
    node_names::given_name(&socket.name)
}

/// The name of input `index` of a node of `kind`.
fn input_name(kind: &KindRef, index: usize) -> Option<&str> {
    match kind {
        KindRef::Static(kind) => node_names::input_name(kind, index),
        KindRef::Group { interface, .. } => interface.inputs.get(index).map(socket_name),
        KindRef::GroupOutput(interface) => interface.outputs.get(index).map(socket_name),
        KindRef::GroupInput(_) => None,
        KindRef::Opaque(opaque) => opaque.inputs.get(index).map(|s| &*s.name),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_input_is_used_when_linked_shown_in_a_field_or_passing_what_is_read() {
        let field = Some(Field::Switch);
        assert!(!is_used(0, None, None));
        assert!(is_used(1, None, None));
        assert!(is_used(0, field, None));
        // Without a field (geometry), passing through an output something reads.
        assert!(is_used(0, None, Some(0)));
    }

    #[test]
    fn a_vector_takes_three_lines_a_row_gap_apart() {
        let style = Style::resolve(
            &koebi_design::DesignSystem::new(&koebi_tokens::KOEBI)
                .expect("Koebi's schema is valid"),
        );
        let row = |field| Row::Input {
            input: 0,
            through: None,
            ends: 0,
            field,
        };
        let vector = row(Some(Field::Vector(Quantity::Length)));
        let expected = 3.0 * style.row_height + 2.0 * style.row_gap;
        assert!((row_height(&vector, &style) - expected).abs() < 1e-4);
        // Its sockets lie by its first line.
        assert!((band(&vector, &style) - style.row_height).abs() < 1e-4);
        assert!((row_height(&row(Some(Field::Switch)), &style) - style.row_height).abs() < 1e-4);
    }
}
