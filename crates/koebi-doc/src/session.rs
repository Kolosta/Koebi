//! What editing a document shares across editors ([ADR 0032]).
//!
//! - **The mode and the selection** ([`Mode`], [`Selection`]) live in the [`Document`]: the
//!   history keeps their changes as steps that do not mark the document as changed
//!   ([ADR 0028]). Their revision ([`Document::focus_revision`]) tells caches
//!   when to refresh.
//! - **The edit context** ([`EditContext`]): pivot point, transform orientation, snapping, the
//!   2D cursor, the default style of new objects, the tools last used, and what Edit mode picks
//!   ([`ElementMode`]). Settings, outside the history.
//! - **The session** ([`Session`]) holds the document and the context, and who owns the
//!   transaction of a gesture in progress: only that editor ([`Owner`]) edits until it
//!   commits or cancels. Every other change waits, so that another editor's keys or clicks
//!   never reach a gesture that is not theirs.
//! - **The clipboard** ([`Clipboard`]): what was copied, shared by every editor and kept when
//!   another document opens. One session edits one document: copies between documents open at
//!   once would need a clipboard of the application.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use koebi_core::LinearRgba;
use koebi_geom::Point;

use crate::clipboard::Clipboard;
use crate::collection::CollectionId;
use crate::document::Document;
use crate::eval::Evaluator;
use crate::graph::{GroupId, NodeId};
use crate::instanced::StampMode;
use crate::marks::{MarkObject, MarkPhase, MarkShape, StrokeMark};
use crate::ops::{self, ObjectCopy, OpError};

/// What clicking edits, and which tools and shortcuts apply.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Mode {
    /// Objects: select, transform, add.
    #[default]
    Object,
    /// The points and handles of paths.
    Edit,
    /// The marks along stroked lines.
    LineMark,
}

/// A part of an anchor of a path, in Edit mode: its point or a handle.
pub use koebi_geom::Part;

/// An element of a path selected in Edit mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Element {
    /// The path object.
    pub object: NodeId,
    /// Its subpath.
    pub subpath: u32,
    /// The anchor in the subpath.
    pub anchor: u32,
    /// Which part of the anchor.
    pub part: Part,
}

/// A mark of a stroke, selected in Line Mark mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct MarkRef {
    /// The stroke node holding the mark.
    pub stroke: NodeId,
    /// Its place among the stroke's marks.
    pub index: u32,
}

/// The selection: objects with the active one, Edit mode's elements and Line Mark mode's marks,
/// the collections the Outliner selects, the nodes the Node Graph editors select with the active
/// one, and the active page.
///
/// Ids may name nodes that a later edit removed: an undo can bring them back, selected as they
/// were. Readers skip what the graph no longer holds.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Selection {
    /// Selected objects, in the order they were selected, each once.
    objects: Vec<NodeId>,
    /// The active object, among the selected ones.
    active: Option<NodeId>,
    /// The last active object, kept after a deselect (for the N panel).
    last_active: Option<NodeId>,
    /// Edit mode's selected elements, sorted, each once.
    elements: Vec<Element>,
    /// The active element, among the selected ones: the last one clicked.
    active_element: Option<Element>,
    /// Line Mark mode's selected marks, sorted, each once.
    marks: Vec<MarkRef>,
    /// Selected collections, sorted, each once: rows of the Outliners, in any mode.
    collections: Vec<CollectionId>,
    /// Selected nodes of the graph at [`Self::node_graph`], sorted, each once: the Node Graph
    /// editors'.
    nodes: Vec<NodeId>,
    /// The address of the graph the selected nodes lie in (ADR 0036): empty for the document's
    /// top graph, a node group's graph's otherwise, whose nodes have ids of their own.
    node_graph: Vec<GroupId>,
    /// The active node, among the selected ones: the last one clicked.
    active_node: Option<NodeId>,
    /// The active page, where new objects go; `None` for the document's first.
    page: Option<NodeId>,
}

impl Selection {
    /// Nothing selected, in the top graph: what an editor showing another graph than the
    /// selected nodes' shows of them.
    pub const NONE: Self = Self {
        objects: Vec::new(),
        active: None,
        last_active: None,
        elements: Vec::new(),
        active_element: None,
        marks: Vec::new(),
        collections: Vec::new(),
        nodes: Vec::new(),
        node_graph: Vec::new(),
        active_node: None,
        page: None,
    };

