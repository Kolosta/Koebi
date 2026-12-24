//! Transforming the selection in a gesture (ADR 0032): the Select tool's click-drag, and G, R
//! and S over a Viewport's canvas.
//!
//! A [`Gesture`] opens its owner's transaction over what the mode selects: the selected objects
//! that no selected object carries already (a child moves with its selected parent, a member
//! with its selected group), or in Edit mode the selected points and handles of the paths
//! edited. Each update applies a [`Change`] in the world from where everything was when the
//! gesture began, so that nothing drifts; the session's document shows each update in every
//! editor. Committed, the gesture is one undo step; cancelled, everything is back exactly.
//!
//! - **Moves** set locations alone, exactly.
//! - **Locks** ([`Locks`]): a part of an object's placement locked keeps the value it had. An
//!   object whose location is locked does not move; one whose rotation is locked goes round the
//!   pivot without turning, as in Blender.
//! - **Rotations and scales** turn and scale each object's world placement about the pivot (the
//!   session's pivot point, or each object's own origin), scales along the axes of the
//!   session's orientation; the new placement is brought back into each object's space and
//!   held as its location, rotation and scale. A non-uniform scale of a turned object through
//!   a parent would shear: the shear is left out, as Blender does.
//! - **Points and handles** are mapped in their path's space by the change brought there
//!   ([`map_parts`]): a point carries its handles, a handle alone keeps its anchor's kind.
//!   Individual origins turn and scale each anchor about its own point; the bounding box is the
//!   selected parts'. Moves snap the selected parts, onto the drawing and the points left in
//!   place.
//!
//! A gesture may add to the document what it moves ([`Added`], [`Gesture::adding`]), in one
//! transaction: a point extruded from the active one, or copies of the selected objects, whole
//! or linked, selected alone and held, which move then as with G.
//!
//! The snap pie's moves of the selection place each object's origin, or in Edit mode each
//! selected point or handle's end, where it says ([`place_each`]), and read the selection's
//! middle ([`middle`]) and active element ([`active_point`]) as the mode has them.

use std::sync::Arc;

use koebi_doc::eval::Program;
use koebi_doc::ops::{ObjectCopy, OpError, Shape};
use koebi_doc::session::{Element, Orientation, Owner, Pivot};
use koebi_doc::transforms::{self, Locks};
use koebi_doc::{Document, Graph, Mode, NodeId, Selection, Session, ops};
use koebi_geom::{Affine, Part, Path, Point, Transform, Vector, extrusions, joined, map_parts};
use koebi_i18n::n_;

use crate::snap::Snapper;

/// What a gesture does, in the world, from where the objects were when it began.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Change {
    /// A move by this vector.
    Move(Vector),
    /// A turn by this angle (radians, from x toward y) about the pivot.
    Rotate(f64),
    /// A scale by these factors along the orientation's axes, about the pivot.
    Scale(Vector),
}

/// What a gesture adds to the document, to move it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Added {
    /// A point extruded, Edit mode's E.
    Point(Extrude),
    /// Copies of the selected objects (Shift+D).
    Copies,
    /// Linked copies of them (Alt+D).
    LinkedCopies,
}

impl Added {
    /// The undo step's name, added and moved.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Point(_) => n_!("Extrude"),
            Self::Copies => n_!("Duplicate & Move"),
            Self::LinkedCopies => n_!("Duplicate Linked & Move"),
        }
    }
}

/// An extrusion from the active point: what [`Gesture::adding`] adds it by.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Extrude {
    /// The point it grows from.
    pub(crate) from: Element,
    /// Where the pointer lay from that point when it began, in the path's space: what orders
    /// the point's extrusions ([`extrusions`]).
    pub(crate) toward: Vector,
    /// Which of them: E pressed again takes the next.
    pub(crate) turn: usize,
}

impl Extrude {
    /// The extrusion from the active point of a path edited, the pointer at `pointer` in the
    /// world; `None` outside Edit mode, without an active point, or when it allows none.
    pub(crate) fn toward(session: &Session, pointer: Point) -> Option<Self> {
        let document = session.document();
        let from = session.selection().active_element()?;
        if session.mode() != Mode::Edit || !ops::edited_paths(document).any(|o| o == from.object) {
            return None;
        }
        let path = ops::path_of(document, from.object)?;
        let at = (from.subpath as usize, from.anchor as usize);
        let anchor = path.subpaths.get(at.0)?.anchors.get(at.1)?;
        let to_local = transforms::world(document.graph(), from.object).inverse()?;
        let toward = to_local * pointer - anchor.position;
        (!extrusions(path, at, toward).is_empty()).then_some(Self {
            from,
            toward,
            turn: 0,
        })
    }

    /// The same extrusion, the next way.
    pub(crate) const fn next(self) -> Self {
        Self {
            turn: self.turn.wrapping_add(1),
            ..self
        }
    }
}

/// About what a gesture turns and scales.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Center {
    /// This point of the world.
    Point(Point),
    /// Each object's own origin, or each anchor's point.
    Individual,
}

/// An object a gesture holds: where it was, and what brings the world into its space.
#[derive(Clone, Copy, Debug, PartialEq)]
struct HeldObject {
    object: NodeId,
    /// Its location, rotation and scale when the gesture began.
    local: Transform,
    /// Its world placement then.
    world: Affine,
    /// The inverse of its space and parent inverse: the world into its local values.
    to_local: Affine,
    /// The linear part of `to_local`: a motion in the world into a motion of its location.
    to_location: Affine,
    /// The parts of its placement locked: left as they were.
    locks: Locks,
}

/// A path whose points and handles a gesture holds.
#[derive(Clone, Debug, PartialEq)]
struct HeldPath {
    object: NodeId,
    /// Its path when the gesture began.
    original: Arc<Path>,
    /// Its selected elements, sorted.
    parts: Vec<Element>,
    /// Its world placement.
    world: Affine,
    /// The world into the path's space.
    to_local: Affine,
}

