//! Copies of objects: beside them in their stacks, whole or linked to them, or kept aside to
//! paste.
//!
//! - **A copied object** comes with the nodes that draw it: its geometry chain and its paints,
//!   what it clips and its masks, for a group its stack and every member. What other nodes give
//!   those (a color two paints share, a size a value drives) is still taken of them.
//! - **Beside it**, a copy enters its original's stack just above it; the copy of a mask masks
//!   the same object, just after it.
//! - **Links among the copies** are their own: a child copied with its parent follows the copy
//!   of its parent, an instance copied with its source shows the copy. What they took of an
//!   object left out, its parent or an instance's source, they still take of it.
//! - **Linked**, a path object gives an instance of it, an instance another of the same source,
//!   and a group a group of linked copies.
//! - **Copies move as one:** shifted, each does that no other copy carries, its parent or its
//!   group. An object whose space cannot be inverted (a scale of zero up its chain) stays
//!   where its copy is made, as [`super::move_page`] leaves it.
//! - **Kept aside** ([`CopiedObjects`]), copies outlive the objects, and their document: they
//!   hold all that draws them, down to the objects that feed them without being copied (an
//!   instance's source, a pattern's motif). Pasted where those are still, they are linked to
//!   them; elsewhere, those gone come along where they were, in no page's stack and no
//!   collection: nothing selects them ([`super::selectable`]), and they go with the last object
//!   using them ([`super::delete`]). Node groups do not go to another document yet.
//! - **Swatches** come along with the Swatch nodes naming them: pasted in the document they
//!   were copied from, the copies follow the same swatches while it holds them; elsewhere, a
//!   swatch of the same name and color, or else a copy of each, added.
//! - **Links keep their order:** the copies' links, those into their stacks with them, are made
//!   in the order of the originals', so that of links closing a cycle, the copy's invalid one is
//!   the original's.

use std::collections::{BTreeMap, BTreeSet};

use koebi_geom::{Affine, Point, Vector};

use super::instances::instance_output;
use super::{
    Document, Edit, Held, LinkId, MergeEntry, NodeId, OpError, SocketRef, SocketValue, add,
    edit_collection, held, instance_object, is_kind, link, link_as, mask_object, masks, merge,
    page_bounds, page_stack, pages, path_object, place_in, placement, put_at, set_input,
    stack_entry, transaction, transforms,
};
use crate::collection::CollectionId;
use crate::graph::{Graph, KindRef, Link, Node, Settings};
use crate::kinds::layer_coverage;
use crate::swatch::{Swatch, SwatchId};
use crate::value::SocketType;

/// How far from what lies under it a copy is put for both to show, in the world.
pub const COPY_STEP: Vector = Vector::new(5.0, 5.0);

/// An object copied, with its copy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObjectCopy {
    /// The object.
    pub of: NodeId,
    /// Its copy.
    pub copy: NodeId,
}

/// Duplicates `objects` (Ctrl+D, Shift+D), `shift` away in the world: each copy enters its
/// original's stack just above it, or for a mask the masks of the same object just after it,
/// and its collections. Those a group among them holds are copied with it. Returns each of the others with its copy, bottom first.
///
/// # Errors
///
/// When one of them is not an object, or is not in one stack, or an edit fails.
pub fn duplicate(
    doc: &mut Document,
    objects: &[NodeId],
    shift: Vector,
) -> Result<Vec<ObjectCopy>, OpError> {
    let copied = Copied::take(doc, objects, Depth::Own)?;
    transaction(doc, "Duplicate", |doc| copied.place_above(doc, shift))
}

/// Duplicates `objects` linked (Alt+D), as [`duplicate`] does: path objects as instances of
/// them, which show what becomes of them.
///
/// # Errors
///
/// When one of them is not an object, or is not in one stack, or an edit fails.
pub fn duplicate_linked(
    doc: &mut Document,
    objects: &[NodeId],
    shift: Vector,
) -> Result<Vec<ObjectCopy>, OpError> {
    let copied = Copied::take(doc, objects, Depth::Linked)?;
    transaction(doc, "Duplicate linked", |doc| {
        copied.place_above(doc, shift)
    })
}

