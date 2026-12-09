//! Edit mode's points and handles over a viewport ([ADR 0032]): the paths edited, what the
//! pointer picks and what a box holds among their parts, and how they are drawn.
//!
//! - **The paths edited** ([`Edited`]) are the selected path objects ([`ops::edited_paths`]),
//!   each with its path and its world placement. They are gathered again only when the document
//!   changes (its revision counts the selection and the mode), so a steady frame allocates
//!   nothing.
//! - **What shows:** every point but the hidden ones ([`koebi_geom::hide_points`]), and the
//!   handles of the Bézier anchors touched (one of their parts selected), in their kind's color
//!   as Blender shows them; the control lines of NURBS curves, broken at hidden points. A selected point or handle end takes the selection's color, the active element
//!   the active object's. A junction shows one point, its lead's: the other members show
//!   their handles when the lead is touched, and no point of their own.
//! - **Picking** within `edit-handle.reach` pixels takes the nearest handle shown first, then
//!   the nearest point. **A box** holds the points and the handles shown inside it.
//!
//! The pen draws the points and handles of the curve it draws with the same marks ([`point`],
//! [`handle`]).
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

use std::sync::Arc;

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::session::{Element, Part};
use koebi_doc::{Mode, NodeId, Selection, Session, ops, transforms};
use koebi_geom::{Affine, HandleKind, Path, Point, Spline};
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
    /// The document's generation and revision they were gathered at; `None` outside Edit mode.
    made: Option<(u64, u64)>,
    paths: Vec<EditedPath>,
}