impl HeldPath {
    /// Whether the part `part` of anchor `anchor` of subpath `subpath` is held.
    fn holds(&self, subpath: usize, anchor: usize, part: Part) -> bool {
        let (Ok(subpath), Ok(anchor)) = (u32::try_from(subpath), u32::try_from(anchor)) else {
            return false;
        };
        let element = Element {
            object: self.object,
            subpath,
            anchor,
            part,
        };
        self.parts.binary_search(&element).is_ok()
    }
}

/// What a gesture holds.
#[derive(Clone, Debug, PartialEq)]
enum Holding {
    /// Objects, and when they are copies the gesture added (Shift+D, Alt+D), the objects they
    /// copy: what the pages drawn before show of them.
    Objects {
        objects: Vec<HeldObject>,
        copied: Vec<NodeId>,
    },
    /// The selected points and handles of paths, and where they lay in the world.
    Elements {
        paths: Vec<HeldPath>,
        points: Vec<Point>,
    },
}

/// A transform in progress.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Gesture {
    owner: Owner,
    holding: Holding,
    center: Center,
    /// The median of the objects' origins, or of the parts held: where the guides of individual
    /// origins start.
    median: Point,
    /// The active object's origin, or the active element, when it is held.
    active: Option<Point>,
    /// The orientation's axes, as a rotation: its first column is x, its second y.
    basis: Affine,
    /// The change applied last: the same again changes nothing, so a gesture held still edits
    /// nothing.
    last: Option<Change>,
    /// The document's revision before the gesture: unchanged at the end, the gesture edited
    /// nothing (what it holds is locked, or it never moved) and makes no step.
    began: u64,
}

impl Gesture {
    /// Opens `owner`'s gesture named `label` over the selection of the session's mode, about the
    /// session's pivot point in the session's orientation; `bounds` is the center of the
    /// selected objects' bounds, when known (the selected parts' are worked out here). `None`
    /// when nothing selected can move, or another editor's gesture is in progress.
    pub(crate) fn begin(
        session: &mut Session,
        owner: Owner,
        label: &str,
        bounds: Option<Point>,
    ) -> Option<Self> {
        let began = session.document().revision();
        let gesture = Self::hold(session, owner, bounds, began)?;
        session.begin(owner, label).ok()?;
        Some(gesture)
    }

    /// Opens `owner`'s gesture over what it adds first, selected alone, as [`Self::begin`] does
    /// over the selection. `None`, nothing changed, when nothing can be added so or moved, or
    /// another editor's gesture is in progress.
    pub(crate) fn adding(
        session: &mut Session,
        owner: Owner,
        added: Added,
        bounds: Option<Point>,
    ) -> Option<Self> {
        let began = session.document().revision();
        session.begin(owner, added.label()).ok()?;
        let gesture = session
            .gesture(owner)
            .and_then(|document| match added {
                Added::Point(extrude) => Some((extruded(document, extrude)?, Vec::new())),
                Added::Copies => copied(document, ops::duplicate),
                Added::LinkedCopies => copied(document, ops::duplicate_linked),
            })
            .filter(|(selection, _)| session.select(owner, selection.clone()).is_ok())
            .and_then(|(_, copied)| {
                let mut gesture = Self::hold(session, owner, bounds, began)?;
                if let Holding::Objects { copied: held, .. } = &mut gesture.holding {
                    *held = copied;
                }
                Some(gesture)
            });
        if gesture.is_none() {
            session.cancel(owner);
        }
        gesture
    }

    /// `owner`'s gesture over the selection of the session's mode, as [`Self::begin`] says,
    /// within a transaction already open or about to be, from the document's revision `began`.
    fn hold(session: &Session, owner: Owner, bounds: Option<Point>, began: u64) -> Option<Self> {
        let graph = session.document().graph();
        let selection = session.selection();
        let context = session.context();
        let (holding, median, bounds, active) = match session.mode() {
            Mode::Edit => {
                let (paths, points) = held_paths(session);
                let median = mean(&points)?;
                let center = bounds_center(&points)?;
                let active = active_element(session);
                (Holding::Elements { paths, points }, median, center, active)
            }
            Mode::Object | Mode::LineMark => {
                let objects = held(session);
                let origins: Vec<Point> = objects
                    .iter()
                    .map(|held| held.world * Point::ORIGIN)
                    .collect();
                let median = mean(&origins)?;
                let active = active_origin(session);
                (
                    Holding::Objects {
                        objects,
                        copied: Vec::new(),
                    },
                    median,
                    bounds.unwrap_or(median),
                    active,
                )
            }
        };
        let center = match context.pivot {
            Pivot::MedianPoint => Center::Point(median),
            Pivot::BoundingBoxCenter => Center::Point(bounds),
            Pivot::Cursor => Center::Point(context.cursor.position),
            Pivot::IndividualOrigins => Center::Individual,
            Pivot::ActiveElement => Center::Point(active.unwrap_or(median)),
        };
        let turn = |affine: Affine| Affine::rotate(affine.decompose().transform.rotation);
        let basis = match context.orientation {
            Orientation::Global | Orientation::View => Affine::IDENTITY,
            Orientation::Local => selection
                .active()
                .filter(|&active| graph.node(active).is_some())
                .map_or(Affine::IDENTITY, |active| {
                    turn(transforms::world(graph, active))
                }),
            Orientation::Cursor => Affine::rotate(context.cursor.rotation),
            Orientation::Parent => selection
                .active()
                .and_then(|active| transforms::parent(graph, active))
                .map_or(Affine::IDENTITY, |parent| {
                    turn(transforms::world(graph, parent))
                }),
        };
        Some(Self {
            owner,
            holding,
            center,
            median,
            active,
            basis,
            last: None,
            began,
        })
    }

    /// The editor whose gesture it is.
    pub(crate) const fn owner(&self) -> Owner {
        self.owner
    }