    /// The selected objects, in the order they were selected.
    pub fn objects(&self) -> &[NodeId] {
        &self.objects
    }

    /// Whether `object` is selected.
    pub fn contains(&self, object: NodeId) -> bool {
        self.objects.contains(&object)
    }

    /// The active object, if one is selected and active.
    pub const fn active(&self) -> Option<NodeId> {
        self.active
    }

    /// The last active object, kept after it was deselected.
    pub const fn last_active(&self) -> Option<NodeId> {
        self.last_active
    }

    /// Edit mode's selected elements.
    pub fn elements(&self) -> &[Element] {
        &self.elements
    }

    /// The active element, if one is selected and active.
    pub const fn active_element(&self) -> Option<Element> {
        self.active_element
    }

    /// Line Mark mode's selected marks.
    pub fn marks(&self) -> &[MarkRef] {
        &self.marks
    }

    /// The active page, when one was activated: readers fall back on the document's first page
    /// when it is `None` or names a page the document no longer holds.
    pub const fn page(&self) -> Option<NodeId> {
        self.page
    }

    /// Makes `page` the active page.
    pub fn set_page(&mut self, page: Option<NodeId>) {
        self.page = page;
    }

    /// Whether nothing is selected, in any mode nor in the Node Graph.
    pub fn is_empty(&self) -> bool {
        self.objects.is_empty()
            && self.elements.is_empty()
            && self.marks.is_empty()
            && self.collections.is_empty()
            && self.nodes.is_empty()
    }

    /// Selects `object` and makes it active.
    pub fn select(&mut self, object: NodeId) {
        if !self.objects.contains(&object) {
            self.objects.push(object);
        }
        self.set_active(Some(object));
    }

    /// Selects every object of `objects` not selected yet, in their order: Select All. The
    /// active object stays.
    pub fn extend(&mut self, objects: impl IntoIterator<Item = NodeId>) {
        // Looked up in a set: selecting thousands of objects stays linear, not quadratic.
        let mut selected: std::collections::BTreeSet<NodeId> =
            self.objects.iter().copied().collect();
        for object in objects {
            if selected.insert(object) {
                self.objects.push(object);
            }
        }
    }

    /// Selects `copies` in place of all else: the active object's copy active, or the topmost.
    pub fn select_copies(&mut self, copies: &[ObjectCopy]) {
        let active = copies
            .iter()
            .find(|copy| Some(copy.of) == self.active)
            .or(copies.last());
        self.clear();
        self.extend(copies.iter().map(|copy| copy.copy));
        self.set_active(active.map(|active| active.copy));
    }

    /// Deselects `object`; the active object stays the last active one.
    pub fn deselect(&mut self, object: NodeId) {
        self.objects.retain(|&id| id != object);
        if self.active == Some(object) {
            self.active = None;
        }
    }

    /// Selects `object`, or deselects it when it is selected (Shift+click). A selected object
    /// that is not active becomes active instead.
    pub fn toggle(&mut self, object: NodeId) {
        if !self.contains(object) {
            self.select(object);
        } else if self.active == Some(object) {
            self.deselect(object);
        } else {
            self.set_active(Some(object));
        }
    }

    /// Makes `object` the active one; it must be selected (or `None`).
    pub fn set_active(&mut self, object: Option<NodeId>) {
        let object = object.filter(|&id| self.contains(id));
        self.active = object;
        if object.is_some() {
            self.last_active = object;
        }
    }

    /// Deselects every object, element, mark and collection; the last active object, the
    /// active page and the selected nodes are kept: the Node Graph's selection is its own
    /// ([`Self::clear_nodes`]).
    pub fn clear(&mut self) {
        self.objects.clear();
        self.active = None;
        self.clear_elements();
        self.marks.clear();
        self.collections.clear();
    }

    /// Selects `element`, unless it is; the active element stays.
    pub fn select_element(&mut self, element: Element) {
        if let Err(at) = self.elements.binary_search(&element) {
            self.elements.insert(at, element);
        }
    }

    /// Deselects `element`, and makes no element active when it was.
    pub fn deselect_element(&mut self, element: Element) {
        if let Ok(at) = self.elements.binary_search(&element) {
            self.elements.remove(at);
        }
        if self.active_element == Some(element) {
            self.active_element = None;
        }
    }

