//! Evaluation: the graph pulled into what the canvas draws, one [`Program`] per page (ADR 0028,
//! ADR 0029).
//!
//! - **Pulled** from the outputs a page needs, each node evaluated after its sources. A link
//!   that is invalid is ignored: its input's own value is used. Nodes of unknown kinds give
//!   nothing. A Swatch node gives the color its settings keep, its swatch's: recoloring a
//!   swatch sets those of its nodes, so that only they and what reads them evaluate again.
//! - **Cached by revision:** each output is kept with its node's revision and the versions of
//!   what it read, so an edit re-evaluates only what depends on it. Stroke outlines are kept by
//!   content (the geometry and the style, not the color), so recoloring a stroke outlines
//!   nothing; outlines placed in the world are kept by their outline and transform, so a
//!   recolored object keeps the very outline it had (the canvas keeps what it prepared from it).
//!   What reads an output is recorded once per structure of the graph, and a multi-input (a
//!   stack of thousands of layers) reads again only the sources that changed since.
//! - **Node groups** (ADR 0036): each use evaluates its group's graph in a scope of
//!   its own, with caches of its own, what enters the use being what the group's Group Input
//!   gives. An edit inside a group, or of what enters a use, evaluates again what depends on it.
//! - **World transforms** come from the chain each time: an object's space is its Parent input
//!   (its parent's world, by link), else its group's world, else the identity.
//! - **Layers** are a tree of draws, merges, blends and masks in world coordinates; a page's
//!   program flattens it into a DAG of steps, a layer shared by two consumers (an object used as
//!   a mask elsewhere) becoming one step.
//! - **Programs** are shared ([`Arc`]) and named by a revision: a page whose layers, size,
//!   background, position and clipping did not change keeps its program, revision included,
//!   without flattening it again, so the canvas sees at once that it has nothing to draw again.
//! - **Pages** lie at their position in the world, where their content is too: moving a page
//!   moves its objects ([`crate::ops::move_page`]). A page that clips its content shows it
//!   through a mask of its bounds.
//! - **Visibility:** an object hidden by itself or by a collection draws nothing.
//! - **Previews** ([`Evaluator::preview`]): what one object draws, as a program of its own over
//!   a transparent page that fits it, kept as pages' are. One hidden shows what it would draw.
//! - **Vignettes** ([`Previewer::vignette`]): what one paint paints on a swatch of its own, as
//!   a program kept as previews are. One muted shows what it would paint.
//! - **Inspections** ([`Previewer::inspect`], ADR 0037): what any socket gives, as the Node
//!   Graph shows it: the value itself, or a picture of what it draws kept as previews are, read
//!   in the scope of the uses of node groups an editor entered.
//! - **Strokes in pixels** ([`StrokeUnits::Viewport`]) are not outlined here: their step,
//!   [`ViewStroke`], carries the geometry placed in the world and the style in pixels, and the
//!   canvas outlines it for each view's zoom.

use std::collections::HashMap;
use std::hash::{Hash, Hasher};

use koebi_core::hash::{IdMap, IdSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Weak};

use koebi_core::LinearRgba;
use koebi_geom::{
    Affine, Cap, Contours, FillRule, Join, Path, Point, Rect, StrokeStyle, Transform, Vector,
};

use crate::document::Document;
use crate::graph::{Graph, KindRef, LinkId, LinkStatus, MergeEntry, NodeId, Settings, SocketRef};
use crate::instanced::InstancedRecipe;
use crate::kinds::{
    along_path, array, blend, coverage, document, group_object, instance_object, layer_coverage,
    mask, merge, page, path_object, swatch, transform,
};
use crate::transforms::{self, Placement};
use crate::value::{BlendMode, PatternAnchor, PatternClip, SocketValue, StrokeUnits, Value};

mod along;
mod arrays;
mod geometry;
mod inspect;
mod objects;
mod paints;
pub(crate) mod scopes;
mod sync;
mod vignettes;

pub use inspect::{Inspected, Inspection};
use scopes::{Scope, Within};

/// A filled outline in world coordinates, with its solid paint.
#[derive(Clone, Debug, PartialEq)]
pub struct Draw {
    /// The object it paints, which picking finds: an instance for what it shows of its source.
    pub object: Option<NodeId>,
    /// The outline.
    pub outline: Arc<Contours>,
    /// The line it outlines, in world coordinates, when it strokes one: what snapping and the
    /// pen's tracing read of a stroke, as of a [`ViewStroke`]'s geometry. `None` for a fill,
    /// whose outline is the geometry itself.
    pub line: Option<Arc<Contours>>,
    /// Its fill rule.
    pub rule: FillRule,
    /// Its color, linear with straight alpha.
    pub color: LinearRgba,
    /// Its opacity.
    pub opacity: f64,
}

/// A stroke whose lengths count the pixels of the view showing it: the canvas outlines its
/// geometry for each view, the style scaled by the view's document units per pixel, and fills
/// the outline with the non-zero rule.
#[derive(Clone, Debug, PartialEq)]
pub struct ViewStroke {
    /// The object it paints, which picking finds: an instance for what it shows of its source.
    pub object: Option<NodeId>,
    /// The stroked geometry, in world coordinates.
    pub geometry: Arc<Contours>,
    /// The style, its lengths in pixels.
    pub style: Arc<StrokeStyle>,
    /// Its color, linear with straight alpha.
    pub color: LinearRgba,
    /// Its opacity.
    pub opacity: f64,
}

/// Where a pattern's motifs go: the points `origin + i·a + j·b` for every whole `i` and `j`,
/// each motif mapped by `motif` (its rotation and scale, and the world's when the lattice
/// follows the object) and moved to its point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lattice {
    /// The point of `i = j = 0`.
    pub origin: Point,
    /// The first axis: its direction and pitch.
    pub a: Vector,
    /// The second axis.
    pub b: Vector,
    /// What maps a motif from its own space, before it moves to its point.
    pub motif: Affine,
}

impl Lattice {
    /// This lattice mapped by `transform`: its points and axes, and its motifs with them.
    #[must_use]
    pub fn transformed(self, transform: Affine) -> Self {
        let linear = Affine::translate(-transform.translation()) * transform;
        Self {
            origin: transform.apply(self.origin),
            a: transform.apply_vector(self.a),
            b: transform.apply_vector(self.b),
            motif: linear * self.motif,
        }
    }
}

/// A motif repeated on a lattice over a region of the world: the fill of a pattern. Cut at an
/// outline, it is the content of a mask whose coverage is that outline.
#[derive(Clone, Debug, PartialEq)]
pub struct PatternValue {
    /// The object it fills, which picking finds.
    pub object: Option<NodeId>,
    /// The motif, in its own space.
    pub motif: Arc<LayerValue>,
    /// Where the motifs go, in world coordinates.
    pub lattice: Lattice,
    /// What it is pinned to: the object's transform moves the lattice, or only the region.
    pub anchor: PatternAnchor,
    /// The region to fill: motifs whose point lies in it are drawn.
    pub bounds: Rect,
}

/// An instanced fill placed in the world: its recipe, generated over `bounds` (and `region`)
/// in the space `frame` maps to the world. Pinned to the object, that space is the object's;
/// pinned to the document, the world itself, the region moved there.
#[derive(Clone, Debug, PartialEq)]
pub struct InstancedValue {
    /// The object it fills, which picking finds.
    pub object: Option<NodeId>,
    /// What it generates.
    pub recipe: Arc<InstancedRecipe>,
    /// What maps the space it is generated in to the world.
    pub frame: Affine,
    /// What its layout is pinned to.
    pub anchor: PatternAnchor,
    /// The region generated over, in that space.
    pub bounds: Rect,
    /// The outline poses must lie in, in that space; the bounds alone without one.
    pub region: Option<Arc<Contours>>,
}

/// Evaluated renderable content.
#[derive(Clone, Debug, PartialEq)]
pub enum LayerValue {
    /// Nothing.
    Empty,
    /// A filled outline.
    Draw(Draw),
    /// A stroke outlined for each view.
    ViewStroke(ViewStroke),
    /// A motif repeated on a lattice.
    Pattern(PatternValue),
    /// Generated shapes and lines: flattened as what they generate.
    Instanced(InstancedValue),
    /// Layers composited in order, bottom first.
    Merge(Vec<(Arc<LayerValue>, MergeEntry)>),
    /// A source blended onto a backdrop.
    Blend {
        /// What lies below.
        backdrop: Arc<LayerValue>,
        /// What is blended.
        source: Arc<LayerValue>,
        /// How.
        mode: BlendMode,
        /// The source's opacity.
        opacity: f64,
        /// Whether the source composites on its own first.
        isolate: bool,
    },
    /// Content shown where a coverage is (or is not).
    Mask {
        /// The content.
        content: Arc<LayerValue>,
        /// Where it shows.
        coverage: Arc<CoverageValue>,
        /// Whether it shows outside instead.
        invert: bool,
    },
}

/// An evaluated mask.
#[derive(Clone, Debug, PartialEq)]
pub enum CoverageValue {
    /// Where an outline is filled, in world coordinates.
    Outline {
        /// The outline.
        outline: Arc<Contours>,
        /// Its fill rule.
        rule: FillRule,
    },
    /// A layer's opacity.
    Layer(Arc<LayerValue>),
}