/// Objects kept aside, to paste ([`paste_objects`]): with all that draws them, as they were.
#[derive(Clone, Debug, PartialEq)]
pub struct CopiedObjects {
    copied: Copied,
    /// The first one and its copies pasted so far, in the document they were copied from or
    /// pasted into last: where one still lies, the next paste goes a step further.
    lying: Vec<NodeId>,
    /// Whether the document is the one they were copied from: what they took of nodes left out
    /// is taken of those there.
    at_home: bool,
}

/// Keeps `objects` aside (Ctrl+C), those a group among them holds with it; `None` when there
/// are none.
///
/// # Errors
///
/// When one of them is not an object.
pub fn copy_objects(doc: &Document, objects: &[NodeId]) -> Result<Option<CopiedObjects>, OpError> {
    let copied = Copied::take(doc, objects, Depth::All)?;
    let Some(&first) = copied.tops.first() else {
        return Ok(None);
    };
    Ok(Some(CopiedObjects {
        copied,
        lying: vec![first],
        at_home: true,
    }))
}

/// Pastes `copied` on `page` (Ctrl+V), above all its stack holds: each where it lay on its own
/// page, all a step further for each copy of the first lying there ([`COPY_STEP`]). In the
/// document they were copied from, each enters the collections it was in. Returns each object
/// with its copy, bottom first.
///
/// # Errors
///
/// When `page` is not a page with a stack, or an edit fails.
pub fn paste_objects(
    doc: &mut Document,
    copied: &mut CopiedObjects,
    page: NodeId,
) -> Result<Vec<ObjectCopy>, OpError> {
    let stack = page_stack(doc, page).ok_or(OpError::Customized("the page has no stack"))?;
    let (position, _) = page_bounds(doc, page).ok_or(OpError::WrongKind(page))?;
    let steps = copied.steps(doc, position);
    let shift = |object: &CopiedObject| position - object.page + steps;
    let (taken, at_home) = (&copied.copied, copied.at_home);
    let pasted = transaction(doc, "Paste", |doc| {
        let copies = taken.insert(doc, at_home, &|_, top| {
            let entered = taken.entries.get(&top).and_then(|entered| entered.entry);
            Ok(Entering::Stack {
                stack,
                position: None,
                entry: Some(entered.unwrap_or_default()),
            })
        })?;
        taken.settle(doc, &copies, &shift)?;
        taken.pairs(&copies)
    })?;
    copied.lying.extend(pasted.first().map(|first| first.copy));
    Ok(pasted)
}

impl CopiedObjects {
    /// Leaves their document for another: what they took of nodes left out they bring, and they
    /// are in no collection.
    pub(crate) fn leave(&mut self) {
        self.at_home = false;
        self.lying.clear();
        for object in &mut self.copied.objects {
            object.collections.clear();
        }
    }

    /// As many steps as it takes for the first one, pasted on a page at `position`, not to
    /// come over a copy of it.
    fn steps(&self, doc: &Document, position: Vector) -> Vector {
        let Some(first) = self
            .copied
            .objects
            .iter()
            .find(|object| self.copied.tops.first() == Some(&object.id))
        else {
            return Vector::ZERO;
        };
        let shift = position - first.page;
        let graph = doc.graph();
        let lying: Vec<Affine> = self
            .lying
            .iter()
            .filter(|&&copy| transforms::stack_of(graph, copy).is_some())
            .map(|&copy| transforms::world(graph, copy))
            .collect();
        let mut steps = Vector::ZERO;
        // Each step leaves one more copy behind.
        for _ in 0..lying.len() {
            let place = Affine::translate(shift + steps) * first.world;
            if !lying.iter().any(|&world| same_place(world, place)) {
                break;
            }
            steps += COPY_STEP;
        }
        steps
    }
}

/// Whether two objects' worlds are one, to what a page can show.
fn same_place(a: Affine, b: Affine) -> bool {
    transforms::close(a, b, 1e-6)
}

