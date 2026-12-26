//! Node groups changed as edits (ADR 0036): adding a group, using it, and adding nodes and links
//! inside it, as the document adds nodes and links at the top.

use std::sync::Arc;

use super::Document;
use crate::edit::{Edit, EditError};
use crate::graph::{Graph, GroupId, Interface, KindRef, LinkId, NodeId, SocketRef};

impl Document {
    /// The graph at `path` (ADR 0036): the top graph for an empty path, else the graph of its
    /// group `path[0]`, of that graph's group `path[1]`, and so on ([`Graph::graph_at`]). `None`
    /// when a group is missing.
    pub fn graph_at(&self, path: &[GroupId]) -> Option<&Graph> {
        self.graph.graph_at(path)
    }

    /// Adds a node group named `name` with `interface`, as an edit: a graph holding its Group
    /// Input and Group Output nodes (ADR 0036). Returns its id.
    ///
    /// # Errors
    ///
    /// When the edit does not apply (it always does on a well-formed document).
    pub fn add_group(&mut self, name: &str, interface: Interface) -> Result<GroupId, EditError> {
        let (id, group) = self.graph.new_group(name, interface);
        self.apply(Edit::AddGroup {
            id,
            group: Box::new(group),
        })?;
        Ok(id)
    }

    /// Adds a use of node group `group` to the document's graph, as an edit; returns its id.
    /// The use is named after the group.
    ///
    /// # Errors
    ///
    /// When there is no such group.
    pub fn use_group(&mut self, group: GroupId) -> Result<NodeId, EditError> {
        let used = self.graph.group(group).ok_or(EditError::Group(group))?;
        let (name, interface) = (used.name.clone(), Arc::clone(&used.interface));
        let node = self
            .graph
            .new_node(KindRef::Group { group, interface }, name);
        let id = node.id();
        self.apply(Edit::AddNode(Box::new(node)))?;
        Ok(id)
    }

    /// Adds a node of `kind` to the graph at `path` (ADR 0036), as an edit: the top graph for
    /// an empty path. Returns its id, one of that graph. A use of a group is named after that
    /// group, found as edits find it: in the innermost graph of the path defining it.
    ///
    /// # Errors
    ///
    /// When a group of the path is missing, or the node cannot lie there
    /// ([`EditError::Misplaced`], [`EditError::Group`] for a use of a group it does not find).
    pub fn add_node_in(&mut self, path: &[GroupId], kind: KindRef) -> Result<NodeId, EditError> {
        let name = match &kind {
            KindRef::Static(kind) => kind.name.to_owned(),
            KindRef::Group { group: used, .. } => (0..=path.len())
                .rev()
                .find_map(|depth| self.graph.graph_at(&path[..depth])?.group(*used))
                .map_or_else(String::new, |used| used.name.clone()),
            _ => String::new(),
        };
        let node = self.graph_mut_at(path)?.new_node(kind, name);
        let id = node.id();
        self.apply(Edit::within(path, Edit::AddNode(Box::new(node))))?;
        Ok(id)
    }

    /// Links output `from` to input `to` of the graph at `path`, as [`Self::link`] does at the
    /// top. Returns the new link, one of that graph.
    ///
    /// # Errors
    ///
    /// When a group of the path is missing, or a node or socket does not exist; the document
    /// is unchanged.
    pub fn link_in(
        &mut self,
        path: &[GroupId],
        from: SocketRef,
        to: SocketRef,
    ) -> Result<LinkId, EditError> {
        self.link_within(path, from, to)
    }

    /// The graph at `path`, for its fresh ids.
    ///
    /// # Errors
    ///
    /// When a group of the path is missing ([`EditError::Group`]).
    pub(super) fn graph_mut_at(&mut self, path: &[GroupId]) -> Result<&mut Graph, EditError> {
        let mut graph = &mut self.graph;
        for &id in path {
            graph = graph.group_graph_mut(id).ok_or(EditError::Group(id))?;
        }
        Ok(graph)
    }
}

#[cfg(test)]
mod tests;
