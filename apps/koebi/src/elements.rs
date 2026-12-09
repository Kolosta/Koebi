//! Edit mode's points, handles, segments and faces over a viewport ([ADR 0032]): the paths
//! edited, what the pointer picks and what a box holds among them, and how they are drawn, in
//! the element mode chosen ([`ElementMode`]).
//!
//! - **The paths edited** ([`Edited`]) are the selected path objects ([`ops::edited_paths`]),
//!   each with its path and its world placement. They are gathered again only when the document
//!   changes (its revision counts the selection and the mode), so a steady frame allocates
//!   nothing.
//! - **What shows:** every point but the hidden ones ([`koebi_geom::hide_points`]), and the
//!   handles of the Bézier anchors touched (one of their parts selected), in their kind's color
//!   as Blender shows them; the control lines of NURBS curves, broken at hidden points. A
//!   selected point or handle end takes the selection's color, the active element the active
//!   object's. A junction shows one point, its lead's: the other members show their handles
//!   when the lead is touched, and no point of their own.
//! - **Picking** within `edit-handle.reach` pixels takes the nearest handle shown first, then
//!   the nearest point. **A box** holds the points and the handles shown inside it.
//! - **Segment mode** shows the segments between points shown, the selected ones (both points
//!   selected) wider in the selection's color; it picks the nearest segment within reach, and a
//!   box holds the segments wholly inside it. **Face mode** shows them with a dot at the center
//!   of each closed subpath, a face; it picks a dot within reach, else the face around the
//!   pointer, and a box holds the faces whose dot it holds. Both select points ([`Target`],
//!   [`Edited::parts`]); deselecting one lets go only of the points no other selected one
//!   holds ([`Edited::released`]). The selected points and handles no selected segment or face
//!   holds (an undo, Select Less or a merge leaves such) show as in Point mode, so that nothing
//!   selected goes unseen.
//!
//! The pen draws the points and handles of the curve it draws with the same marks ([`point`],
//! [`handle`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::{Element, ElementMode, Part};
use koebi_doc::{Mode, NodeId, Selection, Session, ops, transforms};
use koebi_geom::{Affine, HandleKind, Path, Point, Segment, SegmentAt, Spline};
use koebi_render::{LinePrimitive, RectPrimitive, Scene};
use koebi_tokens::component;

/// How points and handles look, from the edit handles' tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct AnchorStyle {
    /// The side of a point, and of a handle's end.
    pub(crate) point: f32,
    /// The inside of a point.
    pub(crate) vertex: Color,
    /// Its ring.
    pub(crate) ring: Color,
    /// The handles of each kind of point, in [`HandleKind::ALL`]'s order.
    pub(crate) handles: [Color; 5],
    /// The lines between the control points of a NURBS curve.
    pub(crate) hull: Color,
    /// The inside of a selected point or handle end.
    pub(crate) selected: Color,
    /// The inside of the active one.
    pub(crate) active: Color,
    /// How near the pointer a point or a handle's end is picked, in logical pixels.
    pub(crate) reach: f32,
    /// The segments of Segment and Face modes.
    pub(crate) edge: Color,
    /// How wide a selected segment is drawn.
    pub(crate) segment_width: f32,
    /// The side of a face's dot.
    pub(crate) face_dot: f32,
}