/// What of an object is copied.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Depth {
    /// Its geometry and its paints, or its members.
    Own,
    /// Its place alone, when it is a path object: its copy shows it.
    Linked,
    /// Its geometry and its paints, or its members, and all that feeds them.
    All,
}

/// Objects taken as they are, with the nodes that draw them.
#[derive(Clone, Debug, Default, PartialEq)]
struct Copied {
    nodes: Vec<CopiedNode>,
    /// The links into them, in each input's order.
    links: Vec<CopiedLink>,
    /// Every object copied.
    objects: Vec<CopiedObject>,
    /// Those no group among them holds, bottom first.
    tops: Vec<NodeId>,
    /// How those entered their stack.
    entries: BTreeMap<NodeId, Entered>,
    /// The swatches their Swatch nodes named, as they were.
    swatches: Vec<Swatch>,
}

/// How an object entered its stack.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Entered {
    /// The link, which orders its copy's among the copies' links.
    link: LinkId,
    /// How it composited.
    entry: Option<MergeEntry>,
}

/// Where the copy of an object enters, worked out as its link is made.
enum Entering {
    /// A stack.
    Stack {
        stack: NodeId,
        /// Its place among the stack's layers; `None` on top.
        position: Option<usize>,
        entry: Option<MergeEntry>,
    },
    /// An object's masks, through a Layer coverage of its own.
    Mask {
        target: NodeId,
        /// Its place among the target's masks.
        position: usize,
    },
}

/// A node taken, with its own id.
#[derive(Clone, Debug, PartialEq)]
struct CopiedNode {
    node: Node,
    /// Whether a copy of an object always has a copy of it; else it feeds one, which takes
    /// what the node itself gives while there is one.
    own: bool,
}

/// A link into a node taken.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CopiedLink {
    /// The original's id, which orders the copies' links; `None` for one it has not.
    order: Option<LinkId>,
    from: SocketRef,
    to: SocketRef,
    /// How it composites, into a Merge.
    entry: Option<MergeEntry>,
    /// Whether it comes from the node taken rather than from its copy.
    original: bool,
}

/// An object copied.
#[derive(Clone, Debug, PartialEq)]
struct CopiedObject {
    id: NodeId,
    /// Whether it only feeds those copied (an instance's source): copied where it is gone,
    /// where it was.
    kept: bool,
    /// Whether another one carries it: its parent, or its group.
    carried: bool,
    /// Where it was.
    world: Affine,
    /// Where the page it lay on was: what a paste shifts it by.
    page: Vector,
    /// The collections it was in; none when kept, which lies on no page.
    collections: Vec<CollectionId>,
}

impl Copied {
    /// Takes `objects` of `doc`, to `depth`.
    fn take(doc: &Document, objects: &[NodeId], depth: Depth) -> Result<Self, OpError> {
        let graph = doc.graph();
        if let Some(&other) = objects
            .iter()
            .find(|&&object| placement(graph, object).is_none())
        {
            return Err(OpError::WrongKind(other));
        }
        let asked: BTreeSet<NodeId> = objects.iter().copied().collect();
        let order: Vec<NodeId> = pages(doc).collect();
        let mut tops: Vec<(Vec<usize>, NodeId)> = asked
            .iter()
            .filter(|&&object| {
                !transforms::holders(graph, object).any(|group| asked.contains(&group))
            })
            .map(|&object| (place_in(graph, &order, object), object))
            .collect();
        tops.sort();
        let tops: Vec<NodeId> = tops.into_iter().map(|(_, object)| object).collect();
        let linked = depth == Depth::Linked;
        let own = upstream(graph, &tops, |link| {
            !(linked && draws(graph, link.to)) && comes_along(graph, link)
        });
        let all = if depth == Depth::All {
            let own: Vec<NodeId> = own.iter().copied().collect();
            upstream(graph, &own, |link| !is_parent(graph, link.to))
        } else {
            own.clone()
        };
        // Who carries whom, worked out once for all: copies are carried by copies, and those
        // kept by any taken.
        let above = transforms::hierarchy(graph);
        let page = |object: NodeId| {
            transforms::page_of(graph, object)
                .and_then(|page| page_bounds(doc, page))
                .map_or(Vector::ZERO, |(position, _)| position)
        };
        Ok(Self {
            nodes: all
                .iter()
                .filter_map(|&id| graph.node(id))
                .map(|node| CopiedNode {
                    node: if linked {
                        instanced(node)
                    } else {
                        node.clone()
                    },
                    own: own.contains(&node.id()),
                })
                .collect(),
            links: all
                .iter()
                .flat_map(|&id| links_into(graph, id, &own, linked))
                .collect(),
            objects: all
                .iter()
                .filter(|&&id| placement(graph, id).is_some())
                .map(|&id| {
                    let kept = !own.contains(&id);
                    let taken = if kept { &all } else { &own };
                    CopiedObject {
                        id,
                        kept,
                        carried: above.get(&id).is_some_and(|up| taken.contains(up)),
                        world: transforms::world(graph, id),
                        page: page(id),
                        collections: if kept {
                            Vec::new()
                        } else {
                            doc.collections().of(id).map(|c| c.id).collect()
                        },
                    }
                })
                .collect(),
            entries: tops
                .iter()
                .filter_map(|&top| {
                    let (link, _) = stack_entry(doc, top).ok()?;
                    let entry = graph.merge_entry(link);
                    Some((top, Entered { link, entry }))
                })
                .collect(),
            swatches: named_swatches(doc, &all),
            tops,
        })
    }

