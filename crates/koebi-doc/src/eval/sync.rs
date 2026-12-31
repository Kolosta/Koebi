//! Bringing an evaluator's caches up to a graph: what changed since they last read it is
//! marked to compute again, with what reads it, and what no output holds any more is forgotten.

use std::sync::Arc;

use super::scopes::Within;
use super::{Context, Evaluator, Key, OUTPUTS};
use crate::collection::Collections;
use crate::document::Document;
use crate::graph::{Graph, KindRef, LinkId, LinkStatus, NodeId};
use crate::transforms;

impl Evaluator {
    /// Marks what changed in `doc` since the caches were last brought up to it, to compute
    /// again; returns the context to evaluate it in.
    pub(super) fn sync<'a>(&mut self, doc: &'a Document) -> Context<'a> {
        self.sync_with(doc.graph(), doc.collections())
    }

    /// [`Self::sync`], of a graph and the collections hiding its objects.
    pub(super) fn sync_with<'a>(
        &mut self,
        graph: &'a Graph,
        collections: &'a Collections,
    ) -> Context<'a> {
        // Group edits advance the document's clock: when it stood, no group changed.
        let is_ticked = graph.clock() > self.seen;
        let within = Within::top(graph);
        let before = self.statuses.clone();
        let statuses = self.sync_graph(&within, is_ticked);
        let is_restructured = before.is_some_and(|before| !Arc::ptr_eq(&before, &statuses));
        // Collections change apart from the clock: compared with those the caches hold.
        if self.collections.as_ref() != Some(collections) {
            if self.collections.is_some() {
                let objects: Vec<NodeId> = graph
                    .nodes()
                    .map(crate::Node::id)
                    .filter(|node| transforms::placement(graph, *node).is_some())
                    .collect();
                for object in objects {
                    self.invalidate_node(object);
                }
            }
            self.collections = Some(collections.clone());
        }
        let context = Context {
            collections,
            within,
            statuses,
            arguments: &[],
            owners: &[],
        };
        if is_restructured {
            self.follow_objects(&context);
        }
        context
    }

    /// Marks to compute again what depends on the graph's structure through no link that its
    /// node reads: the place of an object that another holds now, and what refers to an object
    /// that no longer shows the same ones (a member come or gone, an instance's other source),
    /// which nothing says when the object is hidden.
    fn follow_objects(&mut self, context: &Context<'_>) {
        let graph = context.graph();
        let mut stale: Vec<NodeId> = (self.held.iter())
            .filter(|&(&object, &holder)| transforms::holder(graph, object) != holder)
            .map(|(&object, _)| object)
            .collect();
        self.held.retain(|&object, _| graph.node(object).is_some());
        for (&object, resolved) in &self.resolved {
            if !resolved.reads_alike(context, object) {
                stale.extend(graph.referrers(object).map(|input| input.node));
            }
        }
        for node in stale {
            self.invalidate_node(node);
        }
    }

    /// Marks what changed in `within`'s graph since the caches were last brought up to it, to
    /// compute again, and the uses of groups that changed when `is_ticked`; returns the graph's
    /// links' statuses.
    pub(super) fn sync_graph(
        &mut self,
        within: &Within<'_>,
        is_ticked: bool,
    ) -> Arc<std::collections::BTreeMap<LinkId, LinkStatus>> {
        let graph = within.graph;
        // What changed since: nodes of a later revision; links whose status changed with the
        // structure. Nothing to look for when the clock stood.
        if graph.clock() > self.seen {
            let changed: Vec<NodeId> = graph
                .nodes()
                .filter(|node| node.revision() > self.seen)
                .map(crate::Node::id)
                .collect();
            for node in changed {
                self.invalidate_node(node);
            }
        }
        let statuses = Arc::clone(graph.shared_statuses());
        if let Some(old) = self.statuses.take()
            && !Arc::ptr_eq(&old, &statuses)
        {
            let moved: Vec<NodeId> = statuses
                .iter()
                .filter(|(id, status)| old.get(id) != Some(status))
                .filter_map(|(id, _)| graph.link_of(*id).map(|link| link.to.node))
                .collect();
            for node in moved {
                self.invalidate_node(node);
            }
            // Uses come and go with the structure: the scopes of those gone go too.
            self.scopes.retain(|node, _| {
                matches!(
                    graph.node(*node).map(crate::Node::kind),
                    Some(KindRef::Group { .. })
                )
            });
        }
        if is_ticked {
            self.invalidate_changed_uses(within);
        }
        self.seen = graph.clock();
        self.statuses = Some(Arc::clone(&statuses));
        statuses
    }

    /// Forgets what no output holds any more: outlines of geometry gone, placements of outlines
    /// gone, layers generated for layers gone, pictures of values and regions of nodes gone,
    /// objects nothing refers to any more. `graph` names the Arrays and the nodes still there.
    pub(super) fn forget_dead(&mut self, graph: &Graph) {
        self.forget_pictures(graph);
        self.covered.retain(|node, _| graph.node(*node).is_some());
        self.resolved
            .retain(|object, _| graph.referrers(*object).next().is_some());
        self.outlines
            .forget(|_, (geometry, _)| Arc::strong_count(geometry) == 1);
        self.placed.forget(graph);
        self.generated
            .layers
            .forget(|_, (layer, _)| Arc::strong_count(layer) == 1);
    }

    /// Marks every output of `node`, and what reads them, to compute again.
    pub(super) fn invalidate_node(&mut self, node: NodeId) {
        // Its outputs: the declared ones, and as many pass-through ones as inputs at most.
        let stack: Vec<Key> = (0..OUTPUTS)
            .map(|output| (node, output))
            .filter(|key| self.cache.contains_key(key))
            .collect();
        self.invalidate(stack);
    }

    /// Marks output `key`, and what reads it, to compute again.
    pub(super) fn invalidate_output(&mut self, key: Key) {
        self.invalidate(vec![key]);
    }

    /// Marks the outputs of `stack`, and what reads them, to compute again.
    fn invalidate(&mut self, mut stack: Vec<Key>) {
        while let Some(key) = stack.pop() {
            if self.dirty.insert(key)
                && let Some(readers) = self.consumers.get(&key)
            {
                stack.extend(readers.iter().copied());
            }
        }
    }
}
