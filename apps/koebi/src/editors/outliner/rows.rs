//! The rows of an Outliner ([ADR 0028]), built from the document when it changes and kept
//! between frames otherwise: in Collections mode in [`collections`], in Layers mode in
//! [`layers`].
//!
//! - **What an object holds** comes under it ([`Target::part`]): the object an instance shows
//!   (its linked data), then a path object's paints, top first, each stroke with its marks. In
//!   Collections mode they come first, then what lies under it; in Layers mode, after its masks
//!   and what it clips.
//! - **Keys:** a row's key mixes its parent row's with what it shows (in Layers mode, the link
//!   it enters its stack by), so that folds and the selection stay with it while the document
//!   changes elsewhere.
//! - **Built again** only when the document's outline changes
//!   ([`Document::outline_revision`]: a mark coming or going changes it); a value that changes
//!   (an eye) only works out again which rows are hidden and dimmed ([`Rows::restyle`]),
//!   without sorting or allocating.
//!
//! [ADR 0028]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0028-document-as-a-typed-node-graph.md

use core::cmp::Ordering;

use koebi_doc::kinds::{
    ellipse, group_object, instance_object, instanced_fill, pattern_fill, polygon, rectangle,
    stroke,
};
use koebi_doc::session::MarkRef;
use koebi_doc::{CollectionId, ColorTag, Document, NodeId, ops};

mod collections;
mod layers;

/// How rows are built.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Layout {
    /// Collections mode: the project, its collections, the objects in none, the pages.
    #[default]
    Collections,
    /// Collections mode without collections (the filter's): every object lying under nothing
    /// at the top, once.
    Objects,
    /// Layers mode ([`layers`]): each page and the layers of its stack, top first.
    Layers,
}

impl Layout {
    /// Where the layout lies among the three: each keeps a list of its own (folds, scroll
    /// position).
    pub(crate) const fn index(self) -> usize {
        self as usize
    }

    /// The three, by [`Layout::index`].
    pub(crate) const ALL: [Self; 3] = [Self::Collections, Self::Objects, Self::Layers];

    /// Its name in saved files.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Objects => "objects",
            Self::Layers => "layers",
        }
    }

    /// The layout named `key` in saved files.
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|layout| layout.key() == key)
    }
}

/// What a row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// The project: the document itself, at the root.
    Project,
    /// A collection.
    Collection(CollectionId),
    /// An object.
    Object(NodeId),
    /// A page.
    Page(NodeId),
    /// One of a path object's paints, a fill or a stroke.
    Paint {
        /// The path object.
        object: NodeId,
        /// The paint.
        paint: NodeId,
    },
    /// A mark of one of a path object's strokes.
    Mark {
        /// The path object.
        object: NodeId,
        /// The mark.
        mark: MarkRef,
    },
    /// The object an instance shows: its linked data.
    Linked {
        /// The instance.
        instance: NodeId,
        /// What it shows.
        source: NodeId,
    },
    /// A node entering a stack that is no object (Layers mode): a Merge, a stack of its own, or
    /// another node making a layer, as a customized cluster has.
    Layer(NodeId),
}

impl Target {
    /// The object a row of what an object holds belongs to: its paints, its marks, its linked
    /// data. These rows stand for it: they select it, they list with it.
    pub(crate) const fn part(self) -> Option<NodeId> {
        match self {
            Self::Paint { object, .. } | Self::Mark { object, .. } => Some(object),
            Self::Linked { instance, .. } => Some(instance),
            Self::Project
            | Self::Collection(_)
            | Self::Object(_)
            | Self::Page(_)
            | Self::Layer(_) => None,
        }
    }

    /// The object the row shows or belongs to ([`Target::part`]).
    pub(crate) const fn object(self) -> Option<NodeId> {
        match self {
            Self::Object(object) => Some(object),
            _ => self.part(),
        }
    }
}

