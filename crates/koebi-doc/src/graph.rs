//! The graph: nodes, the links between their sockets, and node groups.
//!
//! Links are never refused for their types or for a cycle: an invalid link stays, with the
//! reason [`Graph::statuses`] gives, and evaluation uses the input's own value instead. Only
//! the structure is checked when linking: both nodes and sockets must exist. A single input
//! takes one link (a new one replaces it); a multi-input takes an ordered list.

use core::marker::PhantomData;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use koebi_geom::{Affine, Path, Point};

use crate::eval::reader::Reader;
use crate::kind::{In, Kind, NodeKind, Out};
use crate::value::{
    BlendMode, Conversion, Quantity, Socket, SocketType, SocketValue, Stored, Value,
};

mod groups;
mod references;

pub use groups::InterfaceChange;

/// A node's id: 64 bits, never reused within a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u64);

/// A link's id, never reused within a document. Ids grow, so they order links by creation.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LinkId(pub u64);

/// A node group's id, never reused within a document.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(pub u64);

/// A socket of a node: the node, and the socket's index among its inputs or outputs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct SocketRef {
    /// The node.
    pub node: NodeId,
    /// The socket's index.
    pub index: usize,
}

impl SocketRef {
    /// Socket `index` of `node`.
    pub const fn new(node: NodeId, index: usize) -> Self {
        Self { node, index }
    }
}

/// A link from an output to an input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Link {
    /// Its id.
    pub id: LinkId,
    /// The output it leaves.
    pub from: SocketRef,
    /// The input it enters.
    pub to: SocketRef,
}

/// A socket of a node group's interface.
#[derive(Clone, Debug, PartialEq)]
pub struct GroupSocket {
    /// Its name.
    pub name: String,
    /// Its type.
    pub ty: SocketType,
    /// What its number means.
    pub quantity: Quantity,
}

/// The sockets of a node group, as its users see them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Interface {
    /// Its inputs.
    pub inputs: Vec<GroupSocket>,
    /// Its outputs.
    pub outputs: Vec<GroupSocket>,
}

/// A node of a kind this version does not know (from a newer one): kept with its sockets and
/// data, and saved back unchanged.
#[derive(Clone, Debug, PartialEq)]
pub struct Opaque {
    /// The kind's id.
    pub id: String,
    /// Its inputs.
    pub inputs: Vec<OpaqueSocket>,
    /// Its outputs.
    pub outputs: Vec<OpaqueSocket>,
    /// Its data, as the file held it.
    pub data: Vec<u8>,
}

/// A socket of a node of an unknown kind.
#[derive(Clone, Debug, PartialEq)]
pub struct OpaqueSocket {
    /// Its name, which links refer to.
    pub name: String,
    /// Its type: [`SocketType::Any`] when this version does not know the type.
    pub ty: SocketType,
    /// The type's id as the file held it, written back unchanged.
    pub type_id: String,
}

/// What a node is an instance of.
#[derive(Clone, Debug, PartialEq)]
pub enum KindRef {
    /// A kind of the application.
    Static(&'static NodeKind),
    /// A use of a node group, with a copy of its interface.
    Group {
        /// The group.
        group: GroupId,
        /// Its interface.
        interface: Arc<Interface>,
    },
    /// Inside a group: the group's inputs, as outputs.
    GroupInput(Arc<Interface>),
    /// Inside a group: the group's outputs, as inputs.
    GroupOutput(Arc<Interface>),
    /// A kind this version does not know.
    Opaque(Arc<Opaque>),
}

impl KindRef {
    /// The type of input `index`, and whether it takes several links.
    pub fn input(&self, index: usize) -> Option<(SocketType, bool)> {
        match self {
            Self::Static(kind) => kind.inputs.get(index).map(|i| (i.ty, i.multi)),
            Self::Group { interface, .. } => interface.inputs.get(index).map(|s| (s.ty, false)),
            Self::GroupOutput(interface) => interface.outputs.get(index).map(|s| (s.ty, false)),
            Self::GroupInput(_) => None,
            Self::Opaque(opaque) => opaque.inputs.get(index).map(|socket| (socket.ty, false)),
        }
    }

    /// The type of output `index`.
    pub fn output(&self, index: usize) -> Option<SocketType> {
        match self {
            Self::Static(kind) => kind.output_type(index),
            Self::Group { interface, .. } => interface.outputs.get(index).map(|s| s.ty),
            Self::GroupInput(interface) => interface.inputs.get(index).map(|s| s.ty),
            Self::GroupOutput(_) => None,
            Self::Opaque(opaque) => opaque.outputs.get(index).map(|socket| socket.ty),
        }
    }

    /// The output a live preview of its nodes shows (ADR 0037): the first of a layer, a
    /// geometry, a paint or a coverage. `None` for a kind without one, and for a kind this
    /// version does not know, which it does not evaluate.
    pub fn preview_output(&self) -> Option<usize> {
        if matches!(self, Self::Opaque(_)) {
            return None;
        }
        (0..self.output_count()).find(|&index| {
            let pictured = [
                SocketType::Layer,
                SocketType::Geometry,
                SocketType::Paint,
                SocketType::Coverage,
            ];
            self.output(index).is_some_and(|ty| pictured.contains(&ty))
        })
    }

    /// Whether its nodes can be muted: an application's kind that gives something of its own
    /// from what goes through it ([`NodeKind::can_mute`]), or a use of a node group. Not a
    /// group's inputs and outputs, which are its interface, nor a kind this version does not
    /// know, whose record keeps what it says.
    pub fn can_mute(&self) -> bool {
        match self {
            Self::Static(kind) => kind.can_mute(),
            Self::Group { .. } => true,
            Self::GroupInput(_) | Self::GroupOutput(_) | Self::Opaque(_) => false,
        }
    }

    /// The input whose value output `output` gives while the node is muted: the one its kind
    /// names, or the first of its type ([`NodeKind::muted_input`]). None for a pass-through output, which carries its own
    /// input muted or not, and for an output no input matches, which then gives nothing.
    pub fn muted_input(&self, output: usize) -> Option<usize> {
        match self {
            Self::Static(kind) => kind.muted_input(output),
            Self::Group { interface, .. } => {
                let ty = interface.outputs.get(output)?.ty;
                interface.inputs.iter().position(|input| input.ty == ty)
            }
            Self::GroupInput(_) | Self::GroupOutput(_) | Self::Opaque(_) => None,
        }
    }

    /// Whether output `output` reads input `input` ([`NodeKind::reads`]): every output of a
    /// kind that is not the application's reads every input.
    pub fn reads(&self, output: usize, input: usize) -> bool {
        match self {
            Self::Static(kind) => kind.reads(output, input),
            Self::Group { .. } | Self::GroupInput(_) | Self::GroupOutput(_) | Self::Opaque(_) => {
                true
            }
        }
    }

