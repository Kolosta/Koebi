//! The nodes as the Node Graph draws them: a header with the node's name, tinted by its
//! family, then its rows ([`super::rows`]): outputs, inputs with their sockets on the node's
//! edges, and the fields of the inputs no link enters. A muted node's header is untinted, its
//! text dimmed, and what it passes through runs across it under its rows (ADR 0034). A node is
//! drawn whole at any scale, smaller as the view zooms out (ADR 0041): where its labels are too
//! small to read, its fields are inert, a press on them reaching the node.
//!
//! A node may show what one of its sockets gives ([`super::preview`]): a Preview node, and a
//! node showing its live preview.
//!
//! [`Shapes`] measures the nodes from their labels and fields only when what decides their sizes
//! changes (the document, its structure, the nodes' names, the unused sockets hidden and the
//! previews shown by the editor's switch or by each node, the document's unit, the language, the
//! fonts and the metrics), and lays them out
//! ([`super::layout`]) and the links between them when their places change too. Every frame
//! compares the document's revision and the context; steady frames read the shapes as they are.

use koebi_core::{Rect, Vec2};
use koebi_doc::{Document, Family, Graph, LinkId, NodeId, Selection, SocketRef};
use koebi_geom::Point;
use koebi_ui::Ui;

use super::fields::{Field, Width};
use super::keys;
use super::layout::{self, Feed, Item, Scratch};
use super::links;
use super::rows::{self, Row, Widths};
use super::style::Style;
use crate::editors::lengths::Lengths;

mod draw;
pub(super) mod pictures;
mod sockets;

pub(super) use pictures::Pictures;
pub(super) use sockets::{Aim, Side, Socket, Target};

/// A node measured: its rows, from `rows.0` to `rows.1` in [`Shapes::rows`], its size and its
/// family.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shape {
    node: NodeId,
    rows: (usize, usize),
    size: Vec2,
    family: Option<Family>,
    /// The widest label of a field right of it: where those fields start, past the label gap.
    column: f32,
    /// What its picture lays out ([`keys::shape`]).
    key: u64,
    /// Whether it shows an object field, whose object's name and kind its picture follows.
    shows_objects: bool,
}

/// A link laid out: the curve from its output to its input, in graph units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Wire {
    pub(super) link: LinkId,
    /// Its control points.
    pub(super) curve: [Vec2; 4],
    /// What the curve covers, its width included.
    pub(super) bounds: Rect,
    /// Whether it gives its input nothing ([`links::gives_nothing`]).
    pub(super) gives_nothing: bool,
}

/// What the shapes were last made from, compared every frame: the document shown, its
/// revision (which a node hiding its unused sockets or not advances), whether the editor's
/// switch hides every node's, and a fingerprint of the language, the fonts and the metrics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Seen {
    generation: u64,
    revision: u64,
    is_hiding_unused: bool,
    context: u64,
}

/// The nodes measured and laid out, and the links between them, kept from frame to frame.
#[derive(Clone, Debug, Default)]
pub(super) struct Shapes {
    seen: Option<Seen>,
    /// What the nodes were measured from: the context, the document, its structure and unit,
    /// the nodes' names and the unused sockets they hide, the interfaces of node groups and
    /// whether the editor's switch hides every node's.
    measured: Option<u64>,
    /// What they were laid out from, besides: the nodes' places.
    placed: Option<u64>,
    /// What, besides the graph, they were measured on, which their pictures follow
    /// ([`Pictures`]).
    basis: Option<keys::Basis>,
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
    /// The rows' widths, measured once per kind in a pass.
    widths: Widths,
    /// How many nodes and links were drawn since [`Shapes::take_drawn`] last forgot them.
    #[cfg(test)]
    drawn: core::cell::Cell<(usize, usize)>,
}

impl Shapes {
    /// Measures and lays out the nodes of `graph`, a graph of `document` (its top graph when
    /// `is_top`, whose object inputs show fields), the document of `generation`, again when what
    /// decides it changed; the unused sockets left out when the node hides them or the editor's
    /// switch hides every node's, `is_hiding_unused`. They do not know which graph they were
    /// made from: showing another graph of the document starts from new shapes
    /// (`View::reset_level`).
    pub(super) fn update(
        &mut self,
        ui: &mut Ui<'_>,
        (document, (graph, is_top), generation): (&Document, (&Graph, bool), u64),
        is_hiding_unused: bool,
        style: &Style,
    ) {
        let seen = Seen {
            generation,
            revision: document.revision(),
            is_hiding_unused,
            context: keys::context(ui, style),
        };
        if self.seen == Some(seen) {
            return;
        }
        self.seen = Some(seen);
        let lengths = Lengths::of_document(document);
        let basis = keys::Basis {
            context: seen.context,
            generation,
            is_hiding_unused,
            lengths,
        };
        let (measured, placed) = (keys::sizes(graph, basis), keys::places(graph));
        let is_measured = self.measured == Some(measured);
        if is_measured && self.placed == Some(placed) {
            self.mark_wires(graph);
            return;
        }
        koebi_core::profile_scope!("node_graph.layout");
        if !is_measured {
            self.measure(ui, (graph, is_top), (is_hiding_unused, lengths), style);
            self.measured = Some(measured);
            self.basis = Some(basis);
        }
        self.lay_out(graph, style);
        self.mark_wires(graph);
        self.placed = Some(placed);
    }