/// What kind of thing a row shows, for its icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// The project.
    Project,
    /// A collection, with its color tag.
    Collection(ColorTag),
    /// A group object.
    Group,
    /// An instance object.
    Instance,
    /// A path object made by a rectangle.
    Rectangle,
    /// A path object made by an ellipse.
    Ellipse,
    /// A path object made by a polygon.
    Polygon,
    /// A path object of its own points.
    Path,
    /// A page.
    Page,
    /// A solid fill.
    Fill,
    /// A pattern fill.
    PatternFill,
    /// An instanced fill.
    InstancedFill,
    /// A stroke.
    Stroke,
    /// A mark: its icon and name are its first object's shape, which its settings hold
    /// ([`super::look::items`]).
    Mark,
    /// An instance's linked data.
    Linked,
    /// A Merge entering a stack: a stack of its own, its layers under it.
    Stack,
    /// Another node making a layer.
    Layer,
}

/// What a row's object is to the row it lies under, its badge (Layers mode).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Badge {
    /// Clipped inside it: in its clip stack, or above the first child of a group clipping to
    /// it.
    Clipped,
    /// One of its masks.
    Mask,
}

/// How the line along a row's children looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Guide {
    /// Plain: what a project, a collection without a color, a group, a page, a stack or a
    /// stroke holds.
    Line,
    /// In the color of a collection's tag.
    Tag(ColorTag),
    /// Dotted: the children of a parent.
    Dotted,
}

/// A row of the Outliner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Row {
    /// Its key in the list.
    pub(crate) key: u64,
    /// How deep it lies: the project at 0.
    pub(crate) depth: u16,
    /// What it shows.
    pub(crate) target: Target,
    /// Its icon.
    pub(crate) kind: Kind,
    /// The line along its children.
    pub(crate) guide: Guide,
    /// What its object is to the row it lies under, in Layers mode.
    pub(crate) badge: Option<Badge>,
    /// Whether its object's cluster is customized ([`ops::is_customized`]), in Layers mode.
    pub(crate) customized: bool,
    /// Whether what it shows is hidden by its own eye (an eye a link drives hides nothing
    /// here: what the link gives is known once the document is evaluated).
    pub(crate) hidden: bool,
    /// Whether it shows dimmed: hidden, by its eye or a collection, or inside what is.
    pub(crate) dimmed: bool,
    /// Where the row of what it lies in lies, what a drop beside it goes into: in Collections
    /// mode, its collection's or the project's (0); in Layers mode, the row it lies under,
    /// which holds it: the page, the group, the stack or the object whose stack holds it, the
    /// object it masks, the object whose paint or mark it is (0 for a page).
    pub(crate) container: u32,
    /// Where its name lies in the names of the rows.
    name: (u32, u32),
}

/// The deepest an object nests: deeper ones would only come from a loop, which edits refuse.
const MAX_DEPTH: u16 = 256;

/// The rows of an Outliner, depth first, and what building them reuses.
#[derive(Clone, Debug, Default)]
pub(crate) struct Rows {
    /// The rows, depth first.
    list: Vec<Row>,
    /// The rows' names, one after the other.
    names: String,
    /// The rows' keys, sorted, each with its row: what a key shows.
    keys: Vec<(u64, u32)>,
    /// The objects on a page, with what each lies under.
    objects: Vec<(NodeId, Option<NodeId>)>,
    /// What each object lies under and the object, by what it lies under then by name.
    below: Vec<(NodeId, NodeId)>,
    /// Scratch space: the members of a collection, the objects in none.
    listed: Vec<NodeId>,
    /// Scratch space: whether the last row at each depth is dimmed.
    dims: Vec<bool>,
    /// Scratch space: the collections and the project above a row, with their depths.
    containers: Vec<(u16, u32)>,
    /// How the rows were built.
    layout: Layout,
}

impl Rows {
    /// The rows, depth first.
    pub(crate) fn rows(&self) -> &[Row] {
        &self.list
    }

    /// How the rows were built.
    pub(crate) const fn layout(&self) -> Layout {
        self.layout
    }

    /// The name of `row`.
    pub(crate) fn name(&self, row: &Row) -> &str {
        let (start, end) = row.name;
        self.names
            .get(start as usize..end as usize)
            .unwrap_or_default()
    }

    /// The row at `index` in [`Rows::rows`].
    pub(crate) fn at(&self, index: u32) -> Option<&Row> {
        self.list.get(index as usize)
    }

    /// The row of key `key`.
    pub(crate) fn of(&self, key: u64) -> Option<&Row> {
        let at = self.keys.binary_search_by_key(&key, |&(key, _)| key).ok()?;
        self.list.get(self.keys[at].1 as usize)
    }

