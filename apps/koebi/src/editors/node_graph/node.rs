//! The nodes as the Node Graph draws them: a header with the node's name, tinted by its
//! family, then a row per declared output and per input. Each socket is a dot of its type's
//! color on the node's edge: outputs on the right, inputs on the left, and on the right as well
//! the output passing an input through. A socket that takes several links shows their ends one
//! below the other, in their order. Far out, where labels can no longer be read, nodes keep
//! their boxes and sockets only (ADR 0030, *Detail by scale*).
//!
//! [`Shapes`] measures the nodes from their labels only when what decides their sizes changes
//! (the document, its structure, the nodes' names, the language, the fonts and the metrics), and
//! lays them out ([`super::layout`]) and the links between them when their places change too.
//! Every frame compares the document's revision and the context; steady frames read the shapes
//! as they are.

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::{Document, Family, Graph, KindRef, LinkId, Node, NodeId, SocketRef, SocketType};
use koebi_geom::Point;
use koebi_render::{Corners, RectPrimitive};
use koebi_ui::{Align, FontStyle, Ui};

use super::keys;
use super::layout::{self, Feed, Item, Scratch};
use super::links;
use super::style::Style;
use crate::editors::node_names;

/// A row of a node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row {
    /// Declared output `index`: its label at the right, its socket on the right edge.
    Output(usize),
    /// Input `input`: its label at the left, its socket on the left edge, and on the right
    /// edge the socket of the output `through` passing it through. `ends` links enter it.
    Input {
        input: usize,
        through: Option<usize>,
        ends: usize,
    },
}

/// A node measured: its rows, from `rows.0` to `rows.1` in [`Shapes::rows`], its size and its
/// family.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    node: NodeId,
    rows: (usize, usize),
    size: Vec2,
    family: Option<Family>,
}

/// A link laid out: the curve from its output to its input, in graph units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wire {
    pub(super) link: LinkId,
    /// Its control points.
    pub(super) curve: [Vec2; 4],
    /// What the curve covers, its width included.
    pub(super) bounds: Rect,
}

/// What the shapes were last made from, compared every frame: the document shown, its
/// revision, and a fingerprint of the language, the fonts and the metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    generation: u64,
    revision: u64,
    context: u64,
}

/// The nodes measured and laid out, and the links between them, kept from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Shapes {
    seen: Option<Seen>,
    /// What the nodes were measured from: the context, the document, its structure, the nodes'
    /// names and the interfaces of node groups.
    measured: Option<u64>,
    /// What they were laid out from, besides: the nodes' places.
    placed: Option<u64>,
    /// By node.
    nodes: Vec<Shape>,
    rows: Vec<Row>,
    /// Each shape's top-left corner, in graph units.
    places: Vec<Vec2>,
    bounds: Option<Rect>,
    /// By link.
    wires: Vec<Wire>,
    items: Vec<Item>,
    feeds: Vec<Feed>,
    scratch: Scratch,
}

impl Shapes {
    /// Measures and lays out the nodes of `document`, the document of `generation`, again when
    /// what decides it changed.
    pub(super) fn update(
        &mut self,
        ui: &mut Ui<'_>,
        document: &Document,
        generation: u64,
        style: &Style,
    ) {
        let seen = Seen {
            generation,
            revision: document.revision(),
            context: keys::context(ui, style),
        };
        if self.seen == Some(seen) {
            return;
        }
        self.seen = Some(seen);
        let graph = document.graph();
        let measured = keys::sizes(graph, seen.context, seen.generation);
        let placed = keys::places(graph);
        let is_measured = self.measured == Some(measured);
        if is_measured && self.placed == Some(placed) {
            return;
        }
        koebi_core::profile_scope!("node_graph.layout");
        if !is_measured {
            self.measure(ui, graph, style);
            self.measured = Some(measured);
        }
        self.lay_out(graph, style);
        self.placed = Some(placed);
    }

    /// Each node's rows and size.
    fn measure(&mut self, ui: &mut Ui<'_>, graph: &Graph, style: &Style) {
        self.nodes.clear();
        self.rows.clear();
        for node in graph.nodes() {
            let start = self.rows.len();
            rows_of(graph, node, &mut self.rows);
            let rows = (start, self.rows.len());
            let size = measure(ui, node, &self.rows[start..], style);
            self.nodes.push(Shape {
                node: node.id(),
                rows,
                size,
                family: family_of(node.kind()),
            });
        }
        self.nodes.sort_unstable_by_key(|shape| shape.node);
    }