    /// Adds copies to `doc`, linked among themselves and, `at_home`, to what the document holds
    /// of what was left out, those of the tops into the stacks `enter` says; returns each copy
    /// by the id of what it copies.
    ///
    /// # Errors
    ///
    /// When a node group would go to another document, or an edit fails.
    fn insert(
        &self,
        doc: &mut Document,
        at_home: bool,
        enter: &dyn Fn(&Document, NodeId) -> Result<Entering, OpError>,
    ) -> Result<BTreeMap<NodeId, NodeId>, OpError> {
        let copied = self.inserted(doc.graph(), at_home);
        let swatches = self.place_swatches(doc, at_home, &copied)?;
        let mut copies = BTreeMap::new();
        for CopiedNode { node, .. } in &self.nodes {
            if !copied.contains(&node.id()) {
                continue;
            }
            if !at_home && matches!(node.kind(), KindRef::Group { .. }) {
                return Err(OpError::Customized(
                    "node groups do not go to another document yet",
                ));
            }
            let mut copy = doc.graph_mut().copy_node(node);
            // A Swatch node names the swatch placed for its own, in its color; one whose swatch
            // was already gone keeps its color, naming it at home, where ids are not given
            // again, and none elsewhere.
            if let Settings::Swatch { swatch, color } = &mut copy.settings {
                let placed = swatch.and_then(|id| swatches.get(&id).copied());
                if let Some(held) = placed.and_then(|id| doc.swatches().get(id)) {
                    *color = held.color;
                }
                *swatch = placed.or(swatch.filter(|_| at_home));
            }
            copies.insert(node.id(), copy.id());
            doc.apply(Edit::AddNode(Box::new(copy)))?;
        }
        // Each link from its source's copy, else from the source still there.
        let mut placed = Vec::with_capacity(self.links.len());
        for link in &self.links {
            let Some(&to) = copies.get(&link.to.node) else {
                continue;
            };
            let copy = copies.get(&link.from.node).filter(|_| !link.original);
            let here = at_home && doc.graph().node(link.from.node).is_some();
            let Some(from) = copy.copied().or(here.then_some(link.from.node)) else {
                continue;
            };
            let from = SocketRef::new(from, link.from.index);
            placed.push((link, from, SocketRef::new(to, link.to.index)));
        }
        // Ids given in the originals' order, the tops' links into their stacks among them; then
        // links made in each input's.
        let entered = self.tops.iter().map(|top| self.entries.get(top));
        let mut ids: Vec<(Option<LinkId>, usize)> = placed
            .iter()
            .map(|(link, ..)| link.order)
            .chain(entered.map(|entered| entered.map(|entered| entered.link)))
            .enumerate()
            .map(|(index, order)| (order, index))
            .collect();
        ids.sort_unstable();
        let mut given = vec![None; ids.len()];
        for (_, index) in ids {
            given[index] = Some(doc.graph_mut().new_link_id());
        }
        let (for_links, for_tops) = given.split_at(placed.len());
        for ((link, from, to), &id) in placed.into_iter().zip(for_links.iter().flatten()) {
            link_as(doc, id, from, to, None, link.entry)?;
        }
        for (&top, &id) in self.tops.iter().zip(for_tops.iter().flatten()) {
            let layer = layer_of(doc.graph(), copy_of(&copies, top)?)?;
            match enter(doc, top)? {
                Entering::Stack {
                    stack,
                    position,
                    entry,
                } => {
                    let to = SocketRef::new(stack, merge::LAYERS.index());
                    link_as(doc, id, layer, to, position, entry)?;
                }
                Entering::Mask { target, position } => {
                    let into = placement(doc.graph(), target)
                        .map(|sockets| SocketRef::new(target, sockets.masks))
                        .ok_or(OpError::WrongKind(target))?;
                    let coverage = add(doc, layer_coverage::KIND)?;
                    let of = SocketRef::new(coverage, layer_coverage::LAYER.index());
                    link_as(doc, id, layer, of, None, None)?;
                    let out = SocketRef::new(coverage, layer_coverage::COVERAGE.index());
                    link(doc, out, into, Some(position), None)?;
                }
            }
        }
        Ok(copies)
    }