impl AnchorStyle {
    /// Reads the style from the design's tokens.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            point: design.get(component::EDIT_HANDLE_POINT),
            vertex: design.get(component::EDIT_HANDLE_VERTEX),
            ring: design.get(component::EDIT_HANDLE_VERTEX_RING),
            handles: [
                design.get(component::EDIT_HANDLE_FREE),
                design.get(component::EDIT_HANDLE_ALIGNED),
                design.get(component::EDIT_HANDLE_MIRRORED),
                design.get(component::EDIT_HANDLE_AUTO),
                design.get(component::EDIT_HANDLE_VECTOR),
            ],
            hull: design.get(component::EDIT_HANDLE_NURBS_HULL),
            selected: design.get(component::EDIT_HANDLE_SELECTED),
            active: design.get(component::EDIT_HANDLE_ACTIVE),
            reach: design.get(component::EDIT_HANDLE_REACH),
            edge: design.get(component::EDIT_HANDLE_EDGE),
            segment_width: design.get(component::EDIT_HANDLE_SEGMENT_WIDTH),
            face_dot: design.get(component::EDIT_HANDLE_FACE_DOT),
        }
    }

    /// The color of the handles of a point of `kind`.
    pub(crate) const fn handle(&self, kind: HandleKind) -> Color {
        match kind {
            HandleKind::Corner => self.handles[0],
            HandleKind::Smooth => self.handles[1],
            HandleKind::Symmetric => self.handles[2],
            HandleKind::Auto => self.handles[3],
            HandleKind::Vector => self.handles[4],
        }
    }
}

/// Draws a point at `at` on screen, its inside `fill`.
pub(crate) fn point(scene: &mut Scene, at: Vec2, style: &AnchorStyle, fill: Color) {
    let rect = Rect::from_center_size(at, Vec2::splat(style.point));
    scene.push_rect(&RectPrimitive::new(rect, fill).with_border(1.0, style.ring));
}

/// Draws a handle from its point `from` to its end `to` on screen: the line in `line`, the end
/// a dot in `end`.
pub(crate) fn handle(
    scene: &mut Scene,
    (from, to): (Vec2, Vec2),
    style: &AnchorStyle,
    line: Color,
    end: Color,
) {
    scene.push_line(&LinePrimitive::new(from, to, 1.0, line));
    let side = style.point * 0.75;
    let dot = Rect::from_center_size(to, Vec2::splat(side));
    scene.push_rect(&RectPrimitive::new(dot, end).with_corner_radius(side / 2.0));
}

/// Strokes the line through `points`, `width` wide, in `color`: two segments a primitive.
pub(crate) fn polyline(
    scene: &mut Scene,
    mut points: impl Iterator<Item = Vec2>,
    width: f32,
    color: Color,
) {
    let Some(mut from) = points.next() else {
        return;
    };
    while let Some(to) = points.next() {
        let mut line = LinePrimitive::new(from, to, width, color);
        from = to;
        if let Some(next) = points.next() {
            line = line.then(next);
            from = next;
        }
        scene.push_line(&line);
    }
}

/// A path edited: its object, its path, and its world placement.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct EditedPath {
    /// The path object.
    pub(crate) object: NodeId,
    /// Its path, in its own space.
    pub(crate) path: Arc<Path>,
    /// Its world placement.
    pub(crate) world: Affine,
    /// The members of its junctions that follow a lead, with it ([`Path::followers`]).
    followers: Vec<((usize, usize), (usize, usize))>,
}

impl EditedPath {
    /// The lead of the anchor `anchor` of subpath `subpath`, when it follows one.
    fn lead(&self, subpath: u32, anchor: u32) -> Option<(u32, u32)> {
        let at = (subpath as usize, anchor as usize);
        let found = self.followers.binary_search_by_key(&at, |&(at, _)| at);
        let (_, (s, a)) = self.followers[found.ok()?];
        Some((u32::try_from(s).ok()?, u32::try_from(a).ok()?))
    }

    /// The point Edit mode selects for the anchor `(subpath, anchor)`: its junction's lead's,
    /// or its own.
    fn point(&self, (subpath, anchor): (usize, usize)) -> Option<Element> {
        let (subpath, anchor) = (u32::try_from(subpath).ok()?, u32::try_from(anchor).ok()?);
        let (subpath, anchor) = self.lead(subpath, anchor).unwrap_or((subpath, anchor));
        Some(Element {
            object: self.object,
            subpath,
            anchor,
            part: Part::Point,
        })
    }