    /// Which links give their input nothing: a value deciding it moves no node.
    fn mark_wires(&mut self, graph: &Graph) {
        for wire in &mut self.wires {
            wire.gives_nothing = links::gives_nothing(graph, wire.link);
        }
    }

    /// What, besides the graph, the nodes were measured on: what their pictures follow
    /// ([`Pictures::keep_for`]).
    pub(super) fn basis(&self) -> Option<keys::Basis> {
        self.basis
    }

    /// Each node's rows and size: wide enough for its name and every row, whole pixels.
    fn measure(
        &mut self,
        ui: &mut Ui<'_>,
        (graph, is_top): (&Graph, bool),
        (is_hiding_unused, lengths): (bool, Lengths),
        style: &Style,
    ) {
        self.nodes.clear();
        self.rows.clear();
        self.widths.clear();
        for node in graph.nodes() {
            let start = self.rows.len();
            rows::rows_of((graph, is_top), node, is_hiding_unused, &mut self.rows);
            let font = &ui.styles().text.label;
            let mut widest = ui.text_width(rows::title(node), font);
            let mut height = style.header_height + 2.0 * style.padding_vertical;
            // The fields right of their labels in one column: past the widest of those labels,
            // as wide as the widest of them.
            let (mut column, mut beside) = (0.0_f32, None::<f32>);
            for (index, row) in self.rows[start..].iter().enumerate() {
                match self.widths.of(ui, (node, row), lengths, style) {
                    Width::Row(width) => widest = widest.max(width),
                    Width::Beside { label, field } => {
                        column = column.max(label);
                        beside = Some(beside.map_or(field, |widest| widest.max(field)));
                    }
                }
                let gap = if index > 0 { style.row_gap } else { 0.0 };
                height += rows::row_height(row, style) + gap;
            }
            if let Some(field) = beside {
                widest = widest.max(column + style.label_gap + field);
            }
            let width = (widest + 2.0 * style.padding).ceil().max(style.min_width);
            let size = Vec2::new(width, height.ceil());
            self.nodes.push(Shape {
                node: node.id(),
                rows: (start, self.rows.len()),
                size,
                family: rows::family_of(node.kind()),
                column,
                key: keys::shape(node, &self.rows[start..], (size, column)),
                shows_objects: self.rows[start..].iter().any(|row| {
                    matches!(
                        row,
                        Row::Input {
                            field: Some(Field::Object),
                            ..
                        }
                    )
                }),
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
            for row in &self.rows[shape.rows.0..shape.rows.1] {
                let Row::Input { input, .. } = *row else {
                    continue;
                };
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
            for (row, top, _) in self.laid_rows(at, style) {
                let Row::Input { input, ends, .. } = row else {
                    continue;
                };
                let socket = SocketRef::new(shape.node, input);
                for (order, &id) in graph.links_into(socket).iter().enumerate() {
                    let Some(link) = graph.link_of(id) else {
                        continue;
                    };
                    let Some(from) = self.output(link.from.node, link.from.index, style) else {
                        continue;
                    };
                    let y = rows::slot(top, rows::band(&row, style), ends, order, style);
                    let to = Vec2::new(self.places[at].x, y);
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
                        gives_nothing: false,
                    });
                }
            }
        }
        wires.sort_unstable_by_key(|wire| wire.link);
        self.wires = wires;
    }

    /// The rows of the shape at `at`, each with its top and its height, in graph units: below
    /// the header and the padding, a row gap apart.
    fn laid_rows<'a>(
        &'a self,
        at: usize,
        style: &'a Style,
    ) -> impl Iterator<Item = (Row, f32, f32)> + 'a {
        let shape = &self.nodes[at];
        let mut top = self.places[at].y + style.header_height + style.padding_vertical;
        self.rows[shape.rows.0..shape.rows.1]
            .iter()
            .map(move |row| {
                let height = rows::row_height(row, style);
                let row_top = top;
                top += height + style.row_gap;
                (*row, row_top, height)
            })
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
    pub(super) fn rect(&self, node: NodeId) -> Option<Rect> {
        let at = self.index(node)?;
        Some(Rect::from_origin_size(self.places[at], self.nodes[at].size))
    }