    /// The swatches the `copied` Swatch nodes are to name in `doc`, by those they named: `at_home`,
    /// the same while it holds them; else one of the same name and color, or else a copy,
    /// added.
    fn place_swatches(
        &self,
        doc: &mut Document,
        at_home: bool,
        copied: &BTreeSet<NodeId>,
    ) -> Result<BTreeMap<SwatchId, SwatchId>, OpError> {
        let mut placed = BTreeMap::new();
        for node in self.nodes.iter().map(|node| &node.node) {
            let Settings::Swatch {
                swatch: Some(id), ..
            } = node.settings
            else {
                continue;
            };
            let Some(swatch) = self.swatches.iter().find(|swatch| swatch.id == id) else {
                continue;
            };
            if !copied.contains(&node.id()) || placed.contains_key(&id) {
                continue;
            }
            let held = doc.swatches();
            let same = (at_home && held.get(id).is_some()).then_some(id);
            let alike = || {
                held.iter()
                    .find(|other| other.name == swatch.name && other.color == swatch.color)
                    .map(|other| other.id)
            };
            if let Some(to) = same.or_else(alike) {
                placed.insert(id, to);
                continue;
            }
            let to = doc.new_swatch_id();
            doc.apply(Edit::AddSwatch {
                swatch: Box::new(Swatch {
                    id: to,
                    ..swatch.clone()
                }),
                position: usize::MAX,
            })?;
            placed.insert(id, to);
        }
        Ok(placed)
    }

    /// The nodes to copy into `graph`: the objects' own, and up the links into them those left
    /// out that `graph` does not hold (all of them, not `at_home`).
    fn inserted(&self, graph: &Graph, at_home: bool) -> BTreeSet<NodeId> {
        let mut sources: BTreeMap<NodeId, Vec<NodeId>> = BTreeMap::new();
        for link in self.links.iter().filter(|link| !link.original) {
            sources
                .entry(link.to.node)
                .or_default()
                .push(link.from.node);
        }
        let own = self.nodes.iter().filter(|node| node.own);
        let mut inserted: BTreeSet<NodeId> = own.map(|node| node.node.id()).collect();
        let mut next: Vec<NodeId> = inserted.iter().copied().collect();
        while let Some(node) = next.pop() {
            for &source in sources.get(&node).into_iter().flatten() {
                let there = at_home && graph.node(source).is_some();
                if !there && inserted.insert(source) {
                    next.push(source);
                }
            }
        }
        inserted
    }