/// An evaluated fill or stroke.
#[derive(Clone, Debug, PartialEq)]
pub enum PaintValue {
    /// A solid fill.
    Fill {
        /// Its color.
        color: LinearRgba,
        /// Its opacity.
        opacity: f64,
        /// Its fill rule.
        rule: FillRule,
        /// How it blends onto the paints below.
        blend: BlendMode,
    },
    /// A pattern: a motif on a lattice over the shape.
    Pattern {
        /// The motif, in its own space; `None` without one.
        motif: Option<Arc<LayerValue>>,
        /// The lattice's pitch along its two axes.
        spacing: Vector,
        /// Where its origin lies.
        phase: Vector,
        /// Its rotation.
        rotation: f64,
        /// Each motif's own rotation.
        motif_rotation: f64,
        /// Each motif's scale.
        scale: f64,
        /// Where it is cut.
        clip: PatternClip,
        /// What its lattice is pinned to.
        anchor: PatternAnchor,
        /// Its opacity.
        opacity: f64,
        /// How it blends onto the paints below.
        blend: BlendMode,
    },
    /// An instanced fill: shapes and lines generated over the shape.
    Instanced {
        /// What it generates.
        recipe: Arc<InstancedRecipe>,
        /// Where it is cut.
        clip: PatternClip,
        /// What its layout is pinned to.
        anchor: PatternAnchor,
        /// Its opacity.
        opacity: f64,
        /// How it blends onto the paints below.
        blend: BlendMode,
    },
    /// A stroke.
    Stroke {
        /// Its color.
        color: LinearRgba,
        /// Its opacity.
        opacity: f64,
        /// Its outline's style.
        style: StrokeStyle,
        /// What the style's lengths count.
        units: StrokeUnits,
        /// Its repeats and marks (its dashes are in the style).
        marks: Arc<crate::marks::StrokeSettings>,
        /// How it blends onto the paints below.
        blend: BlendMode,
    },
}

/// A step's index in its program.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct StepId(pub usize);

/// One layer of a merge step.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MergeInput {
    /// The step drawn.
    pub step: StepId,
    /// Its blend mode.
    pub blend: BlendMode,
    /// Its opacity.
    pub opacity: f64,
}

/// What a mask step shows through.
#[derive(Clone, Debug, PartialEq)]
pub enum StepCoverage {
    /// Where an outline is filled.
    Outline {
        /// The outline, in world coordinates.
        outline: Arc<Contours>,
        /// Its fill rule.
        rule: FillRule,
    },
    /// A step's opacity.
    Layer(StepId),
}

/// A step of a program, over prepared geometry in f64 document coordinates.
#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    /// A filled outline.
    Draw(Draw),
    /// A stroke outlined for each view.
    ViewStroke(ViewStroke),
    /// The step `motif` repeated on a lattice over `bounds`.
    Pattern {
        /// The object it fills.
        object: Option<NodeId>,
        /// The motif's step, in its own space.
        motif: StepId,
        /// Where the motifs go, in world coordinates.
        lattice: Lattice,
        /// The region to fill: motifs whose point lies in it are drawn.
        bounds: Rect,
    },
    /// Steps composited in order, bottom first.
    Merge(Vec<MergeInput>),
    /// A source blended onto a backdrop.
    Blend {
        /// What lies below.
        backdrop: StepId,
        /// What is blended.
        source: StepId,
        /// How.
        mode: BlendMode,
        /// The source's opacity.
        opacity: f64,
        /// Whether the source composites on its own first.
        isolate: bool,
    },
    /// Content shown where a coverage is (or is not).
    Mask {
        /// The content.
        content: StepId,
        /// Where it shows.
        coverage: StepCoverage,
        /// Whether it shows outside instead.
        invert: bool,
    },
}

/// What the canvas draws for one page: a DAG of steps, each after the steps it reads.
///
/// A program never changes once made. Its [revision](Program::revision) names it: no two
/// programs made in the process share one, and an evaluator gives a page whose content did not
/// change the same program again. Equality compares the content, not the revision.
#[derive(Clone, Debug)]
pub struct Program {
    revision: u64,
    page: NodeId,
    size: Vector,
    background: LinearRgba,
    position: Vector,
    clip: bool,
    steps: Vec<Step>,
    root: Option<StepId>,
}

/// The next program's revision: revisions are unique in the process.
static REVISIONS: AtomicU64 = AtomicU64::new(1);

/// The outputs a node's caches may hold: its declared ones, its pass-through ones,
/// [`UNMUTED`] and [`SHOWN`].
const OUTPUTS: usize = 64;

/// An object's layer as it draws when shown, whatever its eye and its collections say: what
/// its preview shows. An output without a socket, past those of every object kind, so that the
/// caches keep it as they keep the others; only objects compute it.
const SHOWN: usize = OUTPUTS - 1;

/// A paint's paint as it paints unmuted, whatever its mute says: what its vignette shows
/// ([`Previewer::vignette`]). An output without a socket, as [`SHOWN`] is; only paints compute
/// it.
const UNMUTED: usize = OUTPUTS - 2;
const _: () = assert!(UNMUTED < SHOWN, "two outputs without sockets");

impl Program {
    /// The program of page `page` of `size` over `background`: `steps`, each after those it
    /// reads, and the step of the whole page (`None` when it draws nothing). It takes a new
    /// revision. The page lies at the origin and does not clip; [`Program::placed`] says
    /// otherwise.
    pub fn new(
        page: NodeId,
        size: Vector,
        background: LinearRgba,
        steps: Vec<Step>,
        root: Option<StepId>,
    ) -> Self {
        Self {
            revision: REVISIONS.fetch_add(1, Ordering::Relaxed),
            page,
            size,
            background,
            position: Vector::ZERO,
            clip: false,
            steps,
            root,
        }
    }

    /// The same program, its page's top left corner at `position` in the world, its content
    /// shown only inside the page when `clip` is on (the steps already mask it: this says
    /// where, for picking).
    #[must_use]
    pub const fn placed(mut self, position: Vector, clip: bool) -> Self {
        self.position = position;
        self.clip = clip;
        self
    }

    /// What names this program: no other program made in the process shares it.
    pub fn revision(&self) -> u64 {
        self.revision
    }

    /// The page node.
    pub fn page(&self) -> NodeId {
        self.page
    }

    /// The page's size, in document units.
    pub fn size(&self) -> Vector {
        self.size
    }

    /// The page's background color, linear with straight alpha.
    pub fn background(&self) -> LinearRgba {
        self.background
    }

    /// The page's top left corner in the world.
    pub fn position(&self) -> Vector {
        self.position
    }

    /// The page in the world: its position and size.
    pub fn bounds(&self) -> Rect {
        page_bounds(self.position, self.size)
    }

    /// The page's bounds when its content shows only inside them.
    pub fn clip(&self) -> Option<Rect> {
        self.clip.then(|| self.bounds())
    }

    /// The steps, each after those it reads.
    pub fn steps(&self) -> &[Step] {
        &self.steps
    }

    /// The step of the whole page; `None` when it draws nothing.
    pub fn root(&self) -> Option<StepId> {
        self.root
    }
}

impl PartialEq for Program {
    fn eq(&self, other: &Self) -> bool {
        self.page == other.page
            && self.size == other.size
            && self.background == other.background
            && self.position == other.position
            && self.clip == other.clip
            && self.steps == other.steps
            && self.root == other.root
    }
}

/// An evaluated output.
#[derive(Clone, Debug)]
enum Out {
    None,
    Value(Value),
    Geometry(Arc<Contours>),
    Paint(Arc<PaintValue>),
    Layer(Arc<LayerValue>),
    Coverage(Arc<CoverageValue>),
    /// An object input's object, resolved (ADR 0042).
    Object(Arc<objects::Referred>),
}

impl Out {
    /// Whether `self` and `other` are the same output: equal values, or the very geometry,
    /// paint, layer or coverage.
    fn is_same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::None, Self::None) => true,
            (Self::Value(a), Self::Value(b)) => a == b,
            // An input's own geometry is made again each time it is read.
            (Self::Geometry(a), Self::Geometry(b)) => Arc::ptr_eq(a, b) || a == b,
            (Self::Paint(a), Self::Paint(b)) => Arc::ptr_eq(a, b),
            (Self::Layer(a), Self::Layer(b)) => Arc::ptr_eq(a, b),
            (Self::Coverage(a), Self::Coverage(b)) => Arc::ptr_eq(a, b),
            (Self::Object(a), Self::Object(b)) => Arc::ptr_eq(a, b),
            _ => false,
        }
    }
}

/// A cached output.
#[derive(Clone, Debug)]
struct Entry {
    revision: u64,
    /// Which computation gave it: one evaluator never gives two the same.
    version: u64,
    out: Out,
}

/// A multi-input's valid links, in order, and what each source gave when last read, with the
/// version of its output then: a source whose output kept its version is not read again.
#[derive(Clone, Debug, Default)]
struct Gathered {
    /// The graph structure the links were found in.
    structure: u64,
    links: Vec<(LinkId, SocketRef)>,
    outs: Vec<(u64, Out)>,
}

/// An output: a node and the output's index.
type Key = (NodeId, usize);

/// How many times things were evaluated, for tests and benchmarks.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Outputs computed, by node kind id.
    pub evaluated: HashMap<String, u64>,
    /// Stroke outlines computed.
    pub outlines: u64,
}

impl Stats {
    /// Outputs computed for kind `id`.
    pub fn of(&self, id: &str) -> u64 {
        self.evaluated.get(id).copied().unwrap_or(0)
    }
}