    /// Makes `element` the active one; it must be selected (or `None`).
    pub fn set_active_element(&mut self, element: Option<Element>) {
        self.active_element = element.filter(|&element| self.contains_element(element));
    }

    /// Selects `element` and makes it active, or deselects it when it is the active one: a
    /// selected element that is not active becomes active instead, as objects do
    /// ([`Self::toggle`]).
    pub fn toggle_element(&mut self, element: Element) {
        if self.active_element == Some(element) {
            self.deselect_element(element);
        } else {
            self.select_element(element);
            self.active_element = Some(element);
        }
    }

    /// Deselects every element; the objects stay selected.
    pub fn clear_elements(&mut self) {
        self.elements.clear();
        self.active_element = None;
    }

    /// Moves the selected elements of `object` where `to` sends each, `None` deselecting it:
    /// what an edit that added, removed or joined the object's anchors does to them. The active
    /// element follows.
    pub fn remap_elements(&mut self, object: NodeId, to: impl Fn(Element) -> Option<Element>) {
        let range = self.range_of(object);
        let moved: Vec<Element> = self.elements.drain(range).filter_map(&to).collect();
        for element in moved {
            self.select_element(element);
        }
        if let Some(active) = self.active_element.filter(|active| active.object == object) {
            self.active_element = to(active);
        }
    }

    /// The selected elements of `object`, in order: by subpath, anchor and part.
    pub fn elements_of(&self, object: NodeId) -> &[Element] {
        &self.elements[self.range_of(object)]
    }

    /// Where the selected elements of `object` lie among all of them.
    fn range_of(&self, object: NodeId) -> core::ops::Range<usize> {
        let start = self
            .elements
            .partition_point(|element| element.object < object);
        let end = self
            .elements
            .partition_point(|element| element.object <= object);
        start..end
    }

    /// Whether `element` is selected.
    pub fn contains_element(&self, element: Element) -> bool {
        self.elements.binary_search(&element).is_ok()
    }

    /// Selects `mark`, unless it is.
    pub fn select_mark(&mut self, mark: MarkRef) {
        if let Err(at) = self.marks.binary_search(&mark) {
            self.marks.insert(at, mark);
        }
    }

    /// Deselects every mark; the objects and elements stay.
    pub fn clear_marks(&mut self) {
        self.marks.clear();
    }

    /// What deleting `deleted` (sorted, each once) does to the selected marks: those deselected,
    /// the ones after them on their strokes moved down as many places as were deleted before.
    pub fn remove_marks(&mut self, deleted: &[MarkRef]) {
        debug_assert!(
            deleted.windows(2).all(|pair| pair[0] < pair[1]),
            "the marks deleted come sorted, each once"
        );
        self.marks.retain_mut(|mark| {
            if deleted.binary_search(mark).is_ok() {
                return false;
            }
            let stroke = mark.stroke;
            let before = deleted.partition_point(|gone| gone < mark)
                - deleted.partition_point(|gone| gone.stroke < stroke);
            mark.index = mark
                .index
                .saturating_sub(u32::try_from(before).unwrap_or(u32::MAX));
            true
        });
    }

    /// Deselects `mark`.
    pub fn deselect_mark(&mut self, mark: MarkRef) {
        if let Ok(at) = self.marks.binary_search(&mark) {
            self.marks.remove(at);
        }
    }

    /// Whether `mark` is selected.
    pub fn contains_mark(&self, mark: MarkRef) -> bool {
        self.marks.binary_search(&mark).is_ok()
    }

    /// The selected collections, sorted.
    pub fn collections(&self) -> &[CollectionId] {
        &self.collections
    }

    /// Selects `collection`, unless it is.
    pub fn select_collection(&mut self, collection: CollectionId) {
        if let Err(at) = self.collections.binary_search(&collection) {
            self.collections.insert(at, collection);
        }
    }

    /// Deselects `collection`.
    pub fn deselect_collection(&mut self, collection: CollectionId) {
        if let Ok(at) = self.collections.binary_search(&collection) {
            self.collections.remove(at);
        }
    }

    /// Whether `collection` is selected.
    pub fn contains_collection(&self, collection: CollectionId) -> bool {
        self.collections.binary_search(&collection).is_ok()
    }

    /// The selected nodes of the graph at [`Self::node_graph`], sorted: the Node Graph's
    /// selection, which [`Self::clear`] keeps.
    pub fn nodes(&self) -> &[NodeId] {
        &self.nodes
    }