    /// The number of outputs, pass-through ones included.
    pub fn output_count(&self) -> usize {
        match self {
            Self::Static(kind) => kind.output_count(),
            Self::Group { interface, .. } => interface.outputs.len(),
            Self::GroupInput(interface) => interface.inputs.len(),
            Self::GroupOutput(_) => 0,
            Self::Opaque(opaque) => opaque.outputs.len(),
        }
    }

    /// The number of inputs.
    pub fn input_count(&self) -> usize {
        match self {
            Self::Static(kind) => kind.inputs.len(),
            Self::Group { interface, .. } => interface.inputs.len(),
            Self::GroupOutput(interface) => interface.outputs.len(),
            Self::GroupInput(_) => 0,
            Self::Opaque(opaque) => opaque.inputs.len(),
        }
    }

    /// The kind's stable id.
    pub fn id(&self) -> &str {
        match self {
            Self::Static(kind) => kind.id,
            Self::Group { .. } => "koebi.group",
            Self::GroupInput(_) => "koebi.group.input",
            Self::GroupOutput(_) => "koebi.group.output",
            Self::Opaque(opaque) => &opaque.id,
        }
    }
}

/// A Merge's entry: how one of its layers composites.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MergeEntry {
    /// The blend mode.
    pub blend: BlendMode,
    /// The opacity, from 0 to 1.
    pub opacity: f64,
    /// Whether it shows.
    pub visible: bool,
}

impl Default for MergeEntry {
    fn default() -> Self {
        Self {
            blend: BlendMode::Normal,
            opacity: 1.0,
            visible: true,
        }
    }
}

/// A node's settings: structured data that is not linkable.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Settings {
    /// None.
    #[default]
    None,
    /// Path data: the path.
    Path(Arc<Path>),
    /// A stroke: its dashes, repeats and marks.
    Stroke(Arc<crate::marks::StrokeSettings>),
    /// An instanced fill: what it stamps and draws.
    Instanced(Arc<crate::instanced::InstancedSettings>),
    /// A Merge: each entry's compositing, by link.
    Merge(BTreeMap<LinkId, MergeEntry>),
    /// An object: the inverse of its parent's world transform when it was parented, and the
    /// parts of its placement locked.
    Object {
        /// `world = space × parent_inverse × local`.
        parent_inverse: Affine,
        /// What transforms leave as it is.
        locks: crate::transforms::Locks,
    },
    /// A Swatch node: the swatch it follows, if any, and the color it gives, the swatch's
    /// ([`crate::ops::set_swatch_color`] keeps them alike) or the last it had.
    Swatch {
        /// The swatch.
        swatch: Option<crate::swatch::SwatchId>,
        /// Its color, linear and straight.
        color: koebi_core::LinearRgba,
    },
}

/// A node.
#[derive(Clone, Debug)]
pub struct Node {
    id: NodeId,
    kind: KindRef,
    inputs: Vec<Value>,
    /// Advanced whenever something its outputs depend on changes: its inputs' values, its
    /// settings, the links into it. Evaluation caches by it.
    revision: u64,
    /// Its name.
    pub name: String,
    /// Its settings.
    pub settings: Settings,
    /// Its place in the Node Graph editor, `None` while no one placed it: the editor lays it
    /// out automatically then, beside what it feeds.
    pub position: Option<Point>,
    /// Whether it is muted: its outputs give what an input of their type takes, or nothing
    /// ([`KindRef::muted_input`]).
    muted: bool,
    /// Whether the Node Graph editor hides its unused sockets, those no link uses and no field
    /// shows, which it shows otherwise unless its switch hides every node's (ADR 0040).
    pub is_hiding_unused: bool,
    /// Whether the Node Graph editor shows a live preview of what it gives, above its rows
    /// (ADR 0037): its first output of a layer, a geometry, a paint or a coverage
    /// ([`KindRef::preview_output`]). Evaluation never reads it.
    pub is_showing_preview: bool,
}

/// Nodes are equal when they hold the same: their revisions only count changes.
impl PartialEq for Node {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id
            && self.kind == other.kind
            && self.inputs == other.inputs
            && self.name == other.name
            && self.settings == other.settings
            && self.position == other.position
            && self.muted == other.muted
            && self.is_hiding_unused == other.is_hiding_unused
            && self.is_showing_preview == other.is_showing_preview
    }
}

impl Node {
    /// Its revision: it changes whenever what its outputs depend on does.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Its id.
    pub const fn id(&self) -> NodeId {
        self.id
    }

    /// Its kind.
    pub const fn kind(&self) -> &KindRef {
        &self.kind
    }

    /// The value input `index` holds (used while nothing valid is linked to it).
    pub fn input(&self, index: usize) -> Option<&Value> {
        self.inputs.get(index)
    }

    /// Whether it is muted: its declared outputs give what an input of their type takes, or
    /// nothing ([`KindRef::muted_input`]). Its pass-through outputs still carry their inputs.
    pub const fn is_muted(&self) -> bool {
        self.muted
    }

    /// The node, input `index` holding `value`: a copy being made, in no graph yet, which the
    /// graph it enters indexes then. Taking the node whole keeps it from reaching one in a
    /// graph, whose index would miss the change.
    #[must_use]
    pub(crate) fn with_held(mut self, index: usize, value: Value) -> Self {
        if let Some(input) = self.inputs.get_mut(index) {
            *input = value;
        }
        self
    }

    /// The node as one of `kind`: its id, name, settings, place, unused sockets hidden or not and
    /// mute (when `kind` can be muted), and the values of its inputs that `moved` pairs with
    /// inputs of `kind` of the same type; the others as `kind` starts them.
    pub(crate) fn as_kind(
        &self,
        kind: &'static NodeKind,
        moved: impl Iterator<Item = (usize, usize)>,
    ) -> Self {
        let name = self.name.clone();
        let mut node = Graph::made(self.id, KindRef::Static(kind), name, self.revision);
        for (from, to) in moved {
            debug_assert_eq!(
                self.kind.input(from).map(|(socket, _)| socket),
                node.kind.input(to).map(|(socket, _)| socket),
                "inputs moved between kinds have one type",
            );
            if let (Some(value), Some(input)) = (self.inputs.get(from), node.inputs.get_mut(to)) {
                input.clone_from(value);
            }
        }
        node.settings = self.settings.clone();
        node.position = self.position;
        node.muted = self.muted && node.kind.can_mute();
        node.is_hiding_unused = self.is_hiding_unused;
        node.is_showing_preview = self.is_showing_preview;
        node
    }
}

/// A node seen as its kind `K`, to read its inputs by `K`'s typed handles.
#[derive(Clone, Copy, Debug)]
pub struct NodeRef<'a, K> {
    node: &'a Node,
    marker: PhantomData<fn() -> K>,
}