/// Evaluates documents, keeping its caches from one evaluation to the next.
#[derive(Clone, Debug)]
pub struct Evaluator {
    cache: IdMap<Key, Entry>,
    /// The version of the next output computed.
    versions: u64,
    /// What reads each output, recorded as they are pulled: what to mark again when it changes.
    consumers: IdMap<Key, IdSet<Key>>,
    /// Outputs to compute again.
    dirty: IdSet<Key>,
    /// Each multi-input's sources as last read.
    gathered: IdMap<Key, Gathered>,
    /// The graph's clock when the caches were last brought up to the document ([`Self::sync`]):
    /// nodes of a later revision changed since.
    seen: u64,
    /// The outputs being pulled: one met again lies on a cycle, and gives nothing.
    pulling: IdSet<Key>,
    /// The graph structure each output's readers were recorded for: links only change with it.
    registered: IdMap<Key, u64>,
    /// Stroke outlines, by geometry and style: the geometry kept, so its address names it.
    outlines: Kept<(usize, u64), (Arc<Contours>, Arc<Contours>)>,
    /// Outlines placed in the world, by the outline placed: it, the transform and the result.
    placed: PlacedOutlines,
    /// Where an Array's or an Along Path's copies lie, kept between them so that laying them
    /// out allocates once.
    placements: Vec<Affine>,
    /// Where an Along Path's copies lie along a subpath, in arc length, kept likewise.
    positions: Vec<f64>,
    /// Where each segment of the subpath an Along Path follows ends, kept likewise.
    ends: Vec<f64>,
    /// What instanced fills generated.
    generated: Generated,
    /// The links' statuses the last evaluation read: those of the graph's structure then.
    statuses: Option<Arc<std::collections::BTreeMap<LinkId, LinkStatus>>>,
    /// The collections the caches were last brought up to: what they hid is cached hidden.
    /// Apart from [`Self::stamp`], which the programs alone set: bounds bring the caches up too.
    collections: Option<crate::collection::Collections>,
    /// What the last programs were evaluated from: the graph's clock and structure, and the
    /// collections.
    stamp: Option<((u64, u64), crate::collection::Collections)>,
    /// The last programs, in the document's order.
    programs: Vec<Arc<Program>>,
    /// Each page's last program and the layer, size and background it was made from.
    pages: IdMap<NodeId, PageProgram>,
    /// Each previewed object's last preview and the layer it was made from.
    previews: IdMap<NodeId, ObjectPreview>,
    /// Each paint's last vignette and the paint it was made from.
    vignettes: IdMap<NodeId, vignettes::Vignette>,
    /// Each socket's last picture, and what it was made from ([`Previewer::inspect`]).
    pictures: IdMap<inspect::PictureKey, inspect::Pictured>,
    /// The scope of each use of a node group: its group's graph evaluated with what enters it.
    scopes: IdMap<NodeId, Scope>,
    /// Each object referred to as last resolved ([`objects`]), the same while it stays.
    resolved: IdMap<NodeId, objects::Resolved>,
    /// The steps the last page flattened: what the next one reserves.
    steps_hint: usize,
    /// The tolerance of stroke outlines, in document units.
    pub tolerance: f64,
    /// What was evaluated since the last [`Evaluator::reset_stats`].
    pub stats: Stats,
}

impl Default for Evaluator {
    fn default() -> Self {
        Self {
            cache: IdMap::default(),
            versions: 1,
            consumers: IdMap::default(),
            dirty: IdSet::default(),
            gathered: IdMap::default(),
            seen: 0,
            pulling: IdSet::default(),
            registered: IdMap::default(),
            outlines: Kept::default(),
            placed: PlacedOutlines::default(),
            placements: Vec::new(),
            positions: Vec::new(),
            ends: Vec::new(),
            generated: Generated::default(),
            statuses: None,
            collections: None,
            stamp: None,
            programs: Vec::new(),
            pages: IdMap::default(),
            previews: IdMap::default(),
            vignettes: IdMap::default(),
            pictures: IdMap::default(),
            scopes: IdMap::default(),
            resolved: IdMap::default(),
            steps_hint: 0,
            tolerance: 1e-3,
            stats: Stats::default(),
        }
    }
}

/// The context of one evaluation: the document, the graph evaluated and its links' statuses,
/// and inside a use of a node group, what enters the use (ADR 0036).
struct Context<'a> {
    doc: &'a Document,
    /// The graph evaluated, and those around it.
    within: Within<'a>,
    statuses: Arc<std::collections::BTreeMap<LinkId, LinkStatus>>,
    /// What enters the use whose group's graph this is, by input: what its Group Input gives.
    /// Empty for the document's graph.
    arguments: &'a [Out],
    /// The path object whose geometry each argument is, when it is one's
    /// ([`scopes::owner`]).
    owners: &'a [Option<NodeId>],
}

impl<'a> Context<'a> {
    /// The graph evaluated: the document's, or a group's inside one of its uses.
    const fn graph(&self) -> &'a Graph {
        self.within.graph
    }
}

impl Evaluator {
    /// An evaluator with empty caches.
    pub fn new() -> Self {
        Self::default()
    }

    /// Forgets the counts in [`Self::stats`].
    pub fn reset_stats(&mut self) {
        self.stats = Stats::default();
    }

    /// The program of every page of `doc`, in the document's order. Asking again when nothing
    /// changed costs a comparison and allocates nothing; a page whose content did not change
    /// keeps its program.
    pub fn programs(&mut self, doc: &Document) -> &[Arc<Program>] {
        let graph = doc.graph();
        let stamp = (graph.clock(), graph.structure());
        let unchanged = self
            .stamp
            .as_ref()
            .is_some_and(|(last, collections)| *last == stamp && collections == doc.collections());
        if !unchanged {
            self.update(doc);
        }
        &self.programs
    }

    /// The bounds of what `object` shows in the world, as the programs draw it: its fills'
    /// outlines, its strokes' geometry (their widths count the pixels of a view), the regions its
    /// patterns and instanced fills fill. A group's are its members', an instance's its
    /// source's where it shows it. `None` when it shows nothing, or is not an object. What it
    /// evaluates stays in the caches.
    pub fn bounds(&mut self, doc: &Document, object: NodeId) -> Option<Rect> {
        let layer = transforms::placement(doc.graph(), object)?.layer;
        let context = self.sync(doc);
        match self.pull(&context, object, layer).0 {
            Out::Layer(layer) => layer_bounds(&layer),
            _ => None,
        }
    }

    /// What `object` draws, as a list's row shows it small: a program of its own
    /// ([`Program::page`] is the object), over a transparent page that its bounds fill, a
    /// group's members drawn with it. An object hidden by its eye or by a collection shows what
    /// it would draw shown. `None` when it draws nothing, or is not an object.
    ///
    /// Asking again when nothing it draws changed gives the same program, revision included,
    /// and allocates nothing: the canvas draws it again only when it changed.
    pub fn preview(&mut self, doc: &Document, object: NodeId) -> Option<Arc<Program>> {
        self.previewer(doc).preview(object)
    }

    /// What gives the previews of several objects of `doc` ([`Previewer::preview`]), the
    /// vignettes of its paints ([`Previewer::vignette`]) and what its sockets give
    /// ([`Previewer::inspect`]), the document's changes taken in once for them all: what rows
    /// and nodes in sight ask for each frame.
    pub fn previewer<'a>(&'a mut self, doc: &'a Document) -> Previewer<'a> {
        let context = self.sync(doc);
        Previewer {
            evaluator: self,
            context,
        }
    }

    /// The bounds of path object `object`'s geometry in its own space, before its transform:
    /// its outline's, strokes left out. `None` when it has no geometry, or is not a path object.
    /// What it evaluates stays in the caches.
    pub fn geometry_bounds(&mut self, doc: &Document, object: NodeId) -> Option<Rect> {
        if !transforms::is_kind(doc.graph(), object, path_object::KIND.id) {
            return None;
        }
        let context = self.sync(doc);
        match self
            .pull(&context, object, path_object::LOCAL_GEOMETRY.index())
            .0
        {
            Out::Geometry(geometry) => Some(geometry.bounds()).filter(|bounds| !bounds.is_empty()),
            _ => None,
        }
    }

    /// Evaluates `doc` again after a change.
    fn update(&mut self, doc: &Document) {
        let graph = doc.graph();
        let stamp = (graph.clock(), graph.structure());
        let context = self.sync(doc);
        self.evaluate(&context);
        self.stamp = Some((stamp, doc.collections().clone()));
        // What no output holds any more: outlines of geometry gone, pages removed.
        self.forget_dead(graph);
        let programs = &self.programs;
        self.pages
            .retain(|page, _| programs.iter().any(|program| program.page == *page));
        self.previews
            .retain(|object, _| transforms::placement(graph, *object).is_some());
        self.vignettes
            .retain(|paint, _| paints::is_paint(graph, *paint));
        self.resolved
            .retain(|object, _| transforms::placement(graph, *object).is_some());
    }

    fn evaluate(&mut self, context: &Context<'_>) {
        self.programs.clear();
        let doc = context.doc;
        let Some(output) = doc
            .graph()
            .nodes()
            .find(|node| node.kind().id() == document::KIND.id)
            .map(crate::Node::id)
        else {
            return;
        };
        let pages: Vec<NodeId> =
            valid_links(context, SocketRef::new(output, document::PAGES.index()))
                .filter(|(_, from)| is(context, from.node, page::KIND.id))
                .map(|(_, from)| from.node)
                .collect();
        for page_node in pages {
            let program = self.program(context, page_node);
            self.programs.push(program);
        }
    }

