//! The values the graph alone decides, read as evaluation reads them: through valid links and
//! their conversions, pass-through outputs, muted nodes, Transform and Swatch nodes, objects'
//! world transforms, and uses of node groups, read through their groups as evaluation reads
//! them in a scope of their own (ADR 0036).

use koebi_geom::{Affine, Transform, Vector};

use super::{placement, world};
use crate::Value;
use crate::eval::scopes::MAX_NESTING;
use crate::graph::{Graph, GroupId, KindRef, LinkStatus, NodeGroup, NodeId, Settings, SocketRef};
use crate::kinds::{swatch, transform};

/// Where a value is read: a graph, and inside a node group the use reading it, in the scope
/// outside, whose inputs the group's Group Input gives.
#[derive(Clone, Copy)]
struct Scope<'a> {
    /// The graph.
    graph: &'a Graph,
    /// The scope outside, the use and its group; `None` for the document's graph.
    outer: Option<(&'a Scope<'a>, NodeId, &'a NodeGroup)>,
    /// The scope of the graph defining its group, where its uses find the groups it does not
    /// define.
    definer: Option<&'a Scope<'a>>,
    /// How many scopes lie around it.
    depth: usize,
}

impl<'a> Scope<'a> {
    /// The document's graph.
    const fn top(graph: &'a Graph) -> Self {
        Self {
            graph,
            outer: None,
            definer: None,
            depth: 0,
        }
    }

    /// The node group `id` as a use in this scope finds it, as evaluation finds it: in the
    /// innermost graph defining it among this one and those defining its group. With it, the
    /// scope of the graph defining it.
    fn find(&'a self, id: GroupId) -> Option<(&'a NodeGroup, &'a Self)> {
        match self.graph.group(id) {
            Some(group) => Some((group, self)),
            None => self.definer?.find(id),
        }
    }

    /// Whether this scope reads `group` already: a use of it inside itself gives nothing, as
    /// in evaluation.
    fn is_reading(&self, group: &NodeGroup) -> bool {
        self.outer
            .is_some_and(|(outer, _, own)| core::ptr::eq(own, group) || outer.is_reading(group))
    }
}

/// The source of the valid link into `input`, and how its value goes through.
pub(super) fn valid_source(
    graph: &Graph,
    input: SocketRef,
) -> Option<(SocketRef, crate::Conversion)> {
    let statuses = graph.statuses();
    graph
        .links_into(input)
        .iter()
        .find_map(|id| match statuses.get(id) {
            Some(LinkStatus::Valid(conversion)) => Some((graph.link_of(*id)?.from, *conversion)),
            _ => None,
        })
}

/// The value `input` of the document's graph takes, as evaluation reads it where the graph
/// alone decides it: through the valid link into it, else its own value. `None` when it is
/// empty, or its link comes from what only evaluation gives (a geometry, a layer). A use of a
/// node group gives what its group gives. What a property editor shows of an input a link
/// drives.
pub fn input_value(graph: &Graph, input: SocketRef) -> Option<Value> {
    input_in(&Scope::top(graph), input)
}

/// The space a Parent input reading `from` gives ([`super::parent_source`]): the transform it
/// reads, or the identity when it reads none, as evaluation takes it.
pub(super) fn space_from(graph: &Graph, from: SocketRef) -> Affine {
    match output_in(&Scope::top(graph), from) {
        Some(Value::Transform(space)) => space,
        _ => Affine::IDENTITY,
    }
}

/// The value `input` takes in `scope`.
fn input_in(scope: &Scope<'_>, input: SocketRef) -> Option<Value> {
    if let Some((from, conversion)) = valid_source(scope.graph, input) {
        return conversion.apply(&output_in(scope, from)?);
    }
    match scope.graph.node(input.node)?.input(input.index)? {
        Value::None => None,
        value => Some(value.clone()),
    }
}

/// The value output `output` gives in `scope`, for the outputs the graph alone decides: a
/// pass-through output's input, a muted node's input of the output's type, a Transform node's
/// transform, a Swatch node's color, an object's world transform, what a use's group gives.
/// `None` for any other.
fn output_in(scope: &Scope<'_>, output: SocketRef) -> Option<Value> {
    let node = scope.graph.node(output.node)?;
    if let KindRef::Static(kind) = node.kind()
        && output.index >= kind.outputs.len()
    {
        let input = kind.passed_through(output.index)?;
        return input_in(scope, SocketRef::new(output.node, input));
    }
    // A muted node gives what its input of the output's type takes, or nothing.
    if node.is_muted() {
        let input = node.kind().muted_input(output.index)?;
        return input_in(scope, SocketRef::new(output.node, input));
    }
    let kind = match node.kind() {
        KindRef::Static(kind) => *kind,
        KindRef::Group { group, .. } => return used(scope, output, *group),
        // Inside a group, its inputs: what enters the use reading it.
        KindRef::GroupInput(_) => {
            let (outer, user, _) = scope.outer?;
            return input_in(outer, SocketRef::new(user, output.index));
        }
        KindRef::GroupOutput(_) | KindRef::Opaque(_) => return None,
    };
    if kind.id == transform::KIND.id {
        let read = |index: usize| input_in(scope, SocketRef::new(output.node, index));
        let vector = |index: usize, default: Vector| match read(index) {
            Some(Value::Vector(v)) => v,
            _ => default,
        };
        let rotation = match read(transform::ROTATION.index()) {
            Some(Value::Float(angle)) => angle,
            _ => 0.0,
        };
        let local = Transform {
            location: vector(transform::LOCATION.index(), Vector::ZERO),
            rotation,
            scale: vector(transform::SCALE.index(), Vector::new(1.0, 1.0)),
        };
        return Some(Value::Transform(local.to_affine()));
    }
    if let Settings::Swatch { color, .. } = node.settings
        && kind.id == swatch::KIND.id
    {
        return Some(Value::Color(color));
    }
    // Objects lie in the document's graph only: inside a group they give nothing.
    if scope.outer.is_some() {
        return None;
    }
    placement(scope.graph, output.node)
        .filter(|sockets| sockets.world == output.index)
        .map(|_| Value::Transform(world(scope.graph, output.node)))
}

