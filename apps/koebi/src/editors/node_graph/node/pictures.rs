//! The pictures of the nodes too small to edit (ADR 0041): each node whose fields are inert is
//! recorded once as it is drawn ([`Ui::record`]) and given again in later frames, moved with
//! its node and scaled with the view, until what it shows changes. A graph seen from far out
//! then costs a copy of what its nodes show, not the drawing of every label and field.
//!
//! A node is recorded at 100 %, its corner on a pixel corner, whatever the view: its picture is
//! the same wherever the node lies and however the view moved since, and given smaller, as it
//! always is, an edge lies less than half a pixel from where drawing it anew would put it.
//!
//! A picture is recorded again when its node changes (its revision: its inputs, settings and
//! the links into it), when its title, its muting or its selection does, the objects its
//! object fields show are renamed or change kind, or what it lays out
//! (its rows, its size, the names of a node group's sockets); they all are when what the nodes
//! are measured on changes (the document, its unit, the language, the fonts and the metrics),
//! the design does (another theme, another token) or the fields may edit or not (a gesture
//! runs elsewhere) or the window's pixels do. What a node shows of its sockets changes on its
//! own: it is asked for every frame, which keeps it, and has a picture of its own, recorded
//! again when what it shows changes or the node's is. Nodes that come or go leave the others'
//! pictures as they were.

use koebi_core::{Space, Vec2};
use koebi_doc::{Node, NodeId};
use koebi_render::Picture;
use koebi_ui::Ui;

use crate::canvas::previews::Showing;

use super::super::keys::Basis;
use super::super::rows;
use super::{Layer, Shapes};

/// What a node's picture shows, besides its title.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Shown {
    node: NodeId,
    revision: u64,
    is_muted: bool,
    layer: Layer,
    /// What it lays out ([`super::super::keys::shape`]).
    shape: u64,
    /// A fingerprint of the objects its object fields show, their names and kinds; 0 without
    /// such a field.
    objects: u64,
}

/// A node's picture, and that of what it shows of its sockets.
#[derive(Clone, Debug, Default)]
struct Entry {
    picture: Picture,
    /// What it shows; `None` until it is recorded.
    shown: Option<Shown>,
    title: String,
    /// Where its node lay when it was recorded, in graph units.
    place: Vec2,
    /// What the node shows of its sockets, in the order of its rows.
    previews: Picture,
    /// What they show, and what the node's picture showed when they were recorded.
    showing: Vec<Showing>,
    previews_of: Option<Shown>,
    /// Where the node lay when they were recorded.
    previews_place: Vec2,
}

/// What every picture was recorded in.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(in crate::editors::node_graph) struct Context {
    /// What, besides the graph, the nodes were measured on ([`super::Shapes::measured`]).
    pub(in crate::editors::node_graph) basis: Option<Basis>,
    /// The design's revision.
    pub(in crate::editors::node_graph) design: u64,
    /// Whether the fields may edit, which they show
    /// ([`super::super::fields::States::editability`]).
    pub(in crate::editors::node_graph) editability: (bool, bool),
    /// The physical pixels per logical pixel of the window, which widgets snap to.
    pub(in crate::editors::node_graph) scale_factor: f32,
}

/// The pictures of the nodes, by node as the shapes hold them, and what they were all recorded
/// in.
#[derive(Clone, Debug, Default)]
pub(in crate::editors::node_graph) struct Pictures {
    context: Option<Context>,
    entries: Vec<Entry>,
    /// The node of each entry, in their order.
    nodes: Vec<NodeId>,
    /// The entries of before, while nodes that came or went are sorted out.
    spare: Vec<Entry>,
    /// What the node being drawn shows of its sockets this frame ([`Pictures::asking`]).
    asked: Vec<Showing>,
    /// How many nodes' pictures, and pictures of what they show of their sockets, were recorded
    /// since [`Pictures::take_recorded`] last forgot them.
    #[cfg(test)]
    recorded: (usize, usize),
}