    /// Adds copies to the document they were taken of, each just above its original, `shift`
    /// away.
    fn place_above(&self, doc: &mut Document, shift: Vector) -> Result<Vec<ObjectCopy>, OpError> {
        let copies = self.insert(doc, true, &|doc, top| {
            if let Some(Held::Mask(target)) = held(doc, top) {
                let graph = doc.graph();
                let position = masks(doc, target)
                    .find(|&(_, coverage)| mask_object(doc, coverage) == Some(top))
                    .and_then(|(link, _)| graph.position_of(link))
                    .map_or(usize::MAX, |at| at + 1);
                return Ok(Entering::Mask { target, position });
            }
            let (entered, stack) = stack_entry(doc, top)?;
            let position = doc.graph().position_of(entered).unwrap_or(0);
            Ok(Entering::Stack {
                stack,
                position: Some(position + 1),
                entry: doc.graph().merge_entry(entered),
            })
        })?;
        self.settle(doc, &copies, &|_| shift)?;
        self.pairs(&copies)
    }

    /// Puts `copies`, in their stacks, in the collections the objects were in and where they
    /// were: those copied `shift` away, those kept where they were.
    fn settle(
        &self,
        doc: &mut Document,
        copies: &BTreeMap<NodeId, NodeId>,
        shift: &dyn Fn(&CopiedObject) -> Vector,
    ) -> Result<(), OpError> {
        // Each collection gains its copies at once; one gone since is passed over.
        let mut members: BTreeMap<CollectionId, Vec<NodeId>> = BTreeMap::new();
        for object in &self.objects {
            if let Some(&copy) = copies.get(&object.id) {
                for &collection in &object.collections {
                    members.entry(collection).or_default().push(copy);
                }
            }
        }
        for (collection, copies) in members {
            if doc.collections().get(collection).is_some() {
                edit_collection(doc, collection, |c| c.members.extend(copies))?;
            }
        }
        // The others go with what carries them.
        for object in self.objects.iter().filter(|object| !object.carried) {
            // A kept object the document still holds was not copied.
            let Some(&copy) = copies.get(&object.id) else {
                continue;
            };
            let shift = if object.kept {
                Vector::ZERO
            } else {
                shift(object)
            };
            if same_place(transforms::world(doc.graph(), copy), object.world) {
                move_by(doc, copy, shift)?;
            } else {
                // What it lay under is gone, or lies elsewhere.
                match put_at(doc, copy, Affine::translate(shift) * object.world) {
                    Ok(()) | Err(OpError::Degenerate) => {}
                    Err(error) => return Err(error),
                }
            }
        }
        Ok(())
    }

    /// The objects no group among them holds, each with its copy.
    fn pairs(&self, copies: &BTreeMap<NodeId, NodeId>) -> Result<Vec<ObjectCopy>, OpError> {
        self.tops
            .iter()
            .map(|&of| copy_of(copies, of).map(|copy| ObjectCopy { of, copy }))
            .collect()
    }
}

/// The copy of `node` among `copies`.
pub(super) fn copy_of(copies: &BTreeMap<NodeId, NodeId>, node: NodeId) -> Result<NodeId, OpError> {
    copies.get(&node).copied().ok_or(OpError::NoNode(node))
}

/// The layer output of `object`.
fn layer_of(graph: &Graph, object: NodeId) -> Result<SocketRef, OpError> {
    let sockets = placement(graph, object).ok_or(OpError::WrongKind(object))?;
    Ok(SocketRef::new(object, sockets.layer))
}

/// Moves `object` by `shift` in the world; it stays when its space cannot be inverted, or a
/// link drives its location (which keeps its own value).
fn move_by(doc: &mut Document, object: NodeId, shift: Vector) -> Result<(), OpError> {
    if shift == Vector::ZERO {
        return Ok(());
    }
    let graph = doc.graph();
    if transforms::driven(graph, object).location {
        return Ok(());
    }
    let sockets = placement(graph, object).ok_or(OpError::WrongKind(object))?;
    let local = transforms::local(graph, object).ok_or(OpError::WrongKind(object))?;
    let Some(inward) = transforms::world_to_location(graph, object) else {
        return Ok(());
    };
    let moved = local.location + (inward.apply(shift.to_point()) - Point::ORIGIN);
    set_input(doc, object, sockets.location, moved.into_value())
}

