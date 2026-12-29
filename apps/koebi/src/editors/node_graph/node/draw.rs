//! Drawing the nodes ([`super`]): each node's box, header and rows over the graph, whole at any
//! scale (ADR 0041), the selected ones over the others, what is outside the clip or out of sight
//! skipped.

use core::hash::{Hash, Hasher};
use std::hash::DefaultHasher;

use koebi_core::{Rect, Vec2};
use koebi_doc::eval::Inspected;
use koebi_doc::{Document, Graph, Node, Selection, SocketRef};
use koebi_ui::{Align, Ui, WidgetId};

use super::super::fields::{Objects, States};
use super::super::links;
use super::super::preview::{self, Inspecting};
use super::super::rows::{self, Detail, Look, Row};
use super::super::style::Style;
use super::{Layer, Pictures, Shapes};
use crate::editors::lengths::Lengths;
use crate::editors::object_field;

/// A fingerprint of the objects `node`'s inputs refer to as its object fields show them from
/// `document`, their names and kinds: what its picture follows besides the node. Names are typed
/// by the user: the standard hasher takes them.
fn objects_shown(node: &Node, document: &Document) -> u64 {
    let mut hasher = DefaultHasher::new();
    let graph = document.graph();
    for index in (0..).take_while(|&index| node.input(index).is_some()) {
        if let Some(object) = graph.reference(SocketRef::new(node.id(), index)) {
            object_field::shown(document, object).hash(&mut hasher);
        }
    }
    hasher.finish()
}