impl Pictures {
    /// Keeps the pictures recorded in `context`, each with its node among those `shapes` hold,
    /// forgetting them all, but their storage, when they were recorded in another one.
    pub(in crate::editors::node_graph) fn keep_for(&mut self, context: Context, shapes: &Shapes) {
        if self.context != Some(context) {
            self.forget();
            self.context = Some(context);
        }
        let nodes = shapes.nodes.iter().map(|shape| shape.node);
        if self.nodes.iter().copied().eq(nodes.clone()) {
            return;
        }
        // Nodes came or went: each node keeps its entry, found in the order of the ids both lists
        // follow, and one that came starts without.
        core::mem::swap(&mut self.entries, &mut self.spare);
        self.entries.clear();
        let mut kept = self.nodes.iter().zip(&mut self.spare).peekable();
        for node in nodes.clone() {
            while kept.next_if(|(old, _)| **old < node).is_some() {}
            let entry = kept
                .next_if(|(old, _)| **old == node)
                .map_or_else(Entry::default, |(_, entry)| core::mem::take(entry));
            self.entries.push(entry);
        }
        self.spare.clear();
        self.nodes.clear();
        self.nodes.extend(nodes);
    }

    /// Forgets every picture, keeping their storage: another graph shows.
    pub(in crate::editors::node_graph) fn forget(&mut self) {
        self.context = None;
        for entry in &mut self.entries {
            entry.shown = None;
            entry.previews_of = None;
        }
    }

    /// Gives the picture of `node`, the node at `at` drawn at `place` in `layer`, laid out as
    /// `shape` says ([`super::super::keys::shape`]), its object fields showing what `objects`
    /// fingerprints, recording it first with `draw` when it shows something else or nothing
    /// yet.
    pub(super) fn give(
        &mut self,
        ui: &mut Ui<'_>,
        (at, node, place): (usize, &Node, Vec2),
        (layer, shape, objects): (Layer, u64, u64),
        draw: impl FnOnce(&mut Ui<'_>),
    ) {
        let Some(entry) = self.entries.get_mut(at) else {
            draw(ui);
            return;
        };
        let shown = Shown {
            node: node.id(),
            revision: node.revision(),
            is_muted: node.is_muted(),
            layer,
            shape,
            objects,
        };
        let title = rows::title(node);
        if entry.shown != Some(shown) || entry.title != title {
            ui.record(&mut entry.picture, Space::new(1.0, -place), draw);
            #[cfg(test)]
            {
                self.recorded.0 += 1;
            }
            entry.shown = Some(shown);
            entry.title.clear();
            entry.title.push_str(title);
            entry.place = place;
        }
        ui.scene().push_picture(&entry.picture, place - entry.place);
    }

    /// Where to put what the node about to be given ([`Pictures::give_previews`]) shows of its
    /// sockets this frame, in the order of its rows: emptied.
    pub(super) fn asking(&mut self) -> &mut Vec<Showing> {
        self.asked.clear();
        &mut self.asked
    }

    /// Gives the picture of what the node at `at`, drawn at `place`, shows of its sockets
    /// ([`Pictures::asking`]), recording it first with `draw` when they show something else,
    /// or its node's picture does ([`Pictures::give`]).
    pub(super) fn give_previews(
        &mut self,
        ui: &mut Ui<'_>,
        (at, place): (usize, Vec2),
        draw: impl FnOnce(&mut Ui<'_>, &[Showing]),
    ) {
        let Some(entry) = self.entries.get_mut(at) else {
            draw(ui, &self.asked);
            return;
        };
        if entry.previews_of != entry.shown || entry.showing != self.asked {
            let asked = &self.asked;
            ui.record(&mut entry.previews, Space::new(1.0, -place), |ui| {
                draw(ui, asked);
            });
            core::mem::swap(&mut entry.showing, &mut self.asked);
            #[cfg(test)]
            {
                self.recorded.1 += 1;
            }
            entry.previews_of = entry.shown;
            entry.previews_place = place;
        }
        ui.scene()
            .push_picture(&entry.previews, place - entry.previews_place);
    }

    /// How many nodes' pictures, and pictures of what they show of their sockets, were recorded
    /// since the last call.
    #[cfg(test)]
    pub(in crate::editors::node_graph) fn take_recorded(&mut self) -> (usize, usize) {
        core::mem::take(&mut self.recorded)
    }
}