    /// Whether the point of the anchor `at` is among `selected` (this object's elements,
    /// sorted).
    fn selected(&self, selected: &[Element], at: (usize, usize)) -> bool {
        self.point(at)
            .is_some_and(|point| selected.binary_search(&point).is_ok())
    }

    /// Whether the segment `at` is selected: its two points are.
    fn segment_selected(&self, selected: &[Element], at: SegmentAt) -> bool {
        at.ends().iter().all(|&end| self.selected(selected, end))
    }

    /// Whether face `subpath` is selected: all its points are.
    fn face_selected(&self, selected: &[Element], subpath: usize) -> bool {
        self.path.subpaths.get(subpath).is_some_and(|face| {
            (0..face.anchors.len()).all(|anchor| self.selected(selected, (subpath, anchor)))
        })
    }

    /// The points of face `subpath`, each as its junction's lead.
    fn face_points(&self, subpath: usize) -> impl Iterator<Item = Element> + '_ {
        let count = self
            .path
            .subpaths
            .get(subpath)
            .map_or(0, |face| face.anchors.len());
        (0..count).filter_map(move |anchor| self.point((subpath, anchor)))
    }

    /// Whether a selected segment but `except` ends at `point`.
    fn segment_holds(&self, selected: &[Element], point: Element, except: SegmentAt) -> bool {
        koebi_geom::shown_segments(&self.path).any(|other| {
            other != except
                && self.segment_selected(selected, other)
                && other
                    .ends()
                    .into_iter()
                    .any(|end| self.point(end) == Some(point))
        })
    }

    /// Whether a selected face but `except` holds `point`.
    fn face_holds(&self, selected: &[Element], point: Element, except: usize) -> bool {
        koebi_geom::shown_faces(&self.path).any(|other| {
            other != except
                && self.face_selected(selected, other)
                && self.face_points(other).any(|held| held == point)
        })
    }

    /// Appends to `out` the elements among `selected` (this object's, sorted) that no selected
    /// segment, or face, of `mode` holds: what it would not show.
    fn loose(&self, selected: &[Element], mode: ElementMode, out: &mut Vec<Element>) {
        let mut held = Vec::new();
        match mode {
            ElementMode::Point => return,
            ElementMode::Segment => {
                for at in koebi_geom::shown_segments(&self.path) {
                    if self.segment_selected(selected, at) {
                        held.extend(at.ends().into_iter().filter_map(|end| self.point(end)));
                    }
                }
            }
            ElementMode::Face => {
                for face in koebi_geom::shown_faces(&self.path) {
                    if self.face_selected(selected, face) {
                        held.extend(self.face_points(face));
                    }
                }
            }
        }
        held.sort_unstable();
        out.extend(
            selected
                .iter()
                .filter(|element| held.binary_search(element).is_err()),
        );
    }

    /// The segment `at` on screen: points along it, its ends included.
    fn segment_on_screen<'a>(
        &'a self,
        at: SegmentAt,
        to_screen: &'a dyn Fn(Point) -> Vec2,
    ) -> impl Iterator<Item = Vec2> + 'a {
        let segment = self.path.edit_segment(at);
        let steps = match segment {
            Some(Segment::Line(_)) => 1,
            Some(_) => CURVE_STEPS,
            None => 0,
        };
        let world = self.world;
        segment.into_iter().flat_map(move |segment| {
            (0..=steps).map(move |step| {
                to_screen(world * segment.eval(f64::from(step) / f64::from(steps)))
            })
        })
    }
}

/// How many straight steps follow a curved segment on screen, to pick and draw it.
const CURVE_STEPS: u32 = 24;

/// The distance from `pointer` to the line through `points`.
fn distance_along(points: impl Iterator<Item = Vec2>, pointer: Vec2) -> f32 {
    let mut best = f32::INFINITY;
    let mut previous: Option<Vec2> = None;
    for point in points {
        let distance = match previous {
            Some(from) => {
                let along = point - from;
                let length = along.dot(along);
                let t = if length > 0.0 {
                    ((pointer - from).dot(along) / length).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                (from + along * t - pointer).length()
            }
            None => (point - pointer).length(),
        };
        best = best.min(distance);
        previous = Some(point);
    }
    best
}

/// What Edit mode finds under the pointer, in its element mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    /// A point or the end of a handle (Point mode).
    Part(Element),
    /// A segment of a path object (Segment mode).
    Segment(NodeId, SegmentAt),
    /// A face of a path object, by subpath (Face mode).
    Face(NodeId, usize),
}