    /// Each node's place, what they cover, and the links between their sockets.
    fn lay_out(&mut self, graph: &Graph, style: &Style) {
        self.items.clear();
        self.items.extend(self.nodes.iter().map(|shape| {
            Item {
                node: shape.node,
                place: graph
                    .node(shape.node)
                    .and_then(|node| node.position)
                    .and_then(narrow),
                size: shape.size,
            }
        }));
        self.feeds.clear();
        for shape in &self.nodes {
            for input in inputs(&self.rows[shape.rows.0..shape.rows.1]) {
                let socket = SocketRef::new(shape.node, input);
                for (order, &id) in graph.links_into(socket).iter().enumerate() {
                    if let Some(link) = graph.link_of(id) {
                        self.feeds.push((link.from.node, shape.node, input, order));
                    }
                }
            }
        }
        layout::lay_out(
            &self.items,
            &self.feeds,
            style.gaps,
            &mut self.scratch,
            &mut self.places,
        );
        self.bounds = self
            .nodes
            .iter()
            .zip(&self.places)
            .map(|(shape, place)| Rect::from_origin_size(*place, shape.size))
            .reduce(|all, rect| all.union(&rect));
        let mut wires = core::mem::take(&mut self.wires);
        wires.clear();
        for (at, shape) in self.nodes.iter().enumerate() {
            let mut top = self.places[at].y + style.header_height;
            for row in &self.rows[shape.rows.0..shape.rows.1] {
                let height = row_height(row, style);
                if let Row::Input { input, ends, .. } = *row {
                    let socket = SocketRef::new(shape.node, input);
                    for (order, &id) in graph.links_into(socket).iter().enumerate() {
                        let Some(link) = graph.link_of(id) else {
                            continue;
                        };
                        let Some(from) = self.output(link.from.node, link.from.index, style) else {
                            continue;
                        };
                        let to =
                            Vec2::new(self.places[at].x, slot(top, height, ends, order, style));
                        let curve = links::curve(from, to, style.gaps[0]);
                        let bounds = Rect::from_min_max(
                            curve.iter().copied().fold(curve[0], Vec2::min),
                            curve.iter().copied().fold(curve[0], Vec2::max),
                        )
                        .inset(-style.link_width);
                        wires.push(Wire {
                            link: id,
                            curve,
                            bounds,
                        });
                    }
                }
                top += height;
            }
        }
        wires.sort_unstable_by_key(|wire| wire.link);
        self.wires = wires;
    }

    /// What the nodes cover, in graph units; `None` without nodes.
    pub(super) const fn bounds(&self) -> Option<Rect> {
        self.bounds
    }

    /// The links laid out, by link.
    pub(super) fn wires(&self) -> &[Wire] {
        &self.wires
    }

    /// Whether `point`, in graph units, lies on a node.
    pub(super) fn covers(&self, point: Vec2) -> bool {
        self.nodes
            .iter()
            .zip(&self.places)
            .any(|(shape, place)| Rect::from_origin_size(*place, shape.size).contains(point))
    }

    /// The rectangle of `node`, in graph units.
    #[cfg(test)]
    pub(super) fn rect(&self, node: NodeId) -> Option<Rect> {
        let at = self.index(node)?;
        Some(Rect::from_origin_size(self.places[at], self.nodes[at].size))
    }

    /// The curve of `link`, in graph units.
    #[cfg(test)]
    pub(super) fn wire(&self, link: LinkId) -> Option<[Vec2; 4]> {
        let at = self
            .wires
            .binary_search_by_key(&link, |wire| wire.link)
            .ok()?;
        Some(self.wires[at].curve)
    }

    fn index(&self, node: NodeId) -> Option<usize> {
        self.nodes
            .binary_search_by_key(&node, |shape| shape.node)
            .ok()
    }

    /// Where the socket of output `output` of `node` lies, in graph units.
    pub(super) fn output(&self, node: NodeId, output: usize, style: &Style) -> Option<Vec2> {
        let at = self.index(node)?;
        let shape = &self.nodes[at];
        let mut top = self.places[at].y + style.header_height;
        for row in &self.rows[shape.rows.0..shape.rows.1] {
            let gives = match *row {
                Row::Output(index) => index == output,
                Row::Input { through, .. } => through == Some(output),
            };
            if gives {
                let x = self.places[at].x + shape.size.x;
                return Some(Vec2::new(x, top + style.row_height * 0.5));
            }
            top += row_height(row, style);
        }
        None
    }

    /// Where the socket of input `input` of `node` takes its link `order` (its place among the
    /// links of a socket that takes several), in graph units.
    #[cfg(test)]
    pub(super) fn input(
        &self,
        node: NodeId,
        input: usize,
        order: usize,
        style: &Style,
    ) -> Option<Vec2> {
        let at = self.index(node)?;
        let shape = &self.nodes[at];
        let mut top = self.places[at].y + style.header_height;
        for row in &self.rows[shape.rows.0..shape.rows.1] {
            let height = row_height(row, style);
            if let Row::Input {
                input: index, ends, ..
            } = *row
                && index == input
            {
                let y = slot(top, height, ends, order, style);
                return Some(Vec2::new(self.places[at].x, y));
            }
            top += height;
        }
        None
    }

