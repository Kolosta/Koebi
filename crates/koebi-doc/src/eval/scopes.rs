//! The scopes of node groups' uses (ADR 0036): each use evaluates its group's graph with an
//! evaluator of its own, whose caches keep what it computed between evaluations.
//!
//! - **Arguments:** the use's inputs, evaluated around it, are what its group's Group Input
//!   gives inside. An argument that changed evaluates again only what reads it.
//! - **Changes inside:** a group edit advances the document's clock. The evaluator around then
//!   asks each scope whether its group's graph, or the group of a use inside it, changed since
//!   it last read them, and evaluates those uses again.
//! - **Cycles:** a use inside its own group gives nothing.

use std::sync::Arc;

use super::{Context, Evaluator, Out};
use crate::graph::{Graph, GroupId, KindRef, NodeGroup, NodeId};

#[cfg(test)]
mod tests;

/// The graphs an evaluation lies within, innermost first: where a use finds its group, and
/// which groups it lies inside.
#[derive(Clone, Copy)]
pub(super) struct Within<'a> {
    pub(super) graph: &'a Graph,
    /// The group whose graph it is, inside one of its uses; `None` for the document's graph.
    pub(super) group: Option<&'a NodeGroup>,
    /// The graph around it.
    outer: Option<&'a Within<'a>>,
}

impl<'a> Within<'a> {
    /// The document's graph.
    pub(super) const fn top(graph: &'a Graph) -> Self {
        Self {
            graph,
            group: None,
            outer: None,
        }
    }

    /// Group `id`, as a use in this graph finds it: the innermost graph defining it.
    fn group(&self, id: GroupId) -> Option<&'a NodeGroup> {
        self.graph
            .group(id)
            .or_else(|| self.outer.and_then(|outer| outer.group(id)))
    }

    /// The graph of `group` inside a use in this graph.
    pub(super) const fn inside(&'a self, group: &'a NodeGroup) -> Self {
        Self {
            graph: &group.graph,
            group: Some(group),
            outer: Some(self),
        }
    }

    /// Whether this graph is `group`'s or lies inside it: a use of it here would be a cycle.
    fn is_inside(&self, group: &NodeGroup) -> bool {
        self.group.is_some_and(|own| core::ptr::eq(own, group))
            || self.outer.is_some_and(|outer| outer.is_inside(group))
    }

    /// The group use `node` of this graph uses, when its graph is one to evaluate: found, and
    /// not one this graph lies inside.
    pub(super) fn used(&self, node: NodeId) -> Option<&'a NodeGroup> {
        let KindRef::Group { group, .. } = self.graph.node(node)?.kind() else {
            return None;
        };
        self.group(*group).filter(|group| !self.is_inside(group))
    }
}

/// The scope of one use of a node group: an evaluator of its group's graph, with what entered
/// the use when it last evaluated.
#[derive(Clone, Debug, Default)]
pub(super) struct Scope {
    evaluator: Box<Evaluator>,
    arguments: Vec<Out>,
}

impl Evaluator {
    /// Marks the uses of groups in `within`'s graph whose group changed, or whose group's uses'
    /// groups did, to compute again.
    pub(super) fn invalidate_changed_uses(&mut self, within: &Within<'_>) {
        let changed: Vec<NodeId> = self
            .scopes
            .iter()
            .filter(|(node, scope)| {
                within
                    .used(**node)
                    .is_none_or(|group| scope.evaluator.has_changed(&within.inside(group)))
            })
            .map(|(node, _)| *node)
            .collect();
        for node in changed {
            self.invalidate_node(node);
        }
    }

    /// Whether what this scope's evaluator last read of `within`'s graph changed since: its
    /// nodes or its links, or the group of a use in it.
    pub(super) fn has_changed(&self, within: &Within<'_>) -> bool {
        let graph = within.graph;
        graph.clock() > self.seen
            || !self
                .statuses
                .as_ref()
                .is_some_and(|statuses| Arc::ptr_eq(statuses, graph.shared_statuses()))
            || self.scopes.iter().any(|(node, scope)| {
                within
                    .used(*node)
                    .is_none_or(|group| scope.evaluator.has_changed(&within.inside(group)))
            })
    }

    /// Output `output` of the group use `node`: its group's Group Output's input, evaluated in
    /// the use's scope with what enters the use. Nothing when its group is missing, or when the
    /// use lies inside its own group.
    pub(super) fn group_use(&mut self, context: &Context<'_>, node: NodeId, output: usize) -> Out {
        let Some(group) = context.within.used(node) else {
            self.scopes.remove(&node);
            return Out::None;
        };
        let arguments: Vec<Out> = (0..group.interface.inputs.len())
            .map(|index| self.input(context, node, index))
            .collect();
        let mut scope = self.scopes.remove(&node).unwrap_or_default();
        let within = context.within.inside(group);
        let evaluator = &mut scope.evaluator;
        evaluator.tolerance = self.tolerance;
        let statuses = evaluator.sync_graph(&within, true);
        // What entered the use and changed since: what reads it inside evaluates again.
        let inputs: Vec<NodeId> = group
            .graph
            .nodes()
            .filter(|inner| matches!(inner.kind(), KindRef::GroupInput(_)))
            .map(crate::Node::id)
            .collect();
        for (index, argument) in arguments.iter().enumerate() {
            if scope
                .arguments
                .get(index)
                .is_none_or(|last| !last.is_same(argument))
            {
                for &input in &inputs {
                    evaluator.invalidate_output((input, index));
                }
            }
        }
        scope.arguments = arguments;
        let inner = Context {
            doc: context.doc,
            within,
            statuses,
            arguments: &scope.arguments,
        };
        let out = group
            .graph
            .nodes()
            .find(|inner| matches!(inner.kind(), KindRef::GroupOutput(_)))
            .map_or(Out::None, |end| evaluator.input(&inner, end.id(), output));
        for (kind, count) in evaluator.stats.evaluated.drain() {
            *self.stats.evaluated.entry(kind).or_default() += count;
        }
        self.stats.outlines += core::mem::take(&mut evaluator.stats.outlines);
        self.scopes.insert(node, scope);
        out
    }
}
