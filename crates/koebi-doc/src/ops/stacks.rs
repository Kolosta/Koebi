//! Stacks as the graph holds them ([ADR 0028]): a page's or a group's content is a Merge, its
//! layers the links into the Merge's Layers input, bottom first, and so is what an object clips
//! (its clip stack); an object's place in a stack is the place of its layer's link there. What
//! lists the layers ([`layers`], [`content_of`], [`stack_in`]) and what moves objects in and
//! between stacks ([`move_to_stack`], [`feeding`]) read and change those links alone: nothing
//! besides the graph keeps an order.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use std::collections::BTreeSet;

use koebi_geom::Affine;

use super::copies::upstream_through;
use super::{
    Document, Edit, EditError, Graph, LinkId, LinkStatus, MergeEntry, NodeId, OpError, SocketRef,
    group_object, is_kind, keep_world, link_as, merge, page, placement, stack_entry, transaction,
    transforms,
};

/// Whether `node` is a stack: a Merge.
#[must_use]
pub fn is_stack(doc: &Document, node: NodeId) -> bool {
    is_kind(doc.graph(), node, merge::KIND.id)
}

/// The layers entering `stack`, bottom first: each node linked into its Layers input, with its
/// link. Nothing when `stack` is no Merge.
pub fn layers(
    doc: &Document,
    stack: NodeId,
) -> impl DoubleEndedIterator<Item = (LinkId, NodeId)> + Clone + '_ {
    let graph = doc.graph();
    let links = if is_kind(graph, stack, merge::KIND.id) {
        graph.links_into(SocketRef::new(stack, merge::LAYERS.index()))
    } else {
        &[]
    };
    links
        .iter()
        .filter_map(move |&id| graph.link_of(id).map(|link| (id, link.from.node)))
}

/// What `holder` holds in a stack: a page's or a group object's content, what a path or
/// instance object clips. The link into that input and the node it leaves, a stack (a Merge) on
/// a canonical cluster. `None` for another node, or an input linked to nothing.
#[must_use]
pub fn content_of(doc: &Document, holder: NodeId) -> Option<(LinkId, NodeId)> {
    let graph = doc.graph();
    let input = if is_kind(graph, holder, page::KIND.id) {
        page::CONTENT.index()
    } else if is_kind(graph, holder, group_object::KIND.id) {
        group_object::CONTENT.index()
    } else {
        placement(graph, holder)?.clipped?
    };
    let link = *graph.links_into(SocketRef::new(holder, input)).first()?;
    graph.link_of(link).map(|link| (link.id, link.from.node))
}

/// The stack `holder` holds ([`content_of`]): its content, or what it clips, when that is a
/// Merge.
#[must_use]
pub fn stack_in(doc: &Document, holder: NodeId) -> Option<NodeId> {
    content_of(doc, holder)
        .map(|(_, content)| content)
        .filter(|&content| is_stack(doc, content))
}

/// The nodes `objects` draw from, sorted, themselves among them: those upstream of them along
/// valid links and the objects referred to (ADR 0042), the stacks of the groups among them as
/// what an instance among them shows, what they clip and their masks. None of `objects` may go
/// into a stack among them ([`move_to_stack`]), nor clip inside or mask an object among them
/// ([`super::clip_inside`], [`super::use_as_mask`]): it would feed itself. Worked out once for
/// objects that ask often where they may go, as a drag does.
#[must_use]
pub fn feeding(doc: &Document, objects: &[NodeId]) -> Vec<NodeId> {
    let graph = doc.graph();
    let statuses = graph.statuses();
    let valid = |link: &crate::Link| matches!(statuses.get(&link.id), Some(LinkStatus::Valid(_)));
    upstream_through(graph, objects, valid, true)
        .into_iter()
        .collect()
}

/// How `object` composites in its stack: its entry there (blend mode, opacity, visibility).
/// `None` when it is not in exactly one stack.
#[must_use]
pub fn entry_of(doc: &Document, object: NodeId) -> Option<MergeEntry> {
    let (link, _) = stack_entry(doc, object).ok()?;
    Some(doc.graph().merge_entry(link).unwrap_or_default())
}

/// Where objects go in a stack (a Merge).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StackPlace {
    /// Just above `layer`, a node whose layer enters `stack` (above its first link there).
    Above {
        /// The stack.
        stack: NodeId,
        /// The layer they go above.
        layer: NodeId,
    },
    /// Just below `layer`, a node whose layer enters `stack` (below its first link there).
    Below {
        /// The stack.
        stack: NodeId,
        /// The layer they go below.
        layer: NodeId,
    },
    /// At the top of the stack.
    Top(NodeId),
}

impl StackPlace {
    /// The stack the objects go into.
    #[must_use]
    pub const fn stack(self) -> NodeId {
        match self {
            Self::Above { stack, .. } | Self::Below { stack, .. } | Self::Top(stack) => stack,
        }
    }
}

/// An object moved to another place, as it was.
struct Moved {
    object: NodeId,
    /// Its link into its stack.
    entered: LinkId,
    /// The stack it lies in.
    stack: NodeId,
    world: Affine,
    /// Whether a link drives its Parent input ([`transforms::parent_source`]): its space is
    /// that link's, whatever holds it.
    parented: bool,
}

