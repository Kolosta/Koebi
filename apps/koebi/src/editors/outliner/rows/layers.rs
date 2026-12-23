//! The rows of an Outliner in Layers mode ([ADR 0028]): the graph's stacks as they are, a view
//! of their Merges and nothing besides.
//!
//! - **Each page**, in the document's order, holds what it draws: the layers of its stack (the
//!   Merge linked into its content), top first, as they enter the Merge's Layers input.
//! - **A group** holds the layers of its own stack the same way, top first; parenting does not
//!   structure this view, the stacks do.
//! - **What an object holds** comes first under it, as in Collections mode: its linked data, its
//!   paints, its marks.
//! - **A node that is no object** entering a stack shows as it is: a Merge as a stack of its own,
//!   its layers under it; another node as a layer. A content that is no Merge shows as that one
//!   layer.
//! - **Keys:** a layer's row is keyed by the link it enters by (a Merge's, or its holder's
//!   content), which moving it in and between stacks keeps: its fold and its selection go with
//!   it.
//! - **Met again:** a node shown again (linked twice into a stack, held by two stacks, or inside
//!   itself through a link kept invalid) shows its row each time, but what it holds only where
//!   it was met first. The rows stay as many as the links.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use std::collections::BTreeSet;

use koebi_doc::{Document, LinkId, NodeId, ops};

use super::{Guide, Kind, MAX_DEPTH, Rows, Target, identity, mix, object_kind};

/// The key of the row of what enters by `link`: a layer of a stack, a holder's content.
fn entered(link: LinkId) -> u64 {
    mix((9 << 56) ^ link.0)
}

impl Rows {
    /// The rows of Layers mode: each page and what it draws.
    pub(super) fn layers(&mut self, doc: &Document) {
        // The nodes whose rows listed what they hold: they list it once.
        let mut met = BTreeSet::new();
        for page in ops::pages(doc) {
            let name = doc.graph().node(page).map_or("", |node| node.name.as_str());
            let key = mix(identity(Target::Page(page)));
            self.push_keyed(key, 0, Target::Page(page), Kind::Page, Guide::Line, name);
            self.drawn(doc, page, 1, &mut met);
        }
    }

    /// The rows of what `holder`, a page or a group, draws, at `depth` under its row: its
    /// stack's layers, or the one layer its content is.
    fn drawn(&mut self, doc: &Document, holder: NodeId, depth: u16, met: &mut BTreeSet<NodeId>) {
        match ops::content_of(doc, holder) {
            Some((_, stack)) if ops::is_stack(doc, stack) => self.stack(doc, stack, depth, met),
            Some((link, layer)) => self.layer(doc, link, layer, depth, met),
            None => {}
        }
    }

    /// The rows of the layers of `stack`, top first, at `depth` under its row: none when they
    /// showed already.
    fn stack(&mut self, doc: &Document, stack: NodeId, depth: u16, met: &mut BTreeSet<NodeId>) {
        if depth > MAX_DEPTH || !met.insert(stack) {
            return;
        }
        for (link, layer) in ops::layers(doc, stack).rev() {
            self.layer(doc, link, layer, depth, met);
        }
    }

    /// The row of `layer`, a node entering by `link`, at `depth`, then what it holds when it
    /// did not show yet: an object's parts, a group's stack, a Merge's layers.
    fn layer(
        &mut self,
        doc: &Document,
        link: LinkId,
        layer: NodeId,
        depth: u16,
        met: &mut BTreeSet<NodeId>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let Some(node) = doc.graph().node(layer) else {
            return;
        };
        let (key, name) = (entered(link), node.name.as_str());
        if let Some(kind) = object_kind(doc, layer) {
            self.push_keyed(key, depth, Target::Object(layer), kind, Guide::Line, name);
            if met.insert(layer) {
                self.parts(doc, layer, depth + 1, key);
                if kind == Kind::Group {
                    self.drawn(doc, layer, depth + 1, met);
                }
            }
        } else if ops::is_stack(doc, layer) {
            let target = Target::Layer(layer);
            self.push_keyed(key, depth, target, Kind::Stack, Guide::Line, name);
            self.stack(doc, layer, depth + 1, met);
        } else {
            let target = Target::Layer(layer);
            self.push_keyed(key, depth, target, Kind::Layer, Guide::Line, name);
        }
    }
}
