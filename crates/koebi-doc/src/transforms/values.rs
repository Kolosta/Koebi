//! The values the graph alone decides, read as evaluation reads them: through valid links and
//! their conversions, pass-through outputs, muted nodes, Transform and Swatch nodes, what Math,
//! Vector Math, Boolean Math and Compare nodes compute and the value a Switch chooses
//! ([`crate::kinds::computed`]), objects' world transforms, the transform of the object an
//! Object Info node refers to (ADR 0042), and uses of node groups, read through their groups
//! as evaluation reads them in a scope of their own (ADR 0036). A read works out each output
//! once ([`Memo`]), and gives up past a budget; reads lie inside one another as far as
//! [`MAX_NESTED`].
//!
//! A value measured on a geometry ([`geometry_info`]) is not the graph's alone to decide: a
//! read that meets one is evaluated, by the evaluator the graph keeps for it ([`crate::eval::reader`]).

use core::cell::{Cell, RefCell};

use koebi_geom::{Affine, Transform, Vector};

use super::{local, parent_inverse, placement, world};
use crate::Value;
use crate::eval::reader::Asked;
use crate::eval::scopes::MAX_NESTING;
use crate::graph::{Graph, GroupId, KindRef, LinkStatus, NodeGroup, NodeId, Settings, SocketRef};
use crate::kinds::{geometry_info, object_info, swatch, transform};
use crate::value::{ObjectSpace, SocketValue};

/// How many outputs a read keeps ([`Memo`]).
const KEPT: usize = 32;

/// How many outputs a read may work out before it gives up and gives nothing: a graph built so
/// that the memo keeps too little cannot hold an editor for long.
const BUDGET: u32 = 1 << 16;

/// What one read keeps of the outputs it worked out, so that an output several inputs read
/// downstream is worked out once: without it, nodes each reading the one before twice (A and B
/// both linked from it) would double the work at each node. The latest outputs, in a ring on
/// the stack: a read allocates nothing.
struct Memo {
    /// The outputs kept: the scope they were read in, the output, and what it gave.
    kept: [Option<(u32, SocketRef, Option<Value>)>; KEPT],
    /// Where the next one goes.
    next: usize,
    /// How many scopes the read opened, the document graph's included: the next one's id.
    scopes: u32,
    /// How many outputs it worked out.
    spent: u32,
    /// Whether it met a value measured on a geometry, which only evaluation gives.
    measured: bool,
}

impl Memo {
    /// A read's, before it starts.
    const fn new() -> Self {
        Self {
            kept: [const { None }; KEPT],
            next: 0,
            scopes: 1,
            spent: 0,
            measured: false,
        }
    }

    /// Where what `output` gave in scope `scope` is kept, if it is.
    fn find(&self, scope: u32, output: SocketRef) -> Option<usize> {
        self.kept.iter().position(|kept| {
            kept.as_ref()
                .is_some_and(|(kept, at, _)| *kept == scope && *at == output)
        })
    }

    /// What the output kept at `at` gave.
    fn gave(&self, at: usize) -> Option<Value> {
        self.kept[at]
            .as_ref()
            .and_then(|(_, _, value)| value.clone())
    }

    /// Keeps what `output` gave in scope `scope`, when it copies without allocating.
    fn keep(&mut self, scope: u32, output: SocketRef, value: Option<&Value>) {
        let copies = value.is_none_or(|value| {
            matches!(
                value,
                Value::Bool(_)
                    | Value::Int(_)
                    | Value::Float(_)
                    | Value::Vector(_)
                    | Value::Color(_)
                    | Value::Transform(_)
                    | Value::Enum(..)
            )
        });
        if copies {
            self.kept[self.next] = Some((scope, output, value.cloned()));
            self.next = (self.next + 1) % KEPT;
        }
    }
}