    /// The address of the graph the selected nodes and the active node lie in (ADR 0036): empty
    /// for the document's top graph. The Node Graph's operations act in it.
    pub fn node_graph(&self) -> &[GroupId] {
        &self.node_graph
    }

    /// Makes the node selection one of the graph at `path`: when it is another graph than its
    /// nodes', none of them stays selected, and none is active.
    pub fn set_node_graph(&mut self, path: &[GroupId]) {
        if self.node_graph != path {
            self.node_graph = path.to_vec();
            self.clear_nodes();
        }
    }

    /// The active node, if one is selected and active.
    pub const fn active_node(&self) -> Option<NodeId> {
        self.active_node
    }

    /// Whether `node` is selected.
    pub fn contains_node(&self, node: NodeId) -> bool {
        self.nodes.binary_search(&node).is_ok()
    }

    /// Selects `node`, unless it is; the active node stays.
    pub fn select_node(&mut self, node: NodeId) {
        if let Err(at) = self.nodes.binary_search(&node) {
            self.nodes.insert(at, node);
        }
    }

    /// Deselects `node`, and makes no node active when it was.
    pub fn deselect_node(&mut self, node: NodeId) {
        if let Ok(at) = self.nodes.binary_search(&node) {
            self.nodes.remove(at);
        }
        if self.active_node == Some(node) {
            self.active_node = None;
        }
    }

    /// Makes `node` the active one; it must be selected (or `None`).
    pub fn set_active_node(&mut self, node: Option<NodeId>) {
        self.active_node = node.filter(|&node| self.contains_node(node));
    }

    /// Selects `node` and makes it active, or deselects it when it is the active one: a
    /// selected node that is not active becomes active instead, as objects do
    /// ([`Self::toggle`]).
    pub fn toggle_node(&mut self, node: NodeId) {
        if self.active_node == Some(node) {
            self.deselect_node(node);
        } else {
            self.select_node(node);
            self.active_node = Some(node);
        }
    }

    /// Deselects every node; the rest stays selected.
    pub fn clear_nodes(&mut self) {
        self.nodes.clear();
        self.active_node = None;
    }
}

/// The mode and the selection, with their revision: what the history keeps beside the content.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Focus {
    pub(crate) mode: Mode,
    pub(crate) selection: Selection,
    /// Advanced whenever the mode or the selection changes.
    pub(crate) revision: u64,
}

/// What Edit mode picks, shows and selects whole (1, 2, 3). Its selection is of points
/// either way: a segment is selected when its two points are, a face when all its points are.
/// Ordered from points up: what a mode shows whole holds what the modes below it show.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ElementMode {
    /// Points and their handles.
    #[default]
    Point,
    /// The segments between points.
    Segment,
    /// Closed subpaths.
    Face,
}

/// Around what transforms turn and scale.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Pivot {
    /// The center of the selection's bounding box.
    BoundingBoxCenter,
    /// The 2D cursor.
    Cursor,
    /// Each object's own origin.
    IndividualOrigins,
    /// The mean of the selected origins.
    #[default]
    MedianPoint,
    /// The active object or element.
    ActiveElement,
}

/// In which axes transforms are constrained.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum Orientation {
    /// The document's axes.
    #[default]
    Global,
    /// The active object's own axes.
    Local,
    /// The view's axes.
    View,
    /// The 2D cursor's axes.
    Cursor,
    /// The axes of the active object's parent.
    Parent,
}

/// What snapping snaps to, as a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SnapTargets(u8);

impl SnapTargets {
    /// Steps of the increment.
    pub const INCREMENT: Self = Self(1);
    /// The grid's dots.
    pub const GRID: Self = Self(1 << 1);
    /// Anchors of paths.
    pub const VERTEX: Self = Self(1 << 2);
    /// The nearest point of an outline.
    pub const EDGE: Self = Self(1 << 3);
    /// The inside of shapes.
    pub const FACE: Self = Self(1 << 4);
    /// The middle of segments.
    pub const EDGE_CENTER: Self = Self(1 << 5);
    /// No target.
    pub const NONE: Self = Self(0);

    /// Whether every target of `other` is in the set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The set with `other`'s targets added, or removed when `on` is false.
    #[must_use]
    pub const fn with(self, other: Self, on: bool) -> Self {
        if on {
            Self(self.0 | other.0)
        } else {
            Self(self.0 & !other.0)
        }
    }
}

