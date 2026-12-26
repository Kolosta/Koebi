//! Drawing the nodes ([`super`]): each node's box, header and rows over the graph, the
//! selected ones over the others, what is outside the clip or out of sight skipped, and what is
//! too small to read left out.

use koebi_core::{Rect, Vec2};
use koebi_doc::{Graph, Node, Selection};
use koebi_render::RectPrimitive;
use koebi_ui::{Align, Ui, WidgetId};

use super::super::fields::States;
use super::super::links;
use super::super::preview::{self, Inspecting};
use super::super::rows::{self, Detail, Row};
use super::super::style::Style;
use super::{Layer, Shapes};
use crate::editors::lengths::Lengths;

impl Shapes {
    /// Draws every node over `graph`, in graph units, under `id`, the selected nodes of
    /// `selection` over the others and its active node on top: what lies outside the clip in
    /// force is skipped, and outside `in_sight` (the graph the editor shows) as well when it is
    /// given, which holding the input does not keep; what is too small to read is left out.
    /// Lengths read as `lengths`; the fields keep their states in `states` and their menus and
    /// pickers inside `bounds` (the editor, in the window); what the nodes show of their
    /// sockets is asked for through `inspecting`.
    pub(in crate::editors::node_graph) fn draw(
        &self,
        ui: &mut Ui<'_>,
        (id, graph, selection, in_sight): (WidgetId, &Graph, &Selection, Option<Rect>),
        style: &Style,
        (lengths, states, bounds): (Lengths, &mut States, Rect),
        mut inspecting: Inspecting<'_>,
    ) {
        let font = &ui.styles().text.label;
        let is_readable = ui.readable(font.size);
        // Farther out, a header is too small to read as well: each node is a block of its tint.
        let is_block = !ui.readable(style.header_height);
        for layer in [Layer::Other, Layer::Selected, Layer::Active] {
            for at in 0..self.nodes.len() {
                if Layer::of(selection, self.nodes[at].node) != layer
                    || in_sight
                        .is_some_and(|seen| self.reach(at, style).intersection(&seen).is_none())
                {
                    continue;
                }
                let detail = is_readable.then_some(Detail {
                    font,
                    lengths,
                    states: &mut *states,
                    bounds,
                });
                let drawn = (layer, is_block);
                self.draw_node(ui, (id, graph, at), style, drawn, (detail, &mut inspecting));
            }
        }
    }

    /// Draws the node at `at` of `graph` under `id`, in `layer`: a block of its header's tint
    /// when `is_block`, else its box and its rows, with their labels and fields when `detail`
    /// says how, and what it shows of a socket asked for through `inspecting`.
    fn draw_node(
        &self,
        ui: &mut Ui<'_>,
        (id, graph, at): (WidgetId, &Graph, usize),
        style: &Style,
        (layer, is_block): (Layer, bool),
        (detail, inspecting): (Option<Detail<'_>>, &mut Inspecting<'_>),
    ) {
        let (shape, place) = (&self.nodes[at], self.places[at]);
        let rect = Rect::from_origin_size(place, shape.size);
        if ui.is_hidden(self.reach(at, style)) {
            return;
        }
        #[cfg(test)]
        self.count_drawn(true);
        let Some(node) = graph.node(shape.node) else {
            return;
        };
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
        if is_block {
            let mut block = RectPrimitive::new(rect, header).with_corner_radius(style.radius);
            if layer != Layer::Other && border.1 > 0.0 {
                block = block.with_border(border.1, border.0);
            }
            ui.scene().push_rect(&block);
            return;
        }
        rows::draw_box(ui, rect, style, (header, border));
        // What a muted node passes through, under its rows: its sockets and labels over it.
        if node.is_muted() {
            self.draw_passed(ui, node, style);
        }
        let id = id.with(shape.node.0);
        let font = detail.as_ref().map(|detail| detail.font);
        if let Some(font) = font {
            let title = Rect::from_min_max(
                Vec2::new(rect.min.x + style.padding, rect.min.y),
                Vec2::new(rect.max.x - style.padding, rect.min.y + style.header_height),
            );
            ui.label(
                rows::title(node),
                title,
                font,
                style.text_of(node),
                Align::Start,
            );
        }
        let mut detail = detail;
        for (row, top, height) in self.laid_rows(at, style) {
            let row_rect = Rect::from_min_max(
                Vec2::new(rect.min.x, top),
                Vec2::new(rect.max.x, top + height),
            );
            if let Row::Preview { socket, look } = row {
                let inner = Rect::from_min_max(
                    Vec2::new(row_rect.min.x + style.padding, row_rect.min.y),
                    Vec2::new(row_rect.max.x - style.padding, row_rect.max.y),
                );
                let read = detail.as_ref().map(|detail| (detail.font, detail.lengths));
                let shown = (node, socket, look);
                preview::draw(ui, shown, inner, style, inspecting, read);
                continue;
            }
            let row_detail = detail.as_mut().map(|detail| Detail {
                font: detail.font,
                lengths: detail.lengths,
                states: &mut *detail.states,
                bounds: detail.bounds,
            });
            let at = (row_rect, shape.column);
            rows::draw_row(ui, id, (node, &row), at, style, row_detail);
        }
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