    /// The rows `node` shows, in order.
    #[cfg(test)]
    pub(super) fn rows_shown(&self, node: NodeId) -> &[Row] {
        self.index(node).map_or(&[], |at| {
            let shape = &self.nodes[at];
            &self.rows[shape.rows.0..shape.rows.1]
        })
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

    /// What the node at `at` covers when it is drawn, its sockets standing out of it by half
    /// their size, in graph units.
    fn reach(&self, at: usize, style: &Style) -> Rect {
        let rect = Rect::from_origin_size(self.places[at], self.nodes[at].size);
        rect.inset(-(style.socket_size * 0.5 + style.socket_border_width))
    }

    /// Counts a node drawn this frame, or a link.
    #[cfg(test)]
    pub(super) fn count_drawn(&self, is_node: bool) {
        let (nodes, links) = self.drawn.get();
        self.drawn.set(if is_node {
            (nodes + 1, links)
        } else {
            (nodes, links + 1)
        });
    }

    /// How many nodes and links the last frame drew, and forgets them.
    #[cfg(test)]
    pub(super) fn take_drawn(&self) -> (usize, usize) {
        self.drawn.take()
    }

    /// Where the socket of output `output` of `node` lies, in graph units.
    pub(super) fn output(&self, node: NodeId, output: usize, style: &Style) -> Option<Vec2> {
        let at = self.index(node)?;
        let right = self.places[at].x + self.nodes[at].size.x;
        self.laid_rows(at, style).find_map(|(row, top, _)| {
            let gives = match row {
                Row::Output(index) => index == output,
                Row::Input { through, .. } => through == Some(output),
                Row::Type | Row::Preview { .. } => false,
            };
            gives.then(|| Vec2::new(right, top + style.row_height * 0.5))
        })
    }

    /// Where the socket of input `input` of `node` takes its link `order` (its place among the
    /// links of a socket that takes several), in graph units.
    pub(super) fn input(
        &self,
        node: NodeId,
        input: usize,
        order: usize,
        style: &Style,
    ) -> Option<Vec2> {
        let at = self.index(node)?;
        let left = self.places[at].x;
        self.laid_rows(at, style)
            .find_map(|(row, top, _)| match row {
                Row::Input {
                    input: index, ends, ..
                } if index == input => {
                    let y = rows::slot(top, rows::band(&row, style), ends, order, style);
                    Some(Vec2::new(left, y))
                }
                _ => None,
            })
    }

    /// The node on top at `point`, in graph units: the active node of `selection` first, then
    /// the selected ones, then the others, the last drawn first.
    pub(super) fn node_at(&self, point: Vec2, selection: &Selection) -> Option<NodeId> {
        self.stacked(selection)
            .find(|&at| {
                Rect::from_origin_size(self.places[at], self.nodes[at].size).contains(point)
            })
            .map(|at| self.nodes[at].node)
    }

    /// The shapes as the pointer finds them, by index: the active node of `selection` first,
    /// then the selected ones, then the others, the last drawn first.
    fn stacked<'a>(&'a self, selection: &'a Selection) -> impl Iterator<Item = usize> + 'a {
        [Layer::Active, Layer::Selected, Layer::Other]
            .into_iter()
            .flat_map(move |layer| {
                (0..self.nodes.len())
                    .rev()
                    .filter(move |&at| Layer::of(selection, self.nodes[at].node) == layer)
            })
    }

    /// Puts on `crossed` the nodes `rect`, in graph units, crosses, by id.
    pub(super) fn crossing(&self, rect: Rect, crossed: &mut Vec<NodeId>) {
        crossed.clear();
        crossed.extend(
            self.nodes
                .iter()
                .zip(&self.places)
                .filter(|(shape, place)| {
                    Rect::from_origin_size(**place, shape.size)
                        .intersection(&rect)
                        .is_some()
                })
                .map(|(shape, _)| shape.node),
        );
    }
}

/// Where a node is drawn among the others: the selected nodes over the others, the active node
/// on top.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Layer {
    /// The nodes not selected, drawn first.
    Other,
    /// The selected nodes but the active one, over the others.
    Selected,
    /// The active node, over everything.
    Active,
}

impl Layer {
    /// The layer of `node` in `selection`.
    fn of(selection: &Selection, node: NodeId) -> Self {
        if selection.active_node() == Some(node) {
            Self::Active
        } else if selection.contains_node(node) {
            Self::Selected
        } else {
            Self::Other
        }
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