/// Where a value is read: a graph, and inside a node group the use reading it, in the scope
/// outside, whose inputs the group's Group Input gives.
#[derive(Clone, Copy)]
struct Scope<'a> {
    /// The read's memo, shared by its scopes.
    memo: &'a RefCell<Memo>,
    /// The scope's id in its read.
    id: u32,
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
    /// The document's graph, in a read keeping what it works out in `memo`.
    const fn top(graph: &'a Graph, memo: &'a RefCell<Memo>) -> Self {
        Self {
            memo,
            id: 0,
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

    /// The document's graph, around every scope.
    fn top_graph(&self) -> &'a Graph {
        match self.outer {
            Some((outer, ..)) => outer.top_graph(),
            None => self.graph,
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
/// alone decides it, or what a geometry it measures gives: through the valid link into it, else
/// its own value. `None` when it is empty, or when its link gives no value (a geometry, a
/// layer). A use of a node group gives what its group gives. What a property editor shows of an
/// input a link drives.
///
/// Allocates nothing, unless the value is measured on a geometry that changed since the last
/// read of one.
pub fn input_value(graph: &Graph, input: SocketRef) -> Option<Value> {
    read(graph, Asked::Input(input))
}

/// The space a Parent input reading `from` gives ([`super::parent_source`]): the transform it
/// reads, or the identity when it reads none, as evaluation takes it.
pub(super) fn space_from(graph: &Graph, from: SocketRef) -> Affine {
    match read(graph, Asked::Output(from)) {
        Some(Value::Transform(space)) => space,
        _ => Affine::IDENTITY,
    }
}

/// The value of `asked` in `graph`: the graph's to decide, else evaluated when it is measured on
/// a geometry. A node group's graph read alone, without a use, does not know what enters it:
/// what it measures is nothing.
fn read(graph: &Graph, asked: Asked) -> Option<Value> {
    let memo = RefCell::new(Memo::new());
    let value = nested(|| {
        let scope = Scope::top(graph, &memo);
        match asked {
            Asked::Input(input) => input_in(&scope, input),
            Asked::Output(output) => output_in(&scope, output),
        }
    });
    if !memo.borrow().measured {
        return value;
    }
    let is_group = |node: &crate::Node| matches!(node.kind(), KindRef::GroupInput(_));
    if graph.nodes().any(is_group) {
        return None;
    }
    graph.reader().read(graph, asked)
}

/// How many reads may lie inside one another: an object placed by the world transform of an
/// object placed so in turn, and so on. Past it a read gives nothing, so that a loop escaping
/// the links' statuses would end there instead of running out of stack.
const MAX_NESTED: u32 = 32;

std::thread_local! {
    /// How many reads lie under way on this thread.
    #[allow(
        clippy::missing_const_for_thread_local,
        reason = "the initializer is const: clippy misreads the macro's expansion on Android"
    )]
    static NESTED: Cell<u32> = const { Cell::new(0) };
}

/// Runs `read` inside the reads under way on this thread, or gives nothing past
/// [`MAX_NESTED`].
fn nested<T>(read: impl FnOnce() -> Option<T>) -> Option<T> {
    /// Leaves the read, unwinding or not.
    struct Leave;
    impl Drop for Leave {
        fn drop(&mut self) {
            NESTED.with(|nested| nested.set(nested.get().saturating_sub(1)));
        }
    }
    let depth = NESTED.with(Cell::get);
    if depth >= MAX_NESTED {
        return None;
    }
    NESTED.with(|nested| nested.set(depth + 1));
    let _leave = Leave;
    read()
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
/// `None` for any other, and once the read spent its budget. Worked out once in a read.
fn output_in(scope: &Scope<'_>, output: SocketRef) -> Option<Value> {
    {
        let mut memo = scope.memo.borrow_mut();
        if let Some(at) = memo.find(scope.id, output) {
            return memo.gave(at);
        }
        if memo.spent >= BUDGET {
            return None;
        }
        memo.spent += 1;
    }
    let value = work_out(scope, output);
    scope
        .memo
        .borrow_mut()
        .keep(scope.id, output, value.as_ref());
    value
}

/// What output `output` gives in `scope` ([`output_in`]), worked out.
fn work_out(scope: &Scope<'_>, output: SocketRef) -> Option<Value> {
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
    if crate::kinds::computes(kind) {
        let read = |index: usize| input_in(scope, SocketRef::new(output.node, index));
        return crate::kinds::computed(kind, output.index, read);
    }
    if kind.id == object_info::KIND.id {
        return object_info_in(scope, output);
    }
    if kind.id == geometry_info::KIND.id {
        scope.memo.borrow_mut().measured = true;
        return None;
    }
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

/// What output `output` of Object Info gives in `scope`, as evaluation gives it: the transform
/// of the object it refers to, in the space it asks for, or a part of it: one held refers to
/// an object of its graph, so to nothing inside a group; one a link brings, to an object of
/// the document's graph. `None` for its geometry and layer.
fn object_info_in(scope: &Scope<'_>, output: SocketRef) -> Option<Value> {
    let input = SocketRef::new(output.node, object_info::OBJECT.index());
    let top = scope.top_graph();
    let object = if valid_source(scope.graph, input).is_some() {
        match input_in(scope, input) {
            Some(Value::Object(Some(object))) => Some(object),
            _ => None,
        }
        .filter(|&object| placement(top, object).is_some())
    } else {
        scope.graph.reference(input)
    };
    let space = input_in(
        scope,
        SocketRef::new(output.node, object_info::SPACE.index()),
    )
    .as_ref()
    .and_then(ObjectSpace::from_value)
    .unwrap_or_default();
    let transform = match (object, space) {
        (None, _) => Affine::IDENTITY,
        (Some(object), ObjectSpace::World) => world(top, object),
        (Some(object), ObjectSpace::Local) => {
            parent_inverse(top, object) * local(top, object)?.to_affine()
        }
    };
    object_info::transformed(transform, output.index)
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
    let id = {
        let mut memo = scope.memo.borrow_mut();
        memo.scopes += 1;
        memo.scopes - 1
    };
    let inner = Scope {
        memo: scope.memo,
        id,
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

    use core::cell::RefCell;

    use super::{BUDGET, Memo, Scope, input_in, input_value};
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
    fn reads_lie_inside_one_another_as_far_as_they_may() {
        fn depth() -> u32 {
            super::nested(|| Some(depth() + 1)).unwrap_or(0)
        }
        assert_eq!(depth(), super::MAX_NESTED);
        // Each read left, the next starts from the top again.
        assert_eq!(depth(), super::MAX_NESTED);
    }

    #[test]
    fn a_read_past_its_budget_gives_nothing() {
        let mut graph = Graph::new();
        let value = number(&mut graph, 3.0);
        let reader = number(&mut graph, 0.0);
        let input = SocketRef::new(reader, float::VALUE.index());
        graph
            .link(SocketRef::new(value, float::VALUE.index()), input)
            .unwrap();
        assert_eq!(input_value(&graph, input), Some(Value::Float(3.0)));
        let spent = RefCell::new(Memo::new());
        spent.borrow_mut().spent = BUDGET;
        assert_eq!(input_in(&Scope::top(&graph, &spent), input), None);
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