    /// Where the row of key `key` lies in [`Rows::rows`].
    pub(crate) fn index_of(&self, key: u64) -> Option<usize> {
        let at = self.keys.binary_search_by_key(&key, |&(key, _)| key).ok()?;
        Some(self.keys[at].1 as usize)
    }

    /// Where the row of the object that the row at `index` belongs to lies, for a row of what
    /// an object holds ([`Target::part`]): the nearest row above showing that object, less deep.
    pub(crate) fn object_row(&self, index: usize) -> Option<usize> {
        let row = self.list.get(index)?;
        let object = Target::Object(row.target.part()?);
        self.list[..index]
            .iter()
            .rposition(|above| above.depth < row.depth && above.target == object)
    }

    /// Builds the rows of `doc` anew as `layout` lists them, then [`Rows::restyle`]s them.
    pub(crate) fn build(&mut self, doc: &Document, layout: Layout) {
        self.list.clear();
        self.names.clear();
        self.layout = layout;
        match layout {
            Layout::Collections => self.collections(doc, true),
            Layout::Objects => self.collections(doc, false),
            Layout::Layers => self.layers(doc),
        }
        // What each row lies in: the nearest collection or project above it, or the row it
        // lies under.
        let holds = |row: &Row| match layout {
            Layout::Collections | Layout::Objects => {
                matches!(row.target, Target::Project | Target::Collection(_))
            }
            Layout::Layers => true,
        };
        let mut containers = core::mem::take(&mut self.containers);
        containers.clear();
        for (index, row) in self.list.iter_mut().enumerate() {
            while containers
                .last()
                .is_some_and(|&(depth, _)| depth >= row.depth)
            {
                containers.pop();
            }
            row.container = containers.last().map_or(0, |&(_, at)| at);
            if holds(row) {
                containers.push((row.depth, u32::try_from(index).unwrap_or(u32::MAX)));
            }
        }
        self.containers = containers;
        self.keys.clear();
        self.keys.extend(
            self.list
                .iter()
                .enumerate()
                .map(|(index, row)| (row.key, u32::try_from(index).unwrap_or(u32::MAX))),
        );
        self.keys.sort_unstable_by_key(|&(key, _)| key);
        self.restyle(doc);
    }

    /// Works out which rows are hidden, by their own eye, and dimmed: hidden, by their eye or a
    /// collection, or inside what is. After every edit, without building the rows again.
    pub(crate) fn restyle(&mut self, doc: &Document) {
        let mut above = core::mem::take(&mut self.dims);
        above.clear();
        for row in &mut self.list {
            let depth = usize::from(row.depth);
            above.resize(depth, false);
            let inside = depth.checked_sub(1).is_some_and(|parent| above[parent]);
            let (hidden, hides) = match row.target {
                Target::Object(object) => (
                    ops::visibility(doc, object)
                        .is_some_and(|shown| !shown.visible && !shown.linked),
                    doc.collections().hides(object),
                ),
                Target::Collection(id) => (
                    doc.collections()
                        .get(id)
                        .is_some_and(|found| !found.visible),
                    false,
                ),
                Target::Project
                | Target::Page(_)
                | Target::Paint { .. }
                | Target::Mark { .. }
                | Target::Linked { .. }
                | Target::Layer(_) => (false, false),
            };
            row.hidden = hidden;
            row.dimmed = inside || hidden || hides;
            above.push(row.dimmed);
        }
        self.dims = above;
    }

    /// The rows of what `object` holds at `depth`, under its row `parent`: the object an
    /// instance shows, then a path object's paints, top first, each stroke with its marks in
    /// their order. Their names come from the kinds as the rows show ([`super::look::items`]), but
    /// the linked data's, its source's.
    fn parts(&mut self, doc: &Document, object: NodeId, depth: u16, parent: u64) {
        let graph = doc.graph();
        if let Some(source) = ops::source_of(doc, object) {
            let name = graph.node(source).map_or("", |node| node.name.as_str());
            let linked = Target::Linked {
                instance: object,
                source,
            };
            self.push_under(parent, depth, linked, Kind::Linked, Guide::Line, name);
        }
        for paint in ops::paints(doc, object).rev() {
            let kind = paint_kind(doc, paint);
            let target = Target::Paint { object, paint };
            let key = self.push_under(parent, depth, target, kind, Guide::Line, "");
            let marks = ops::stroke_settings(doc, paint).map_or(0, |settings| settings.marks.len());
            for index in 0..u32::try_from(marks).unwrap_or(u32::MAX) {
                let mark = MarkRef {
                    stroke: paint,
                    index,
                };
                let target = Target::Mark { object, mark };
                self.push_under(key, depth + 1, target, Kind::Mark, Guide::Line, "");
            }
        }
    }