    /// The program of page `node`: its last one when its layer, size and background are the
    /// same.
    fn program(&mut self, context: &Context<'_>, node: NodeId) -> Arc<Program> {
        let size = match self.input(context, node, page::SIZE.index()) {
            Out::Value(Value::Vector(size)) => size,
            _ => Vector::new(297.0, 210.0),
        };
        let background = match self.input(context, node, page::BACKGROUND.index()) {
            Out::Value(Value::Color(color)) => color,
            _ => LinearRgba::new(1.0, 1.0, 1.0, 1.0),
        };
        let position = match self.input(context, node, page::POSITION.index()) {
            Out::Value(Value::Vector(position)) => position,
            _ => Vector::ZERO,
        };
        let clip = matches!(
            self.input(context, node, page::CLIP.index()),
            Out::Value(Value::Bool(true))
        );
        let layer = match self.pull(context, node, page::PAGE.index()).0 {
            Out::Layer(layer) => Some(layer),
            _ => None,
        };
        if let Some(last) = self.pages.get(&node)
            && last.size == size
            && last.background == background
            && last.position == position
            && last.clip == clip
            && match (&last.layer, &layer) {
                (Some(old), Some(new)) => Arc::ptr_eq(old, new),
                (None, None) => true,
                _ => false,
            }
        {
            return Arc::clone(&last.program);
        }
        self.generated.tolerance = self.tolerance;
        let mut steps = Vec::with_capacity(self.steps_hint);
        let mut seen = IdMap::default();
        seen.reserve(self.steps_hint * 2);
        let mut root = layer
            .as_ref()
            .and_then(|layer| flatten(layer, &mut steps, &mut seen, &mut self.generated));
        if clip && let Some(content) = root {
            // Shown only inside the page.
            steps.push(Step::Mask {
                content,
                coverage: StepCoverage::Outline {
                    outline: Arc::new(Path::rectangle(page_bounds(position, size)).contours()),
                    rule: FillRule::NonZero,
                },
                invert: false,
            });
            root = Some(StepId(steps.len() - 1));
        }
        self.steps_hint = steps.len();
        let program =
            Arc::new(Program::new(node, size, background, steps, root).placed(position, clip));
        self.pages.insert(
            node,
            PageProgram {
                layer,
                size,
                background,
                position,
                clip,
                program: Arc::clone(&program),
            },
        );
        program
    }

    /// Output `output` of `node`: from the cache unless something it reads changed.
    fn pull(&mut self, context: &Context<'_>, node: NodeId, output: usize) -> (Out, u64) {
        let key = (node, output);
        let Some(current) = context.graph().node(node) else {
            return (Out::None, 0);
        };
        let revision = current.revision();
        if let Some(entry) = self.cache.get(&key)
            && entry.revision == revision
            && !self.dirty.contains(&key)
        {
            return (entry.out.clone(), 0);
        }
        if !self.pulling.insert(key) {
            return (Out::None, 0);
        }
        // Who reads what: its sources, and what reaches it outside links (a group's world).
        // Links change only with the graph's structure: recorded once for each.
        let structure = context.graph().structure();
        if self.registered.get(&key) != Some(&structure) {
            let reads = dependencies(context, node, output);
            for &index in &reads.inputs {
                let input = SocketRef::new(node, index);
                let sources: Vec<SocketRef> =
                    valid_links(context, input).map(|(_, from)| from).collect();
                for from in &sources {
                    self.consumers
                        .entry((from.node, from.index))
                        .or_default()
                        .insert(key);
                }
                // An object referred to is read as its outputs are (ADR 0042).
                if sources.is_empty()
                    && let Some(object) = context.graph().reference(input)
                {
                    let mut reads = Vec::new();
                    objects::referred_keys(context, object, &mut reads);
                    for read in reads {
                        self.consumers.entry(read).or_default().insert(key);
                    }
                }
            }
            let graph = context.graph();
            if reads.world
                && let Some(holder) = transforms::holder(graph, node)
                && let Some(sockets) = transforms::placement(graph, holder)
            {
                let world = (holder, sockets.world);
                self.consumers.entry(world).or_default().insert(key);
            }
            self.registered.insert(key, structure);
        }
        let out = self.compute(context, node, output);
        self.pulling.remove(&key);
        *self
            .stats
            .evaluated
            .entry(current.kind().id().to_owned())
            .or_default() += 1;
        self.dirty.remove(&key);
        let version = self.versions;
        self.versions += 1;
        self.cache.insert(
            key,
            Entry {
                revision,
                version,
                out: out.clone(),
            },
        );
        (out, 0)
    }

    /// The value of single input `index` of `node`: its valid link's source, converted, or its
    /// own value.
    fn input(&mut self, context: &Context<'_>, node: NodeId, index: usize) -> Out {
        let link = valid_links(context, SocketRef::new(node, index)).next();
        if let Some((id, from)) = link {
            let out = self.pull(context, from.node, from.index).0;
            return match (out, context.statuses.get(&id)) {
                (Out::Value(value), Some(LinkStatus::Valid(conversion))) => {
                    conversion.apply(&value).map_or(Out::None, Out::Value)
                }
                (other, _) => other,
            };
        }
        match context.graph().node(node).and_then(|n| n.input(index)) {
            Some(Value::None) | None => Out::None,
            Some(Value::Geometry(path)) => Out::Geometry(Arc::new(path.0.contours())),
            Some(Value::Object(_)) => self.referred(context, node, index),
            Some(value) => Out::Value(value.clone()),
        }
    }

    /// The values of multi-input `index` of `node`, from its valid links in order. Only the
    /// sources that changed since the last read are read again: a stack of thousands of layers
    /// where one changed reads one.
    fn inputs(&mut self, context: &Context<'_>, node: NodeId, index: usize) -> Vec<(LinkId, Out)> {
        let structure = context.graph().structure();
        let mut gathered = match self.gathered.remove(&(node, index)) {
            Some(gathered) if gathered.structure == structure => gathered,
            _ => Gathered {
                structure,
                links: valid_links(context, SocketRef::new(node, index)).collect(),
                outs: Vec::new(),
            },
        };
        let known = gathered.outs.len() == gathered.links.len();
        if !known {
            gathered.outs.clear();
        }
        for (at, &(_, from)) in gathered.links.iter().enumerate() {
            let key = (from.node, from.index);
            let version = |this: &Self| this.cache.get(&key).map(|entry| entry.version);
            if known && !self.dirty.contains(&key) && version(self) == Some(gathered.outs[at].0) {
                continue;
            }
            let out = self.pull(context, from.node, from.index).0;
            let read = (version(self).unwrap_or(0), out);
            if known {
                gathered.outs[at] = read;
            } else {
                gathered.outs.push(read);
            }
        }
        let values = gathered
            .links
            .iter()
            .zip(&gathered.outs)
            .map(|(&(id, _), (_, out))| (id, out.clone()))
            .collect();
        self.gathered.insert((node, index), gathered);
        values
    }

    fn value<T: SocketValue>(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        index: usize,
    ) -> Option<T> {
        match self.input(context, node, index) {
            Out::Value(value) => T::from_value(&value),
            _ => None,
        }
    }