impl<'a, K: Kind> NodeRef<'a, K> {
    /// The node.
    pub const fn node(&self) -> &'a Node {
        self.node
    }

    /// The value `socket` holds.
    ///
    /// ```
    /// use koebi_doc::{Graph, kinds::fill};
    ///
    /// let mut graph = Graph::new();
    /// let id = graph.add_kind(fill::KIND);
    /// let node = graph.typed::<fill::Fill>(id).expect("a fill");
    /// let opacity: f64 = node.get(fill::OPACITY);
    /// assert_eq!(opacity, 1.0);
    /// ```
    ///
    /// Reading a socket as another type does not compile:
    ///
    /// ```compile_fail
    /// use koebi_doc::{Graph, kinds::fill};
    ///
    /// let mut graph = Graph::new();
    /// let id = graph.add_kind(fill::KIND);
    /// let node = graph.typed::<fill::Fill>(id).expect("a fill");
    /// let opacity: koebi_core::LinearRgba = node.get(fill::OPACITY);
    /// ```
    ///
    /// Nor does reading another kind's socket.
    ///
    /// # Panics
    ///
    /// Never: a node seen as kind `K` holds a `T` at the index of every `In<K, T>`, since its
    /// kind's declarations are built from those handles and its inputs are only set by type.
    ///
    /// Reading another kind's socket, as said, does not compile:
    ///
    /// ```compile_fail
    /// use koebi_doc::{Graph, kinds::{fill, stroke}};
    ///
    /// let mut graph = Graph::new();
    /// let id = graph.add_kind(fill::KIND);
    /// let node = graph.typed::<fill::Fill>(id).expect("a fill");
    /// let width = node.get(stroke::WIDTH);
    /// ```
    pub fn get<T: Stored>(&self, socket: In<K, T>) -> T {
        self.node
            .inputs
            .get(socket.index())
            .and_then(T::from_value)
            .expect("a node of kind K holds a T at the index of K's In<K, T>: its declaration is that handle's, and its inputs are only set by type")
    }

    /// The value `socket` holds, for the types an input may hold no value of (geometry, text).
    pub fn value<T: SocketValue>(&self, socket: In<K, T>) -> Option<T> {
        self.node.inputs.get(socket.index()).and_then(T::from_value)
    }
}

/// Why a link is invalid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Invalid {
    /// Its types do not connect, and no conversion exists.
    Types {
        /// The output's type.
        from: SocketType,
        /// The input's type.
        to: SocketType,
    },
    /// It closes a cycle: the newest link of a cycle is the invalid one.
    Cycle,
}

/// Whether a link is valid, and how its value goes through.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkStatus {
    /// It carries its value, converted as said.
    Valid(Conversion),
    /// It is kept, and drawn as invalid; evaluation uses the input's own value instead.
    Invalid(Invalid),
}

/// Why a link could not be made at all.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkError {
    /// No such node.
    NoNode(NodeId),
    /// No such output on the source node.
    NoOutput(SocketRef),
    /// No such input on the target node.
    NoInput(SocketRef),
    /// The node is not of the kind the typed handle belongs to.
    WrongKind(NodeId),
}

/// A link made: its id, and the link it replaced on a single input.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Linked {
    /// The new link.
    pub id: LinkId,
    /// The link it replaced.
    pub replaced: Option<Link>,
}

/// A node removed, with the links it had.
#[derive(Clone, Debug, PartialEq)]
pub struct Removed {
    /// The node.
    pub node: Node,
    /// Its links, in and out.
    pub links: Vec<Link>,
    /// The inputs that referred to it, emptied (ADR 0042).
    pub references: Vec<SocketRef>,
}

/// A node group: a subgraph behind its own sockets, a reusable component.
#[derive(Clone, Debug, PartialEq)]
pub struct NodeGroup {
    /// Its name.
    pub name: String,
    /// Its sockets.
    pub interface: Arc<Interface>,
    /// Its nodes, with a Group input node and a Group output node.
    pub graph: Graph,
}

/// A document's graph.
#[derive(Clone, Debug, Default)]
pub struct Graph {
    nodes: BTreeMap<NodeId, Node>,
    links: BTreeMap<LinkId, Link>,
    /// The links into each input, in order.
    into: BTreeMap<SocketRef, Vec<LinkId>>,
    /// The links out of each output.
    out_of: BTreeMap<SocketRef, Vec<LinkId>>,
    /// The inputs that refer to each node (ADR 0042), from the nodes' values.
    referrers: BTreeMap<NodeId, BTreeSet<SocketRef>>,
    groups: BTreeMap<GroupId, NodeGroup>,
    /// The next id, for nodes, links and groups alike: never reused.
    next: u64,
    /// The last revision given.
    clock: u64,
    /// Advanced when nodes or links are added or removed: what links' statuses depend on.
    structure: u64,
    /// The links' statuses for this structure, once asked for.
    statuses: Statuses,
    /// What evaluates the values the graph does not decide alone, for its static reader.
    reader: Reader,
}

/// The links' statuses ([`Graph::statuses`]), worked out when first asked for after a change of
/// the graph's structure, and shared until the next.
#[derive(Clone, Default)]
struct Statuses(OnceLock<Arc<BTreeMap<LinkId, LinkStatus>>>);

/// Shown alike whether worked out or not: equal graphs show alike.
impl core::fmt::Debug for Statuses {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Statuses").finish_non_exhaustive()
    }
}

/// Graphs are equal when their nodes, links and groups are: the next id, which never goes
/// back, is not part of what they hold.
impl PartialEq for Graph {
    fn eq(&self, other: &Self) -> bool {
        self.nodes == other.nodes
            && self.links == other.links
            && self.into == other.into
            && self.groups == other.groups
    }
}

impl Graph {
    /// An empty graph.
    pub fn new() -> Self {
        Self::default()
    }

    fn fresh(&mut self) -> u64 {
        self.next += 1;
        self.next
    }

    /// What evaluates the values its static reader finds measured on a geometry
    /// ([`crate::transforms::input_value`]).
    pub(crate) const fn reader(&self) -> &Reader {
        &self.reader
    }

    /// The revision of the graph's structure: it changes when a node or a link is added or
    /// removed, which is what links' statuses depend on.
    pub const fn structure(&self) -> u64 {
        self.structure
    }

    /// Advances the structure's revision: nodes or links came or went, and the links' statuses
    /// are worked out again when next asked for.
    fn restructured(&mut self) {
        self.structure += 1;
        self.statuses = Statuses::default();
    }

    /// The last revision given to a node: it changes whenever anything a node's outputs depend
    /// on does.
    pub const fn clock(&self) -> u64 {
        self.clock
    }

    /// Mutes node `id` or not, when its kind can be muted ([`KindRef::can_mute`]); returns
    /// whether it was. None when there is no such node, or its kind cannot be muted.
    pub(crate) fn set_muted(&mut self, id: NodeId, muted: bool) -> Option<bool> {
        let node = self
            .nodes
            .get_mut(&id)
            .filter(|node| node.kind.can_mute())?;
        let was = core::mem::replace(&mut node.muted, muted);
        if was != muted {
            self.touch(id);
        }
        Some(was)
    }