    /// The pivot, when the gesture turns and scales about one point.
    #[cfg(test)]
    pub(crate) const fn pivot(&self) -> Option<Point> {
        match self.center {
            Center::Point(point) => Some(point),
            Center::Individual => None,
        }
    }

    /// Where the gesture's guides start: the pivot, or the median of the origins when each
    /// object turns about its own.
    pub(crate) const fn reference(&self) -> Point {
        match self.center {
            Center::Point(point) => point,
            Center::Individual => self.median,
        }
    }

    /// The median of the objects' origins, or of the parts held.
    pub(crate) const fn median(&self) -> Point {
        self.median
    }

    /// The active object's origin, or the active element, when it is held.
    pub(crate) const fn active(&self) -> Option<Point> {
        self.active
    }

    /// Whether `object` moves with the gesture: it is held, its location free, or lies under
    /// one held so; or its path's parts are held.
    pub(crate) fn moves(&self, graph: &Graph, object: NodeId) -> bool {
        match &self.holding {
            Holding::Objects { objects, .. } => {
                // An object whose location is locked stays, and so does what lies under it.
                let moving = |id: NodeId| {
                    objects
                        .iter()
                        .any(|held| held.object == id && !held.locks.location)
                };
                moving(object) || transforms::ancestors(graph, object).any(moving)
            }
            Holding::Elements { paths, .. } => paths.iter().any(|held| held.object == object),
        }
    }

    /// What the gesture's moves snap with: what `pages` draw of what stays, and the points of
    /// the paths edited left in place; the objects' points that move, or the parts held.
    pub(crate) fn snapper(&self, pages: &[Arc<Program>], graph: &Graph) -> Snapper {
        let moves = |object| self.moves(graph, object);
        match &self.holding {
            // Copies lie over their objects, which the pages drawn before them show: those
            // points move, and the objects stay to land on. What has a copy: those copied, and
            // the members of their groups. Of those, the copy moves when one copied carries it
            // up a chain of objects that all have copies: a parent left out (a child left
            // uncopied) holds it where it was, whatever carries that parent.
            Holding::Objects { copied, .. } if !copied.is_empty() => {
                let copied = |object: NodeId| copied.contains(&object);
                let has_copy = |object: &NodeId| {
                    copied(*object) || transforms::holders(graph, *object).any(copied)
                };
                let moves = |object| {
                    core::iter::once(object)
                        .chain(transforms::ancestors(graph, object))
                        .take_while(has_copy)
                        .any(copied)
                };
                Snapper::of_copies(pages, &moves)
            }
            Holding::Objects { .. } => Snapper::new(pages, &moves),
            Holding::Elements { paths, points } => {
                // The points that stay: neither held, nor carried by a junction held.
                let mut still = Vec::new();
                for held in paths {
                    let holds = |s, a| held.holds(s, a, Part::Point);
                    let carried = joined(&held.original, &holds);
                    for (s, subpath) in held.original.subpaths.iter().enumerate() {
                        for (a, anchor) in subpath.anchors.iter().enumerate() {
                            if !carried(s, a) {
                                still.push(held.world * anchor.position);
                            }
                        }
                    }
                }
                Snapper::with_moving(pages, &moves, points.clone(), still)
            }
        }
    }

    /// The orientation's axis `index` (0 for x, 1 for y), a unit vector in the world.
    pub(crate) fn axis(&self, index: usize) -> Vector {
        self.basis.apply_vector(if index == 0 {
            Vector::new(1.0, 0.0)
        } else {
            Vector::new(0.0, 1.0)
        })
    }

    /// The map of `change` in the world, about `pivot`.
    fn about(&self, change: Change, pivot: Point) -> Affine {
        let linear = match change {
            Change::Move(motion) => return Affine::translate(motion),
            Change::Rotate(angle) => Affine::rotate(angle),
            Change::Scale(factors) => {
                let inverse = self.basis.inverse().unwrap_or(Affine::IDENTITY);
                self.basis * Affine::new([factors.x, 0.0, 0.0, factors.y, 0.0, 0.0]) * inverse
            }
        };
        Affine::translate(pivot - Point::ORIGIN) * linear * Affine::translate(Point::ORIGIN - pivot)
    }

    /// Applies `change` to everything held from where it was when the gesture began; the
    /// change applied last again does nothing.
    pub(crate) fn update(&mut self, session: &mut Session, change: Change) {
        if self.last == Some(change) {
            return;
        }
        let Some(document) = session.gesture(self.owner) else {
            return;
        };
        self.last = Some(change);
        let pivot = |own: Point| match self.center {
            Center::Point(point) => point,
            Center::Individual => own,
        };
        match &self.holding {
            Holding::Objects { objects, .. } => {
                for held in objects {
                    let result = match change {
                        Change::Move(_) if held.locks.location => Ok(()),
                        Change::Move(motion) => ops::set_location(
                            document,
                            held.object,
                            held.local.location + held.to_location.apply_vector(motion),
                        ),
                        Change::Rotate(_) | Change::Scale(_) => {
                            let about = self.about(change, pivot(held.world * Point::ORIGIN));
                            let local = (held.to_local * about * held.world).decompose().transform;
                            let local = held.locks.keep(held.local, local);
                            ops::set_transform(document, held.object, local)
                        }
                    };
                    if let Err(error) = result {
                        koebi_core::warn!("an object could not be transformed: {error:?}");
                    }
                }
            }
            Holding::Elements { paths, .. } => {
                for held in paths {
                    let mut path = Path::default();
                    map_parts(
                        &mut path,
                        &held.original,
                        &|s, a, part| held.holds(s, a, part),
                        &|at| {
                            held.to_local * self.about(change, pivot(held.world * at)) * held.world
                        },
                    );
                    if let Err(error) = ops::reshape(document, held.object, Shape::Path(path)) {
                        koebi_core::warn!("a path could not be edited: {error:?}");
                    }
                }
            }
        }
    }

