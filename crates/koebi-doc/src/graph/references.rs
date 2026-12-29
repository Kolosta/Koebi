//! The index of references (ADR 0042): which inputs refer to each object, kept as the inputs'
//! values change, as nodes come and go and as a group's interface renumbers its uses' inputs.
//! A reference counts as an edge from every output of its object, and from the world transform
//! of each object it lies in, to the input, for cycles ([`Graph::statuses`]) and for what an
//! input reaches ([`Graph::reached_from`]): an object's place reads its group's, which no link
//! shows.

use std::collections::BTreeMap;

use super::{Graph, NodeId, SocketRef};
use crate::transforms::placement;
use crate::value::Value;

impl Graph {
    /// Brings the index of references up to input `input`, which held `old`: a reference set,
    /// changed or emptied advances the structure, as a link does (ADR 0042).
    pub(super) fn referred(&mut self, input: SocketRef, old: &Value) {
        let new = match self
            .nodes
            .get(&input.node)
            .and_then(|node| node.input(input.index))
        {
            Some(Value::Object(object)) => *object,
            _ => None,
        };
        let old = match old {
            Value::Object(object) => *object,
            _ => None,
        };
        if old == new {
            return;
        }
        if let Some(old) = old {
            self.unrefer(old, input);
        }
        if let Some(new) = new {
            self.referrers.entry(new).or_default().insert(input);
        }
        self.restructured();
    }

    /// Takes `input` out of the inputs that refer to `object`.
    fn unrefer(&mut self, object: NodeId, input: SocketRef) {
        if let Some(inputs) = self.referrers.get_mut(&object) {
            inputs.remove(&input);
            if inputs.is_empty() {
                self.referrers.remove(&object);
            }
        }
    }

    /// Puts node `id`'s references in the index, or takes them out.
    pub(super) fn index_references(&mut self, id: NodeId, is_in: bool) {
        let Some(node) = self.nodes.get(&id) else {
            return;
        };
        let held: Vec<(NodeId, SocketRef)> = node
            .inputs
            .iter()
            .enumerate()
            .filter_map(|(index, value)| match value {
                Value::Object(Some(object)) => Some((*object, SocketRef::new(id, index))),
                _ => None,
            })
            .collect();
        for (object, input) in held {
            if is_in {
                self.referrers.entry(object).or_default().insert(input);
            } else {
                self.unrefer(object, input);
            }
        }
    }

    /// The inputs that refer to node `object` (ADR 0042), by their values: emptied when it is
    /// removed.
    pub fn referrers(&self, object: NodeId) -> impl Iterator<Item = SocketRef> + '_ {
        self.referrers.get(&object).into_iter().flatten().copied()
    }

    /// The object input `input` refers to: one of this graph's objects, else none.
    #[must_use]
    pub fn reference(&self, input: SocketRef) -> Option<NodeId> {
        match self.nodes.get(&input.node)?.input(input.index)? {
            Value::Object(Some(object)) => placement(self, *object).map(|_| *object),
            _ => None,
        }
    }

    /// The objects of this graph node `node`'s inputs refer to, with the inputs' indices.
    pub fn references_held(&self, node: NodeId) -> impl Iterator<Item = (usize, NodeId)> + '_ {
        let inputs = self.nodes.get(&node).map(|node| &node.inputs[..]);
        (inputs.into_iter().flatten().enumerate()).filter_map(move |(index, _)| {
            self.reference(SocketRef::new(node, index))
                .map(|object| (index, object))
        })
    }

    /// The edges references make (ADR 0042), into `downstream`: from every output of each
    /// object referred to, and from the world transform of each object it lies in without a
    /// link ([`Self::placing_holders`]), to the inputs that refer to it. A reference to what is
    /// no object makes none.
    pub(super) fn reference_edges(
        &self,
        downstream: &mut BTreeMap<(NodeId, usize), Vec<SocketRef>>,
    ) {
        for (object, inputs) in &self.referrers {
            let Some(node) = self.nodes.get(object) else {
                continue;
            };
            if placement(self, *object).is_none() {
                continue;
            }
            for output in 0..node.kind.output_count() {
                (downstream.entry((*object, output)).or_default()).extend(inputs.iter().copied());
            }
            for holder in self.placing_holders(*object) {
                if let Some(sockets) = placement(self, holder) {
                    let world = downstream.entry((holder, sockets.world)).or_default();
                    world.extend(inputs.iter().copied());
                }
            }
        }
    }

    /// The objects whose world transform `object`'s reads without a link, nearest first: the
    /// one holding it (its group, the object it is clipped into or masks) while no link enters
    /// its Parent input, then the one holding that one, and so on. A link into a Parent input
    /// shows the rest; a loop of holders stops before the first met again. Read from the links
    /// alone, valid or not: the statuses are worked out from it.
    pub(crate) fn placing_holders(&self, object: NodeId) -> Vec<NodeId> {
        let mut holders = Vec::new();
        let mut current = object;
        while let Some(sockets) = placement(self, current)
            && self
                .links_into(SocketRef::new(current, sockets.parent))
                .is_empty()
            && let Some(holder) = crate::transforms::holder(self, current)
            && holder != object
            && !holders.contains(&holder)
        {
            holders.push(holder);
            current = holder;
        }
        holders
    }
}