    /// Draws every node over `graph`, in graph units: what lies outside the clip in force is
    /// skipped, and labels too small to read are left out.
    pub(super) fn draw(&self, ui: &mut Ui<'_>, graph: &Graph, style: &Style) {
        let font = &ui.styles().text.label;
        let font = ui.readable(font.size).then_some(font);
        // Sockets stand out of their node by half their size.
        let overhang = style.socket_size * 0.5 + style.socket_border_width;
        for (shape, place) in self.nodes.iter().zip(&self.places) {
            let rect = Rect::from_origin_size(*place, shape.size);
            if ui.is_hidden(rect.inset(-overhang)) {
                continue;
            }
            let Some(node) = graph.node(shape.node) else {
                continue;
            };
            draw_box(ui, rect, style, style.header(shape.family));
            let header = Rect::from_min_max(
                rect.min,
                Vec2::new(rect.max.x, rect.min.y + style.header_height),
            );
            if let Some(font) = font {
                let title_rect = Rect::from_min_max(
                    Vec2::new(header.min.x + style.padding, header.min.y),
                    Vec2::new(header.max.x - style.padding, header.max.y),
                );
                ui.label(title(node), title_rect, font, style.text, Align::Start);
            }
            let mut top = header.max.y;
            for row in &self.rows[shape.rows.0..shape.rows.1] {
                let height = row_height(row, style);
                let line = Rect::from_min_max(
                    Vec2::new(rect.min.x, top),
                    Vec2::new(rect.max.x, top + style.row_height),
                );
                draw_row(ui, node, row, (line, height), style, font);
                top += height;
            }
        }
    }
}

/// The inputs that `rows` show.
fn inputs(rows: &[Row]) -> impl Iterator<Item = usize> + '_ {
    rows.iter().filter_map(|row| match *row {
        Row::Input { input, .. } => Some(input),
        Row::Output(_) => None,
    })
}

/// The node's frame: its body, its header in `header`, and its border over both.
fn draw_box(ui: &mut Ui<'_>, rect: Rect, style: &Style, header: Color) {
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
    if style.border_width > 0.0 {
        let frame = RectPrimitive::new(rect, Color::TRANSPARENT)
            .with_corner_radius(style.radius)
            .with_border(style.border_width, style.border);
        scene.push_rect(&frame);
    }
}