    /// Ends the gesture as one undo step. False when it edited nothing, which makes no step.
    pub(crate) fn commit(&self, session: &mut Session) -> bool {
        let edited = session.document().revision() != self.began;
        session.commit(self.owner);
        edited
    }

    /// Ends the gesture by putting everything back.
    pub(crate) fn cancel(&self, session: &mut Session) {
        session.cancel(self.owner);
    }
}

/// The selected points and handles of the paths edited, by path, and where each lies in the
/// world; paths without any left out.
fn held_paths(session: &Session) -> (Vec<HeldPath>, Vec<Point>) {
    let document = session.document();
    let graph = document.graph();
    let selection = session.selection();
    let (mut paths, mut points) = (Vec::new(), Vec::new());
    for object in ops::edited_paths(document) {
        let (Some(original), parts) = (
            ops::path_of(document, object),
            selection.elements_of(object),
        ) else {
            continue;
        };
        let world = transforms::world(graph, object);
        let Some(to_local) = world.inverse() else {
            continue;
        };
        let before = points.len();
        for element in parts {
            let at = original
                .subpaths
                .get(element.subpath as usize)
                .and_then(|subpath| subpath.anchors.get(element.anchor as usize))
                .and_then(|anchor| anchor.at(element.part));
            points.extend(at.map(|at| world * at));
        }
        if points.len() > before {
            paths.push(HeldPath {
                object,
                original: Arc::clone(original),
                parts: parts.to_vec(),
                world,
                to_local,
            });
        }
    }
    (paths, points)
}

/// The selected objects that no selected object carries (a child moves with its selected
/// parent, a member with its selected group), as they are.
fn held(session: &Session) -> Vec<HeldObject> {
    let graph = session.document().graph();
    let selection = session.selection();
    selection
        .objects()
        .iter()
        .copied()
        .filter(|&object| {
            transforms::ancestors(graph, object).all(|above| !selection.contains(above))
        })
        .filter_map(|object| {
            let local = transforms::local(graph, object)?;
            let around =
                transforms::space(graph, object) * transforms::parent_inverse(graph, object);
            let to_local = around.inverse()?;
            let [a, b, c, d, _, _] = to_local.coefficients;
            Some(HeldObject {
                object,
                local,
                world: transforms::world(graph, object),
                to_local,
                to_location: Affine::new([a, b, c, d, 0.0, 0.0]),
                // A part a link drives stays as a locked one does.
                locks: transforms::locks(graph, object).union(transforms::driven(graph, object)),
            })
        })
        .collect()
}

/// The mean of `points`; `None` without any.
fn mean(points: &[Point]) -> Option<Point> {
    if points.is_empty() {
        return None;
    }
    #[allow(clippy::cast_precision_loss, reason = "a selection's size")]
    let count = points.len() as f64;
    let sum = points
        .iter()
        .fold(Vector::ZERO, |sum, point| sum + (*point - Point::ORIGIN));
    Some(Point::ORIGIN + sum * (1.0 / count))
}

/// The center of the bounds of `points`; `None` without any.
fn bounds_center(points: &[Point]) -> Option<Point> {
    let (first, rest) = points.split_first()?;
    let bounds = rest
        .iter()
        .fold(koebi_geom::Rect::new(*first, *first), |rect, point| {
            rect.including(*point)
        });
    Some(bounds.min.midpoint(bounds.max))
}

/// The active object's origin in the world, when there is one.
fn active_origin(session: &Session) -> Option<Point> {
    let active = session.selection().active()?;
    let graph = session.document().graph();
    graph.node(active)?;
    Some(transforms::world(graph, active) * Point::ORIGIN)
}

/// Where the active element lies in the world (a point, or a handle's end), when it is one of
/// a path edited.
fn active_element(session: &Session) -> Option<Point> {
    let element = session.selection().active_element()?;
    let document = session.document();
    if !session.selection().contains(element.object) {
        return None;
    }
    let at = ops::path_of(document, element.object)?
        .subpaths
        .get(element.subpath as usize)?
        .anchors
        .get(element.anchor as usize)?
        .at(element.part)?;
    Some(transforms::world(document.graph(), element.object) * at)
}

/// Whether the mode has an active object or element, without working out where it lies (which
/// allocates): what polls read each frame.
pub(crate) fn has_active(session: &Session) -> bool {
    let selection = session.selection();
    let document = session.document();
    match session.mode() {
        Mode::Edit => selection.active_element().is_some_and(|element| {
            selection.contains(element.object) && ops::path_of(document, element.object).is_some()
        }),
        Mode::Object | Mode::LineMark => selection
            .active()
            .is_some_and(|active| document.graph().node(active).is_some()),
    }
}

/// Where the mode's active object's origin or active element lies in the world.
pub(crate) fn active_point(session: &Session) -> Option<Point> {
    match session.mode() {
        Mode::Edit => active_element(session),
        Mode::Object | Mode::LineMark => active_origin(session),
    }
}

/// Whether the mode has something selected that the snap pie moves: objects, or in Edit mode
/// points or handles of paths edited. Line Mark mode's marks do not move so.
pub(crate) fn has_selected(session: &Session) -> bool {
    let selection = session.selection();
    match session.mode() {
        Mode::Edit => ops::edited_paths(session.document())
            .any(|object| !selection.elements_of(object).is_empty()),
        Mode::Object => !selection.objects().is_empty(),
        Mode::LineMark => false,
    }
}

/// The middle of the selection: the center of its bounds about the bounding box center pivot,
/// else the median of what moves (the selected objects' origins, or the selected points and
/// handles' ends). `bounds` is the center of the selected objects' bounds, when known; the
/// selected parts' are worked out here. `None` when nothing selected moves.
pub(crate) fn middle(session: &Session, bounds: Option<Point>) -> Option<Point> {
    let by_bounds = session.context().pivot == Pivot::BoundingBoxCenter;
    match session.mode() {
        Mode::Edit => {
            let (_, points) = held_paths(session);
            if by_bounds {
                bounds_center(&points)
            } else {
                mean(&points)
            }
        }
        Mode::Object | Mode::LineMark => {
            let origins: Vec<Point> = held(session)
                .iter()
                .map(|held| held.world * Point::ORIGIN)
                .collect();
            bounds.filter(|_| by_bounds).or_else(|| mean(&origins))
        }
    }
}