/// A part shown: its element, where it lies in the world, and its anchor's point and kind.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Shown {
    element: Element,
    at: Point,
    anchor: Point,
    kind: HandleKind,
}

/// The paths Edit mode edits in a viewport, kept until the document changes. Its storage
/// stays: a steady frame allocates nothing.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Edited {
    /// The document's generation and revision they were gathered at, and the element mode;
    /// `None` outside Edit mode.
    made: Option<(u64, u64, ElementMode)>,
    paths: Vec<EditedPath>,
    /// What is picked and shown: points, segments or faces.
    mode: ElementMode,
    /// The selected elements no selected segment or face holds, in Segment and Face modes.
    loose: Vec<Element>,
}

impl Edited {
    /// Gathers the paths `session` edits again when its document or the element mode changed
    /// since; none outside Edit mode. `generation` tells documents apart: a new or opened
    /// one's revisions start over.
    pub(crate) fn refresh(&mut self, session: &Session, generation: u64) {
        self.mode = session.context().element_mode;
        let document = session.document();
        let made =
            (session.mode() == Mode::Edit).then(|| (generation, document.revision(), self.mode));
        if made == self.made {
            return;
        }
        self.made = made;
        self.paths.clear();
        self.loose.clear();
        if made.is_none() {
            return;
        }
        let graph = document.graph();
        for object in ops::edited_paths(document) {
            if let Some(path) = ops::path_of(document, object) {
                self.paths.push(EditedPath {
                    object,
                    path: Arc::clone(path),
                    world: transforms::world(graph, object),
                    followers: path.followers(),
                });
            }
        }
        let selection = session.selection();
        for edited in &self.paths {
            let selected = selection.elements_of(edited.object);
            edited.loose(selected, self.mode, &mut self.loose);
        }
    }

    /// Calls `visit` with each part shown under `selection`: every point but a hidden one and a
    /// junction follower's, and the handles of the Bézier anchors touched (a follower's when
    /// its lead is).
    fn each(&self, selection: &Selection, mut visit: impl FnMut(Shown)) {
        for edited in &self.paths {
            let selected = selection.elements_of(edited.object);
            let has = |subpath, anchor, part| {
                let element = Element {
                    object: edited.object,
                    subpath,
                    anchor,
                    part,
                };
                selected.binary_search(&element).is_ok()
            };
            for (s, subpath) in (0..).zip(&edited.path.subpaths) {
                let bezier = subpath.spline == Spline::Bezier;
                for (a, anchor) in (0..).zip(&subpath.anchors) {
                    if anchor.hidden {
                        continue;
                    }
                    let element = |part| Element {
                        object: edited.object,
                        subpath: s,
                        anchor: a,
                        part,
                    };
                    let lead = edited.lead(s, a);
                    let touched = bezier
                        && (Part::ALL.into_iter().any(|part| has(s, a, part))
                            || lead.is_some_and(|(s, a)| has(s, a, Part::Point)));
                    let point = edited.world * anchor.position;
                    for part in Part::ALL {
                        let shown = match part {
                            Part::Point => lead.is_none(),
                            Part::In | Part::Out => touched,
                        };
                        if !shown {
                            continue;
                        }
                        if let Some(at) = anchor.at(part) {
                            visit(Shown {
                                element: element(part),
                                at: edited.world * at,
                                anchor: point,
                                kind: anchor.kind,
                            });
                        }
                    }
                }
            }
        }
    }