    /// Advances node `id`'s revision: what its outputs depend on changed.
    pub(crate) fn touch(&mut self, id: NodeId) {
        self.clock += 1;
        if let Some(node) = self.nodes.get_mut(&id) {
            node.revision = self.clock;
        }
    }

    /// Adds a node of `kind` named `name`, its inputs at their initial values.
    pub fn add(&mut self, kind: KindRef, name: impl Into<String>) -> NodeId {
        let id = NodeId(self.fresh());
        self.clock += 1;
        self.restructured();
        let node = Self::made(id, kind, name.into(), self.clock);
        self.nodes.insert(id, node);
        id
    }

    /// Puts back a node of `kind` named `name` with its own `id`, as a file holds it: its
    /// inputs at their initial values, its settings the kind's, until the file sets them.
    /// False when the id is taken.
    pub(crate) fn restore(&mut self, id: NodeId, kind: KindRef, name: String) -> bool {
        let node = Self::made(id, kind, name, self.clock);
        self.insert_node(node)
    }

    /// The next id given, at least `next`: ids a file saw used are never given again.
    pub(crate) fn reserve(&mut self, next: u64) {
        self.next = self.next.max(next);
    }

    /// The last id given, for nodes, links, groups and collections alike.
    pub(crate) const fn last_id(&self) -> u64 {
        self.next
    }

    /// A node of `kind` with id `id`, its inputs at their initial values.
    fn made(id: NodeId, kind: KindRef, name: String, revision: u64) -> Node {
        let (inputs, settings) = match &kind {
            KindRef::Static(definition) => (
                definition
                    .inputs
                    .iter()
                    .map(|i| i.initial.value())
                    .collect(),
                settings_of(definition),
            ),
            other => (
                (0..other.input_count())
                    .map(|index| other.input(index).map_or(Value::None, |(ty, _)| zero(ty)))
                    .collect(),
                Settings::None,
            ),
        };
        Node {
            id,
            kind,
            inputs,
            revision,
            name,
            settings,
            position: None,
            muted: false,
            is_hiding_unused: false,
            is_showing_preview: false,
        }
    }

    /// Adds a node of the application's `kind`, named after it.
    pub fn add_kind(&mut self, kind: &'static NodeKind) -> NodeId {
        self.add(KindRef::Static(kind), kind.name)
    }