    fn compute(&mut self, context: &Context<'_>, node: NodeId, output: usize) -> Out {
        let Some(current) = context.graph().node(node) else {
            return Out::None;
        };
        // Groups hold no object (ADR 0036): one a file put there gives nothing.
        if context.within.group.is_some() && transforms::placement(context.graph(), node).is_some()
        {
            return Out::None;
        }
        if let KindRef::Static(kind) = current.kind() {
            if output == SHOWN && transforms::placement(context.graph(), node).is_some() {
                return self.object(context, node, output);
            }
            if output == UNMUTED {
                return self
                    .paint_value(context, node, kind.id)
                    .map_or(Out::None, |paint| Out::Paint(Arc::new(paint)));
            }
            // A pass-through output carries its input's value.
            if output >= kind.outputs.len() {
                let input = kind.passed_through(output);
                return input.map_or(Out::None, |index| self.input(context, node, index));
            }
        }
        // A muted node gives what its input of the output's type takes, or nothing. Its
        // dependencies stay all its inputs ([`dependencies`]): read once per structure, they
        // must hold once it is unmuted.
        if current.is_muted() {
            let input = current.kind().muted_input(output);
            return input.map_or(Out::None, |index| self.input(context, node, index));
        }
        let kind = match current.kind() {
            KindRef::Static(kind) => *kind,
            KindRef::Group { .. } => return self.group_use(context, node, output),
            KindRef::GroupInput(_) => {
                return context.arguments.get(output).cloned().unwrap_or(Out::None);
            }
            KindRef::GroupOutput(_) | KindRef::Opaque(_) => return Out::None,
        };
        let id = kind.id;
        if id == crate::kinds::object_info::KIND.id {
            return self.object_info(context, node, output);
        }
        let float = |this: &mut Self, index: usize, default: f64| {
            this.value::<f64>(context, node, index).unwrap_or(default)
        };
        let vector = |this: &mut Self, index: usize, default: Vector| {
            this.value::<Vector>(context, node, index)
                .unwrap_or(default)
        };
        // A Switch passes on what its chosen input takes, whatever it is: a layer as a number.
        if crate::kinds::switch::is_switch(kind) {
            let switch = crate::kinds::switch::float::SWITCH.index();
            let on = self.value::<bool>(context, node, switch).unwrap_or(false);
            return self.input(context, node, crate::kinds::switch::chosen(on));
        }
        // What the graph alone decides, as what an editor shows reads it.
        if crate::kinds::computes(kind) {
            let computed = crate::kinds::computed(kind, output, |index| {
                match self.input(context, node, index) {
                    Out::Value(value) => Some(value),
                    _ => None,
                }
            });
            return computed.map_or(Out::None, Out::Value);
        }
        if id == swatch::KIND.id {
            return match current.settings {
                Settings::Swatch { color, .. } => Out::Value(Value::Color(color)),
                _ => Out::None,
            };
        }
        if id == transform::KIND.id {
            let local = Transform {
                location: vector(self, transform::LOCATION.index(), Vector::ZERO),
                rotation: float(self, transform::ROTATION.index(), 0.0),
                scale: vector(self, transform::SCALE.index(), Vector::new(1.0, 1.0)),
            };
            return Out::Value(Value::Transform(local.to_affine()));
        }
        if let Some(geometry) = self.geometry_value(context, node, id) {
            return geometry;
        }
        if id == array::KIND.id {
            return self.array_value(context, node);
        }
        if id == along_path::KIND.id {
            return self.along_value(context, node);
        }
        if let Some(paint) = self.paint_value(context, node, id) {
            return Out::Paint(Arc::new(paint));
        }
        if id == merge::KIND.id {
            let entries = match &current.settings {
                Settings::Merge(entries) => Some(entries),
                _ => None,
            };
            let entry = |link: &LinkId| {
                entries
                    .and_then(|entries| entries.get(link).copied())
                    .unwrap_or_default()
            };
            let layers = self
                .inputs(context, node, merge::LAYERS.index())
                .into_iter()
                .filter_map(|(link, out)| match out {
                    Out::Layer(layer) => Some((layer, entry(&link))),
                    _ => None,
                })
                .collect();
            return Out::Layer(Arc::new(LayerValue::Merge(layers)));
        }
        if id == blend::KIND.id {
            let layer = |this: &mut Self, index: usize| match this.input(context, node, index) {
                Out::Layer(layer) => layer,
                _ => Arc::new(LayerValue::Empty),
            };
            return Out::Layer(Arc::new(LayerValue::Blend {
                backdrop: layer(self, blend::BACKDROP.index()),
                source: layer(self, blend::SOURCE.index()),
                mode: self
                    .value(context, node, blend::MODE.index())
                    .unwrap_or_default(),
                opacity: float(self, blend::OPACITY.index(), 1.0),
                isolate: self
                    .value(context, node, blend::ISOLATE.index())
                    .unwrap_or(false),
            }));
        }
        if id == mask::KIND.id {
            let content = match self.input(context, node, mask::CONTENT.index()) {
                Out::Layer(layer) => layer,
                _ => Arc::new(LayerValue::Empty),
            };
            let invert = self
                .value(context, node, mask::INVERT.index())
                .unwrap_or(false);
            return match self.input(context, node, mask::COVERAGE.index()) {
                Out::Coverage(coverage) => Out::Layer(Arc::new(LayerValue::Mask {
                    content,
                    coverage,
                    invert,
                })),
                // No coverage: nothing shows, or everything when inverted.
                _ if invert => Out::Layer(content),
                _ => Out::Layer(Arc::new(LayerValue::Empty)),
            };
        }
        if id == coverage::KIND.id {
            let rule = self
                .value(context, node, coverage::RULE.index())
                .unwrap_or_default();
            return match self.input(context, node, coverage::GEOMETRY.index()) {
                Out::Geometry(outline) => {
                    Out::Coverage(Arc::new(CoverageValue::Outline { outline, rule }))
                }
                _ => Out::None,
            };
        }
        if id == layer_coverage::KIND.id {
            return match self.input(context, node, layer_coverage::LAYER.index()) {
                Out::Layer(layer) => Out::Coverage(Arc::new(CoverageValue::Layer(layer))),
                _ => Out::None,
            };
        }
        if id == page::KIND.id {
            return self.input(context, node, page::CONTENT.index());
        }
        if transforms::placement(context.graph(), node).is_some() {
            return self.object(context, node, output);
        }
        Out::None
    }

    /// An object's outputs.
    fn object(&mut self, context: &Context<'_>, node: NodeId, output: usize) -> Out {
        let graph = context.graph();
        let Some(sockets) = transforms::placement(graph, node) else {
            return Out::None;
        };
        let is_path = is(context, node, path_object::KIND.id);
        if output == sockets.world {
            return Out::Value(Value::Transform(self.world(context, node)));
        }
        if is_path && output == path_object::LOCAL_GEOMETRY.index() {
            return self.input(context, node, path_object::GEOMETRY.index());
        }
        if is_path && output == path_object::WORLD_GEOMETRY.index() {
            let world = self.world(context, node);
            return match self.input(context, node, path_object::GEOMETRY.index()) {
                Out::Geometry(contours) => Out::Geometry(Arc::new(contours.transformed(world))),
                other => other,
            };
        }
        if Some(output) == sockets.local_layer {
            return Out::Layer(self.local_held(context, node, sockets));
        }
        if is_path && output == path_object::DRAWING.index() {
            return Out::Layer(self.local_layer(context, node));
        }
        if output != sockets.layer && output != SHOWN {
            return Out::None;
        }
        // The layer, placed in the world: nothing when hidden, but for its preview.
        if output == sockets.layer {
            let visible = self
                .value::<bool>(context, node, sockets.visible)
                .unwrap_or(true);
            if !visible || context.doc.collections().hides(node) {
                return Out::Layer(Arc::new(LayerValue::Empty));
            }
        }
        let opacity = self
            .value::<f64>(context, node, sockets.opacity)
            .unwrap_or(1.0);
        let drawn = self.drawn(context, node);
        let placed = self.held(context, node, sockets, drawn);
        if (opacity - 1.0).abs() < f64::EPSILON {
            Out::Layer(placed)
        } else {
            let entry = MergeEntry {
                opacity,
                ..MergeEntry::default()
            };
            Out::Layer(Arc::new(LayerValue::Merge(vec![(placed, entry)])))
        }
    }

    /// What object `node` draws in the world, what it clips and its masks aside: what a path
    /// object shows, what an instance shows of its source, what a group's stack draws.
    fn drawn(&mut self, context: &Context<'_>, node: NodeId) -> Arc<LayerValue> {
        // A group's members are placed in the world already, its transform with them.
        if is(context, node, group_object::KIND.id) {
            return self.content(context, node);
        }
        // An instance's draws are its own: picking what it shows finds it.
        let (local, object) = if is(context, node, path_object::KIND.id) {
            (self.arranged(context, node), None)
        } else {
            match self.input(context, node, instance_object::SOURCE.index()) {
                Out::Layer(layer) => (layer, Some(node)),
                _ => return Arc::new(LayerValue::Empty),
            }
        };
        let world = self.world(context, node);
        Arc::new(transformed(&local, (world, None), object, &mut self.placed))
    }

    /// What the stack of group `node` draws in the world: when the group clips to its first
    /// child, the layers above its bottom one inside that one's coverage.
    fn content(&mut self, context: &Context<'_>, node: NodeId) -> Arc<LayerValue> {
        let Out::Layer(content) = self.input(context, node, group_object::CONTENT.index()) else {
            return Arc::new(LayerValue::Empty);
        };
        let clips = self
            .value::<bool>(context, node, group_object::CLIP.index())
            .unwrap_or(false);
        if clips
            && let LayerValue::Merge(layers) = content.as_ref()
            && let [bottom, above @ ..] = layers.as_slice()
            && !above.is_empty()
        {
            return clipped_over(bottom.clone(), above);
        }
        content
    }

    /// The layer of `node`, a path or group object, in its own space, what it clips and its
    /// masks with it: gathered in the world, then brought back. When its world transform has no
    /// inverse, what a path object shows alone ([`Self::arranged`]), as when it holds nothing;
    /// nothing of a group, whose members lie in the world.
    fn local_held(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        sockets: Placement,
    ) -> Arc<LayerValue> {
        let is_path = is(context, node, path_object::KIND.id);
        if is_path && !holds(context, node, sockets) {
            return self.arranged(context, node);
        }
        let Some(inverse) = self.world(context, node).inverse() else {
            return if is_path {
                self.arranged(context, node)
            } else {
                Arc::new(LayerValue::Empty)
            };
        };
        let drawn = self.drawn(context, node);
        let held = self.held(context, node, sockets, drawn);
        Arc::new(transformed(&held, (inverse, None), None, &mut self.placed))
    }

    /// `drawn`, what object `node` draws in the world, with what it holds (ADR 0028, *Masks
    /// and clips*): what it clips over it, inside its coverage, then its masks in order. Masks
    /// that draw nothing are left out.
    fn held(
        &mut self,
        context: &Context<'_>,
        node: NodeId,
        sockets: Placement,
        drawn: Arc<LayerValue>,
    ) -> Arc<LayerValue> {
        let mut layer = drawn;
        if let Out::Layer(content) = self.input(context, node, sockets.clipped)
            && layer_bounds(&content).is_some()
        {
            let layers = match content.as_ref() {
                LayerValue::Merge(layers) => layers.clone(),
                _ => vec![(content, MergeEntry::default())],
            };
            layer = clipped_over((layer, MergeEntry::default()), &layers);
        }
        for (_, mask) in self.inputs(context, node, sockets.masks) {
            if let Out::Coverage(coverage) = mask
                && covers(&coverage)
            {
                layer = Arc::new(LayerValue::Mask {
                    content: layer,
                    coverage,
                    invert: false,
                });
            }
        }
        layer
    }

    /// What path object `node` shows in its own space, what it holds aside: what its
    /// instancing chain gives, or else what it draws.
    fn arranged(&mut self, context: &Context<'_>, node: NodeId) -> Arc<LayerValue> {
        match self.input(context, node, path_object::ARRANGED.index()) {
            Out::Layer(layer) => layer,
            _ => self.local_layer(context, node),
        }
    }