/// Moves what the mode selects so that each selected object's origin, or in Edit mode each
/// selected point or handle's end, lands where `to` takes it in the world, as one undo step
/// named `label`: the snap pie's moves of the selection. Only the selected objects that move
/// together move (see [`Gesture`]), those whose location is locked staying; a point carries its
/// handles, a handle alone keeps its anchor's kind. False when nothing selected moves, or a
/// gesture is in progress.
pub(crate) fn place_each(session: &mut Session, label: &str, to: &dyn Fn(Point) -> Point) -> bool {
    if session.mode() == Mode::Edit {
        return place_parts(session, label, to);
    }
    // An object whose location is locked stays.
    let mut objects = held(session);
    objects.retain(|held| !held.locks.location);
    if objects.is_empty() {
        return false;
    }
    session
        .run(label, |document| {
            objects.iter().try_for_each(|held| {
                let origin = held.world * Point::ORIGIN;
                let motion = to(origin) - origin;
                ops::set_location(
                    document,
                    held.object,
                    held.local.location + held.to_location.apply_vector(motion),
                )
            })
        })
        .is_ok()
}

/// [`place_each`] for Edit mode's selected points and handles.
fn place_parts(session: &mut Session, label: &str, to: &dyn Fn(Point) -> Point) -> bool {
    let (paths, _) = held_paths(session);
    if paths.is_empty() {
        return false;
    }
    let placed: Vec<(NodeId, Path)> = paths
        .iter()
        .map(|held| {
            let mut path = (*held.original).clone();
            let local = |at: Point| held.to_local * to(held.world * at);
            for (s, subpath) in path.subpaths.iter_mut().enumerate() {
                for (a, anchor) in subpath.anchors.iter_mut().enumerate() {
                    let [point, handle_in, handle_out] =
                        Part::ALL.map(|part| held.holds(s, a, part));
                    if point || (handle_in && handle_out) {
                        anchor.position = local(anchor.position);
                    } else if let Some(part) = [(handle_in, Part::In), (handle_out, Part::Out)]
                        .into_iter()
                        .find_map(|(held, part)| held.then_some(part))
                        && let Some(end) = anchor.at(part)
                    {
                        anchor.set_handle(part, Some(local(end) - anchor.position));
                    }
                }
            }
            path.settle();
            (held.object, path)
        })
        .collect();
    session
        .run(label, |document| {
            placed
                .into_iter()
                .try_for_each(|(object, path)| ops::reshape(document, object, Shape::Path(path)))
        })
        .is_ok()
}

/// Adds the point `extrude` says to its path: the selection, that point alone and active.
/// `None` when the point it grows from is gone, or allows no extrusion.
fn extruded(document: &mut Document, extrude: Extrude) -> Option<Selection> {
    let from = extrude.from;
    let mut path = Path::clone(ops::path_of(document, from.object)?);
    let at = (from.subpath as usize, from.anchor as usize);
    let ways = extrusions(&path, at, extrude.toward);
    let how = *ways.get(extrude.turn.checked_rem(ways.len())?)?;
    let (subpath, anchor) = koebi_geom::extrude(&mut path, at, how)?;
    let added = Element {
        object: from.object,
        subpath: u32::try_from(subpath).ok()?,
        anchor: u32::try_from(anchor).ok()?,
        part: Part::Point,
    };
    ops::reshape(document, from.object, Shape::Path(path)).ok()?;
    let mut selection = document.selection().clone();
    selection.clear_elements();
    selection.select_element(added);
    selection.set_active_element(Some(added));
    Some(selection)
}

/// How objects are copied: whole ([`ops::duplicate`]) or linked ([`ops::duplicate_linked`]).
type Duplicate = fn(&mut Document, &[NodeId], Vector) -> Result<Vec<ObjectCopy>, OpError>;

/// Copies the selected objects in place by `duplicate`: the selection, the copies alone, and
/// the objects copied.
fn copied(document: &mut Document, duplicate: Duplicate) -> Option<(Selection, Vec<NodeId>)> {
    let graph = document.graph();
    let objects = document.selection().objects().iter().copied();
    let objects: Vec<NodeId> = objects.filter(|&o| graph.node(o).is_some()).collect();
    let copies = duplicate(document, &objects, Vector::ZERO)
        .inspect_err(|error| koebi_core::warn!("the objects could not be duplicated: {error:?}"))
        .ok()?;
    let mut selection = document.selection().clone();
    selection.select_copies(&copies);
    Some((selection, copies.iter().map(|copy| copy.of).collect()))
}