    /// The node `id`.
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    /// The node `id`, to change its name, settings or place.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.nodes.get_mut(&id)
    }

    /// The nodes, by id.
    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    /// How many nodes it holds.
    #[must_use]
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// The node `id` seen as kind `K`, if it is one.
    pub fn typed<K: Kind>(&self, id: NodeId) -> Option<NodeRef<'_, K>> {
        let node = self.nodes.get(&id)?;
        // Kinds are told apart by id: a const's address is not unique.
        matches!(node.kind, KindRef::Static(kind) if kind.id == K::KIND.id).then_some(NodeRef {
            node,
            marker: PhantomData,
        })
    }

    /// Sets `socket` of node `id`, of kind `K`, to `value`. Returns the value it held, or
    /// `None` when the node is not of kind `K`.
    pub fn set<K: Kind, T: SocketValue>(
        &mut self,
        id: NodeId,
        socket: In<K, T>,
        value: T,
    ) -> Option<Value> {
        self.typed::<K>(id)?;
        let node = self.nodes.get_mut(&id)?;
        let old = core::mem::replace(&mut node.inputs[socket.index()], value.into_value());
        self.referred(SocketRef::new(id, socket.index()), &old);
        self.touch(id);
        Some(old)
    }

    /// Sets input `index` of node `id` to `value`, when it is of the input's type (or
    /// [`Value::None`] for data that only links carry). Returns the value it held.
    pub fn set_input(&mut self, id: NodeId, index: usize, value: Value) -> Option<Value> {
        let node = self.nodes.get_mut(&id)?;
        let (ty, _) = node.kind.input(index)?;
        // A value of the input's type, or none for data that only links carry.
        let fits = match value.socket_type() {
            Some(found) => found == ty,
            None => matches!(zero(ty), Value::None),
        };
        let old = fits.then(|| core::mem::replace(&mut node.inputs[index], value))?;
        self.referred(SocketRef::new(id, index), &old);
        self.touch(id);
        Some(old)
    }

    /// Removes node `id` and its links, and empties the references to it (ADR 0042).
    pub fn remove(&mut self, id: NodeId) -> Option<Removed> {
        if !self.nodes.contains_key(&id) {
            return None;
        }
        // What it refers to stops being referred to by it; what refers to it, to nothing.
        self.index_references(id, false);
        let references: Vec<SocketRef> = self.referrers(id).collect();
        for &input in &references {
            if let Some(holder) = self.nodes.get_mut(&input.node)
                && let Some(value) = holder.inputs.get_mut(input.index)
            {
                *value = Value::Object(None);
                self.touch(input.node);
            }
        }
        self.referrers.remove(&id);
        let node = self.nodes.remove(&id)?;
        self.restructured();
        let touching: Vec<LinkId> = self
            .into
            .range(SocketRef::new(id, 0)..=SocketRef::new(id, usize::MAX))
            .chain(
                self.out_of
                    .range(SocketRef::new(id, 0)..=SocketRef::new(id, usize::MAX)),
            )
            .flat_map(|(_, links)| links.iter().copied())
            .collect();
        let links = touching
            .into_iter()
            .filter_map(|link| self.unlink(link))
            .collect();
        Some(Removed {
            node,
            links,
            references,
        })
    }

    /// Links output `from` to input `to`: appended to a multi-input, replacing the link of a
    /// single one. Types and cycles do not refuse a link (see [`Self::statuses`]).
    ///
    /// # Errors
    ///
    /// When a node or a socket does not exist.
    pub fn link(&mut self, from: SocketRef, to: SocketRef) -> Result<Linked, LinkError> {
        let position = self.into.get(&to).map_or(0, Vec::len);
        self.link_at(from, to, position)
    }

    /// Links `from`, an output of a node of kind `A`, to `to`, an input of a node of kind `B`,
    /// of the same type `T`: a link that cannot be invalid for its types, checked at compile
    /// time. What the operations wire clusters with.
    ///
    /// # Errors
    ///
    /// When a node does not exist or is not of its handle's kind.
    pub fn connect<A: Kind, B: Kind, T: Socket>(
        &mut self,
        (source, from): (NodeId, Out<A, T>),
        (target, to): (NodeId, In<B, T>),
    ) -> Result<Linked, LinkError> {
        self.typed::<A>(source)
            .ok_or(LinkError::WrongKind(source))?;
        self.typed::<B>(target)
            .ok_or(LinkError::WrongKind(target))?;
        self.link(
            SocketRef::new(source, from.index()),
            SocketRef::new(target, to.index()),
        )
    }

    /// [`Self::link`], at `position` among a multi-input's links.
    ///
    /// # Errors
    ///
    /// When a node or a socket does not exist.
    pub fn link_at(
        &mut self,
        from: SocketRef,
        to: SocketRef,
        position: usize,
    ) -> Result<Linked, LinkError> {
        let source = self
            .nodes
            .get(&from.node)
            .ok_or(LinkError::NoNode(from.node))?;
        source
            .kind
            .output(from.index)
            .ok_or(LinkError::NoOutput(from))?;
        let target = self.nodes.get(&to.node).ok_or(LinkError::NoNode(to.node))?;
        let (_, multi) = target.kind.input(to.index).ok_or(LinkError::NoInput(to))?;
        let replaced = if multi {
            None
        } else {
            self.into
                .get(&to)
                .and_then(|links| links.first().copied())
                .and_then(|old| self.unlink(old))
        };
        let id = LinkId(self.fresh());
        self.links.insert(id, Link { id, from, to });
        let list = self.into.entry(to).or_default();
        list.insert(position.min(list.len()), id);
        self.out_of.entry(from).or_default().push(id);
        self.touch(to.node);
        self.restructured();
        Ok(Linked { id, replaced })
    }

    /// Removes link `id`.
    pub fn unlink(&mut self, id: LinkId) -> Option<Link> {
        let link = self.links.remove(&id)?;
        if let Some(list) = self.into.get_mut(&link.to) {
            list.retain(|other| *other != id);
            if list.is_empty() {
                self.into.remove(&link.to);
            }
        }
        if let Some(list) = self.out_of.get_mut(&link.from) {
            list.retain(|other| *other != id);
            if list.is_empty() {
                self.out_of.remove(&link.from);
            }
        }
        if let Some(node) = self.nodes.get_mut(&link.to.node)
            && let Settings::Merge(entries) = &mut node.settings
        {
            entries.remove(&id);
        }
        self.touch(link.to.node);
        self.restructured();
        Some(link)
    }

    /// The link `id`.
    pub fn link_of(&self, id: LinkId) -> Option<&Link> {
        self.links.get(&id)
    }

    /// The links, by id.
    pub fn links(&self) -> impl Iterator<Item = &Link> {
        self.links.values()
    }

    /// The links into input `to`, in order.
    pub fn links_into(&self, to: SocketRef) -> &[LinkId] {
        self.into.get(&to).map_or(&[], Vec::as_slice)
    }

    /// The status of every link: valid (and how it converts) or invalid (and why). Links are
    /// taken in the order they were made, so that of the links closing a cycle, the newest is
    /// the invalid one.
    ///
    /// Worked out when first asked for after a node or a link came or went, then kept: asking
    /// again costs nothing and allocates nothing.
    pub fn statuses(&self) -> &BTreeMap<LinkId, LinkStatus> {
        self.shared_statuses()
    }

    /// [`Self::statuses`], shared: what an evaluation keeps to compare with the next.
    pub(crate) fn shared_statuses(&self) -> &Arc<BTreeMap<LinkId, LinkStatus>> {
        self.statuses
            .0
            .get_or_init(|| Arc::new(self.work_out_statuses()))
    }

    /// The links' statuses, worked out from the links ([`Self::statuses`]) and from the edges no
    /// link shows ([`Self::unlinked_edges`]). A cycle runs through what outputs read
    /// ([`KindRef::reads`]): an object's world transform reads its placement alone, so it may
    /// drive a node of its own geometry.
    fn work_out_statuses(&self) -> BTreeMap<LinkId, LinkStatus> {
        // The Parent inputs whose link proved invalid: their object lies in its holder's space
        // after all, so the statuses are worked out again with that edge. Mostly none.
        //
        // An edge added stays, so that this ends: should a link become valid again once another
        // one, invalid with it, is kept out by such an edge, its object keeps the edge as well.
        // A link closing a cycle through that edge alone is then invalid, though nothing loops:
        // one refused too many, where several cycles run through one another, never one let in.
        let mut orphans = BTreeSet::new();
        loop {
            let statuses = self.statuses_beside(self.unlinked_edges(|input| {
                !self.links_into(input).is_empty() && !orphans.contains(&input)
            }));
            let known = orphans.len();
            orphans.extend(
                (statuses.iter())
                    .filter(|(_, status)| matches!(status, LinkStatus::Invalid(_)))
                    .filter_map(|(id, _)| self.link_of(*id))
                    .map(|link| link.to)
                    .filter(|&to| self.is_parent_input(to)),
            );
            if orphans.len() == known {
                return statuses;
            }
        }
    }

    /// The links' statuses, the edges of `downstream` coming before every link: of a cycle
    /// through one, a link is the invalid one. `downstream` holds the inputs each output enters.
    fn statuses_beside(
        &self,
        mut downstream: BTreeMap<(NodeId, usize), Vec<SocketRef>>,
    ) -> BTreeMap<LinkId, LinkStatus> {
        let mut statuses = BTreeMap::new();
        for link in self.links.values() {
            let status = self.typed_status(link).unwrap_or_else(|| {
                let from = (link.from.node, link.from.index);
                if self.reaches(&downstream, link.to, from) {
                    LinkStatus::Invalid(Invalid::Cycle)
                } else {
                    downstream.entry(from).or_default().push(link.to);
                    LinkStatus::Valid(self.conversion(link).unwrap_or(Conversion::Same))
                }
            });
            statuses.insert(link.id, status);
        }
        statuses
    }

    /// Whether what enters input `from` reaches output `target`: through the outputs that read
    /// it, then the inputs their links in `downstream` enter, and so on.
    fn reaches(
        &self,
        downstream: &BTreeMap<(NodeId, usize), Vec<SocketRef>>,
        from: SocketRef,
        target: (NodeId, usize),
    ) -> bool {
        let mut inputs = vec![from];
        let mut seen = BTreeSet::new();
        while let Some(input) = inputs.pop() {
            let Some(node) = self.nodes.get(&input.node) else {
                continue;
            };
            for output in 0..node.kind.output_count() {
                if !self.reads(node, output, input.index) {
                    continue;
                }
                let at = (input.node, output);
                if at == target {
                    return true;
                }
                if seen.insert(at)
                    && let Some(next) = downstream.get(&at)
                {
                    inputs.extend(next.iter().copied());
                }
            }
        }
        false
    }

    /// The outputs what enters input `input` reaches along valid links: those of its node that
    /// read it, then those of the nodes their links enter that read those inputs, and so on. A
    /// link from one of them into `input` would close a cycle ([`Self::statuses`]); a link from
    /// any other output would not.
    pub fn reached_from(&self, input: SocketRef) -> BTreeSet<(NodeId, usize)> {
        let statuses = self.statuses();
        let is_valid = |id: &LinkId| matches!(statuses.get(id), Some(LinkStatus::Valid(_)));
        let mut downstream =
            self.unlinked_edges(|input| self.links_into(input).iter().any(is_valid));
        for link in self.links.values() {
            if is_valid(&link.id) {
                (downstream
                    .entry((link.from.node, link.from.index))
                    .or_default())
                .push(link.to);
            }
        }
        let mut inputs = vec![input];
        let mut reached = BTreeSet::new();
        while let Some(input) = inputs.pop() {
            let Some(node) = self.nodes.get(&input.node) else {
                continue;
            };
            for output in 0..node.kind.output_count() {
                let at = (input.node, output);
                if self.reads(node, output, input.index)
                    && reached.insert(at)
                    && let Some(next) = downstream.get(&at)
                {
                    inputs.extend(next.iter().copied());
                }
            }
        }
        reached
    }

    /// The status of link `id` (see [`Self::statuses`]).
    pub fn status(&self, id: LinkId) -> Option<LinkStatus> {
        self.statuses().get(&id).copied()
    }

    /// The conversion of a link, `None` when its types do not connect.
    fn conversion(&self, link: &Link) -> Option<Conversion> {
        let from = self
            .nodes
            .get(&link.from.node)?
            .kind
            .output(link.from.index)?;
        let (to, _) = self.nodes.get(&link.to.node)?.kind.input(link.to.index)?;
        from.conversion(to)
    }

    /// `Some(invalid)` when a link's types do not connect; `None` when they do, and the cycle
    /// is left to check.
    fn typed_status(&self, link: &Link) -> Option<LinkStatus> {
        let from = self
            .nodes
            .get(&link.from.node)?
            .kind
            .output(link.from.index)?;
        let (to, _) = self.nodes.get(&link.to.node)?.kind.input(link.to.index)?;
        from.conversion(to)
            .is_none()
            .then_some(LinkStatus::Invalid(Invalid::Types { from, to }))
    }

    /// A node of `kind` named `name`, with a fresh id, not yet in the graph: what an
    /// [`crate::Edit::AddNode`] adds.
    ///
    /// # Panics
    ///
    /// Never: the node is made, then taken out at once.
    pub fn new_node(&mut self, kind: KindRef, name: impl Into<String>) -> Node {
        let id = self.add(kind, name);
        self.nodes.remove(&id).expect("just added")
    }

    /// A copy of `node` with a fresh id, not yet in the graph: same kind, values, settings, mute
    /// and unused sockets hidden or not, unlinked and unplaced, so that the Node Graph lays it
    /// out beside what it feeds rather than on top of its original.
    pub(crate) fn copy_node(&mut self, node: &Node) -> Node {
        let mut copy = node.clone();
        copy.id = NodeId(self.fresh());
        copy.position = None;
        // Its links' entries stay with them.
        if let Settings::Merge(entries) = &mut copy.settings {
            entries.clear();
        }
        copy
    }

    /// A fresh link id, for an [`crate::Edit::Link`].
    pub fn new_link_id(&mut self) -> LinkId {
        LinkId(self.fresh())
    }

    /// A fresh id for something outside the graph, such as a collection.
    pub(crate) fn new_id(&mut self) -> u64 {
        self.fresh()
    }

    /// Puts `node` in, with its own id. False when the id is taken.
    pub(crate) fn insert_node(&mut self, node: Node) -> bool {
        if self.nodes.contains_key(&node.id) {
            return false;
        }
        self.next = self.next.max(node.id.0);
        let id = node.id;
        self.nodes.insert(id, node);
        self.index_references(id, true);
        self.touch(id);
        self.restructured();
        true
    }

    /// Puts `link` in with its own id, at `position` in its input's list. False when its id
    /// is taken, a node or socket is missing, or a single input already has a link.
    pub(crate) fn insert_link(&mut self, link: Link, position: usize) -> bool {
        let fits = !self.links.contains_key(&link.id)
            && self
                .nodes
                .get(&link.from.node)
                .and_then(|node| node.kind.output(link.from.index))
                .is_some()
            && self
                .nodes
                .get(&link.to.node)
                .and_then(|node| node.kind.input(link.to.index))
                .is_some_and(|(_, multi)| multi || !self.into.contains_key(&link.to));
        if fits {
            self.next = self.next.max(link.id.0);
            self.links.insert(link.id, link);
            let list = self.into.entry(link.to).or_default();
            list.insert(position.min(list.len()), link.id);
            self.out_of.entry(link.from).or_default().push(link.id);
            self.touch(link.to.node);
            self.restructured();
        }
        fits
    }

    /// Where link `id` sits in its input's list.
    pub fn position_of(&self, id: LinkId) -> Option<usize> {
        let link = self.links.get(&id)?;
        self.into
            .get(&link.to)?
            .iter()
            .position(|other| *other == id)
    }

    /// The links into or out of node `id`.
    pub fn links_of(&self, id: NodeId) -> impl Iterator<Item = &Link> {
        let range = SocketRef::new(id, 0)..=SocketRef::new(id, usize::MAX);
        self.into
            .range(range.clone())
            .chain(self.out_of.range(range))
            .flat_map(|(_, links)| links.iter())
            .filter_map(|link| self.links.get(link))
    }

    /// The links leaving output `from`.
    pub fn links_from(&self, from: SocketRef) -> impl Iterator<Item = &Link> {
        self.out_of
            .get(&from)
            .into_iter()
            .flatten()
            .filter_map(|id| self.links.get(id))
    }

    /// The Merge entry of link `id`, when it enters a Merge that has one.
    pub fn merge_entry(&self, id: LinkId) -> Option<MergeEntry> {
        let link = self.links.get(&id)?;
        match &self.nodes.get(&link.to.node)?.settings {
            Settings::Merge(entries) => entries.get(&id).copied(),
            _ => None,
        }
    }
}