impl Default for SnapTargets {
    fn default() -> Self {
        Self::INCREMENT
    }
}

/// Which transforms snap, as a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct SnapAffect(u8);

impl SnapAffect {
    /// Moves.
    pub const MOVE: Self = Self(1);
    /// Rotations.
    pub const ROTATE: Self = Self(1 << 1);
    /// Scales.
    pub const SCALE: Self = Self(1 << 2);
    /// Every transform.
    pub const ALL: Self = Self(0b111);

    /// Whether every transform of `other` is in the set.
    pub const fn contains(self, other: Self) -> bool {
        self.0 & other.0 == other.0
    }

    /// The set with `other`'s transforms added, or removed when `on` is false.
    #[must_use]
    pub const fn with(self, other: Self, on: bool) -> Self {
        if on {
            Self(self.0 | other.0)
        } else {
            Self(self.0 & !other.0)
        }
    }
}

impl Default for SnapAffect {
    fn default() -> Self {
        Self::ALL
    }
}

/// Which point of the selection snaps.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SnapBase {
    /// The point closest to the target.
    #[default]
    Closest,
    /// The pivot point.
    Pivot,
    /// The median of the selection.
    Median,
    /// The active object or element.
    Active,
}

/// How transforms and drawing snap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snapping {
    /// The magnet: on or off (Ctrl inverts it during an operation).
    pub enabled: bool,
    /// What it snaps to.
    pub targets: SnapTargets,
    /// Which point of the selection snaps.
    pub base: SnapBase,
    /// Which transforms snap.
    pub affect: SnapAffect,
    /// The step of moves, in document units.
    pub move_increment: f64,
    /// The step of rotations, in degrees.
    pub rotate_increment: f64,
    /// The step of moves under Shift.
    pub move_precision: f64,
    /// The step of rotations under Shift, in degrees.
    pub rotate_precision: f64,
}

impl Default for Snapping {
    fn default() -> Self {
        Self {
            enabled: false,
            targets: SnapTargets::default(),
            base: SnapBase::default(),
            affect: SnapAffect::default(),
            move_increment: 10.0,
            rotate_increment: 5.0,
            move_precision: 1.0,
            rotate_precision: 1.0,
        }
    }
}

/// The 2D cursor: where new objects go, and a pivot.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Cursor {
    /// Its position, in document units.
    pub position: Point,
    /// Its rotation, in radians.
    pub rotation: f64,
    /// Whether it was placed (shown) or rests at the origin unseen.
    pub placed: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Self {
            position: Point::ORIGIN,
            rotation: 0.0,
            placed: false,
        }
    }
}

/// The stroke new objects take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DefaultStroke {
    /// Its color.
    pub color: LinearRgba,
    /// Its width, in document units.
    pub width: f64,
}

/// The style new objects take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DefaultStyle {
    /// Their fill, if any.
    pub fill: Option<LinearRgba>,
    /// Their stroke, if any.
    pub stroke: Option<DefaultStroke>,
}

impl Default for DefaultStyle {
    fn default() -> Self {
        Self {
            fill: Some(LinearRgba::new(0.5, 0.5, 0.5, 1.0)),
            stroke: Some(DefaultStroke {
                color: LinearRgba::new(0.0, 0.0, 0.0, 1.0),
                width: 1.0,
            }),
        }
    }
}

/// The tools last used: one per mode, each multi-tool's variant, and the tools' options turned
/// on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    /// The tool last used in each mode, by id.
    last: [Option<&'static str>; 3],
    /// Each multi-tool's variant, by tool id.
    variants: Vec<(&'static str, &'static str)>,
    /// The options turned on, by id.
    options: Vec<&'static str>,
}

impl Tools {
    const fn slot(mode: Mode) -> usize {
        match mode {
            Mode::Object => 0,
            Mode::Edit => 1,
            Mode::LineMark => 2,
        }
    }