    /// What lies under `pointer` (a point of the area) in the element mode: a part
    /// ([`Self::pick`]), the nearest segment within `reach`, or a face, its dot within `reach`
    /// first, else the last one around the pointer. `to_screen` maps the world into the area,
    /// `to_world` back.
    pub(crate) fn find(
        &self,
        selection: &Selection,
        (to_screen, to_world): (&dyn Fn(Point) -> Vec2, &dyn Fn(Vec2) -> Point),
        pointer: Vec2,
        reach: f32,
    ) -> Option<Target> {
        match self.mode {
            ElementMode::Point => self
                .pick(selection, to_screen, pointer, reach)
                .map(Target::Part),
            ElementMode::Segment => {
                let mut nearest: Option<(f32, Target)> = None;
                for edited in &self.paths {
                    for at in koebi_geom::shown_segments(&edited.path) {
                        let distance =
                            distance_along(edited.segment_on_screen(at, to_screen), pointer);
                        if distance <= reach && nearest.is_none_or(|(best, _)| distance < best) {
                            nearest = Some((distance, Target::Segment(edited.object, at)));
                        }
                    }
                }
                nearest.map(|(_, picked)| picked)
            }
            ElementMode::Face => {
                let mut nearest: Option<(f32, Target)> = None;
                for edited in &self.paths {
                    for face in koebi_geom::shown_faces(&edited.path) {
                        if let Some(center) = edited.path.face_center(face) {
                            let distance = (to_screen(edited.world * center) - pointer).length();
                            if distance <= reach && nearest.is_none_or(|(best, _)| distance < best)
                            {
                                nearest = Some((distance, Target::Face(edited.object, face)));
                            }
                        }
                    }
                }
                if let Some((_, dot)) = nearest {
                    return Some(dot);
                }
                // The last face around the pointer, the one drawn over the others.
                let mut around = None;
                for edited in &self.paths {
                    let Some(to_local) = edited.world.inverse() else {
                        continue;
                    };
                    let inside = to_local * to_world(pointer);
                    for face in koebi_geom::shown_faces(&edited.path) {
                        if edited.path.face_winding(face, inside) != 0 {
                            around = Some(Target::Face(edited.object, face));
                        }
                    }
                }
                around
            }
        }
    }

    /// The points and handles `target` stands for: a part, the two points of a segment, the
    /// points of a face; each as its junction's lead, once.
    pub(crate) fn parts(&self, target: Target) -> Vec<Element> {
        let mut parts: Vec<Element> = match target {
            Target::Part(element) => return vec![element],
            Target::Segment(object, at) => self.path_of(object).map_or_else(Vec::new, |edited| {
                at.ends()
                    .into_iter()
                    .filter_map(|end| edited.point(end))
                    .collect()
            }),
            Target::Face(object, face) => self
                .path_of(object)
                .map_or_else(Vec::new, |edited| edited.face_points(face).collect()),
        };
        parts.sort_unstable();
        parts.dedup();
        parts
    }

    /// The points of `target`, a segment or a face, that deselecting it under `selection` lets
    /// go of: those no other selected segment, or face, holds. A part lets go of itself.
    pub(crate) fn released(&self, selection: &Selection, target: Target) -> Vec<Element> {
        let mut parts = self.parts(target);
        let (Target::Segment(object, _) | Target::Face(object, _)) = target else {
            return parts;
        };
        let Some(edited) = self.path_of(object) else {
            return parts;
        };
        let selected = selection.elements_of(object);
        parts.retain(|&point| match target {
            Target::Part(_) => true,
            Target::Segment(_, at) => !edited.segment_holds(selected, point, at),
            Target::Face(_, face) => !edited.face_holds(selected, point, face),
        });
        parts
    }

    /// The path edited of `object`.
    fn path_of(&self, object: NodeId) -> Option<&EditedPath> {
        self.paths.iter().find(|edited| edited.object == object)
    }