/// Does `change` again in place of the last step, as `owner`'s gesture named `label` with the
/// selection's bounds centered at `bounds` then, over what the step `added` when it did: the
/// redo panel's adjustment. False when there is nothing to undo, or nothing selected moves, or
/// the change done again edits nothing.
pub(crate) fn redo(
    session: &mut Session,
    owner: Owner,
    label: &str,
    bounds: Option<Point>,
    added: Option<Added>,
    change: Change,
) -> bool {
    if session.undo() != Ok(true) {
        return false;
    }
    let gesture = match added {
        Some(added) => Gesture::adding(session, owner, added, bounds),
        None => Gesture::begin(session, owner, label, bounds),
    };
    let Some(mut gesture) = gesture else {
        return false;
    };
    gesture.update(session, change);
    gesture.commit(session)
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops::Shape;
    use koebi_doc::{Selection, Value};

    use super::*;

    const OWNER: Owner = Owner(7);

    /// A session with a parent at the origin (scaled twice), its child, and a third object at
    /// (100, 50); nothing to undo.
    fn session() -> (Session, NodeId, NodeId, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let parent = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let child = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let other = ops::add_shape(&mut document, page.stack, square).unwrap();
        let scale = koebi_doc::kinds::path_object::SCALE.index();
        ops::set_property(
            &mut document,
            parent,
            scale,
            Value::Vector(Vector::new(2.0, 2.0)),
        )
        .unwrap();
        ops::set_location(&mut document, child, Vector::new(30.0, 10.0)).unwrap();
        ops::set_location(&mut document, other, Vector::new(100.0, 50.0)).unwrap();
        ops::parent(&mut document, child, parent).unwrap();
        document.reset_history();
        (Session::new(document), parent, child, other)
    }

    fn select(session: &mut Session, objects: &[NodeId]) {
        let mut selection = Selection::default();
        for &object in objects {
            selection.select(object);
        }
        session.select(OWNER, selection).unwrap();
    }

    fn origin(session: &Session, object: NodeId) -> Point {
        transforms::world(session.document().graph(), object) * Point::ORIGIN
    }

    fn near(a: Point, b: Point) -> bool {
        (a - b).length() < 1e-9
    }

    #[test]
    fn copies_are_added_by_a_gesture_that_can_begin_only() {
        let (mut session, parent, _, other) = session();
        // Nothing selected: nothing added, no step.
        assert!(Gesture::adding(&mut session, OWNER, Added::Copies, None).is_none());
        assert_eq!(session.document().undo_labels().count(), 0);
        assert_eq!(session.owner(), None);
        // Another editor's gesture in progress: the same.
        select(&mut session, &[parent, other]);
        let nodes = session.document().graph().nodes().count();
        let moving = Gesture::begin(&mut session, Owner(9), "Move", None).expect("a move");
        assert!(Gesture::adding(&mut session, OWNER, Added::LinkedCopies, None).is_none());
        assert_eq!(session.owner(), Some(Owner(9)));
        assert_eq!(session.document().graph().nodes().count(), nodes);
        assert!(!moving.commit(&mut session));
        // Free, the copies are held, and they snap by their objects' points.
        let copies =
            Gesture::adding(&mut session, OWNER, Added::Copies, None).expect("copies held");
        assert!(
            matches!(&copies.holding, Holding::Objects { copied, .. } if *copied == [parent, other])
        );
        assert!(copies.commit(&mut session));
        assert_eq!(
            session.document().undo_labels().last(),
            Some("Duplicate & Move")
        );
    }

    #[test]
    fn a_move_follows_the_motion_from_its_start_and_is_one_step() {
        let (mut session, parent, child, other) = session();
        select(&mut session, &[parent, child, other]);
        let before = [parent, child, other].map(|object| origin(&session, object));
        let mut moving =
            Gesture::begin(&mut session, OWNER, "Move", None).expect("something moves");
        // The child moves with its parent: it is not moved twice.
        assert!(matches!(&moving.holding, Holding::Objects { objects, .. } if objects.len() == 2));
        for step in [
            Vector::new(5.0, 0.0),
            Vector::new(12.0, -3.0),
            Vector::new(20.0, 8.0),
        ] {
            moving.update(&mut session, Change::Move(step));
        }
        for (object, start) in [parent, child, other].into_iter().zip(before) {
            assert!(near(
                origin(&session, object),
                start + Vector::new(20.0, 8.0)
            ));
        }
        moving.commit(&mut session);
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Select", "Move"]
        );
    }

    #[test]
    fn rotations_and_scales_turn_about_the_pivot_or_each_origin() {
        let (mut session, parent, child, other) = session();
        // At (0, 0) and (100, 50): their median point is (50, 25).
        select(&mut session, &[parent, other]);
        let child_before = origin(&session, child);
        let mut turning = Gesture::begin(&mut session, OWNER, "Rotate", None).unwrap();
        assert_eq!(turning.pivot(), Some(Point::new(50.0, 25.0)));
        turning.update(&mut session, Change::Rotate(core::f64::consts::PI));
        // A half turn swaps them about the median, and turns each; the child turns with its
        // parent.
        assert!(near(origin(&session, parent), Point::new(100.0, 50.0)));
        assert!(near(origin(&session, other), Point::ORIGIN));
        let local = transforms::local(session.document().graph(), other).unwrap();
        assert!((local.rotation.abs() - core::f64::consts::PI).abs() < 1e-9);
        let turned = Point::new(100.0 - child_before.x, 50.0 - child_before.y);
        assert!(near(origin(&session, child), turned));
        turning.cancel(&mut session);
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        // Scaled about each origin: they stay, and grow.
        session.context_mut().pivot = Pivot::IndividualOrigins;
        let mut scaling = Gesture::begin(&mut session, OWNER, "Scale", None).unwrap();
        assert_eq!(scaling.pivot(), None);
        scaling.update(&mut session, Change::Scale(Vector::new(3.0, 0.5)));
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        let local = transforms::local(session.document().graph(), other).unwrap();
        assert!((local.scale - Vector::new(3.0, 0.5)).length() < 1e-9);
        scaling.cancel(&mut session);
        // About the 2D cursor, along its axes: the cursor's x is the world's y.
        select(&mut session, &[other]);
        let context = session.context_mut();
        context.pivot = Pivot::Cursor;
        context.cursor.position = Point::new(100.0, 0.0);
        context.orientation = Orientation::Cursor;
        context.cursor.rotation = core::f64::consts::FRAC_PI_2;
        let mut along = Gesture::begin(&mut session, OWNER, "Scale", None).unwrap();
        assert!((along.axis(0) - Vector::new(0.0, 1.0)).length() < 1e-9);
        along.update(&mut session, Change::Scale(Vector::new(2.0, 1.0)));
        assert!(near(origin(&session, other), Point::new(100.0, 100.0)));
        along.cancel(&mut session);
    }

    #[test]
    fn a_redo_does_the_change_again_in_place_of_the_last_step() {
        let (mut session, _, _, other) = session();
        select(&mut session, &[other]);
        let mut moving = Gesture::begin(&mut session, OWNER, "Move", None).unwrap();
        moving.update(&mut session, Change::Move(Vector::new(5.0, 5.0)));
        moving.commit(&mut session);
        assert!(redo(
            &mut session,
            OWNER,
            "Move",
            None,
            None,
            Change::Move(Vector::new(-10.0, 0.0))
        ));
        assert!(near(origin(&session, other), Point::new(90.0, 50.0)));
        // Still one step after the selection.
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Select", "Move"]
        );
        // Nothing to undo: nothing redone.
        let (mut fresh, _, _, _) = tests::session();
        assert!(!redo(
            &mut fresh,
            OWNER,
            "Move",
            None,
            None,
            Change::Move(Vector::ZERO)
        ));
    }

    /// Regression (#379): a part a link drives is held as a locked one, its own value kept.
    #[test]
    fn driven_parts_are_held_as_locked_ones() {
        let (mut session, _, _, other) = session();
        let location = koebi_doc::kinds::path_object::LOCATION.index();
        let own = |session: &Session| {
            let node = session.document().graph().node(other).unwrap();
            node.input(location).cloned()
        };
        let before = own(&session);
        session
            .run("Drive", |document| {
                let value = document.add_node(koebi_doc::kinds::vector::KIND)?;
                let at = Value::Vector(Vector::new(60.0, 40.0));
                document.apply(koebi_doc::Edit::SetInput {
                    node: value,
                    index: koebi_doc::kinds::vector::VALUE.index(),
                    value: at,
                })?;
                document.link(
                    koebi_doc::SocketRef::new(value, 0),
                    koebi_doc::SocketRef::new(other, location),
                )?;
                Ok::<_, OpError>(())
            })
            .unwrap();
        // It lies where the link places it.
        assert!(near(origin(&session, other), Point::new(60.0, 40.0)));
        select(&mut session, &[other]);
        let mut moving = Gesture::begin(&mut session, OWNER, "Move", None).unwrap();
        assert!(!moving.moves(session.document().graph(), other));
        moving.update(&mut session, Change::Move(Vector::new(20.0, 8.0)));
        moving.commit(&mut session);
        assert!(near(origin(&session, other), Point::new(60.0, 40.0)));
        // A turn about the 2D cursor, away from it, turns it in place, its own location kept.
        let context = session.context_mut();
        context.pivot = Pivot::Cursor;
        context.cursor.position = Point::ORIGIN;
        let mut turning = Gesture::begin(&mut session, OWNER, "Rotate", None).unwrap();
        turning.update(&mut session, Change::Rotate(core::f64::consts::FRAC_PI_2));
        turning.commit(&mut session);
        assert!(near(origin(&session, other), Point::new(60.0, 40.0)));
        assert_eq!(own(&session), before);
    }

    #[test]
    fn locked_parts_keep_their_values_through_moves_turns_scales_and_snaps() {
        let (mut session, parent, child, other) = session();
        let lock = |session: &mut Session, object, locks| {
            session
                .run("Lock", |document| ops::set_locks(document, object, locks))
                .unwrap();
        };
        let locked = |part: fn(&mut Locks)| {
            let mut locks = Locks::default();
            part(&mut locks);
            locks
        };
        lock(&mut session, other, locked(|locks| locks.location = true));
        lock(&mut session, parent, locked(|locks| locks.rotation = true));
        select(&mut session, &[parent, other]);
        let local = |session: &Session, object| {
            transforms::local(session.document().graph(), object).unwrap()
        };
        // A move leaves the object whose location is locked: snapping takes it as staying.
        let mut moving = Gesture::begin(&mut session, OWNER, "Move", None).unwrap();
        let graph = session.document().graph();
        assert!(moving.moves(graph, parent) && moving.moves(graph, child));
        assert!(!moving.moves(graph, other));
        moving.update(&mut session, Change::Move(Vector::new(20.0, 8.0)));
        assert!(near(origin(&session, parent), Point::new(20.0, 8.0)));
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        moving.cancel(&mut session);
        // A half turn about their median (50, 25): the parent goes round without turning, and
        // its child with it; the other turns where it stands.
        let child_before = origin(&session, child);
        let mut turning = Gesture::begin(&mut session, OWNER, "Rotate", None).unwrap();
        turning.update(&mut session, Change::Rotate(core::f64::consts::PI));
        assert!(near(origin(&session, parent), Point::new(100.0, 50.0)));
        assert_eq!(local(&session, parent).rotation, 0.0);
        assert!(near(
            origin(&session, child),
            child_before + Vector::new(100.0, 50.0)
        ));
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        assert!((local(&session, other).rotation.abs() - core::f64::consts::PI).abs() < 1e-9);
        turning.cancel(&mut session);
        // A scale leaves a locked scale.
        lock(&mut session, other, locked(|locks| locks.scale = true));
        let mut scaling = Gesture::begin(&mut session, OWNER, "Scale", None).unwrap();
        scaling.update(&mut session, Change::Scale(Vector::new(3.0, 3.0)));
        assert_eq!(local(&session, other).scale, Vector::new(1.0, 1.0));
        assert_eq!(local(&session, parent).scale, Vector::new(6.0, 6.0));
        scaling.cancel(&mut session);
        // The snap pie moves only what may move; nothing at all when all of it is locked.
        lock(&mut session, other, locked(|locks| locks.location = true));
        assert!(place_each(&mut session, "Snap", &|_| Point::new(5.0, 5.0)));
        assert!(near(origin(&session, parent), Point::new(5.0, 5.0)));
        assert!(near(origin(&session, other), Point::new(100.0, 50.0)));
        select(&mut session, &[other]);
        assert!(!place_each(&mut session, "Snap", &|_| Point::ORIGIN));
    }

    #[test]
    fn a_cancelled_gesture_puts_everything_back_and_nothing_selected_opens_none() {
        let (mut session, parent, _, other) = session();
        select(&mut session, &[other, parent]);
        let before = session.document().content().0.clone();
        let mut moving = Gesture::begin(&mut session, OWNER, "Move", None).unwrap();
        moving.update(&mut session, Change::Move(Vector::new(30.0, 30.0)));
        moving.cancel(&mut session);
        assert_eq!(session.document().content().0, &before);
        assert_eq!(session.owner(), None);
        select(&mut session, &[]);
        assert!(Gesture::begin(&mut session, OWNER, "Move", None).is_none());
        assert_eq!(session.owner(), None);
    }

    /// A session in Edit mode over an open path of three corners along x, 10 apart, moved to
    /// (100, 50); its last point selected and active, nothing to undo.
    fn extruding() -> (Session, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let path = Path {
            subpaths: vec![koebi_geom::Subpath {
                anchors: (0..3)
                    .map(|i| koebi_geom::Anchor::corner(Point::new(f64::from(i) * 10.0, 0.0)))
                    .collect(),
                closed: false,
                spline: koebi_geom::Spline::Bezier,
            }],
        };
        let object = ops::add_shape(&mut document, page.stack, Shape::Path(path)).unwrap();
        ops::set_location(&mut document, object, Vector::new(100.0, 50.0)).unwrap();
        let mut selection = Selection::default();
        selection.select(object);
        document.select(selection, "Select");
        let mut session = Session::new(document);
        session.set_mode(Mode::Edit).unwrap();
        let mut selection = session.selection().clone();
        let last = point(object, 0, 2);
        selection.select_element(last);
        selection.set_active_element(Some(last));
        session.select(OWNER, selection).unwrap();
        session.document_mut().unwrap().reset_history();
        (session, object)
    }

    fn point(object: NodeId, subpath: u32, anchor: u32) -> Element {
        Element {
            object,
            subpath,
            anchor,
            part: Part::Point,
        }
    }

    fn xs(session: &Session, object: NodeId) -> Vec<Vec<f64>> {
        let path = ops::path_of(session.document(), object).unwrap();
        path.subpaths
            .iter()
            .map(|subpath| subpath.anchors.iter().map(|a| a.position.x).collect())
            .collect()
    }

    #[test]
    fn an_extrusion_adds_a_point_selected_alone_that_the_gesture_moves_as_one_step() {
        let (mut session, object) = extruding();
        // The pointer beyond the last point, at (130, 50) in the world: outward first.
        let extrude = Extrude::toward(&session, Point::new(130.0, 50.0)).unwrap();
        assert_eq!(extrude.from, point(object, 0, 2));
        assert_eq!(extrude.toward, Vector::new(10.0, 0.0));
        let mut gesture =
            Gesture::adding(&mut session, OWNER, Added::Point(extrude), None).unwrap();
        assert_eq!(session.selection().elements(), [point(object, 0, 3)]);
        assert_eq!(
            session.selection().active_element(),
            Some(point(object, 0, 3))
        );
        gesture.update(&mut session, Change::Move(Vector::new(7.0, 0.0)));
        gesture.commit(&mut session);
        assert_eq!(xs(&session, object), [vec![0.0, 10.0, 20.0, 27.0]]);
        assert_eq!(
            session.document().undo_labels().collect::<Vec<_>>(),
            ["Extrude"]
        );
        // The redo panel extrudes again in place of the step, moved its new way.
        assert!(redo(
            &mut session,
            OWNER,
            "Extrude",
            None,
            Some(Added::Point(extrude)),
            Change::Move(Vector::new(-4.0, 0.0))
        ));
        assert_eq!(xs(&session, object), [vec![0.0, 10.0, 20.0, 16.0]]);
        assert_eq!(session.document().undo_labels().count(), 1);
        // Undone, the point and the selection are back.
        session.undo().unwrap();
        assert_eq!(xs(&session, object), [vec![0.0, 10.0, 20.0]]);
        assert_eq!(
            session.selection().active_element(),
            Some(point(object, 0, 2))
        );
    }

    #[test]
    fn the_next_extrusion_goes_another_way_and_a_cancel_leaves_nothing() {
        let (mut session, object) = extruding();
        let first = Extrude::toward(&session, Point::new(130.0, 50.0)).unwrap();
        // The next way from an end: into its segment, before it.
        let gesture =
            Gesture::adding(&mut session, OWNER, Added::Point(first.next()), None).unwrap();
        assert_eq!(xs(&session, object), [vec![0.0, 10.0, 20.0, 20.0]]);
        assert_eq!(session.selection().elements(), [point(object, 0, 2)]);
        gesture.cancel(&mut session);
        assert_eq!(xs(&session, object), [vec![0.0, 10.0, 20.0]]);
        assert_eq!(session.document().undo_labels().count(), 0);
        // From the middle point, the second way is a branch: a new subpath from a junction.
        let mut selection = session.selection().clone();
        selection.clear_elements();
        selection.select_element(point(object, 0, 1));
        selection.set_active_element(Some(point(object, 0, 1)));
        session.select(OWNER, selection).unwrap();
        let middle = Extrude::toward(&session, Point::new(110.0, 80.0)).unwrap();
        let gesture =
            Gesture::adding(&mut session, OWNER, Added::Point(middle.next()), None).unwrap();
        gesture.commit(&mut session);
        assert_eq!(
            xs(&session, object),
            [vec![0.0, 10.0, 20.0], vec![10.0, 10.0]]
        );
        assert_eq!(session.selection().elements(), [point(object, 1, 1)]);
        // Outside Edit mode, or without an active point, nothing to extrude.
        session.set_mode(Mode::Object).unwrap();
        assert_eq!(Extrude::toward(&session, Point::ORIGIN), None);
    }
}