    /// Pushes a row under `parent`, its key mixed from `parent`'s and what it shows; returns
    /// the key.
    fn push_under(
        &mut self,
        parent: u64,
        depth: u16,
        target: Target,
        kind: Kind,
        guide: Guide,
        name: &str,
    ) -> u64 {
        let key = mix(parent ^ mix(identity(target)));
        self.push_keyed(key, depth, target, kind, guide, name);
        key
    }

    /// Pushes a row of key `key`; [`Rows::restyle`] works out whether it is hidden and dimmed.
    fn push_keyed(
        &mut self,
        key: u64,
        depth: u16,
        target: Target,
        kind: Kind,
        guide: Guide,
        name: &str,
    ) {
        let start = u32::try_from(self.names.len()).unwrap_or(u32::MAX);
        self.names.push_str(name);
        let end = u32::try_from(self.names.len()).unwrap_or(u32::MAX);
        self.list.push(Row {
            key,
            depth,
            target,
            kind,
            guide,
            badge: None,
            customized: false,
            hidden: false,
            dimmed: false,
            container: 0,
            name: (start, end),
        });
    }
}

/// What a row shows, as one number: its kind in the top byte.
fn identity(target: Target) -> u64 {
    match target {
        Target::Project => 1 << 56,
        Target::Collection(id) => (2 << 56) ^ id.0,
        Target::Object(id) => (3 << 56) ^ id.0,
        Target::Page(id) => (4 << 56) ^ id.0,
        Target::Paint { paint, .. } => (5 << 56) ^ paint.0,
        Target::Mark { mark, .. } => (6 << 56) ^ u64::from(mark.index),
        Target::Linked { source, .. } => (7 << 56) ^ source.0,
        Target::Layer(id) => (8 << 56) ^ id.0,
    }
}

/// Spreads the bits of `value` (`SplitMix64`'s finalizer): keys of nearby ids lie far apart.
const fn mix(value: u64) -> u64 {
    let mut z = value.wrapping_add(0x9E37_79B9_7F4A_7C15);
    z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    z ^ (z >> 31)
}

/// `a` before `b` by name, case left out, then by id: the alphabetical order of Carto and
/// Blender, the same every time.
pub(crate) fn by_name(doc: &Document, a: NodeId, b: NodeId) -> Ordering {
    let name = |id: NodeId| doc.graph().node(id).map_or("", |node| node.name.as_str());
    let (first, second) = (name(a), name(b));
    first
        .chars()
        .flat_map(char::to_lowercase)
        .cmp(second.chars().flat_map(char::to_lowercase))
        .then_with(|| first.cmp(second))
        .then_with(|| a.cmp(&b))
}

/// The icon of `object`: by what makes its geometry, or its own kind.
fn kind_of(doc: &Document, object: NodeId) -> Kind {
    object_kind(doc, object).unwrap_or(Kind::Path)
}

/// The icon of `node` when it is an object ([`kind_of`]), `None` when it is not.
fn object_kind(doc: &Document, node: NodeId) -> Option<Kind> {
    Some(match ops::type_of(doc, node)? {
        id if id == group_object::KIND.id => Kind::Group,
        id if id == instance_object::KIND.id => Kind::Instance,
        id if id == rectangle::KIND.id => Kind::Rectangle,
        id if id == ellipse::KIND.id => Kind::Ellipse,
        id if id == polygon::KIND.id => Kind::Polygon,
        _ => Kind::Path,
    })
}

/// The icon of `paint`, by its kind.
fn paint_kind(doc: &Document, paint: NodeId) -> Kind {
    match doc.graph().node(paint).map(|node| node.kind().id()) {
        Some(id) if id == stroke::KIND.id => Kind::Stroke,
        Some(id) if id == pattern_fill::KIND.id => Kind::PatternFill,
        Some(id) if id == instanced_fill::KIND.id => Kind::InstancedFill,
        _ => Kind::Fill,
    }
}