    /// The tool last used in `mode`.
    pub const fn last(&self, mode: Mode) -> Option<&'static str> {
        self.last[Self::slot(mode)]
    }

    /// Remembers `tool` as the last used in `mode`.
    pub const fn set_last(&mut self, mode: Mode, tool: &'static str) {
        self.last[Self::slot(mode)] = Some(tool);
    }

    /// The variant chosen for the multi-tool `tool`.
    pub fn variant(&self, tool: &str) -> Option<&'static str> {
        self.variants
            .iter()
            .find(|(id, _)| *id == tool)
            .map(|&(_, variant)| variant)
    }

    /// Chooses `variant` for the multi-tool `tool`.
    pub fn set_variant(&mut self, tool: &'static str, variant: &'static str) {
        match self.variants.iter_mut().find(|(id, _)| *id == tool) {
            Some(slot) => slot.1 = variant,
            None => self.variants.push((tool, variant)),
        }
    }

    /// Whether the tool option `option` is on.
    pub fn option(&self, option: &str) -> bool {
        self.options.contains(&option)
    }

    /// Turns the tool option `option` on or off.
    pub fn set_option(&mut self, option: &'static str, on: bool) {
        let found = self.options.iter().position(|id| *id == option);
        match (found, on) {
            (None, true) => self.options.push(option),
            (Some(index), false) => {
                self.options.swap_remove(index);
            }
            _ => {}
        }
    }
}

/// The settings of editing, shared by every editor, outside the history.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditContext {
    /// Around what transforms turn and scale.
    pub pivot: Pivot,
    /// In which axes transforms are constrained.
    pub orientation: Orientation,
    /// How transforms and drawing snap.
    pub snapping: Snapping,
    /// The 2D cursor.
    pub cursor: Cursor,
    /// The style new objects take.
    pub style: DefaultStyle,
    /// The tools last used.
    pub tools: Tools,
    /// What Edit mode picks and shows: points, segments or faces.
    pub element_mode: ElementMode,
    /// What Line Mark mode places.
    pub mark: NewMark,
    /// The address of the graph the Node Graph's operations act in (ADR 0036): the one the Node
    /// Graph the pointer is over shows, or the last one it was over. Its selected nodes are
    /// those of the selection when they lie in it, none otherwise.
    pub node_graph: Vec<GroupId>,
}

/// What a click on a line places in Line Mark mode: a mark with an object of the header's
/// shape, or an empty one; added to the stroke, or subtracted from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NewMark {
    /// The shape of its object; an empty mark without.
    pub shape: Option<MarkShape>,
    /// Whether its object erases the stroke rather than adding to it.
    pub subtract: bool,
}

impl Default for NewMark {
    fn default() -> Self {
        Self {
            shape: Some(MarkShape::Circle),
            subtract: false,
        }
    }
}

impl NewMark {
    /// The mark it places on contour `contour` at `at` (a share of its length).
    #[must_use]
    pub fn mark(self, contour: usize, at: f64) -> StrokeMark {
        let objects = self.shape.map(|shape| MarkObject {
            mode: if self.subtract && shape != MarkShape::Gap {
                StampMode::Subtract
            } else {
                StampMode::Fusion
            },
            ..MarkObject::from_shape(shape)
        });
        StrokeMark {
            contour,
            at,
            objects: objects.into_iter().collect(),
            ..StrokeMark::default()
        }
    }

    /// A dash tick on contour `contour` at `at`: a mark centering a dash, without objects.
    #[must_use]
    pub fn tick(contour: usize, at: f64) -> StrokeMark {
        StrokeMark {
            contour,
            at,
            phase: MarkPhase::Dash,
            ..StrokeMark::default()
        }
    }
}

/// An editor owning a gesture's transaction: an id the application gives each editor.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Owner(pub u64);

/// A change refused while a gesture is in progress: `0` owns its transaction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Busy(pub Owner);

impl core::fmt::Display for Busy {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "editor {} is in the middle of a change", self.0.0)
    }
}

impl std::error::Error for Busy {}

/// One open document and what editing it shares ([ADR 0032]).
///
/// [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Session {
    document: Document,
    context: EditContext,
    /// The editor whose gesture's transaction is open.
    owner: Option<Owner>,
    /// What was copied, kept when another document opens.
    clipboard: Clipboard,
}

impl Session {
    /// A session editing `document`, with the default context.
    pub fn new(document: Document) -> Self {
        Self {
            document,
            context: EditContext::default(),
            owner: None,
            clipboard: Clipboard::default(),
        }
    }

    /// The document.
    pub const fn document(&self) -> &Document {
        &self.document
    }

    /// Takes `document`'s place: a new or opened document. A gesture in progress ends,
    /// reverted; the context and the clipboard stay, but the graph the Node Graph's operations
    /// act in, an address in the document that left, which goes back to the top graph.
    pub fn replace(&mut self, document: Document) -> Document {
        self.document.cancel();
        self.owner = None;
        self.context.node_graph.clear();
        if let Some(mut objects) = self.clipboard.take_objects() {
            objects.leave();
            self.clipboard.copy_objects(objects);
        }
        core::mem::replace(&mut self.document, document)
    }