    /// The element shown under `pointer` (a point of the area) within `reach`: the nearest
    /// handle's end, else the nearest point. `to_screen` maps the world into the area.
    pub(crate) fn pick(
        &self,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        pointer: Vec2,
        reach: f32,
    ) -> Option<Element> {
        let [handle, point] = self.nearest(selection, to_screen, pointer, reach);
        handle.or(point)
    }

    /// The point shown under `pointer` within `reach`, handles left aside: where the pen goes
    /// on from.
    pub(crate) fn pick_point(
        &self,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        pointer: Vec2,
        reach: f32,
    ) -> Option<Element> {
        let [_, point] = self.nearest(selection, to_screen, pointer, reach);
        point
    }

    /// The nearest handle's end shown under `pointer` within `reach`, and the nearest point.
    fn nearest(
        &self,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        pointer: Vec2,
        reach: f32,
    ) -> [Option<Element>; 2] {
        let mut nearest: [Option<(f32, Element)>; 2] = [None, None];
        self.each(selection, |shown| {
            let distance = (to_screen(shown.at) - pointer).length();
            let slot = &mut nearest[usize::from(shown.element.part == Part::Point)];
            if distance <= reach && slot.is_none_or(|(best, _)| distance < best) {
                *slot = Some((distance, shown.element));
            }
        });
        nearest.map(|nearest| nearest.map(|(_, element)| element))
    }

    /// Appends to `out` the elements a box over `rect` (of the area) holds, in the element
    /// mode: the points and handles shown inside it; the points of the segments inside it; the
    /// points of the faces whose dot is.
    pub(crate) fn boxed(
        &self,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        rect: Rect,
        out: &mut Vec<Element>,
    ) {
        match self.mode {
            ElementMode::Point => self.each(selection, |shown| {
                if rect.contains(to_screen(shown.at)) {
                    out.push(shown.element);
                }
            }),
            ElementMode::Segment => {
                for edited in &self.paths {
                    for at in koebi_geom::shown_segments(&edited.path) {
                        if edited
                            .segment_on_screen(at, to_screen)
                            .all(|point| rect.contains(point))
                        {
                            out.extend(at.ends().into_iter().filter_map(|end| edited.point(end)));
                        }
                    }
                }
            }
            ElementMode::Face => {
                for edited in &self.paths {
                    for face in koebi_geom::shown_faces(&edited.path) {
                        let dot = edited.path.face_center(face);
                        if dot.is_some_and(|dot| rect.contains(to_screen(edited.world * dot))) {
                            let count = edited.path.subpaths[face].anchors.len();
                            let points =
                                (0..count).filter_map(|anchor| edited.point((face, anchor)));
                            out.extend(points);
                        }
                    }
                }
            }
        }
    }