#[cfg(test)]
impl Graph {
    /// Asserts that the index holds exactly the references the nodes' inputs hold.
    #[track_caller]
    pub(crate) fn assert_references_indexed(&self) {
        let mut held: BTreeMap<NodeId, std::collections::BTreeSet<SocketRef>> = BTreeMap::new();
        for (&id, node) in &self.nodes {
            for (index, value) in node.inputs.iter().enumerate() {
                if let Value::Object(Some(object)) = value {
                    held.entry(*object)
                        .or_default()
                        .insert(SocketRef::new(id, index));
                }
            }
        }
        assert_eq!(self.referrers, held);
    }
}

#[cfg(test)]
mod tests {
    use koebi_geom::Vector;

    use crate::kinds::object_info;
    use crate::ops::{self, Shape};
    use crate::{
        Document, Edit, GroupSocket, Interface, InterfaceChange, Quantity, SocketRef, SocketType,
    };

    /// Asserts that the index of `doc`'s graph, and of each group's graph, holds what the inputs
    /// hold.
    #[track_caller]
    fn indexed(doc: &Document) {
        let graph = doc.graph();
        graph.assert_references_indexed();
        for (_, group) in graph.groups() {
            group.graph.assert_references_indexed();
        }
    }

    #[test]
    fn the_index_follows_every_edit_its_undo_and_redo_and_files() {
        let (mut doc, page) = ops::new_document().expect("a document");
        let square = Shape::Rectangle(Vector::new(4.0, 4.0));
        let object = ops::add_shape(&mut doc, page.stack, square).expect("a square");
        let input = object_info::OBJECT.index();
        let info = doc.add_node(object_info::KIND).expect("an Object Info");
        ops::refer(&mut doc, &[], info, input, Some(object)).expect("referred");
        indexed(&doc);
        // Made single, the instance referred to keeps its references.
        let shift = Vector::new(9.0, 0.0);
        let instance = ops::duplicate_linked(&mut doc, &[object], shift).expect("an instance")[0];
        let other = doc.add_node(object_info::KIND).expect("another");
        ops::refer(&mut doc, &[], other, input, Some(instance.copy)).expect("referred");
        ops::make_single(&mut doc, instance.copy).expect("made single");
        indexed(&doc);
        // Grouped, its use holds the reference; its interface renumbered, still.
        let user = ops::group_nodes(&mut doc, &[], &[info], "Where").expect("grouped");
        indexed(&doc);
        let group = match doc.graph().node(user).map(crate::Node::kind) {
            Some(crate::KindRef::Group { group, .. }) => *group,
            _ => panic!("a use"),
        };
        let interface = doc.graph().group(group).expect("a group").interface.clone();
        let mut inputs = vec![GroupSocket {
            name: "First".into(),
            ty: SocketType::Float,
            quantity: Quantity::Scalar,
        }];
        inputs.extend(interface.inputs.iter().cloned());
        let change = InterfaceChange {
            group,
            inputs: (1..=interface.inputs.len()).map(Some).collect(),
            outputs: (0..interface.outputs.len()).map(Some).collect(),
            interface: Interface {
                inputs,
                outputs: interface.outputs.clone(),
            },
        };
        doc.apply(Edit::SetInterface(Box::new(change)))
            .expect("renumbered");
        assert_eq!(doc.graph().reference(SocketRef::new(user, 1)), Some(object));
        indexed(&doc);
        ops::delete(&mut doc, object).expect("deleted");
        indexed(&doc);
        while doc.undo() {
            indexed(&doc);
        }
        while doc.redo() {
            indexed(&doc);
        }
        let file = crate::file::DocumentFile {
            document: doc,
            ..crate::file::DocumentFile::default()
        };
        let (read, _) = crate::file::read(&crate::file::write(&file)).expect("read back");
        indexed(&read.document);
    }
}