/// The settings a node of `kind` starts with.
fn settings_of(kind: &NodeKind) -> Settings {
    use crate::kinds;
    let is = |other: &NodeKind| kind.id == other.id;
    if is(kinds::path_data::KIND) {
        Settings::Path(Arc::new(Path::default()))
    } else if is(kinds::stroke::KIND) {
        Settings::Stroke(Arc::default())
    } else if is(kinds::instanced_fill::KIND) {
        Settings::Instanced(Arc::default())
    } else if is(kinds::merge::KIND) {
        Settings::Merge(BTreeMap::new())
    } else if is(kinds::swatch::KIND) {
        Settings::Swatch {
            swatch: None,
            color: koebi_core::LinearRgba::new(1.0, 1.0, 1.0, 1.0),
        }
    } else if is(kinds::path_object::KIND)
        || is(kinds::group_object::KIND)
        || is(kinds::instance_object::KIND)
    {
        Settings::Object {
            parent_inverse: Affine::IDENTITY,
            locks: crate::transforms::Locks::default(),
        }
    } else {
        Settings::None
    }
}

/// The value an input of type `ty` holds when nothing says otherwise.
fn zero(ty: SocketType) -> Value {
    use koebi_core::LinearRgba;
    use koebi_geom::Vector;
    match ty {
        SocketType::Bool => Value::Bool(false),
        SocketType::Int => Value::Int(0),
        SocketType::Float => Value::Float(0.0),
        SocketType::Vector => Value::Vector(Vector::ZERO),
        SocketType::Color => Value::Color(LinearRgba::new(0.0, 0.0, 0.0, 1.0)),
        SocketType::Transform => Value::Transform(Affine::IDENTITY),
        SocketType::Enum(kind) => Value::Enum(kind, 0),
        SocketType::Object => Value::Object(None),
        SocketType::Geometry
        | SocketType::Paint
        | SocketType::Layer
        | SocketType::Coverage
        | SocketType::Text
        | SocketType::Any => Value::None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::{
        color, document, fill, float, merge, page, path_object, preview, stroke, transform_geometry,
    };
    use crate::value::{EnumKind, SocketType};
    use koebi_core::LinearRgba;

    fn socket(node: NodeId, index: usize) -> SocketRef {
        SocketRef::new(node, index)
    }

    #[test]
    fn links_convert_or_stay_invalid() {
        let mut graph = Graph::new();
        let (number, paint) = (graph.add_kind(float::KIND), graph.add_kind(fill::KIND));
        // A number feeds a color as a gray, and an opacity as itself.
        let gray = graph.link(socket(number, 0), socket(paint, fill::COLOR.index()));
        let same = graph.link(socket(number, 0), socket(paint, fill::OPACITY.index()));
        let statuses = graph.statuses();
        assert_eq!(
            statuses[&gray.unwrap().id],
            LinkStatus::Valid(Conversion::Gray)
        );
        assert_eq!(
            statuses[&same.unwrap().id],
            LinkStatus::Valid(Conversion::Same)
        );
        // A paint does not feed a fill rule: kept, invalid, with why.
        let wrong = graph
            .link(
                socket(paint, fill::PAINT.index()),
                socket(paint, fill::RULE.index()),
            )
            .unwrap();
        let expected = Invalid::Types {
            from: SocketType::Paint,
            to: SocketType::Enum(EnumKind::FillRule),
        };
        assert_eq!(graph.status(wrong.id), Some(LinkStatus::Invalid(expected)));
        assert_eq!(graph.links().count(), 3);
    }

    #[test]
    fn of_the_links_closing_a_cycle_the_newest_is_invalid() {
        let mut graph = Graph::new();
        let (a, b, c) = (
            graph.add_kind(float::KIND),
            graph.add_kind(float::KIND),
            graph.add_kind(float::KIND),
        );
        let ab = graph.link(socket(a, 0), socket(b, 0)).unwrap().id;
        let bc = graph.link(socket(b, 0), socket(c, 0)).unwrap().id;
        let ca = graph.link(socket(c, 0), socket(a, 0)).unwrap().id;
        let statuses = graph.statuses();
        assert!(matches!(statuses[&ab], LinkStatus::Valid(_)));
        assert!(matches!(statuses[&bc], LinkStatus::Valid(_)));
        assert_eq!(statuses[&ca], LinkStatus::Invalid(Invalid::Cycle));
        // A node feeding itself.
        let paint = graph.add_kind(fill::KIND);
        let own = graph
            .link(
                socket(paint, fill::KIND.pass_through_of(0).unwrap()),
                socket(paint, 0),
            )
            .unwrap()
            .id;
        assert_eq!(graph.status(own), Some(LinkStatus::Invalid(Invalid::Cycle)));
        // Removing the oldest link of the cycle makes the newest valid.
        graph.unlink(ab);
        assert!(matches!(graph.status(ca), Some(LinkStatus::Valid(_))));
    }

    #[test]
    fn a_cycle_runs_through_what_outputs_read() {
        let mut graph = Graph::new();
        // A pass-through output reads its input alone: it may drive another input of its node.
        let paint = graph.add_kind(fill::KIND);
        let opacity = fill::KIND.pass_through_of(fill::OPACITY.index()).unwrap();
        let gray = graph
            .link(socket(paint, opacity), socket(paint, fill::COLOR.index()))
            .unwrap()
            .id;
        assert!(matches!(graph.status(gray), Some(LinkStatus::Valid(_))));
        // An object's world reads its placement alone: it may drive its own geometry's nodes.
        let object = graph.add_kind(path_object::KIND);
        let moved = graph.add_kind(transform_geometry::KIND);
        let geometry = socket(object, path_object::GEOMETRY.index());
        graph
            .link(socket(moved, transform_geometry::RESULT.index()), geometry)
            .unwrap();
        let world = socket(object, path_object::WORLD.index());
        let driven = graph
            .link(world, socket(moved, transform_geometry::TRANSFORM.index()))
            .unwrap()
            .id;
        assert!(matches!(graph.status(driven), Some(LinkStatus::Valid(_))));
        // Not its own parent, which its world reads.
        let parent = socket(object, path_object::PARENT.index());
        let own = graph.link(world, parent).unwrap().id;
        assert_eq!(graph.status(own), Some(LinkStatus::Invalid(Invalid::Cycle)));
        // Nor its geometry made from itself.
        let made = socket(object, path_object::LOCAL_GEOMETRY.index());
        let looped = graph
            .link(made, socket(moved, transform_geometry::GEOMETRY.index()))
            .unwrap()
            .id;
        assert_eq!(
            graph.status(looped),
            Some(LinkStatus::Invalid(Invalid::Cycle))
        );
    }

    #[test]
    fn single_inputs_take_one_link_and_multi_inputs_an_ordered_list() {
        let mut graph = Graph::new();
        let (first, second) = (graph.add_kind(color::KIND), graph.add_kind(color::KIND));
        let paint = graph.add_kind(fill::KIND);
        let color_in = socket(paint, fill::COLOR.index());
        let old = graph.link(socket(first, 0), color_in).unwrap();
        let new = graph.link(socket(second, 0), color_in).unwrap();
        assert_eq!(new.replaced.map(|link| link.id), Some(old.id));
        assert_eq!(graph.links_into(color_in), &[new.id]);
        // A merge's layers: appended, or inserted where asked.
        let stack = graph.add_kind(merge::KIND);
        let objects: Vec<NodeId> = (0..3).map(|_| graph.add_kind(path_object::KIND)).collect();
        let layers = socket(stack, merge::LAYERS.index());
        let a = graph.link(socket(objects[0], 0), layers).unwrap().id;
        let b = graph.link(socket(objects[1], 0), layers).unwrap().id;
        let c = graph.link_at(socket(objects[2], 0), layers, 1).unwrap().id;
        assert_eq!(graph.links_into(layers), &[a, c, b]);
        assert_eq!(
            graph.link(socket(stack, 9), layers),
            Err(LinkError::NoOutput(socket(stack, 9)))
        );
    }

    #[test]
    fn removing_a_node_takes_its_links() {
        let mut graph = Graph::new();
        let (swatch, paint) = (graph.add_kind(color::KIND), graph.add_kind(fill::KIND));
        graph.link(socket(swatch, 0), socket(paint, 0)).unwrap();
        let removed = graph.remove(swatch).unwrap();
        assert_eq!(removed.links.len(), 1);
        assert_eq!(graph.links().count(), 0);
        assert_eq!(graph.links_into(socket(paint, 0)), &[] as &[LinkId]);
    }

    #[test]
    fn typed_access_reads_and_writes_by_kind() {
        let mut graph = Graph::new();
        let paint = graph.add_kind(stroke::KIND);
        let red = LinearRgba::new(1.0, 0.0, 0.0, 1.0);
        assert!(graph.set(paint, stroke::COLOR, red).is_some());
        assert!(graph.set(paint, stroke::WIDTH, 2.5).is_some());
        let node = graph.typed::<stroke::Stroke>(paint).unwrap();
        assert_eq!(node.get(stroke::COLOR), red);
        assert!((node.get(stroke::WIDTH) - 2.5).abs() < f64::EPSILON);
        assert_eq!(node.get(stroke::JOIN), crate::StrokeJoin::Miter);
        // Not a fill: no typed view, no typed write.
        assert!(graph.typed::<fill::Fill>(paint).is_none());
        assert!(graph.set(paint, fill::OPACITY, 0.5).is_none());
        // Untyped writes check the type.
        assert!(
            graph
                .set_input(paint, stroke::WIDTH.index(), Value::Bool(true))
                .is_none()
        );
        assert!(
            graph
                .set_input(paint, stroke::WIDTH.index(), Value::Float(3.0))
                .is_some()
        );
        // A page starts as A4 landscape on white.
        let sheet = graph.add_kind(page::KIND);
        let sheet = graph.typed::<page::Page>(sheet).unwrap();
        assert_eq!(sheet.get(page::SIZE), koebi_geom::Vector::new(297.0, 210.0));
    }

    #[test]
    fn a_preview_shows_anything() {
        let mut graph = Graph::new();
        let shown = graph.add_kind(preview::KIND);
        let sources = [
            (graph.add_kind(fill::KIND), fill::PAINT.index()),
            (graph.add_kind(page::KIND), page::PAGE.index()),
            (graph.add_kind(float::KIND), 0),
        ];
        for (node, output) in sources {
            let link = graph.link(socket(node, output), socket(shown, 0)).unwrap();
            assert!(matches!(graph.status(link.id), Some(LinkStatus::Valid(_))));
        }
        // It feeds nothing: it has no output.
        assert!(
            graph
                .link(socket(shown, 0), socket(sources[2].0, 0))
                .is_err()
        );
        let _ = document::KIND;
    }

    #[test]
    fn a_live_preview_shows_the_first_picture_a_node_outputs() {
        let shows = |kind: &'static NodeKind| KindRef::Static(kind).preview_output();
        assert_eq!(shows(path_object::KIND), Some(path_object::LAYER.index()));
        assert_eq!(shows(page::KIND), Some(page::PAGE.index()));
        assert_eq!(shows(fill::KIND), Some(fill::PAINT.index()));
        assert_eq!(shows(transform_geometry::KIND), Some(0));
        assert_eq!(shows(crate::kinds::coverage::KIND), Some(0));
        // Nothing to picture: a number, a color, the document, and a Preview, with no output.
        for kind in [float::KIND, color::KIND, document::KIND, preview::KIND] {
            assert_eq!(shows(kind), None, "{}", kind.id);
        }
        // A use of a node group: the first of its outputs that is a picture.
        let mut graph = Graph::new();
        let output = |name: &str, ty| GroupSocket {
            name: name.into(),
            ty,
            quantity: Quantity::Scalar,
        };
        let interface = Interface {
            inputs: Vec::new(),
            outputs: vec![
                output("Size", SocketType::Float),
                output("Shape", SocketType::Geometry),
            ],
        };
        let group = graph.add_group("Sized", interface);
        let used = graph.use_group(group).unwrap();
        assert_eq!(graph.node(used).unwrap().kind().preview_output(), Some(1));
        // A kind this version does not know is not evaluated: nothing, though it outputs a layer.
        let layer = OpaqueSocket {
            name: "Layer".into(),
            ty: SocketType::Layer,
            type_id: "layer".into(),
        };
        let opaque = Opaque {
            id: "koebi.future.sparkle".into(),
            inputs: Vec::new(),
            outputs: vec![layer],
            data: Vec::new(),
        };
        assert_eq!(KindRef::Opaque(Arc::new(opaque)).preview_output(), None);
    }

    #[test]
    fn node_groups_are_used_through_their_interface() {
        let mut graph = Graph::new();
        let interface = Interface {
            inputs: vec![GroupSocket {
                name: "Tint".into(),
                ty: SocketType::Color,
                quantity: Quantity::Scalar,
            }],
            outputs: vec![GroupSocket {
                name: "Paint".into(),
                ty: SocketType::Paint,
                quantity: Quantity::Scalar,
            }],
        };
        let group = graph.add_group("Tinted fill", interface);
        // Inside: the group's input feeds a fill, whose paint is the group's output.
        let inner = &mut graph.group_mut(group).unwrap().graph;
        let ids: Vec<NodeId> = inner.nodes().map(Node::id).collect();
        let (input, output) = (ids[0], ids[1]);
        let paint = inner.add_kind(fill::KIND);
        let tint = inner
            .link(socket(input, 0), socket(paint, fill::COLOR.index()))
            .unwrap();
        let out = inner
            .link(socket(paint, fill::PAINT.index()), socket(output, 0))
            .unwrap();
        assert!(matches!(inner.status(tint.id), Some(LinkStatus::Valid(_))));
        assert!(matches!(inner.status(out.id), Some(LinkStatus::Valid(_))));
        // Outside: a node using it, with its sockets.
        let used = graph.use_group(group).unwrap();
        let object = graph.add_kind(path_object::KIND);
        let paints = socket(object, path_object::PAINTS.index());
        let link = graph.link(socket(used, 0), paints).unwrap();
        assert!(matches!(graph.status(link.id), Some(LinkStatus::Valid(_))));
        let swatch = graph.add_kind(color::KIND);
        let tinted = graph.link(socket(swatch, 0), socket(used, 0)).unwrap();
        assert!(matches!(
            graph.status(tinted.id),
            Some(LinkStatus::Valid(_))
        ));
    }

    #[test]
    fn unknown_kinds_are_kept_with_their_sockets() {
        let mut graph = Graph::new();
        let layer = OpaqueSocket {
            name: "Layer".into(),
            ty: SocketType::Layer,
            type_id: "layer".into(),
        };
        let opaque = Opaque {
            id: "koebi.future.sparkle".into(),
            inputs: vec![layer.clone()],
            outputs: vec![layer],
            data: vec![1, 2, 3],
        };
        let node = graph.add(KindRef::Opaque(Arc::new(opaque)), "Sparkle");
        assert_eq!(
            graph.node(node).unwrap().kind().id(),
            "koebi.future.sparkle"
        );
        let stack = graph.add_kind(merge::KIND);
        let link = graph.link(socket(node, 0), socket(stack, 0)).unwrap();
        assert!(matches!(graph.status(link.id), Some(LinkStatus::Valid(_))));
    }
}