    /// Draws what the element mode shows under `selection`: the control lines of NURBS
    /// curves, the handles, then the points; the segments, the selected ones over the others;
    /// or the segments and the dots of the faces.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &AnchorStyle,
    ) {
        match self.mode {
            ElementMode::Point => self.draw_parts(scene, selection, to_screen, style),
            ElementMode::Segment | ElementMode::Face => {
                self.draw_segments(scene, selection, to_screen, style);
            }
        }
    }

    /// Draws the segments shown, those selected over the others, wider; in Face mode, those of
    /// the faces selected, and the faces' dots.
    fn draw_segments(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &AnchorStyle,
    ) {
        let faces = self.mode == ElementMode::Face;
        for selected_pass in [false, true] {
            for edited in &self.paths {
                let elements = selection.elements_of(edited.object);
                // Whether the face of the segments' subpath is selected, worked out once a
                // subpath: they come in order.
                let mut face: Option<(usize, bool)> = None;
                for at in koebi_geom::shown_segments(&edited.path) {
                    let selected = if faces {
                        match face {
                            Some((subpath, whole)) if subpath == at.subpath => whole,
                            _ => {
                                let whole = edited
                                    .path
                                    .subpaths
                                    .get(at.subpath)
                                    .is_some_and(|subpath| subpath.closed)
                                    && edited.face_selected(elements, at.subpath);
                                face = Some((at.subpath, whole));
                                whole
                            }
                        }
                    } else {
                        edited.segment_selected(elements, at)
                    };
                    if selected != selected_pass {
                        continue;
                    }
                    let (width, color) = if selected {
                        (style.segment_width, style.selected)
                    } else {
                        (1.0, style.edge)
                    };
                    polyline(scene, edited.segment_on_screen(at, to_screen), width, color);
                }
            }
        }
        if faces {
            self.draw_dots(scene, selection, to_screen, style);
        }
        self.draw_loose(scene, selection, to_screen, style);
    }

    /// Draws the faces' dots, the selected ones in the selection's color.
    fn draw_dots(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &AnchorStyle,
    ) {
        for edited in &self.paths {
            let elements = selection.elements_of(edited.object);
            for face in koebi_geom::shown_faces(&edited.path) {
                let Some(center) = edited.path.face_center(face) else {
                    continue;
                };
                let fill = if edited.face_selected(elements, face) {
                    style.selected
                } else {
                    style.vertex
                };
                let rect = Rect::from_center_size(
                    to_screen(edited.world * center),
                    Vec2::splat(style.face_dot),
                );
                scene.push_rect(&RectPrimitive::new(rect, fill).with_border(1.0, style.ring));
            }
        }
    }

    /// Draws the selected points and handles no selected segment or face holds, as Point mode
    /// draws them.
    fn draw_loose(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &AnchorStyle,
    ) {
        for &element in &self.loose {
            let Some(edited) = self.path_of(element.object) else {
                continue;
            };
            let anchor = edited
                .path
                .subpaths
                .get(element.subpath as usize)
                .and_then(|subpath| subpath.anchors.get(element.anchor as usize));
            let Some((anchor, at)) =
                anchor.and_then(|anchor| Some((anchor, anchor.at(element.part)?)))
            else {
                continue;
            };
            let color = if selection.active_element() == Some(element) {
                style.active
            } else {
                style.selected
            };
            let at = to_screen(edited.world * at);
            if element.part == Part::Point {
                point(scene, at, style, color);
            } else {
                let from = to_screen(edited.world * anchor.position);
                handle(scene, (from, at), style, style.handle(anchor.kind), color);
            }
        }
    }

    /// Draws the parts shown under `selection`: the control lines of NURBS curves, the
    /// handles, then the points.
    fn draw_parts(
        &self,
        scene: &mut Scene,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        style: &AnchorStyle,
    ) {
        for edited in &self.paths {
            for subpath in &edited.path.subpaths {
                if !matches!(subpath.spline, Spline::Nurbs { .. }) {
                    continue;
                }
                // The control polygon, broken where a point is hidden.
                let back = subpath.anchors.first().filter(|_| subpath.closed);
                let mut points = subpath.anchors.iter().chain(back);
                loop {
                    let mut run = points
                        .by_ref()
                        .skip_while(|anchor| anchor.hidden)
                        .take_while(|anchor| !anchor.hidden)
                        .peekable();
                    if run.peek().is_none() {
                        break;
                    }
                    let run = run.map(|anchor| to_screen(edited.world * anchor.position));
                    polyline(scene, run, 1.0, style.hull);
                }
            }
        }
        let fill = |element: Element, otherwise: Color| {
            if selection.active_element() == Some(element) {
                style.active
            } else if selection.contains_element(element) {
                style.selected
            } else {
                otherwise
            }
        };
        self.each(selection, |shown| {
            if shown.element.part != Part::Point {
                let color = style.handle(shown.kind);
                let ends = (to_screen(shown.anchor), to_screen(shown.at));
                handle(scene, ends, style, color, fill(shown.element, color));
            }
        });
        self.each(selection, |shown| {
            if shown.element.part == Part::Point {
                point(
                    scene,
                    to_screen(shown.at),
                    style,
                    fill(shown.element, style.vertex),
                );
            }
        });
    }
}

#[cfg(test)]
mod tests;
