//! The rows of an Outliner in Layers mode ([ADR 0028]): the graph's stacks as they are, a view
//! of their Merges and of what objects hold, and nothing besides.
//!
//! - **Each page**, in the document's order, holds what it draws: the layers of its stack (the
//!   Merge linked into its content), top first, as they enter the Merge's Layers input.
//! - **Under an object** comes what it holds, top first as it draws: its masks, in the order
//!   they apply, marked as masks; then what it clips, its clip stack's layers top first, marked
//!   as clipped; then a group's own stack, top first (in a group clipping to its first child,
//!   the layers above that child marked as clipped too); then what it draws itself, as in
//!   Collections mode: its linked data, its paints, its marks. Parenting does not structure
//!   this view, the stacks do.
//! - **A node that is no object** entering a stack shows as it is: a Merge as a stack of its own,
//!   its layers under it; another node as a layer. A content that is no Merge shows as that one
//!   layer; a mask through another node than an object's layer, as that node.
//! - **Keys:** a layer's row is keyed by the link it enters by (a Merge's, its holder's content,
//!   the masks of the object it masks), which moving it in and between stacks keeps: its fold
//!   and its selection go with it.
//! - **Met again:** a node shown again (linked twice into a stack, held by two stacks, or inside
//!   itself through a link kept invalid) shows its row each time, but what it holds only where
//!   it was met first. The rows stay as many as the links.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use std::collections::BTreeSet;

use koebi_doc::{Document, LinkId, NodeId, ops};

use super::{Badge, Guide, Kind, MAX_DEPTH, Rows, Target, identity, mix, object_kind};
use crate::editors::objects::ObjectKind;

/// The key of the row of what enters by `link`: a layer of a stack, a holder's content, a
/// mask.
pub(in super::super) fn entered(link: LinkId) -> u64 {
    mix((9 << 56) ^ link.0)
}

/// Which layers of a stack are clipped, for their badges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Clipping {
    /// None: a page's stack, a group's, a Merge's.
    None,
    /// Every one: an object's clip stack.
    All,
    /// Those above the first: the stack of a group clipping to its first child.
    AboveFirst,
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
        let clipping = if ops::clips_to_first(doc, holder) {
            Clipping::AboveFirst
        } else {
            Clipping::None
        };
        match ops::content_of(doc, holder) {
            Some((_, stack)) if ops::is_stack(doc, stack) => {
                self.stack(doc, stack, (depth, clipping), met);
            }
            Some((link, layer)) => self.layer(doc, (link, layer), (depth, None), met),
            None => {}
        }
    }

    /// The rows of the layers of `stack`, top first, at `depth` under its row, badged as
    /// `clipping` says: none when they showed already.
    fn stack(
        &mut self,
        doc: &Document,
        stack: NodeId,
        (depth, clipping): (u16, Clipping),
        met: &mut BTreeSet<NodeId>,
    ) {
        if depth > MAX_DEPTH || !met.insert(stack) {
            return;
        }
        let first = ops::layers(doc, stack).next().map(|(link, _)| link);
        for (link, layer) in ops::layers(doc, stack).rev() {
            let clipped = match clipping {
                Clipping::None => false,
                Clipping::All => true,
                Clipping::AboveFirst => Some(link) != first,
            };
            let badge = clipped.then_some(Badge::Clipped);
            self.layer(doc, (link, layer), (depth, badge), met);
        }
    }

    /// The row of `layer`, a node entering by `link`, at `depth` with `badge`, then what it
    /// holds when it did not show yet: an object's masks, what it clips, a group's own stack and
    /// the object's parts; a Merge's layers.
    fn layer(
        &mut self,
        doc: &Document,
        (link, layer): (LinkId, NodeId),
        (depth, badge): (u16, Option<Badge>),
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
            self.badge_last(badge);
            if let Some(row) = self.list.last_mut() {
                row.customized = ops::is_customized(doc, layer);
            }
            if met.insert(layer) {
                self.held(doc, layer, (depth + 1, kind), met);
                self.parts(doc, layer, depth + 1, key);
            }
        } else if ops::is_stack(doc, layer) {
            let target = Target::Layer(layer);
            self.push_keyed(key, depth, target, Kind::Stack, Guide::Line, name);
            self.badge_last(badge);
            self.stack(doc, layer, (depth + 1, Clipping::None), met);
        } else {
            let target = Target::Layer(layer);
            self.push_keyed(key, depth, target, Kind::Layer, Guide::Line, name);
            self.badge_last(badge);
        }
    }

    /// The rows of what `object`, of `kind`, holds besides its parts, at `depth` under its row:
    /// its masks in the order they apply, then what it clips, then a group's own stack.
    fn held(
        &mut self,
        doc: &Document,
        object: NodeId,
        (depth, kind): (u16, Kind),
        met: &mut BTreeSet<NodeId>,
    ) {
        for (link, coverage) in ops::masks(doc, object) {
            let mask = ops::mask_object(doc, coverage).unwrap_or(coverage);
            self.layer(doc, (link, mask), (depth, Some(Badge::Mask)), met);
        }
        if let Some(stack) = ops::clip_stack(doc, object) {
            self.stack(doc, stack, (depth, Clipping::All), met);
        }
        if kind == Kind::Object(ObjectKind::Group) {
            self.drawn(doc, object, depth, met);
        }
    }

    /// Gives the row pushed last `badge`.
    fn badge_last(&mut self, badge: Option<Badge>) {
        if let Some(row) = self.list.last_mut() {
            row.badge = badge;
        }
    }
}