/// The nodes of `from`, and those upstream of them along the links that `follow`.
pub(super) fn upstream(
    graph: &Graph,
    from: &[NodeId],
    follow: impl Fn(&Link) -> bool,
) -> BTreeSet<NodeId> {
    let mut found: BTreeSet<NodeId> = from.iter().copied().collect();
    let mut next = from.to_vec();
    while let Some(node) = next.pop() {
        for link in incoming(graph, node) {
            if follow(link) && found.insert(link.from.node) {
                next.push(link.from.node);
            }
        }
    }
    found
}

/// New link ids, one for each of `originals`, given in the originals' order, so that the new
/// links order among themselves as the originals do: of a cycle through them alone, the one kept
/// invalid is the original's. A cycle through links left as they are may keep another (ids only
/// grow, the new ones come after all).
pub(super) fn ids_in_order(doc: &mut Document, originals: &[LinkId]) -> Vec<LinkId> {
    let mut order: Vec<(LinkId, usize)> = originals.iter().copied().zip(0..).collect();
    order.sort_unstable();
    let mut ids = vec![LinkId(0); originals.len()];
    for (_, index) in order {
        ids[index] = doc.graph_mut().new_link_id();
    }
    ids
}

/// The links into `node`, input after input, each input's in order.
pub(super) fn incoming(graph: &Graph, node: NodeId) -> impl Iterator<Item = &Link> {
    let inputs = graph.node(node).map_or(0, |node| node.kind().input_count());
    (0..inputs)
        .flat_map(move |index| graph.links_into(SocketRef::new(node, index)))
        .filter_map(|&id| graph.link_of(id))
}

/// The links into `node` as its copy has them, `own` the nodes copied. `linked`, a path
/// object's copy is an instance of it.
fn links_into<'a>(
    graph: &'a Graph,
    node: NodeId,
    own: &'a BTreeSet<NodeId>,
    linked: bool,
) -> impl Iterator<Item = CopiedLink> + 'a {
    let instance = linked && is_path(graph, node);
    let source = instance.then(|| CopiedLink {
        order: None,
        from: SocketRef::new(node, path_object::LOCAL_LAYER.index()),
        to: SocketRef::new(node, instance_object::SOURCE.index()),
        entry: None,
        original: true,
    });
    let placed = incoming(graph, node)
        .filter(move |link| !(instance && draws(graph, link.to)))
        .map(move |link| {
            let (mut from, mut to, mut original) = (link.from, link.to, false);
            if instance {
                to.index = instance_input(to.index);
            }
            if linked && own.contains(&from.node) && is_path(graph, from.node) {
                // An instance gives its layer, its place and its placement's parts; its geometry
                // is its source's.
                if from.index == path_object::WORLD.index() {
                    from.index = instance_object::WORLD.index();
                } else if let Some(passed) = instance_output(from.index) {
                    from.index = passed;
                } else if from.index != path_object::LAYER.index() {
                    original = true;
                }
            }
            CopiedLink {
                order: Some(link.id),
                from,
                to,
                entry: graph.merge_entry(link.id),
                original,
            }
        });
    source.into_iter().chain(placed)
}

/// The input of an instance that is input `index` of a path object: both have the same ones
/// after their own.
pub(super) const fn instance_input(index: usize) -> usize {
    index - path_object::LOCATION.index() + instance_object::LOCATION.index()
}

/// `node`, or an instance placed as it is when it is a path object.
fn instanced(node: &Node) -> Node {
    if node.kind().id() != path_object::KIND.id {
        return node.clone();
    }
    let shared = path_object::LOCATION.index()..=path_object::VISIBLE.index();
    node.as_kind(
        instance_object::KIND,
        shared.map(|index| (index, instance_input(index))),
    )
}

pub(super) fn is_path(graph: &Graph, node: NodeId) -> bool {
    is_kind(graph, node, path_object::KIND.id)
}