impl Shapes {
    /// Draws every node over `graph`, in graph units, under `id`, the selected nodes of
    /// `selection` over the others and its active node on top: what lies outside the clip in
    /// force is skipped, and outside `in_sight` (the graph the editor shows) as well when it is
    /// given, which no field of theirs owning the input does not keep. Each node is drawn whole
    /// at any scale; where the labels are too small to read, its fields are inert (ADR 0041),
    /// and when `pictures` are given it is drawn again from its own among them. Lengths
    /// read as `lengths`; the fields keep their states in `states`, list and pick objects through
    /// `objects` and keep their menus and pickers inside `bounds` (the editor, in the window);
    /// what the nodes show of their sockets is asked for through `inspecting`.
    pub(in crate::editors::node_graph) fn draw(
        &self,
        ui: &mut Ui<'_>,
        (id, graph, selection, in_sight): (WidgetId, &Graph, &Selection, Option<Rect>),
        style: &Style,
        (lengths, states, mut objects, bounds): (Lengths, &mut States, Objects<'_>, Rect),
        mut inspecting: Inspecting<'_>,
        pictures: Option<&mut Pictures>,
    ) {
        let font = &ui.styles().text.label;
        // Too small to edit: a press on a field reaches the node, which is drawn as it was last
        // when given its pictures.
        let is_inert = !ui.readable(font.size);
        let mut pictures = pictures.filter(|_| is_inert);
        for layer in [Layer::Other, Layer::Selected, Layer::Active] {
            for at in 0..self.nodes.len() {
                if Layer::of(selection, self.nodes[at].node) != layer
                    || in_sight
                        .is_some_and(|seen| self.reach(at, style).intersection(&seen).is_none())
                {
                    continue;
                }
                let detail = Detail {
                    font,
                    lengths,
                    states: &mut *states,
                    objects: objects.reborrow(),
                    bounds,
                    is_inert,
                };
                let drawn = (detail, &mut inspecting, pictures.as_deref_mut());
                self.draw_node(ui, (id, graph, at), style, layer, drawn);
            }
        }
    }

    /// Draws the node at `at` of `graph` under `id`, in `layer`: its box and its rows, with
    /// their labels and fields as `detail` says, then what it shows of its sockets, asked for
    /// through `inspecting`; both from their pictures in `pictures` when they are given.
    fn draw_node(
        &self,
        ui: &mut Ui<'_>,
        (id, graph, at): (WidgetId, &Graph, usize),
        style: &Style,
        layer: Layer,
        (detail, inspecting, pictures): (Detail<'_>, &mut Inspecting<'_>, Option<&mut Pictures>),
    ) {
        if ui.is_hidden(self.reach(at, style)) {
            return;
        }
        #[cfg(test)]
        self.count_drawn(true);
        let Some(node) = graph.node(self.nodes[at].node) else {
            return;
        };
        let objects = if pictures.is_some() && self.nodes[at].shows_objects {
            objects_shown(node, detail.objects.document)
        } else {
            0
        };
        let (read, mut detail) = ((detail.font, detail.lengths), detail);
        let mut body =
            |ui: &mut Ui<'_>| self.draw_body(ui, (id, node, at), style, layer, &mut detail);
        let Some(pictures) = pictures else {
            body(ui);
            for (socket, look, rect) in self.previews(at, style) {
                let shown = preview::ask(ui, (node, socket, look), rect, style, inspecting);
                preview::show(ui, (node, look, &shown), rect, style, read);
            }
            return;
        };
        let place = self.places[at];
        let look = (layer, self.nodes[at].key, objects);
        pictures.give(ui, (at, node, place), look, body);
        let asked = pictures.asking();
        for (socket, look, rect) in self.previews(at, style) {
            asked.push(preview::ask(
                ui,
                (node, socket, look),
                rect,
                style,
                inspecting,
            ));
        }
        if !asked.is_empty() {
            pictures.give_previews(ui, (at, place), |ui, shown| {
                for ((_, look, rect), shown) in self.previews(at, style).zip(shown) {
                    preview::show(ui, (node, look, shown), rect, style, read);
                }
            });
        }
    }

    /// Draws `node`, at `at`, under `id` in `layer`: its box, its title and its rows but what it
    /// shows of its sockets, with their labels and fields as `detail` says.
    fn draw_body(
        &self,
        ui: &mut Ui<'_>,
        (id, node, at): (WidgetId, &Node, usize),
        style: &Style,
        layer: Layer,
        detail: &mut Detail<'_>,
    ) {
        let (shape, place) = (&self.nodes[at], self.places[at]);
        let rect = Rect::from_origin_size(place, shape.size);
        // A muted node loses its family's tint and dims its text.
        let header = if node.is_muted() {
            style.header_muted
        } else {
            style.header(shape.family)
        };
        let border = match layer {
            Layer::Other => (style.border, style.border_width),
            Layer::Selected => (style.border_selected, style.border_width_selected),
            Layer::Active => (style.border_active, style.border_width_selected),
        };
        rows::draw_box(ui, rect, style, (header, border));
        // What a muted node passes through, under its rows: its sockets and labels over it.
        if node.is_muted() {
            self.draw_passed(ui, node, style);
        }
        let id = id.with(shape.node.0);
        let title = Rect::from_min_max(
            Vec2::new(rect.min.x + style.padding, rect.min.y),
            Vec2::new(rect.max.x - style.padding, rect.min.y + style.header_height),
        );
        ui.label(
            rows::title(node),
            title,
            detail.font,
            style.text_of(node),
            Align::Start,
        );
        for (row, top, height) in self.laid_rows(at, style) {
            if matches!(row, Row::Preview { .. }) {
                continue;
            }
            let row_rect = Rect::from_min_max(
                Vec2::new(rect.min.x, top),
                Vec2::new(rect.max.x, top + height),
            );
            let row_detail = Detail {
                font: detail.font,
                lengths: detail.lengths,
                states: &mut *detail.states,
                objects: detail.objects.reborrow(),
                bounds: detail.bounds,
                is_inert: detail.is_inert,
            };
            let at = (row_rect, shape.column);
            rows::draw_row(ui, id, (node, &row), at, style, row_detail);
        }
    }

    /// What the node at `at` shows of its sockets, in the order of its rows: each socket, as
    /// what, and where, inside the node's padding.
    fn previews<'a>(
        &'a self,
        at: usize,
        style: &'a Style,
    ) -> impl Iterator<Item = (Inspected, Look, Rect)> + 'a {
        let rect = Rect::from_origin_size(self.places[at], self.nodes[at].size);
        let padding = style.padding;
        self.laid_rows(at, style)
            .filter_map(move |(row, top, height)| match row {
                Row::Preview { socket, look } => {
                    let inner = Rect::from_min_max(
                        Vec2::new(rect.min.x + padding, top),
                        Vec2::new(rect.max.x - padding, top + height),
                    );
                    Some((socket, look, inner))
                }
                _ => None,
            })
    }

    /// Draws across muted `node` what it passes through ([ADR 0034]): from the input each of
    /// its outputs gives, to that output, where both sockets show.
    ///
    /// [ADR 0034]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0034-muted-nodes.md
    fn draw_passed(&self, ui: &mut Ui<'_>, node: &Node, style: &Style) {
        let kind = node.kind();
        for output in 0..kind.output_count() {
            let Some(input) = kind.muted_input(output) else {
                continue;
            };
            let ends =
                (self.input(node.id(), input, 0, style)).zip(self.output(node.id(), output, style));
            if let Some((from, to)) = ends {
                let curve = links::curve(from, to, 0.0);
                links::push(ui, &curve, style.link_muted, style, None);
            }
        }
    }
}