impl Edited {
    /// Gathers the paths `session` edits again when its document changed since; none outside
    /// Edit mode. `generation` tells documents apart: a new or opened one's revisions start
    /// over.
    pub(crate) fn refresh(&mut self, session: &Session, generation: u64) {
        let document = session.document();
        let made = (session.mode() == Mode::Edit).then(|| (generation, document.revision()));
        if made == self.made {
            return;
        }
        self.made = made;
        self.paths.clear();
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

    /// Appends to `out` the elements shown inside `rect` (of the area), in order.
    pub(crate) fn boxed(
        &self,
        selection: &Selection,
        to_screen: &dyn Fn(Point) -> Vec2,
        rect: Rect,
        out: &mut Vec<Element>,
    ) {
        self.each(selection, |shown| {
            if rect.contains(to_screen(shown.at)) {
                out.push(shown.element);
            }
        });
    }

    /// Draws the parts shown under `selection`: the control lines of NURBS curves, the
    /// handles, then the points.
    pub(crate) fn draw(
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
mod tests {
    use koebi_geom::{Anchor, Subpath, Vector};

    use super::*;

    const OBJECT: NodeId = NodeId(3);

    fn element(subpath: u32, anchor: u32, part: Part) -> Element {
        Element {
            object: OBJECT,
            subpath,
            anchor,
            part,
        }
    }

    /// A Bézier subpath of two symmetric anchors, 100 apart, handles 20 long, and a NURBS one
    /// below; placed 10 to the right.
    fn edited() -> Edited {
        let bezier = Subpath {
            anchors: vec![
                Anchor::symmetric(Point::new(0.0, 0.0), Vector::new(20.0, 0.0)),
                Anchor::symmetric(Point::new(100.0, 0.0), Vector::new(20.0, 0.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        };
        let nurbs = Subpath {
            anchors: vec![
                Anchor::symmetric(Point::new(0.0, 50.0), Vector::new(20.0, 0.0)),
                Anchor::corner(Point::new(50.0, 80.0)),
            ],
            closed: false,
            spline: Spline::Nurbs {
                order: 3,
                knots: koebi_geom::NurbsKnots::default(),
            },
        };
        edited_path(Path {
            subpaths: vec![bezier, nurbs],
        })
    }

    /// `path` edited, placed 10 to the right.
    fn edited_path(path: Path) -> Edited {
        Edited {
            made: Some((0, 0)),
            paths: vec![EditedPath {
                object: OBJECT,
                followers: path.followers(),
                path: Arc::new(path),
                world: Affine::translate(Vector::new(10.0, 0.0)),
            }],
        }
    }

    #[allow(clippy::cast_possible_truncation, reason = "test coordinates, small")]
    fn screen(point: Point) -> Vec2 {
        Vec2::new(point.x as f32, point.y as f32)
    }

    #[test]
    fn handles_show_on_touched_bezier_anchors_alone_and_are_picked_before_points() {
        let edited = edited();
        let mut selection = Selection::default();
        // Nothing touched: the first point's out handle, at (30, 0), is not shown.
        let near_handle = Vec2::new(27.0, 0.0);
        assert_eq!(edited.pick(&selection, &screen, near_handle, 9.0), None);
        assert_eq!(
            edited.pick(&selection, &screen, Vec2::new(14.0, 3.0), 9.0),
            Some(element(0, 0, Part::Point))
        );
        // The point selected: its handles show, and the out handle wins over the point within
        // reach of both, though the point is nearer.
        selection.select_element(element(0, 0, Part::Point));
        assert_eq!(
            edited.pick(&selection, &screen, Vec2::new(18.0, 0.0), 15.0),
            Some(element(0, 0, Part::Out))
        );
        assert_eq!(
            edited.pick(&selection, &screen, near_handle, 9.0),
            Some(element(0, 0, Part::Out))
        );
        // Beyond the reach, nothing.
        assert_eq!(
            edited.pick(&selection, &screen, Vec2::new(60.0, 0.0), 9.0),
            None
        );
        // A NURBS anchor shows no handles, touched or not.
        selection.select_element(element(1, 0, Part::Point));
        assert_eq!(
            edited.pick(&selection, &screen, Vec2::new(29.0, 50.0), 9.0),
            None
        );
    }

    #[test]
    fn a_junction_shows_its_leads_point_and_every_members_handles() {
        // A branch from the second point of the Bézier subpath, its start leaving with a
        // handle up.
        let mut path = Arc::unwrap_or_clone(edited().paths.swap_remove(0).path);
        let junction = Some(path.new_junction());
        path.subpaths[0].anchors[1].junction = junction;
        path.subpaths.push(Subpath {
            anchors: vec![
                Anchor {
                    handle_out: Some(Vector::new(0.0, -20.0)),
                    junction,
                    ..Anchor::corner(Point::new(100.0, 0.0))
                },
                Anchor::corner(Point::new(100.0, -50.0)),
            ],
            closed: false,
            spline: Spline::Bezier,
        });
        let edited = edited_path(path);
        let mut selection = Selection::default();
        // One point at the junction, the lead's.
        let rect = Rect::from_min_max(Vec2::new(105.0, -5.0), Vec2::new(115.0, 5.0));
        let mut out = Vec::new();
        edited.boxed(&selection, &screen, rect, &mut out);
        assert_eq!(out, [element(0, 1, Part::Point)]);
        // The lead selected: the branch start's handle shows too.
        selection.select_element(element(0, 1, Part::Point));
        assert_eq!(
            edited.pick(&selection, &screen, Vec2::new(110.0, -18.0), 9.0),
            Some(element(2, 0, Part::Out))
        );
    }

    #[test]
    fn hidden_points_show_nothing_and_are_not_picked() {
        let mut path = Arc::unwrap_or_clone(edited().paths.swap_remove(0).path);
        path.subpaths[0].anchors[1].hidden = true;
        let edited = edited_path(path);
        let mut selection = Selection::default();
        selection.select_element(element(0, 1, Part::Out));
        let rect = Rect::from_min_max(Vec2::new(-20.0, -5.0), Vec2::new(200.0, 5.0));
        let mut out = Vec::new();
        edited.boxed(&selection, &screen, rect, &mut out);
        assert_eq!(out, [element(0, 0, Part::Point)]);
        assert_eq!(
            edited.pick(&selection, &screen, Vec2::new(110.0, 0.0), 9.0),
            None
        );
    }

    #[test]
    fn a_box_holds_the_points_and_the_handles_shown_inside_it() {
        let edited = edited();
        let mut selection = Selection::default();
        let rect = Rect::from_min_max(Vec2::new(-20.0, -5.0), Vec2::new(115.0, 5.0));
        let mut out = Vec::new();
        edited.boxed(&selection, &screen, rect, &mut out);
        assert_eq!(
            out,
            [element(0, 0, Part::Point), element(0, 1, Part::Point)]
        );
        // The second anchor touched: its in handle, at (90, 0), is inside; its out handle, at
        // (130, 0), is not.
        selection.select_element(element(0, 1, Part::Out));
        out.clear();
        edited.boxed(&selection, &screen, rect, &mut out);
        assert_eq!(
            out,
            [
                element(0, 0, Part::Point),
                element(0, 1, Part::Point),
                element(0, 1, Part::In)
            ]
        );
    }

    #[test]
    fn the_paths_are_gathered_again_only_when_the_document_changes() {
        let (mut document, page) = ops::new_document().unwrap();
        let path = Path {
            subpaths: vec![Subpath {
                anchors: vec![
                    Anchor::corner(Point::ORIGIN),
                    Anchor::corner(Point::new(5.0, 0.0)),
                ],
                closed: false,
                spline: Spline::Bezier,
            }],
        };
        let object = ops::add_shape(&mut document, page.stack, ops::Shape::Path(path)).unwrap();
        let mut session = Session::new(document);
        let mut edited = Edited::default();
        // Outside Edit mode, nothing.
        edited.refresh(&session, 1);
        assert_eq!(edited.paths, []);
        let mut selection = Selection::default();
        selection.select(object);
        session
            .select(koebi_doc::session::Owner(1), selection)
            .unwrap();
        session.set_mode(Mode::Edit).unwrap();
        edited.refresh(&session, 1);
        assert_eq!(edited.paths.len(), 1);
        assert_eq!(edited.paths[0].object, object);
        // Kept as it is while nothing changes; gathered again for another document.
        let kept = edited.clone();
        edited.paths[0].world = Affine::translate(Vector::new(1.0, 0.0));
        edited.refresh(&session, 1);
        assert_ne!(edited, kept);
        edited.refresh(&session, 2);
        assert_eq!(edited.paths, kept.paths);
        // Back in Object mode, none.
        session.set_mode(Mode::Object).unwrap();
        edited.refresh(&session, 2);
        assert_eq!(edited.paths, []);
    }
}
