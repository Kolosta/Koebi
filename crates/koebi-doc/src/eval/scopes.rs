//! The scopes of node groups' uses (ADR 0036): each use evaluates its group's graph with an
//! evaluator of its own, whose caches keep what it computed between evaluations.
//!
//! - **Arguments:** the use's inputs, evaluated around it, are what its group's Group Input
//!   gives inside. An argument that changed evaluates again only what reads it.
//! - **Changes inside:** a group edit advances the document's clock. The evaluator around then
//!   asks each scope whether its group's graph, or the group of a use inside it, changed since
//!   it last read them, and evaluates those uses again.
//! - **Finding groups:** a use finds its group in the innermost graph defining its id among its
//!   own graph and the graphs defining it, as edits and files find it: wherever a group is used
//!   from, its graph evaluates the same.
//! - **Cycles:** a use inside its own group gives nothing, as does a use whose group is
//!   missing. Each keeps a scope that never read its graph, so that it is evaluated again at
//!   each change of the document, in case its group comes.
//! - **Memory:** after each evaluation, a scope forgets what no output holds any more, as the
//!   document's evaluator does.

use std::sync::Arc;

use super::{Context, Evaluator, Out, Stats};
use crate::graph::{Graph, GroupId, KindRef, NodeGroup, NodeId, SocketRef};
use crate::kinds::path_object;

#[cfg(test)]
mod tests;

/// How deep uses of groups nest: a use deeper gives nothing, so that evaluating them never
/// runs out of stack, nor reading values through them ([`crate::transforms`]).
pub(crate) const MAX_NESTING: usize = 32;

/// The graphs an evaluation lies within, innermost first: which groups it lies inside, and
/// where a use finds its group.
#[derive(Clone, Copy)]
pub(super) struct Within<'a> {
    /// The graph.
    pub(super) graph: &'a Graph,
    /// The group whose graph it is, inside one of its uses; `None` for the document's graph.
    pub(super) group: Option<&'a NodeGroup>,
    /// The graph around it, holding the use it is evaluated for.
    outer: Option<&'a Within<'a>>,
    /// The graph defining its group, where its uses find the groups it does not define.
    definer: Option<&'a Within<'a>>,
    /// How many graphs lie around it.
    depth: usize,
}

/// A group a use finds, and the graph defining it.
#[derive(Clone, Copy)]
pub(super) struct Found<'a> {
    /// The group.
    group: &'a NodeGroup,
    /// The graph defining it, as evaluated around the use.
    definer: &'a Within<'a>,
}

impl<'a> Within<'a> {
    /// The document's graph.
    pub(super) const fn top(graph: &'a Graph) -> Self {
        Self {
            graph,
            group: None,
            outer: None,
            definer: None,
            depth: 0,
        }
    }