    /// A path object's paints over its geometry, in its own space.
    fn local_layer(&mut self, context: &Context<'_>, node: NodeId) -> Arc<LayerValue> {
        let Out::Geometry(geometry) = self.input(context, node, path_object::GEOMETRY.index())
        else {
            return Arc::new(LayerValue::Empty);
        };
        let paints = self.inputs(context, node, path_object::PAINTS.index());
        // The widest stroke in document units: where a pattern cut at a stroke's edge meets it.
        let widest = paints
            .iter()
            .filter_map(|(_, paint)| match paint {
                Out::Paint(paint) => match paint.as_ref() {
                    PaintValue::Stroke {
                        style,
                        units: StrokeUnits::Document,
                        ..
                    } => Some(style.clone()),
                    _ => None,
                },
                _ => None,
            })
            .max_by(|a, b| a.width.abs().total_cmp(&b.width.abs()));
        let mut layers = Vec::with_capacity(paints.len());
        for (_, paint) in paints {
            let Out::Paint(paint) = paint else {
                continue;
            };
            if let Some(layer) = self.paint_layer(node, &geometry, &paint, widest.as_ref()) {
                layers.push(layer);
            }
        }
        Arc::new(LayerValue::Merge(layers))
    }

    /// The outline of `geometry` stroked in `style`, from the cache when the same geometry was
    /// stroked in the same style (the color does not count).
    fn outline(&mut self, geometry: &Arc<Contours>, style: &StrokeStyle) -> Arc<Contours> {
        let key = (
            Arc::as_ptr(geometry) as usize,
            style_key(style, self.tolerance),
        );
        if let Some((kept, outline)) = self.outlines.entries.get(&key)
            && Arc::ptr_eq(kept, geometry)
        {
            return outline.clone();
        }
        self.stats.outlines += 1;
        let outline = Arc::new(koebi_geom::outline(geometry, style, self.tolerance));
        self.outlines
            .entries
            .insert(key, (geometry.clone(), outline.clone()));
        outline
    }

    /// An object's world transform: its space (its Parent input when linked, else its group's
    /// world, else the identity), its parent inverse and its own transform.
    fn world(&mut self, context: &Context<'_>, node: NodeId) -> Affine {
        let graph = context.graph();
        let Some(sockets) = transforms::placement(graph, node) else {
            return Affine::IDENTITY;
        };
        let placement = self.placement(context, node);
        let parented = valid_links(context, SocketRef::new(node, sockets.parent))
            .next()
            .is_some();
        let space = if parented {
            self.value::<Affine>(context, node, sockets.parent)
                .unwrap_or(Affine::IDENTITY)
        } else if let Some(holder) = transforms::holder(graph, node)
            && let Some(sockets) = transforms::placement(graph, holder)
        {
            match self.pull(context, holder, sockets.world).0 {
                Out::Value(Value::Transform(world)) => world,
                _ => Affine::IDENTITY,
            }
        } else {
            Affine::IDENTITY
        };
        space * placement
    }
}

/// What an output reads.
struct Reads {
    /// Its node's inputs.
    inputs: Vec<usize>,
    /// Its object's world transform, so its group's.
    world: bool,
}

/// What output `output` of `node` reads: all its node's inputs, except for a pass-through
/// output, which reads its input, and objects, whose world transform reads only their
/// placement (a group's layer would read its members, which read its world), and whose own
/// layers and geometry read what they use.
fn dependencies(context: &Context<'_>, node: NodeId, output: usize) -> Reads {
    let graph = context.graph();
    if let Some(KindRef::Static(kind)) = graph.node(node).map(crate::Node::kind)
        && let Some(input) = kind.passed_through(output)
    {
        return Reads {
            inputs: vec![input],
            world: false,
        };
    }
    let count = graph.node(node).map_or(0, |n| n.kind().input_count());
    let all = Reads {
        inputs: (0..count).collect(),
        world: false,
    };
    let Some(sockets) = transforms::placement(graph, node) else {
        return all;
    };
    let placement = vec![
        sockets.location,
        sockets.rotation,
        sockets.scale,
        sockets.parent,
    ];
    let is_group = transforms::is_kind(graph, node, group_object::KIND.id);
    let is_path = transforms::is_kind(graph, node, path_object::KIND.id);
    // What a group draws, what it clips and its masks with it.
    let group_drawing = [
        group_object::CONTENT.index(),
        group_object::CLIP.index(),
        sockets.clipped,
        sockets.masks,
    ];
    if output == sockets.world {
        Reads {
            inputs: placement,
            world: true,
        }
    } else if is_group && Some(output) == sockets.local_layer {
        // Gathered in the world, then brought back: a group moving without what it holds, which
        // follows other objects, shows it elsewhere in its own space.
        Reads {
            inputs: [&group_drawing[..], &placement].concat(),
            world: true,
        }
    } else if (output == sockets.layer || output == SHOWN) && is_group {
        Reads {
            inputs: [&group_drawing[..], &[sockets.opacity, sockets.visible]].concat(),
            world: false,
        }
    } else if output == sockets.layer || output == SHOWN {
        Reads { world: true, ..all }
    } else if is_path && output == path_object::LOCAL_LAYER.index() && holds(context, node, sockets)
    {
        // Gathered in the world, then brought back.
        Reads { world: true, ..all }
    } else if is_path && output == path_object::LOCAL_LAYER.index() {
        // What it draws, or what its arrays make of it.
        Reads {
            inputs: vec![
                path_object::GEOMETRY.index(),
                path_object::PAINTS.index(),
                path_object::ARRANGED.index(),
            ],
            world: false,
        }
    } else if is_path
        && (output == path_object::DRAWING.index() || output == path_object::LOCAL_GEOMETRY.index())
    {
        Reads {
            inputs: vec![path_object::GEOMETRY.index(), path_object::PAINTS.index()],
            world: false,
        }
    } else {
        Reads { world: true, ..all }
    }
}

/// Whether object `node` holds something: a valid link into what it clips or its masks.
fn holds(context: &Context<'_>, node: NodeId, sockets: Placement) -> bool {
    let linked = |index: usize| {
        valid_links(context, SocketRef::new(node, index))
            .next()
            .is_some()
    };
    linked(sockets.clipped) || linked(sockets.masks)
}

/// `base` with `layers` over it, each shown only where `base` covers and compositing onto what
/// lies below it as it would unclipped: its blend mode and opacity kept. Over a hidden base,
/// they hide with it.
fn clipped_over(
    base: (Arc<LayerValue>, MergeEntry),
    layers: &[(Arc<LayerValue>, MergeEntry)],
) -> Arc<LayerValue> {
    if !base.1.visible {
        return Arc::new(LayerValue::Merge(vec![base]));
    }
    let coverage = coverage_of(&base.0);
    let mut merged = Vec::with_capacity(layers.len() + 1);
    merged.push(base);
    merged.extend(layers.iter().map(|(layer, entry)| {
        let masked = LayerValue::Mask {
            content: Arc::clone(layer),
            coverage: Arc::clone(&coverage),
            invert: false,
        };
        (Arc::new(masked), *entry)
    }));
    Arc::new(LayerValue::Merge(merged))
}

/// Where `layer` covers: its outline, exact, when it is a single opaque fill (merged alone as
/// it is); else its opacity.
fn coverage_of(layer: &Arc<LayerValue>) -> Arc<CoverageValue> {
    let mut drawn = layer.as_ref();
    while let LayerValue::Merge(layers) = drawn
        && let [(inner, entry)] = layers.as_slice()
        && *entry == MergeEntry::default()
    {
        drawn = inner;
    }
    Arc::new(match drawn {
        LayerValue::Draw(draw) if draw.color.a >= 1.0 && draw.opacity >= 1.0 => {
            CoverageValue::Outline {
                outline: Arc::clone(&draw.outline),
                rule: draw.rule,
            }
        }
        _ => CoverageValue::Layer(Arc::clone(layer)),
    })
}

/// Whether `coverage` covers anything: a layer that draws something, or an outline of some
/// area.
fn covers(coverage: &CoverageValue) -> bool {
    match coverage {
        CoverageValue::Layer(layer) => layer_bounds(layer).is_some(),
        CoverageValue::Outline { outline, .. } => !outline.bounds().is_empty(),
    }
}

/// The valid links into `to`, in order, with their sources.
fn valid_links<'a>(
    context: &'a Context<'_>,
    to: SocketRef,
) -> impl Iterator<Item = (LinkId, SocketRef)> + 'a {
    let graph = context.graph();
    graph
        .links_into(to)
        .iter()
        .filter(move |id| matches!(context.statuses.get(id), Some(LinkStatus::Valid(_))))
        .filter_map(move |id| graph.link_of(*id).map(|link| (*id, link.from)))
}

fn is(context: &Context<'_>, node: NodeId, id: &str) -> bool {
    transforms::is_kind(context.graph(), node, id)
}

/// A cache whose dead entries are forgotten in amortized constant time: a sweep runs once the
/// cache has doubled since the last one left it.
#[derive(Clone, Debug)]
struct Kept<K, V> {
    entries: IdMap<K, V>,
    /// The entries the last sweep kept.
    kept: usize,
}

impl<K, V> Default for Kept<K, V> {
    fn default() -> Self {
        Self {
            entries: IdMap::default(),
            kept: 0,
        }
    }
}

impl<K: Eq + Hash, V> Kept<K, V> {
    /// Forgets the entries `dead` names, when the cache has doubled since the last sweep.
    fn forget(&mut self, dead: impl Fn(&K, &V) -> bool) {
        if self.entries.len() > 2 * self.kept + 64 {
            self.sweep(dead);
        }
    }

    /// Forgets the entries `dead` names now.
    fn sweep(&mut self, dead: impl Fn(&K, &V) -> bool) {
        self.entries.retain(|key, value| !dead(key, value));
        self.kept = self.entries.len();
    }
}