    /// The edit context.
    pub const fn context(&self) -> &EditContext {
        &self.context
    }

    /// The edit context, to change a setting.
    pub const fn context_mut(&mut self) -> &mut EditContext {
        &mut self.context
    }

    /// What was copied, to paste in this document or the next.
    pub const fn clipboard(&self) -> &Clipboard {
        &self.clipboard
    }

    /// What was copied, to copy something else.
    pub const fn clipboard_mut(&mut self) -> &mut Clipboard {
        &mut self.clipboard
    }

    /// The mode.
    pub const fn mode(&self) -> Mode {
        self.document.mode()
    }

    /// The selection.
    pub const fn selection(&self) -> &Selection {
        self.document.selection()
    }

    /// The editor whose gesture is in progress, if one is.
    pub const fn owner(&self) -> Option<Owner> {
        self.owner
    }

    /// Whether a change from `editor` may apply now: no gesture is in progress, or it is
    /// `editor`'s.
    pub fn may_edit(&self, editor: Owner) -> bool {
        self.owner.is_none_or(|owner| owner == editor)
    }

    /// Opens the transaction of a gesture `editor` starts, named `label`: its edits show in the
    /// document at once, everywhere, until it commits or cancels.
    ///
    /// # Errors
    ///
    /// [`Busy`] while another editor's gesture is in progress; its own gesture's transaction
    /// is committed first, as a new gesture begins.
    pub fn begin(&mut self, editor: Owner, label: impl Into<String>) -> Result<(), Busy> {
        self.check(editor)?;
        self.document.begin(label);
        self.owner = Some(editor);
        Ok(())
    }

    /// The document, for `editor`'s gesture to edit; `None` unless the gesture is `editor`'s.
    pub fn gesture(&mut self, editor: Owner) -> Option<&mut Document> {
        (self.owner == Some(editor)).then_some(&mut self.document)
    }

    /// Ends `editor`'s gesture as one undo step. False when it had none.
    pub fn commit(&mut self, editor: Owner) -> bool {
        if self.owner != Some(editor) {
            return false;
        }
        self.document.commit();
        self.owner = None;
        true
    }

    /// Ends `editor`'s gesture by reverting its edits exactly. False when it had none.
    pub fn cancel(&mut self, editor: Owner) -> bool {
        if self.owner != Some(editor) {
            return false;
        }
        self.document.cancel();
        self.owner = None;
        true
    }

    /// Runs `change` as one undo step named `label`: committed when it succeeds, reverted
    /// otherwise. A one-shot operation.
    ///
    /// # Errors
    ///
    /// [`RunError::Busy`] while a gesture is in progress, or the error `change` gave.
    pub fn run<T, E>(
        &mut self,
        label: impl Into<String>,
        change: impl FnOnce(&mut Document) -> Result<T, E>,
    ) -> Result<T, RunError<E>> {
        if let Some(owner) = self.owner {
            return Err(RunError::Busy(Busy(owner)));
        }
        self.document.begin(label);
        match change(&mut self.document) {
            Ok(value) => {
                self.document.commit();
                Ok(value)
            }
            Err(error) => {
                self.document.cancel();
                Err(RunError::Failed(error))
            }
        }
    }

    /// Pastes the objects copied on `page` ([`ops::paste_objects`]) and selects the copies
    /// ([`Selection::select_copies`]), as one undo step. Returns each with its copy, bottom
    /// first; nothing when none were copied.
    ///
    /// # Errors
    ///
    /// [`RunError::Busy`] while a gesture is in progress, or what kept them from pasting.
    pub fn paste_objects(&mut self, page: NodeId) -> Result<Vec<ObjectCopy>, RunError<OpError>> {
        // Out of the clipboard for the time of the paste, which notes there where copies lie.
        let Some(mut objects) = self.clipboard.take_objects() else {
            return Ok(Vec::new());
        };
        let pasted = self.run("Paste", |document| {
            let copies = ops::paste_objects(document, &mut objects, page)?;
            let mut selection = document.selection().clone();
            selection.select_copies(&copies);
            document.select(selection, "Select");
            Ok(copies)
        });
        self.clipboard.copy_objects(objects);
        pasted
    }