/// Whether input `to` feeds what a path object draws, rather than its place: its geometry, its
/// paints, the copies its Arrays make, what it clips and its masks, which an instance of it
/// shows through its source.
pub(super) fn draws(graph: &Graph, to: SocketRef) -> bool {
    let drawing = [
        path_object::GEOMETRY.index(),
        path_object::PAINTS.index(),
        path_object::ARRANGED.index(),
        path_object::CLIPPED.index(),
        path_object::MASKS.index(),
    ];
    drawing.contains(&to.index) && is_path(graph, to.node)
}

/// Whether input `to` is an object's parent.
fn is_parent(graph: &Graph, to: SocketRef) -> bool {
    placement(graph, to.node).is_some_and(|sockets| sockets.parent == to.index)
}

/// Whether the node `link` comes from is copied with the one it goes to: a geometry, a paint, a
/// coverage or a layer made for it, and the members of a group. Values, and what an object gives
/// another, stay theirs.
pub(super) fn comes_along(graph: &Graph, link: &Link) -> bool {
    let from = link.from.node;
    if let Some(sockets) = placement(graph, from) {
        return link.from.index == sockets.layer && placement(graph, link.to.node).is_none();
    }
    let output = graph
        .node(from)
        .and_then(|node| node.kind().output(link.from.index));
    matches!(
        output,
        Some(SocketType::Geometry | SocketType::Paint | SocketType::Coverage | SocketType::Layer)
    )
}

/// The swatches `doc` holds that Swatch nodes among `nodes` name, each once.
fn named_swatches(doc: &Document, nodes: &BTreeSet<NodeId>) -> Vec<Swatch> {
    let mut named: Vec<Swatch> = Vec::new();
    for node in nodes.iter().filter_map(|&id| doc.graph().node(id)) {
        if let Settings::Swatch {
            swatch: Some(id), ..
        } = node.settings
            && let Some(swatch) = doc.swatches().get(id)
            && !named.iter().any(|other| other.id == id)
        {
            named.push(swatch.clone());
        }
    }
    named
}

#[cfg(test)]
mod tests {
    use koebi_geom::Vector;

    use super::{copy_objects, paste_objects};
    use crate::Document;
    use crate::graph::{GroupSocket, Interface, SocketRef};
    use crate::kinds::{fill, path_object};
    use crate::ops::{OpError, Shape, add_shape, new_document};
    use crate::value::{Quantity, SocketType};

    /// Review of #312: a use of a node group pasted in another document named a group that
    /// document does not hold, and the file saved from it would not open.
    #[test]
    fn node_groups_do_not_go_to_another_document() {
        let (mut doc, page) = new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(4.0, 4.0));
        let object = add_shape(&mut doc, page.stack, square).unwrap();
        let (graph, collections, swatches, setup) = doc.content();
        let (mut graph, collections, swatches) =
            (graph.clone(), collections.clone(), swatches.clone());
        let paints = graph.links_into(SocketRef::new(object, path_object::PAINTS.index()));
        let paint = graph.link_of(paints[0]).unwrap().from.node;
        let interface = Interface {
            inputs: Vec::new(),
            outputs: vec![GroupSocket {
                name: "Opacity".into(),
                ty: SocketType::Float,
                quantity: Quantity::Scalar,
            }],
        };
        let group = graph.add_group("Fade", interface);
        let user = graph.use_group(group).unwrap();
        let opacity = SocketRef::new(paint, fill::OPACITY.index());
        graph.link(SocketRef::new(user, 0), opacity).unwrap();
        let mut doc = Document::restored(graph, collections, swatches, setup);
        let mut copied = copy_objects(&doc, &[object]).unwrap().unwrap();
        // Where the use is, the copy takes of it.
        paste_objects(&mut doc, &mut copied.clone(), page.page).unwrap();
        copied.leave();
        let (mut other, new) = new_document().unwrap();
        let before = other.clone();
        let pasted = paste_objects(&mut other, &mut copied, new.page);
        assert!(matches!(pasted, Err(OpError::Customized(_))), "{pasted:?}");
        assert_eq!(other.content(), before.content());
    }
}