/// What output `output` of a use of node group `id` gives in `scope`: what its group's first
/// Group Output takes, read inside the group in a scope of its own. Nothing, as in evaluation,
/// for a use inside its own group or nested too deep.
fn used(scope: &Scope<'_>, output: SocketRef, id: GroupId) -> Option<Value> {
    if scope.depth >= MAX_NESTING {
        return None;
    }
    let (group, definer) = scope.find(id)?;
    if scope.is_reading(group) {
        return None;
    }
    let end = (group.graph.nodes()).find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))?;
    let inner = Scope {
        graph: &group.graph,
        outer: Some((scope, output.node, group)),
        definer: Some(definer),
        depth: scope.depth + 1,
    };
    input_in(&inner, SocketRef::new(end.id(), output.index))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::input_value;
    use crate::Value;
    use crate::graph::{Graph, GroupId, GroupSocket, Interface, KindRef, NodeId, SocketRef};
    use crate::kinds::float;
    use crate::value::{Quantity, SocketType};

    /// A group's graph's Group Output.
    fn output_of(graph: &Graph) -> NodeId {
        (graph.nodes())
            .find(|node| matches!(node.kind(), KindRef::GroupOutput(_)))
            .map(crate::Node::id)
            .unwrap()
    }

    /// A use in `graph` of `group`, from the top graph's `groups`.
    fn use_of(graph: &mut Graph, group: GroupId, interface: &Arc<Interface>) -> NodeId {
        let interface = Arc::clone(interface);
        graph.add(KindRef::Group { group, interface }, "Use")
    }

    /// Links output 0 of `from` into the Group Output of the group's `graph`.
    fn giving(graph: &mut Graph, from: NodeId) {
        let output = output_of(graph);
        graph
            .link(SocketRef::new(from, 0), SocketRef::new(output, 0))
            .unwrap();
    }

    /// A Float node of `value` in `graph`.
    fn number(graph: &mut Graph, value: f64) -> NodeId {
        let node = graph.add(KindRef::Static(float::KIND), "Float");
        graph
            .set_input(node, float::VALUE.index(), Value::Float(value))
            .unwrap();
        node
    }

    #[test]
    fn a_use_reads_its_group_where_its_graph_is_defined() {
        let interface = || Interface {
            inputs: Vec::new(),
            outputs: vec![GroupSocket {
                name: "Value".into(),
                ty: SocketType::Float,
                quantity: Quantity::Scalar,
            }],
        };
        let mut graph = Graph::new();
        let one = graph.add_group("One", interface());
        let shared = Arc::clone(&graph.group(one).unwrap().interface);
        let inside = &mut graph.group_mut(one).unwrap().graph;
        let value = number(inside, 1.0);
        giving(inside, value);
        // `middle`, defined in the top graph, gives the top graph's `one`.
        let middle = graph.add_group("Middle", interface());
        let inside = &mut graph.group_mut(middle).unwrap().graph;
        let user = use_of(inside, one, &shared);
        giving(inside, user);
        // `outer` defines a group of `one`'s id of its own, giving two, and gives `middle`.
        let mut shadow = graph.group(one).unwrap().clone();
        shadow
            .graph
            .set_input(value, float::VALUE.index(), Value::Float(2.0))
            .unwrap();
        let outer = graph.add_group("Outer", interface());
        let inside = &mut graph.group_mut(outer).unwrap().graph;
        assert!(inside.restore_group(one, shadow));
        let inner = use_of(inside, middle, &shared);
        giving(inside, inner);
        let user = use_of(&mut graph, outer, &shared);
        let reader = number(&mut graph, 0.0);
        graph
            .link(SocketRef::new(user, 0), SocketRef::new(reader, 0))
            .unwrap();
        let read = SocketRef::new(reader, float::VALUE.index());
        assert_eq!(input_value(&graph, read), Some(Value::Float(1.0)));
        // A use in `outer`'s own graph reads `outer`'s.
        let inside = &mut graph.group_mut(outer).unwrap().graph;
        inside.remove(inner).unwrap();
        let own = use_of(inside, one, &shared);
        giving(inside, own);
        assert_eq!(input_value(&graph, read), Some(Value::Float(2.0)));
    }
}