/// Outlines placed in the world, by the outline placed and a slot: the transform and the placed
/// outline. The outline is held weakly, which keeps its address its own while the entry lives;
/// it is forgotten once the outline is gone. An outline placed again in the same slot by the
/// same transform gives the very outline it gave. Each copy of each Array takes a slot of its
/// own ([`arrays`]), so that the placements of one outline by nested Arrays, or by the Arrays
/// of objects sharing a geometry, are kept side by side; a copy's entry is forgotten once no
/// value holds what it gave (its Array lays out fewer copies). Everything else takes no slot,
/// its last placement replacing the one before.
#[derive(Clone, Debug, Default)]
struct PlacedOutlines {
    outlines: Kept<(usize, Slot), PlacedOutline>,
    /// How many copies each Array laid out last.
    laid: IdMap<NodeId, usize>,
    /// Whether an Array laid out fewer copies than before: the copies it no longer lays out
    /// are forgotten at once.
    has_fewer: bool,
}

/// Where an outline is placed: as a copy of an Array (the Array, the copy's place among its
/// copies), or `None` (an object's world placement, an instance's, a holder's way back).
type Slot = Option<(NodeId, usize)>;

/// An outline placed: the outline, held weakly, the transform and what it gave.
type PlacedOutline = (Weak<Contours>, Affine, Arc<Contours>);

impl PlacedOutlines {
    /// `outline` moved by `transform`, in `slot`: the very outline when the transform moves
    /// nothing.
    fn get(&mut self, outline: &Arc<Contours>, (transform, slot): (Affine, Slot)) -> Arc<Contours> {
        if transform == Affine::IDENTITY {
            return Arc::clone(outline);
        }
        let key = (Arc::as_ptr(outline) as usize, slot);
        if let Some((kept, kept_transform, placed)) = self.outlines.entries.get(&key)
            && core::ptr::eq(kept.as_ptr(), Arc::as_ptr(outline))
            && *kept_transform == transform
        {
            return Arc::clone(placed);
        }
        let placed = Arc::new(outline.transformed(transform));
        self.outlines.entries.insert(
            key,
            (Arc::downgrade(outline), transform, Arc::clone(&placed)),
        );
        placed
    }

    /// Records that Array `array` laid out `count` copies.
    fn laid(&mut self, array: NodeId, count: usize) {
        let before = self.laid.insert(array, count).unwrap_or(0);
        self.has_fewer |= count < before;
    }

    /// Forgets the placements of outlines gone, and the copies no value holds any more: at
    /// once when an Array laid out fewer copies, as the cache grows otherwise. `graph` names the
    /// Arrays still there.
    fn forget(&mut self, graph: &Graph) {
        let dead = |&(_, slot): &(usize, Slot), (outline, _, placed): &PlacedOutline| {
            outline.strong_count() == 0 || (slot.is_some() && Arc::strong_count(placed) == 1)
        };
        if core::mem::take(&mut self.has_fewer) {
            self.outlines.sweep(dead);
            self.laid.retain(|array, _| graph.node(*array).is_some());
        } else {
            self.outlines.forget(dead);
        }
    }
}

/// What instanced fills generated, by the layer that placed them (kept, so that its address
/// names it): a fill whose placement did not change generates nothing again.
#[derive(Clone, Debug, Default)]
struct Generated {
    layers: Kept<usize, (Arc<LayerValue>, Arc<LayerValue>)>,
    /// The tolerance of the lines' outlines, in document units.
    tolerance: f64,
}

impl Generated {
    /// What the instanced fill `layer` generates.
    fn get(&mut self, layer: &Arc<LayerValue>) -> Arc<LayerValue> {
        let key = Arc::as_ptr(layer) as usize;
        if let Some((kept, made)) = self.layers.entries.get(&key)
            && Arc::ptr_eq(kept, layer)
        {
            return Arc::clone(made);
        }
        let made = Arc::new(match layer.as_ref() {
            LayerValue::Instanced(instanced) => crate::instanced::generate(
                &instanced.recipe,
                instanced.frame,
                instanced.bounds,
                instanced.region.as_deref(),
                instanced.object,
                self.tolerance,
            ),
            _ => LayerValue::Empty,
        });
        self.layers
            .entries
            .insert(key, (Arc::clone(layer), Arc::clone(&made)));
        made
    }
}

/// The previews of objects, the vignettes of paints and the inspections of sockets of one
/// document as it stands ([`Evaluator::previewer`]).
pub struct Previewer<'a> {
    evaluator: &'a mut Evaluator,
    context: Context<'a>,
}

impl std::fmt::Debug for Previewer<'_> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Previewer").finish_non_exhaustive()
    }
}

impl Previewer<'_> {
    /// What `object` draws, as a program fit to its bounds ([`Evaluator::preview`]). A new
    /// program that draws what the last one drew is the last one, revision included.
    pub fn preview(&mut self, object: NodeId) -> Option<Arc<Program>> {
        let Self { evaluator, context } = self;
        let doc = context.doc;
        let sockets = transforms::placement(doc.graph(), object)?;
        let shown = evaluator
            .value::<bool>(context, object, sockets.visible)
            .unwrap_or(true)
            && !doc.collections().hides(object);
        // Shown, what it draws on its page; hidden, what it would draw there.
        let output = if shown { sockets.layer } else { SHOWN };
        let Out::Layer(layer) = evaluator.pull(context, object, output).0 else {
            return None;
        };
        let last = evaluator.previews.get(&object);
        if let Some(last) = last
            && Arc::ptr_eq(&last.layer, &layer)
        {
            return last.program.clone();
        }
        let program = evaluator.fitted(object, &layer);
        // The same drawing again, as after an eye turned off and on: the same revision.
        let program = kept(
            evaluator.previews.get(&object).map(|last| &last.program),
            program,
        );
        evaluator.previews.insert(
            object,
            ObjectPreview {
                layer,
                program: program.clone(),
            },
        );
        program
    }
}

impl Evaluator {
    /// The program of what `layer` draws, of its own ([`Program::page`] is `page`), over a
    /// transparent page its bounds fill: a preview's or a vignette's. `None` when it draws
    /// nothing.
    fn fitted(&mut self, page: NodeId, layer: &Arc<LayerValue>) -> Option<Arc<Program>> {
        let bounds = layer_bounds(layer)?;
        self.generated.tolerance = self.tolerance;
        let mut steps = Vec::new();
        let mut seen = IdMap::default();
        let root = flatten(layer, &mut steps, &mut seen, &mut self.generated);
        let size = Vector::new(bounds.width(), bounds.height());
        let transparent = LinearRgba::new(0.0, 0.0, 0.0, 0.0);
        let program = Program::new(page, size, transparent, steps, root);
        Some(Arc::new(
            program.placed(Vector::new(bounds.min.x, bounds.min.y), false),
        ))
    }
}

/// `program`, or the `last` one when it draws the same: its revision kept, the canvas has
/// nothing to draw again.
fn kept(
    last: Option<&Option<Arc<Program>>>,
    program: Option<Arc<Program>>,
) -> Option<Arc<Program>> {
    match last {
        Some(last) if last.as_deref() == program.as_deref() => last.clone(),
        _ => program,
    }
}

/// An object's last preview ([`Evaluator::preview`]), and the layer it was made from.
#[derive(Clone, Debug)]
struct ObjectPreview {
    layer: Arc<LayerValue>,
    program: Option<Arc<Program>>,
}

/// A page's last program and what it was made from.
#[derive(Clone, Debug)]
struct PageProgram {
    /// The page's layer: the program flattens it.
    layer: Option<Arc<LayerValue>>,
    size: Vector,
    background: LinearRgba,
    position: Vector,
    clip: bool,
    program: Arc<Program>,
}

/// The bounds of what `layer` shows, in the world ([`Evaluator::bounds`]); `None` when it shows
/// nothing.
fn layer_bounds(layer: &LayerValue) -> Option<Rect> {
    let shown = |bounds: Rect| (!bounds.is_empty()).then_some(bounds);
    match layer {
        LayerValue::Empty => None,
        LayerValue::Draw(draw) => shown(draw.outline.bounds()),
        LayerValue::ViewStroke(stroke) => shown(stroke.geometry.bounds()),
        LayerValue::Pattern(pattern) => shown(pattern.bounds),
        LayerValue::Instanced(instanced) => shown(instanced.bounds.transformed(instanced.frame)),
        LayerValue::Merge(layers) => layers
            .iter()
            .filter_map(|(layer, _)| layer_bounds(layer))
            .reduce(Rect::union),
        LayerValue::Blend {
            backdrop, source, ..
        } => [backdrop, source]
            .into_iter()
            .filter_map(|layer| layer_bounds(layer))
            .reduce(Rect::union),
        LayerValue::Mask {
            content,
            coverage,
            invert,
        } => {
            let content = layer_bounds(content)?;
            match &**coverage {
                // Shown only inside an outline: where both are.
                CoverageValue::Outline { outline, .. } if !invert => {
                    shown(content.intersection(outline.bounds()))
                }
                _ => Some(content),
            }
        }
    }
}

/// A page of `size` whose top left corner is at `position`.
fn page_bounds(position: Vector, size: Vector) -> Rect {
    Rect::new(
        Point::new(position.x, position.y),
        Point::new(position.x + size.x, position.y + size.y),
    )
}

/// `layer` with every outline moved by the transform of `moved`, through `placed` in its slot
/// ([`PlacedOutlines`]), its draws given to `object` when there is one.
fn transformed(
    layer: &LayerValue,
    moved: (Affine, Slot),
    object: Option<NodeId>,
    placed: &mut PlacedOutlines,
) -> LayerValue {
    if moved.0 == Affine::IDENTITY && object.is_none() {
        return layer.clone();
    }
    let mut moving = Moving {
        moved,
        object,
        placed,
        has_shared: false,
        met: IdMap::default(),
    };
    moving.value(layer)
}