/// One row: its label in `font` when it is read, and its sockets on the node's edges. `line` is
/// the row's first line, `height` the whole row's.
fn draw_row(
    ui: &mut Ui<'_>,
    node: &Node,
    row: &Row,
    (line, height): (Rect, f32),
    style: &Style,
    font: Option<&FontStyle>,
) {
    let label = Rect::from_min_max(
        Vec2::new(line.min.x + style.padding, line.min.y),
        Vec2::new(line.max.x - style.padding, line.max.y),
    );
    let kind = node.kind();
    match *row {
        Row::Output(index) => {
            if let Some(font) = font {
                let name = output_name(kind, index).unwrap_or_default();
                ui.label(name, label, font, style.text, Align::End);
            }
            if let Some(ty) = kind.output(index) {
                socket(ui, Vec2::new(line.max.x, line.center().y), ty, 1, style);
            }
        }
        Row::Input {
            input,
            through,
            ends,
        } => {
            if let Some(font) = font {
                let name = input_name(kind, input).unwrap_or_default();
                ui.label(name, label, font, style.text, Align::Start);
            }
            if let Some((ty, multi)) = kind.input(input) {
                // In the middle of the row, which grows with the ends a multi socket takes.
                let center = Vec2::new(line.min.x, line.min.y + height * 0.5);
                socket(ui, center, ty, if multi { ends } else { 1 }, style);
            }
            if let Some(ty) = through.and_then(|output| kind.output(output)) {
                socket(ui, Vec2::new(line.max.x, line.center().y), ty, 1, style);
            }
        }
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

/// The height of a socket taking `ends` links' ends: a dot for one or none, a pill for more.
fn socket_height(ends: usize, style: &Style) -> f32 {
    #[allow(clippy::cast_precision_loss, reason = "a few links")]
    let ends = ends.max(1) as f32;
    ends * (style.socket_size + style.multi_gap) - style.multi_gap
}

/// Where the end `order` of a socket taking `ends` links lies, on a row from `top`, `height`
/// high: the socket sits in the middle of the row, its ends one below the other.
fn slot(top: f32, height: f32, ends: usize, order: usize, style: &Style) -> f32 {
    let spare = height - socket_height(ends, style);
    let first = top + spare * 0.5 + style.socket_size * 0.5;
    #[allow(clippy::cast_precision_loss, reason = "a few links")]
    let order = order.min(ends.saturating_sub(1)) as f32;
    first + order * (style.socket_size + style.multi_gap)
}

/// The rows of `node`, in order, pushed on `rows`.
fn rows_of(graph: &Graph, node: &Node, rows: &mut Vec<Row>) {
    let id = node.id();
    let ends = |input: usize| graph.links_into(SocketRef::new(id, input)).len();
    match node.kind() {
        KindRef::Static(kind) => {
            rows.extend((0..kind.outputs.len()).map(Row::Output));
            rows.extend((0..kind.inputs.len()).map(|input| Row::Input {
                input,
                through: kind.pass_through_of(input),
                ends: ends(input),
            }));
        }
        KindRef::Group { interface, .. } => {
            rows.extend((0..interface.outputs.len()).map(Row::Output));
            rows.extend((0..interface.inputs.len()).map(|input| Row::Input {
                input,
                through: None,
                ends: ends(input),
            }));
        }
        KindRef::GroupInput(interface) => {
            rows.extend((0..interface.inputs.len()).map(Row::Output));
        }
        KindRef::GroupOutput(interface) => {
            rows.extend((0..interface.outputs.len()).map(|input| Row::Input {
                input,
                through: None,
                ends: ends(input),
            }));
        }
        KindRef::Opaque(opaque) => {
            rows.extend((0..opaque.outputs.len()).map(Row::Output));
            rows.extend((0..opaque.inputs.len()).map(|input| Row::Input {
                input,
                through: None,
                ends: ends(input),
            }));
        }
    }
}

/// The height of `row`: a socket that takes several links grows with them, a gap above and
/// below.
fn row_height(row: &Row, style: &Style) -> f32 {
    match *row {
        Row::Input { ends, .. } if ends > 1 => style
            .row_height
            .max(socket_height(ends, style) + 2.0 * style.multi_gap),
        _ => style.row_height,
    }
}

/// The size of `node` with `rows`: wide enough for its name and every label, whole pixels.
fn measure(ui: &mut Ui<'_>, node: &Node, rows: &[Row], style: &Style) -> Vec2 {
    let font = &ui.styles().text.label;
    let kind = node.kind();
    let mut widest = ui.text_width(title(node), font);
    let mut height = style.header_height + style.padding_vertical;
    for row in rows {
        let name = match *row {
            Row::Output(index) => output_name(kind, index),
            Row::Input { input, .. } => input_name(kind, input),
        };
        widest = widest.max(ui.text_width(name.unwrap_or_default(), font));
        height += row_height(row, style);
    }
    let width = (widest + 2.0 * style.padding).ceil().max(style.min_width);
    Vec2::new(width, height.ceil())
}

/// The name a node's header shows: the kind's, translated, unless the node has one of its own.
fn title(node: &Node) -> &str {
    match node.kind() {
        KindRef::Static(kind) if node.name == kind.name => node_names::kind_name(kind),
        _ => &node.name,
    }
}

/// The family whose color tints a node of `kind`.
fn family_of(kind: &KindRef) -> Option<Family> {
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
        KindRef::Group { interface, .. } => interface.outputs.get(index).map(|s| &*s.name),
        KindRef::GroupInput(interface) => interface.inputs.get(index).map(|s| &*s.name),
        KindRef::GroupOutput(_) => None,
        KindRef::Opaque(opaque) => opaque.outputs.get(index).map(|s| &*s.name),
    }
}

/// The name of input `index` of a node of `kind`.
fn input_name(kind: &KindRef, index: usize) -> Option<&str> {
    match kind {
        KindRef::Static(kind) => node_names::input_name(kind, index),
        KindRef::Group { interface, .. } => interface.inputs.get(index).map(|s| &*s.name),
        KindRef::GroupOutput(interface) => interface.outputs.get(index).map(|s| &*s.name),
        KindRef::GroupInput(_) => None,
        KindRef::Opaque(opaque) => opaque.inputs.get(index).map(|s| &*s.name),
    }
}

/// `point` in f32, held to what f32 holds; `None` when it is no number.
fn narrow(point: Point) -> Option<Vec2> {
    let is_finite = point.x.is_finite() && point.y.is_finite();
    #[allow(
        clippy::cast_possible_truncation,
        reason = "a node's place, clamped to what f32 holds"
    )]
    let narrow = |value: f64| value.clamp(-1e30, 1e30) as f32;
    is_finite.then(|| Vec2::new(narrow(point.x), narrow(point.y)))
}