/// Moves `objects` together to `place`, bottom first in the order given: within their stack or
/// into another one, a page's or a group's. Their links keep their ids and entries (how they
/// composite: blend mode, opacity, visibility), and they keep their places in the world; those
/// with a parent of their own follow it still. Those a group among them holds go with it, and
/// so do the masks one among them holds; the other masks are released first
/// ([`super::release`]). A move that would leave every layer where it lies changes nothing: no
/// undo step.
///
/// # Errors
///
/// When one of them is not an object, or not in exactly one stack; when `place`'s stack is not
/// in the document ([`OpError::NoNode`]) or is no Merge ([`OpError::WrongKind`]), or its layer
/// does not enter it or is one of `objects` ([`OpError::WrongKind`] of the layer);
/// [`OpError::Cycle`] when one of them would go inside itself, or lie under itself, or feed the
/// stack it would go in (an instance showing what holds that stack), and nothing changed; or
/// when an edit fails.
pub fn move_to_stack(
    doc: &mut Document,
    objects: &[NodeId],
    place: StackPlace,
) -> Result<(), OpError> {
    if !super::masks::has_strays(doc, objects) {
        return move_layers(doc, objects, place);
    }
    transaction(doc, "Move in stack", |doc| {
        super::masks::release_masks(doc, objects)?;
        move_layers(doc, objects, place)
    })
}

/// [`move_to_stack`], once the masks none of the others holds are released.
fn move_layers(doc: &mut Document, objects: &[NodeId], place: StackPlace) -> Result<(), OpError> {
    let stack = place.stack();
    let graph = doc.graph();
    if graph.node(stack).is_none() {
        return Err(OpError::NoNode(stack));
    }
    if !is_kind(graph, stack, merge::KIND.id) {
        return Err(OpError::WrongKind(stack));
    }
    let asked: BTreeSet<NodeId> = objects.iter().copied().collect();
    let mut moved: Vec<Moved> = Vec::with_capacity(objects.len());
    for &object in objects {
        if placement(graph, object).is_none() {
            return Err(OpError::WrongKind(object));
        }
        let held = transforms::holders(graph, object).any(|group| asked.contains(&group));
        if held || moved.iter().any(|known| known.object == object) {
            continue;
        }
        let (entered, from) = stack_entry(doc, object)?;
        moved.push(Moved {
            object,
            entered,
            stack: from,
            world: transforms::world(graph, object),
            parented: transforms::parent_source(graph, object).is_some(),
        });
    }
    let entered: BTreeSet<LinkId> = moved.iter().map(|known| known.entered).collect();
    // The stack's layers once they left, and where they go among those.
    let layers_in = SocketRef::new(stack, merge::LAYERS.index());
    let current = graph.links_into(layers_in);
    let rest: Vec<LinkId> = current
        .iter()
        .copied()
        .filter(|id| !entered.contains(id))
        .collect();
    let position = match place {
        StackPlace::Top(_) => rest.len(),
        StackPlace::Above { layer, .. } | StackPlace::Below { layer, .. } => {
            if asked.contains(&layer) {
                return Err(OpError::WrongKind(layer));
            }
            let at = rest
                .iter()
                .position(|&id| {
                    graph
                        .link_of(id)
                        .is_some_and(|link| link.from.node == layer)
                })
                .ok_or(OpError::WrongKind(layer))?;
            at + usize::from(matches!(place, StackPlace::Above { .. }))
        }
    };
    let mut after = rest;
    after.splice(position..position, moved.iter().map(|known| known.entered));
    if after == current {
        return Ok(());
    }
    // A loop is found by the links it makes invalid: of the links closing one, the one with the
    // highest id, which the links moved keep, so maybe another one than theirs.
    let invalid = |graph: &Graph| -> BTreeSet<LinkId> {
        graph
            .statuses()
            .iter()
            .filter(|(_, status)| matches!(status, LinkStatus::Invalid(_)))
            .map(|(&id, _)| id)
            .collect()
    };
    let invalid_before = invalid(graph);
    transaction(doc, "Move in stack", |doc| {
        let mut links = Vec::with_capacity(moved.len());
        for known in &moved {
            let entry = doc.graph().merge_entry(known.entered);
            let link = *doc
                .graph()
                .link_of(known.entered)
                .ok_or(EditError::NoLink(known.entered))?;
            doc.apply(Edit::Unlink(known.entered))?;
            links.push((link, entry));
        }
        for (offset, (link, entry)) in links.into_iter().enumerate() {
            link_as(
                doc,
                link.id,
                link.from,
                layers_in,
                Some(position + offset),
                entry,
            )?;
        }
        // In the space of the stack they went to: the group's that holds it, else the world.
        for known in moved
            .iter()
            .filter(|known| known.stack != stack && !known.parented)
        {
            let space = transforms::space(doc.graph(), known.object);
            keep_world(doc, known.object, known.world, space)?;
        }
        let graph = doc.graph();
        // Nor a loop of transforms: one of them under itself, through the group it went in.
        let looped = moved.iter().any(|known| {
            transforms::ancestors(graph, known.object)
                .any(|above| transforms::above(graph, above) == Some(known.object))
        });
        if looped || !invalid(graph).is_subset(&invalid_before) {
            return Err(OpError::Cycle);
        }
        let left: BTreeSet<NodeId> = moved.iter().map(|known| known.stack).collect();
        super::masks::drop_emptied(doc, left)
    })
}