/// A layer being placed again ([`transformed`]).
struct Moving<'a> {
    moved: (Affine, Slot),
    object: Option<NodeId>,
    placed: &'a mut PlacedOutlines,
    /// Whether a merge met reads a layer at several places: what an object draws, and the
    /// coverage of each layer it clips ([`clipped_over`]).
    has_shared: bool,
    /// From then on, the layers met, by where they lie, with what each gave: one read at several
    /// places stays one, drawn once.
    met: IdMap<usize, Arc<LayerValue>>,
}

impl Moving<'_> {
    /// `layer` placed again: the very one it gave when it was met before.
    fn layer(&mut self, layer: &Arc<LayerValue>) -> Arc<LayerValue> {
        let at = Arc::as_ptr(layer) as usize;
        if let Some(again) = self.met.get(&at) {
            return Arc::clone(again);
        }
        let again = Arc::new(self.value(layer));
        if self.has_shared {
            self.met.insert(at, Arc::clone(&again));
        }
        again
    }

    fn value(&mut self, layer: &LayerValue) -> LayerValue {
        let transform = self.moved.0;
        match layer {
            LayerValue::Empty => LayerValue::Empty,
            LayerValue::Draw(draw) => LayerValue::Draw(Draw {
                object: self.object.or(draw.object),
                outline: self.placed.get(&draw.outline, self.moved),
                line: draw
                    .line
                    .as_ref()
                    .map(|line| self.placed.get(line, self.moved)),
                ..draw.clone()
            }),
            // The geometry moves; the style's pixels stay pixels.
            LayerValue::ViewStroke(stroke) => LayerValue::ViewStroke(ViewStroke {
                object: self.object.or(stroke.object),
                geometry: self.placed.get(&stroke.geometry, self.moved),
                ..stroke.clone()
            }),
            // The region moves; the lattice with it when pinned to the object, the motif never
            // (the lattice maps it).
            // Pinned to the object, it is generated in the object's space, mapped by the frame;
            // pinned to the document, in the world, its region moved there.
            LayerValue::Instanced(instanced) => LayerValue::Instanced(match instanced.anchor {
                PatternAnchor::Object => InstancedValue {
                    object: self.object.or(instanced.object),
                    frame: transform * instanced.frame,
                    ..instanced.clone()
                },
                PatternAnchor::Document => InstancedValue {
                    object: self.object.or(instanced.object),
                    bounds: instanced.bounds.transformed(transform),
                    region: instanced
                        .region
                        .as_ref()
                        .map(|region| self.placed.get(region, self.moved)),
                    ..instanced.clone()
                },
            }),
            LayerValue::Pattern(pattern) => LayerValue::Pattern(PatternValue {
                object: self.object.or(pattern.object),
                lattice: match pattern.anchor {
                    PatternAnchor::Object => pattern.lattice.transformed(transform),
                    PatternAnchor::Document => pattern.lattice,
                },
                bounds: pattern.bounds.transformed(transform),
                ..pattern.clone()
            }),
            LayerValue::Merge(layers) => {
                self.has_shared |= layers.iter().any(|(layer, _)| {
                    matches!(layer.as_ref(), LayerValue::Mask { coverage, .. }
                        if matches!(coverage.as_ref(), CoverageValue::Layer(_)))
                });
                LayerValue::Merge(
                    layers
                        .iter()
                        .map(|(layer, entry)| (self.layer(layer), *entry))
                        .collect(),
                )
            }
            LayerValue::Blend {
                backdrop,
                source,
                mode,
                opacity,
                isolate,
            } => LayerValue::Blend {
                backdrop: self.layer(backdrop),
                source: self.layer(source),
                mode: *mode,
                opacity: *opacity,
                isolate: *isolate,
            },
            LayerValue::Mask {
                content,
                coverage,
                invert,
            } => {
                let content = self.layer(content);
                let coverage = Arc::new(match coverage.as_ref() {
                    CoverageValue::Outline { outline, rule } => CoverageValue::Outline {
                        outline: self.placed.get(outline, self.moved),
                        rule: *rule,
                    },
                    CoverageValue::Layer(layer) => CoverageValue::Layer(self.layer(layer)),
                });
                LayerValue::Mask {
                    content,
                    coverage,
                    invert: *invert,
                }
            }
        }
    }
}

/// Appends the steps of `layer` to `steps`, each after those it reads, a layer met twice (the
/// same `Arc`) giving one step; returns its step, `None` when it draws nothing.
fn flatten(
    layer: &Arc<LayerValue>,
    steps: &mut Vec<Step>,
    seen: &mut IdMap<*const LayerValue, Option<StepId>>,
    generated: &mut Generated,
) -> Option<StepId> {
    let key = Arc::as_ptr(layer);
    if let Some(step) = seen.get(&key) {
        return *step;
    }
    let step = match layer.as_ref() {
        LayerValue::Empty => None,
        LayerValue::Draw(draw) => Some(Step::Draw(draw.clone())),
        LayerValue::ViewStroke(stroke) => Some(Step::ViewStroke(stroke.clone())),
        LayerValue::Instanced(_) => {
            let made = generated.get(layer);
            let step = flatten(&made, steps, seen, generated);
            seen.insert(key, step);
            return step;
        }
        LayerValue::Pattern(pattern) => {
            flatten(&pattern.motif, steps, seen, generated).map(|motif| Step::Pattern {
                object: pattern.object,
                motif,
                lattice: pattern.lattice,
                bounds: pattern.bounds,
            })
        }
        // One layer at full opacity, blended normally, is that layer: no step, nothing gathered.
        LayerValue::Merge(layers)
            if matches!(layers.as_slice(), [(_, entry)] if entry.visible
                && entry.blend == BlendMode::Normal
                && (entry.opacity - 1.0).abs() < f64::EPSILON) =>
        {
            let single = flatten(&layers[0].0, steps, seen, generated);
            seen.insert(key, single);
            return single;
        }
        LayerValue::Merge(layers) => {
            let inputs: Vec<MergeInput> = layers
                .iter()
                .filter(|(_, entry)| entry.visible)
                .filter_map(|(layer, entry)| {
                    flatten(layer, steps, seen, generated).map(|step| MergeInput {
                        step,
                        blend: entry.blend,
                        opacity: entry.opacity,
                    })
                })
                .collect();
            match inputs.as_slice() {
                [] => None,
                // One layer at full opacity, blended normally, is that layer.
                [single]
                    if single.blend == BlendMode::Normal
                        && (single.opacity - 1.0).abs() < f64::EPSILON =>
                {
                    seen.insert(key, Some(single.step));
                    return Some(single.step);
                }
                _ => Some(Step::Merge(inputs)),
            }
        }
        LayerValue::Blend {
            backdrop,
            source,
            mode,
            opacity,
            isolate,
        } => {
            let backdrop = flatten(backdrop, steps, seen, generated);
            let source = flatten(source, steps, seen, generated);
            match (backdrop, source) {
                (Some(backdrop), Some(source)) => Some(Step::Blend {
                    backdrop,
                    source,
                    mode: *mode,
                    opacity: *opacity,
                    isolate: *isolate,
                }),
                (backdrop, None) => {
                    seen.insert(key, backdrop);
                    return backdrop;
                }
                (None, Some(source)) => Some(Step::Merge(vec![MergeInput {
                    step: source,
                    blend: *mode,
                    opacity: *opacity,
                }])),
            }
        }
        LayerValue::Mask {
            content,
            coverage,
            invert,
        } => match flatten(content, steps, seen, generated) {
            None => None,
            Some(content) => {
                let coverage = match coverage.as_ref() {
                    CoverageValue::Outline { outline, rule } => StepCoverage::Outline {
                        outline: outline.clone(),
                        rule: *rule,
                    },
                    CoverageValue::Layer(layer) => match flatten(layer, steps, seen, generated) {
                        Some(step) => StepCoverage::Layer(step),
                        // An empty coverage: nothing shows, or all of it when inverted.
                        None if *invert => {
                            seen.insert(key, Some(content));
                            return Some(content);
                        }
                        None => {
                            seen.insert(key, None);
                            return None;
                        }
                    },
                };
                Some(Step::Mask {
                    content,
                    coverage,
                    invert: *invert,
                })
            }
        },
    };
    let id = step.map(|step| {
        steps.push(step);
        StepId(steps.len() - 1)
    });
    seen.insert(key, id);
    id
}

/// A key for a stroke style and a tolerance: everything its outline depends on.
fn style_key(style: &StrokeStyle, tolerance: f64) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    let mut add = |tag: u64, value: f64| {
        tag.hash(&mut hasher);
        value.to_bits().hash(&mut hasher);
    };
    add(0, style.width);
    add(1, tolerance);
    add(2, style.offset.resolve(1.0));
    add(3, f64::from(style.align as u8));
    match style.cap {
        Cap::Butt { tilt } => add(4, tilt),
        Cap::Round => add(5, 0.0),
        Cap::Square => add(6, 0.0),
        Cap::Taper { length } => add(7, length),
    }
    match style.join {
        Join::Miter { limit } => add(8, limit),
        Join::Round => add(9, 0.0),
        Join::Bevel => add(10, 0.0),
    }
    add(11, style.dashes.offset);
    add(12, f64::from(style.dashes.fit as u8));
    for length in &style.dashes.pattern {
        add(13, *length);
    }
    for anchor in &style.dashes.anchors {
        #[allow(clippy::cast_precision_loss, reason = "a contour's index")]
        add(14, anchor.contour as f64);
        add(15, anchor.at);
        add(16, f64::from(anchor.center as u8));
        add(17, anchor.size.unwrap_or(-1.0));
    }
    hasher.finish()
}