    /// Replaces the selection, as a step of the history that does not change the document.
    /// Within `editor`'s gesture, part of its transaction.
    ///
    /// # Errors
    ///
    /// [`Busy`] while another editor's gesture is in progress.
    pub fn select(&mut self, editor: Owner, selection: Selection) -> Result<(), Busy> {
        self.check(editor)?;
        self.document.select(selection, "Select");
        Ok(())
    }

    /// Makes `page` the active page, where new objects go: a step of the history that does not
    /// change the document, as a selection is. Within `editor`'s gesture, part of its
    /// transaction.
    ///
    /// # Errors
    ///
    /// [`Busy`] while another editor's gesture is in progress.
    pub fn activate_page(&mut self, editor: Owner, page: NodeId) -> Result<(), Busy> {
        self.check(editor)?;
        let mut selection = self.document.selection().clone();
        selection.set_page(Some(page));
        self.document.select(selection, "Activate page");
        Ok(())
    }

    /// Changes the mode, as a step of the history that does not change the document.
    ///
    /// # Errors
    ///
    /// [`Busy`] while a gesture is in progress.
    pub fn set_mode(&mut self, mode: Mode) -> Result<(), Busy> {
        if let Some(owner) = self.owner {
            return Err(Busy(owner));
        }
        self.document.set_mode(mode);
        Ok(())
    }

    /// Enters Edit mode over the selected paths. The selected objects that a rectangle, ellipse
    /// or polygon node makes become paths ([`ops::make_path`]), whose points can be edited: one
    /// step named `label` holds that and the change of mode, so that undoing it brings the nodes
    /// back. When every one is a path already, only the mode changes ([`Self::set_mode`]). In
    /// Edit mode already, nothing does.
    ///
    /// # Errors
    ///
    /// [`RunError::Busy`] while a gesture is in progress, or what kept a shape from becoming a
    /// path: nothing changed then.
    pub fn edit_paths(&mut self, label: &str) -> Result<(), RunError<OpError>> {
        let shapes: Vec<NodeId> = if self.mode() == Mode::Edit {
            Vec::new()
        } else {
            (self.selection().objects().iter().copied())
                .filter(|&object| ops::shape_node_of(&self.document, object).is_some())
                .collect()
        };
        if shapes.is_empty() {
            return self.set_mode(Mode::Edit).map_err(RunError::Busy);
        }
        self.run(label, |document| {
            let mut evaluator = Evaluator::new();
            for object in shapes {
                ops::make_path(document, &mut evaluator, object)?;
            }
            document.set_mode(Mode::Edit);
            Ok(())
        })
    }

    /// Undoes the last step. False when there is none.
    ///
    /// # Errors
    ///
    /// [`Busy`] while a gesture is in progress.
    pub fn undo(&mut self) -> Result<bool, Busy> {
        match self.owner {
            Some(owner) => Err(Busy(owner)),
            None => Ok(self.document.undo()),
        }
    }

    /// Redoes the last undone step. False when there is none.
    ///
    /// # Errors
    ///
    /// [`Busy`] while a gesture is in progress.
    pub fn redo(&mut self) -> Result<bool, Busy> {
        match self.owner {
            Some(owner) => Err(Busy(owner)),
            None => Ok(self.document.redo()),
        }
    }

    /// The document, for what neither edits nor a gesture cover: marking it saved, its history
    /// limit. Refused while a gesture is in progress.
    pub fn document_mut(&mut self) -> Option<&mut Document> {
        self.owner.is_none().then_some(&mut self.document)
    }

    /// Refuses `editor` while another editor's gesture is in progress.
    fn check(&self, editor: Owner) -> Result<(), Busy> {
        match self.owner {
            Some(owner) if owner != editor => Err(Busy(owner)),
            _ => Ok(()),
        }
    }
}

/// Why [`Session::run`] did not change the document.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunError<E> {
    /// A gesture is in progress.
    Busy(Busy),
    /// The change failed and was reverted.
    Failed(E),
}

impl<E: core::fmt::Display> core::fmt::Display for RunError<E> {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Busy(busy) => write!(f, "{busy}"),
            Self::Failed(error) => write!(f, "{error}"),
        }
    }
}

impl<E: core::fmt::Debug + core::fmt::Display> std::error::Error for RunError<E> {}

#[cfg(test)]
mod tests;