    /// Group `id`, as a use in this graph finds it, as edits and files find it: in the
    /// innermost graph defining it among this one and those defining its group, wherever it
    /// is used from.
    fn find(&'a self, id: GroupId) -> Option<Found<'a>> {
        match self.graph.group(id) {
            Some(group) => Some(Found {
                group,
                definer: self,
            }),
            None => self.definer?.find(id),
        }
    }

    /// The graph of the group `found` inside a use in this graph.
    pub(super) const fn inside(&'a self, found: Found<'a>) -> Self {
        Self {
            graph: &found.group.graph,
            group: Some(found.group),
            outer: Some(self),
            definer: Some(found.definer),
            depth: self.depth + 1,
        }
    }

    /// Whether this graph is `group`'s or lies inside it: a use of it here would be a cycle.
    fn is_inside(&self, group: &NodeGroup) -> bool {
        self.group.is_some_and(|own| core::ptr::eq(own, group))
            || self.outer.is_some_and(|outer| outer.is_inside(group))
    }

    /// The group use `node` of this graph uses, when its graph is one to evaluate: found, not
    /// one this graph lies inside, and not nested too deep.
    pub(super) fn used(&'a self, node: NodeId) -> Option<Found<'a>> {
        let KindRef::Group { group, .. } = self.graph.node(node)?.kind() else {
            return None;
        };
        if self.depth >= MAX_NESTING {
            return None;
        }
        self.find(*group)
            .filter(|found| !self.is_inside(found.group))
    }
}

/// The scope of one use of a node group: an evaluator of its group's graph, with what entered
/// the use when it last evaluated.
#[derive(Clone, Debug, Default)]
pub(super) struct Scope {
    /// What evaluates the group's graph for the use, with its caches.
    evaluator: Box<Evaluator>,
    /// What entered the use, by input, when it last evaluated.
    arguments: Vec<Out>,
    /// The path object whose geometry each argument was, when it was one's.
    owners: Vec<Option<NodeId>>,
    /// The group's Group Input and Group Output nodes, found for the structure named.
    ends: Option<(u64, Ends)>,
}

impl Scope {
    /// How many pictures its evaluator keeps ([`super::Previewer::inspect`]).
    #[cfg(test)]
    pub(super) fn picture_count(&self) -> usize {
        self.evaluator.pictures.len()
    }
}

/// A group graph's Group Input nodes (one, unless a file holds more) and its first Group
/// Output node.
#[derive(Clone, Debug, Default)]
struct Ends {
    /// The Group Input nodes.
    inputs: Vec<NodeId>,
    /// The Group Output node whose inputs the use's outputs are.
    output: Option<NodeId>,
}

impl Ends {
    /// Those of `graph`.
    fn of(graph: &Graph) -> Self {
        let mut ends = Self::default();
        for node in graph.nodes() {
            match node.kind() {
                KindRef::GroupInput(_) => ends.inputs.push(node.id()),
                KindRef::GroupOutput(_) if ends.output.is_none() => ends.output = Some(node.id()),
                _ => {}
            }
        }
        ends
    }
}

/// How many nodes evaluating `graph` reaches, those of the groups its uses use counted again
/// for each use, up to `limit`. A file whose groups use one another many times over would ask
/// for this many scopes' work (ADR 0036). It costs as much as what it counts, so at most
/// `limit`: each use counted enters its group's graph once.
pub(crate) fn reach(graph: &Graph, limit: usize) -> usize {
    fn count(within: &Within<'_>, limit: usize) -> usize {
        let mut total = 0usize;
        for node in within.graph.nodes() {
            total += 1;
            if total >= limit {
                return limit;
            }
            if let Some(found) = within.used(node.id()) {
                total += count(&within.inside(found), limit - total);
            }
        }
        total.min(limit)
    }
    count(&Within::top(graph), limit)
}

/// The path object whose geometry enters input `to` of the graph evaluated, through the Group
/// Inputs of the scopes around: the object an Along Path following it gives its copies to, as
/// it would without groups. `None` when the geometry is no object's.
pub(super) fn owner(context: &Context<'_>, to: SocketRef) -> Option<NodeId> {
    let graph = context.graph();
    let link = graph.link_of(*graph.links_into(to).first()?)?;
    let from = graph.node(link.from.node)?;
    match from.kind() {
        KindRef::GroupInput(_) => context.owners.get(link.from.index).copied().flatten(),
        // Groups hold no object (ADR 0036): one a file put there owns nothing outside.
        kind if kind.id() == path_object::KIND.id && context.within.group.is_none() => {
            Some(from.id())
        }
        _ => None,
    }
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
                    .is_none_or(|found| scope.evaluator.has_changed(&within.inside(found)))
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
                    .is_none_or(|found| scope.evaluator.has_changed(&within.inside(found)))
            })
    }

    /// What `read` gives in the scope of the group use `node` of `context`'s graph, with what
    /// enters the use as it stands: the use is evaluated first, from the caches when nothing
    /// it reads changed. `None` when `node` is no use, when its group is missing, when it lies
    /// inside its own group or too deep, and when it is muted: a muted use evaluates no scope.
    /// What `read` evaluates counts in [`Evaluator::stats`].
    pub(super) fn in_scope<R>(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        read: impl FnOnce(&mut Self, &Context<'_>) -> R,
    ) -> Option<R> {
        let found = context.within.used(node)?;
        if context.graph().node(node)?.is_muted() {
            return None;
        }
        // Any of its outputs evaluates its scope again when what it reads changed, all of them
        // marked together: one already cached evaluates nothing else.
        let outputs = context.graph().node(node)?.kind().output_count();
        let output = (0..outputs)
            .find(|&output| self.cache.contains_key(&(node, output)))
            .unwrap_or(0);
        self.pull(context, node, output);
        let Scope {
            evaluator,
            arguments,
            owners,
            ..
        } = self.scopes.get_mut(&node)?;
        let statuses = Arc::clone(evaluator.statuses.as_ref()?);
        let inner = Context {
            collections: context.collections,
            within: context.within.inside(found),
            statuses,
            arguments,
            owners,
        };
        let read = read(evaluator, &inner);
        absorb(&mut self.stats, &mut evaluator.stats);
        Some(read)
    }

    /// Output `output` of the group use `node`: its group's Group Output's input, evaluated in
    /// the use's scope with what enters the use. Nothing when its group is missing, or when the
    /// use lies inside its own group.
    pub(super) fn group_use(&mut self, context: &Context<'_>, node: NodeId, output: usize) -> Out {
        let Some(found) = context.within.used(node) else {
            // A scope that never read a graph: the use is evaluated again at each change.
            self.scopes.insert(node, Scope::default());
            return Out::None;
        };
        let graph = &found.group.graph;
        let count = context
            .graph()
            .node(node)
            .map_or(0, |user| user.kind().input_count());
        let arguments: Vec<Out> = (0..count)
            .map(|index| self.input(context, node, index))
            .collect();
        let owners: Vec<Option<NodeId>> = (0..count)
            .map(|index| owner(context, SocketRef::new(node, index)))
            .collect();
        let mut scope = self.scopes.remove(&node).unwrap_or_default();
        // A graph whose clock went back is not the one the caches read: they start again.
        if graph.clock() < scope.evaluator.seen {
            scope = Scope::default();
        }
        let within = context.within.inside(found);
        let evaluator = &mut scope.evaluator;
        evaluator.tolerance = self.tolerance;
        let statuses = evaluator.sync_graph(&within, true);
        let structure = graph.structure();
        let ends = match scope.ends.take() {
            Some((seen, ends)) if seen == structure => ends,
            _ => Ends::of(graph),
        };
        // What entered the use and changed since, or no longer enters it: what reads it inside
        // evaluates again.
        for index in 0..count.max(scope.arguments.len()) {
            let is_same = arguments
                .get(index)
                .zip(scope.arguments.get(index))
                .is_some_and(|(now, last)| now.is_same(last))
                && owners.get(index) == scope.owners.get(index);
            if !is_same {
                for &input in &ends.inputs {
                    evaluator.invalidate_output((input, index));
                }
            }
        }
        scope.arguments = arguments;
        scope.owners = owners;
        let inner = Context {
            collections: context.collections,
            within,
            statuses,
            arguments: &scope.arguments,
            owners: &scope.owners,
        };
        let out = ends
            .output
            .map_or(Out::None, |end| evaluator.input(&inner, end, output));
        evaluator.forget_dead(graph);
        absorb(&mut self.stats, &mut evaluator.stats);
        scope.ends = Some((structure, ends));
        self.scopes.insert(node, scope);
        out
    }
}

/// Adds what a scope's evaluator counted, `inner`, to the counts around it, and forgets it
/// there. Nothing counted allocates nothing.
fn absorb(stats: &mut Stats, inner: &mut Stats) {
    for (kind, count) in inner.evaluated.drain() {
        *stats.evaluated.entry(kind).or_default() += count;
    }
    stats.outlines += core::mem::take(&mut inner.outlines);
    stats.regions += core::mem::take(&mut inner.regions);
}
