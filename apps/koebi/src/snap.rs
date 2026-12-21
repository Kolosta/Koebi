//! Snapping (#302): transforms and drawing land on increments, the grid, and the document's
//! geometry, as in Blender and Carto.
//!
//! - **Targets** ([`Targets`]), gathered once when a gesture begins from what the canvas draws,
//!   leaving out what moves: the ends of every segment (*Vertex*), their middles (*Edge
//!   Center*), the outlines themselves (*Edge*), the inside of filled outlines (*Face*: the
//!   pointer's own point, held while over a face). A stroke counts by its line, not by the
//!   edges of its outline. The grid's dots come from the view's zoom.
//! - **Finding** ([`Targets::find`]): the nearest target within a reach in the view's pixels,
//!   vertices first, then edge centers, then edges, then the grid, then faces: a corner beats
//!   the edge it lies on.
//! - **Increments** ([`increment`]): a value rounded to steps (10 units and 5° by default; 1 and
//!   1° under Shift; scales by tenths, hundredths under Shift).
//! - **The base** (the session's *Snap Base*): the point of the selection that lands on the
//!   target: the one closest to a target, the pivot, the median point or the active object's
//!   origin.
//!
//! The magnet of the session's settings snaps; Ctrl inverts it during a gesture. Which
//! transforms snap follows the settings' *Affect*. A [`Snapper`] holds what a gesture snaps
//! with, and marks what its last move engaged: a ring on the target, dots on the candidates
//! near where it lands.

use std::sync::Arc;

use koebi_core::{Color, Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::eval::{Program, Step};
use koebi_doc::session::{SnapAffect, SnapBase, SnapTargets, Snapping};
use koebi_geom::{Contours, FillRule, Point, Vector};
use koebi_render::{RectPrimitive, Scene};

/// The most candidates marked near where a move lands.
const CANDIDATES: usize = 16;

/// What a snap landed on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// An end of a segment.
    Vertex,
    /// The middle of a segment.
    EdgeCenter,
    /// The nearest point of an outline.
    Edge,
    /// A dot of the grid.
    Grid,
    /// The inside of a filled outline.
    Face,
}

/// A target engaged: where, and what it is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Found {
    /// The point, in the world.
    pub(crate) point: Point,
    /// What it is.
    pub(crate) kind: Kind,
}

/// What a gesture can snap to, gathered when it begins.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Targets {
    vertices: Vec<Point>,
    centers: Vec<Point>,
    outlines: Vec<(Arc<Contours>, bool)>,
}

impl Targets {
    /// The targets of what `pages` draw, but the objects `moving` says move.
    pub(crate) fn gather(pages: &[Arc<Program>], moving: &dyn Fn(NodeId) -> bool) -> Self {
        let mut targets = Self::default();
        for step in pages.iter().flat_map(|page| page.steps()) {
            let (object, geometry, filled) = match step {
                // A stroke snaps on its line, not on the edges of its outline.
                Step::Draw(draw) => match &draw.line {
                    Some(line) => (draw.object, line, false),
                    None => (draw.object, &draw.outline, true),
                },
                Step::ViewStroke(stroke) => (stroke.object, &stroke.geometry, false),
                _ => continue,
            };
            if object.is_none_or(moving) {
                continue;
            }
            if targets
                .outlines
                .iter()
                .any(|(known, _)| Arc::ptr_eq(known, geometry))
            {
                continue;
            }
            for contour in geometry.contours() {
                for segment in contour.segments() {
                    targets.vertices.push(segment.start());
                    targets.vertices.push(segment.end());
                    targets.centers.push(segment.eval(0.5));
                }
            }
            targets.outlines.push((Arc::clone(geometry), filled));
        }
        targets
    }

    /// The vertices of `pages`' drawing of the objects `moving` says move: the points of the
    /// selection that may land on a target (the *Closest* base).
    pub(crate) fn moving_vertices(
        pages: &[Arc<Program>],
        moving: &dyn Fn(NodeId) -> bool,
    ) -> Vec<Point> {
        let mut points = Vec::new();
        for step in pages.iter().flat_map(|page| page.steps()) {
            let (object, geometry) = match step {
                Step::Draw(draw) => (draw.object, draw.line.as_ref().unwrap_or(&draw.outline)),
                Step::ViewStroke(stroke) => (stroke.object, &stroke.geometry),
                _ => continue,
            };
            if object.is_some_and(moving) {
                for contour in geometry.contours() {
                    for segment in contour.segments() {
                        points.push(segment.start());
                    }
                }
            }
        }
        points
    }

    /// The target of `set` nearest to `point` within `reach` (world units), the grid's dots
    /// `grid` apart; the kinds in the order corners win over their edges.
    pub(crate) fn find(
        &self,
        point: Point,
        reach: f64,
        set: SnapTargets,
        grid: Option<f64>,
    ) -> Option<Found> {
        let nearest = |points: &[Point], kind: Kind| {
            points
                .iter()
                .map(|&candidate| (candidate, candidate.distance(point)))
                .filter(|&(_, distance)| distance <= reach)
                .min_by(|a, b| a.1.total_cmp(&b.1))
                .map(|(point, _)| Found { point, kind })
        };
        if set.contains(SnapTargets::VERTEX)
            && let Some(found) = nearest(&self.vertices, Kind::Vertex)
        {
            return Some(found);
        }
        if set.contains(SnapTargets::EDGE_CENTER)
            && let Some(found) = nearest(&self.centers, Kind::EdgeCenter)
        {
            return Some(found);
        }
        if set.contains(SnapTargets::EDGE) {
            let edge = self
                .outlines
                .iter()
                .filter_map(|(outline, _)| outline.nearest(point))
                .filter(|found| found.distance <= reach)
                .min_by(|a, b| a.distance.total_cmp(&b.distance));
            if let Some(found) = edge {
                return Some(Found {
                    point: found.point,
                    kind: Kind::Edge,
                });
            }
        }
        if set.contains(SnapTargets::GRID)
            && let Some(spacing) = grid.filter(|spacing| *spacing > 0.0)
        {
            let dot = Point::new(
                (point.x / spacing).round() * spacing,
                (point.y / spacing).round() * spacing,
            );
            if dot.distance(point) <= reach {
                return Some(Found {
                    point: dot,
                    kind: Kind::Grid,
                });
            }
        }
        if set.contains(SnapTargets::FACE)
            && self
                .outlines
                .iter()
                .any(|(outline, filled)| *filled && outline.contains(point, FillRule::NonZero))
        {
            return Some(Found {
                point,
                kind: Kind::Face,
            });
        }
        None
    }

    /// The targets of `set` within `reach` of `point`, at most `limit`: the candidates a
    /// viewport marks near the pointer.
    pub(crate) fn near(
        &self,
        point: Point,
        reach: f64,
        set: SnapTargets,
        limit: usize,
    ) -> impl Iterator<Item = Point> + '_ {
        let vertices = set
            .contains(SnapTargets::VERTEX)
            .then_some(self.vertices.iter())
            .into_iter()
            .flatten();
        let centers = set
            .contains(SnapTargets::EDGE_CENTER)
            .then_some(self.centers.iter())
            .into_iter()
            .flatten();
        vertices
            .chain(centers)
            .copied()
            .filter(move |candidate| candidate.distance(point) <= reach)
            .take(limit)
    }
}

/// A move snapped: each of `bases` (points of the selection) moved by `motion`, the one that
/// lands nearest a target of `set` within `reach` taken onto it, kept along `axis` when there
/// is one; else the motion rounded to `step` along `axes` when `set` holds the increment.
/// Returns the motion and the target engaged.
#[allow(
    clippy::too_many_arguments,
    reason = "a snap's settings, read apart from the session"
)]
pub(crate) fn snap_move(
    motion: Vector,
    bases: &[Point],
    targets: &Targets,
    set: SnapTargets,
    reach: f64,
    grid: Option<f64>,
    step: f64,
    axes: [Vector; 2],
    axis: Option<usize>,
) -> (Vector, Option<Found>) {
    let geometric = set.with(SnapTargets::INCREMENT, false);
    let mut best: Option<(Found, Point, f64)> = None;
    for &base in bases {
        let at = base + motion;
        if let Some(found) = targets.find(at, reach, geometric, grid) {
            let distance = found.point.distance(at);
            if best.is_none_or(|(_, _, nearest)| distance < nearest) {
                best = Some((found, base, distance));
            }
        }
    }
    if let Some((found, base, _)) = best {
        let landed = found.point - base;
        let landed = match axis {
            Some(index) => {
                let along = axes[index];
                along * (landed.x * along.x + landed.y * along.y)
            }
            None => landed,
        };
        return (landed, Some(found));
    }
    if set.contains(SnapTargets::INCREMENT) {
        return (increment_along(motion, step, axes), None);
    }
    (motion, None)
}

/// What snapping reads from the view each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SnapView {
    /// How near a target lands on it, in world units.
    pub(crate) reach: f64,
    /// The spacing of the grid's dots shown, in world units.
    pub(crate) grid: Option<f64>,
}

/// The base points a move can land with, as the gesture gives them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Bases {
    /// The pivot, or the median when each object turns about its own origin.
    pub(crate) pivot: Point,
    /// The median of the origins.
    pub(crate) median: Point,
    /// The active object's origin.
    pub(crate) active: Option<Point>,
}

/// How snapping's marks look.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SnapStyle {
    /// The marks.
    pub(crate) mark: Color,
    /// Their outline, which keeps them visible on light pages.
    pub(crate) outline: Color,
    /// A candidate's dot, in local units; the ring is three times as wide.
    pub(crate) size: f32,
}

/// What a gesture snaps with: the targets that do not move, and the selection's points, both
/// gathered when it begins; and what its last move engaged, to mark it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Snapper {
    targets: Targets,
    moving: Vec<Point>,
    /// The target the last move landed on.
    snapped: Option<Found>,
    /// The vertices and middles near where it landed.
    candidates: Vec<Point>,
}

impl Snapper {
    /// The snapper of `pages`' drawing, the objects `moves` says move leaving it.
    pub(crate) fn new(pages: &[Arc<Program>], moves: &dyn Fn(NodeId) -> bool) -> Self {
        Self {
            targets: Targets::gather(pages, moves),
            moving: Targets::moving_vertices(pages, moves),
            snapped: None,
            candidates: Vec::with_capacity(CANDIDATES),
        }
    }

    /// The snapper of copies the pages do not draw yet, lying over the objects they copy, which
    /// `copied` says: the points of those move, and every object drawn is a target.
    pub(crate) fn of_copies(pages: &[Arc<Program>], copied: &dyn Fn(NodeId) -> bool) -> Self {
        Self {
            targets: Targets::gather(pages, &|_| false),
            moving: Targets::moving_vertices(pages, copied),
            snapped: None,
            candidates: Vec::with_capacity(CANDIDATES),
        }
    }

    /// The snapper of points and handles moving: `moving`, where they lie in the world; the
    /// targets are what `pages` draw but the objects `moves` says move, and the points `still`
    /// left in place.
    pub(crate) fn with_moving(
        pages: &[Arc<Program>],
        moves: &dyn Fn(NodeId) -> bool,
        moving: Vec<Point>,
        still: impl IntoIterator<Item = Point>,
    ) -> Self {
        let mut targets = Targets::gather(pages, moves);
        targets.vertices.extend(still);
        Self {
            targets,
            moving,
            snapped: None,
            candidates: Vec::with_capacity(CANDIDATES),
        }
    }

    /// Forgets what the last move engaged: nothing is marked.
    pub(crate) fn unmark(&mut self) {
        self.snapped = None;
        self.candidates.clear();
    }

    /// Draws the target engaged, a ring, and the candidates, dots, through `to_screen`.
    pub(crate) fn draw(
        &self,
        scene: &mut Scene,
        style: SnapStyle,
        to_screen: &dyn Fn(Point) -> Vec2,
    ) {
        for &candidate in &self.candidates {
            let dot = Rect::from_center_size(to_screen(candidate), Vec2::splat(style.size));
            scene.push_rect(
                &RectPrimitive::new(dot, style.mark)
                    .with_corner_radius(style.size / 2.0)
                    .with_border(1.0, style.outline),
            );
        }
        if let Some(found) = self.snapped {
            // A ring over its outline.
            let ring =
                Rect::from_center_size(to_screen(found.point), Vec2::splat(style.size * 3.0));
            for (width, color) in [(3.0, style.outline), (1.0, style.mark)] {
                scene.push_rect(
                    &RectPrimitive::new(ring, Color::TRANSPARENT)
                        .with_corner_radius(style.size * 1.5)
                        .with_border(width, color),
                );
            }
        }
    }

    /// `motion` snapped as `settings` say, when they snap moves: the base point they name
    /// (among `bases`, or the selection's points) landing on a target, or increments (finer
    /// when `precise`), kept along `axis` of `axes`. The target engaged and the candidates near
    /// where the pivot lands are marked.
    #[allow(clippy::too_many_arguments, reason = "a move and the view it snaps in")]
    pub(crate) fn snap_move(
        &mut self,
        settings: &Snapping,
        bases: Bases,
        motion: Vector,
        view: SnapView,
        precise: bool,
        axes: [Vector; 2],
        axis: Option<usize>,
    ) -> Vector {
        self.unmark();
        if !settings.affect.contains(SnapAffect::MOVE) {
            return motion;
        }
        let base = match settings.base {
            SnapBase::Pivot => Some(bases.pivot),
            SnapBase::Median => Some(bases.median),
            SnapBase::Active => Some(bases.active.unwrap_or(bases.median)),
            SnapBase::Closest if self.moving.is_empty() => Some(bases.pivot),
            SnapBase::Closest => None,
        };
        let single = base.map(|point| [point]);
        let points: &[Point] = single.as_ref().map_or(&self.moving, |point| point);
        let step = if precise {
            settings.move_precision
        } else {
            settings.move_increment
        };
        let (motion, found) = snap_move(
            motion,
            points,
            &self.targets,
            settings.targets,
            view.reach,
            view.grid,
            step,
            axes,
            axis,
        );
        self.snapped = found;
        self.candidates.extend(self.targets.near(
            bases.pivot + motion,
            view.reach * 4.0,
            settings.targets,
            CANDIDATES,
        ));
        motion
    }

    /// `point` snapped as `settings` say: onto the nearest target within reach, else rounded to
    /// increments along the world's axes when the set holds them (finer when `precise`): where
    /// a placed point lands (the 2D cursor, a point drawn). The target engaged and the
    /// candidates near the point are marked.
    pub(crate) fn snap_point(
        &mut self,
        settings: &Snapping,
        point: Point,
        view: SnapView,
        precise: bool,
    ) -> Point {
        self.unmark();
        let geometric = settings.targets.with(SnapTargets::INCREMENT, false);
        let landed = if let Some(found) = self.targets.find(point, view.reach, geometric, view.grid)
        {
            self.snapped = Some(found);
            found.point
        } else if settings.targets.contains(SnapTargets::INCREMENT) {
            let step = if precise {
                settings.move_precision
            } else {
                settings.move_increment
            };
            let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
            Point::ORIGIN + increment_along(point - Point::ORIGIN, step, axes)
        } else {
            point
        };
        self.candidates.extend(self.targets.near(
            landed,
            view.reach * 4.0,
            settings.targets,
            CANDIDATES,
        ));
        landed
    }
}

/// `value` rounded to a whole number of `step`s; `value` itself without a positive step.
pub(crate) fn increment(value: f64, step: f64) -> f64 {
    if step > 0.0 && step.is_finite() {
        (value / step).round() * step
    } else {
        value
    }
}

/// `motion` rounded to `step`s along each of `axes` (unit vectors of the orientation).
pub(crate) fn increment_along(motion: Vector, step: f64, axes: [Vector; 2]) -> Vector {
    let along = |axis: Vector| increment(motion.x * axis.x + motion.y * axis.y, step);
    axes[0] * along(axes[0]) + axes[1] * along(axes[1])
}

#[cfg(test)]
mod tests {
    use koebi_doc::eval::Evaluator;
    use koebi_doc::ops::{self, Shape};
    use koebi_doc::session::{DefaultStroke, DefaultStyle};

    use super::*;

    /// The program of a page with two 10 × 10 squares, the second moved to (100, 0); and them.
    fn program() -> (Arc<Program>, NodeId, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let a = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let b = ops::add_shape(&mut document, page.stack, square).unwrap();
        ops::set_location(&mut document, b, Vector::new(100.0, 0.0)).unwrap();
        let mut evaluator = Evaluator::new();
        (Arc::clone(&evaluator.programs(&document)[0]), a, b)
    }

    fn all() -> SnapTargets {
        [
            SnapTargets::VERTEX,
            SnapTargets::EDGE_CENTER,
            SnapTargets::EDGE,
            SnapTargets::GRID,
            SnapTargets::FACE,
        ]
        .into_iter()
        .fold(SnapTargets::NONE, |set, target| set.with(target, true))
    }

    #[test]
    fn corners_beat_edge_centers_which_beat_edges_the_grid_and_faces() {
        let (program, a, b) = program();
        // `a` moves: only `b`'s square (from (95, -5) to (105, 5)) is a target.
        let targets = Targets::gather(core::slice::from_ref(&program), &|object| object == a);
        let corner = Point::new(105.0, 5.0);
        let found = targets.find(Point::new(104.0, 4.0), 3.0, all(), Some(50.0));
        assert_eq!(
            found.map(|found| (found.point, found.kind)),
            Some((corner, Kind::Vertex))
        );
        // The middle of the right side.
        let found = targets
            .find(Point::new(104.0, 0.5), 2.0, all(), None)
            .unwrap();
        assert_eq!(
            (found.point, found.kind),
            (Point::new(105.0, 0.0), Kind::EdgeCenter)
        );
        // Along the right side, away from its ends and middle: the edge.
        let found = targets
            .find(Point::new(106.0, 2.5), 1.5, all(), None)
            .unwrap();
        assert_eq!(found.kind, Kind::Edge);
        assert!((found.point - Point::new(105.0, 2.5)).length() < 1e-9);
        // Away from the square: the grid's dot, within reach.
        let found = targets
            .find(Point::new(49.0, 1.0), 2.0, all(), Some(50.0))
            .unwrap();
        assert_eq!(
            (found.point, found.kind),
            (Point::new(50.0, 0.0), Kind::Grid)
        );
        // Inside it, far from its sides: its face.
        let found = targets
            .find(Point::new(100.5, 0.5), 0.1, all(), None)
            .unwrap();
        assert_eq!(found.kind, Kind::Face);
        // Out of reach of everything.
        assert_eq!(
            targets.find(Point::new(60.0, 60.0), 2.0, all(), Some(50.0)),
            None
        );
        // What moves is no target, and a set without a kind does not find it.
        assert_eq!(
            targets.find(Point::new(4.5, 4.5), 2.0, SnapTargets::VERTEX, None),
            None
        );
        let only_edges = SnapTargets::NONE.with(SnapTargets::EDGE, true);
        assert_eq!(
            targets
                .find(Point::new(104.0, 4.0), 3.0, only_edges, None)
                .map(|found| found.kind),
            Some(Kind::Edge)
        );
        // The moving square's own corners are the points that may land.
        let moving =
            Targets::moving_vertices(core::slice::from_ref(&program), &|object| object == a);
        assert!(moving.contains(&Point::new(-5.0, -5.0)));
        assert!(!moving.contains(&corner));
        let _ = b;
    }

    #[test]
    fn a_stroke_snaps_on_its_line_not_on_the_edges_of_its_outline() {
        let (mut document, page) = ops::new_document().unwrap();
        let line = koebi_geom::Path {
            subpaths: vec![koebi_geom::Subpath {
                anchors: vec![
                    koebi_geom::Anchor::corner(Point::new(0.0, 0.0)),
                    koebi_geom::Anchor::corner(Point::new(20.0, 0.0)),
                ],
                closed: false,
                spline: koebi_geom::Spline::Bezier,
            }],
        };
        let style = DefaultStyle {
            fill: None,
            stroke: Some(DefaultStroke {
                color: koebi_core::LinearRgba::new(0.0, 0.0, 0.0, 1.0),
                width: 4.0,
            }),
        };
        let object =
            ops::add_styled_shape(&mut document, page.stack, Shape::Path(line), &style).unwrap();
        let program = Arc::clone(&Evaluator::new().programs(&document)[0]);
        let pages = core::slice::from_ref(&program);
        let targets = Targets::gather(pages, &|_| false);
        // The end of the line, not the corner of the stroke's outline 2 units above it.
        let found = targets
            .find(Point::new(20.5, 1.5), 3.0, all(), None)
            .unwrap();
        assert_eq!(
            (found.point, found.kind),
            (Point::new(20.0, 0.0), Kind::Vertex)
        );
        // Beside the line, within the stroke: its edge, not a face.
        let found = targets
            .find(Point::new(13.0, 1.0), 1.5, all(), None)
            .unwrap();
        assert_eq!(found.kind, Kind::Edge);
        assert!((found.point - Point::new(13.0, 0.0)).length() < 1e-9);
        let moving = Targets::moving_vertices(pages, &|moved| moved == object);
        assert_eq!(moving, [Point::new(0.0, 0.0)]);
    }

    #[test]
    fn candidates_near_the_pointer_are_vertices_and_centers_within_reach() {
        let (program, a, _) = program();
        let targets = Targets::gather(core::slice::from_ref(&program), &|object| object == a);
        let near: Vec<Point> = targets
            .near(Point::new(105.0, 5.0), 6.0, all(), 16)
            .collect();
        assert!(near.contains(&Point::new(105.0, 5.0)));
        assert!(near.contains(&Point::new(105.0, 0.0)));
        assert!(
            near.iter()
                .all(|point| point.distance(Point::new(105.0, 5.0)) <= 6.0)
        );
        assert_eq!(
            targets.near(Point::new(105.0, 5.0), 6.0, all(), 1).count(),
            1
        );
    }

    #[test]
    fn a_move_lands_its_nearest_base_on_a_target_or_rounds_to_increments() {
        let (program, a, _) = program();
        let targets = Targets::gather(core::slice::from_ref(&program), &|object| object == a);
        let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
        let vertex = SnapTargets::NONE.with(SnapTargets::VERTEX, true);
        // `a`'s corner (5, 5), moved by (88, -1), comes near `b`'s corner (95, 5): the motion
        // takes it there exactly.
        let bases = [Point::new(5.0, 5.0), Point::new(-5.0, -5.0)];
        let (motion, found) = snap_move(
            Vector::new(88.0, -1.0),
            &bases,
            &targets,
            vertex,
            3.0,
            None,
            10.0,
            axes,
            None,
        );
        assert_eq!(found.map(|found| found.point), Some(Point::new(95.0, 5.0)));
        assert_eq!(motion, Vector::new(90.0, 0.0));
        // Kept along x, the landing loses its y.
        let (motion, _) = snap_move(
            Vector::new(88.0, 1.0),
            &bases,
            &targets,
            vertex,
            3.0,
            None,
            10.0,
            axes,
            Some(0),
        );
        assert_eq!(motion, Vector::new(90.0, 0.0));
        // Nothing within reach: increments when the set holds them, the motion itself else.
        let increments = vertex.with(SnapTargets::INCREMENT, true);
        let (motion, found) = snap_move(
            Vector::new(33.0, 18.0),
            &bases,
            &targets,
            increments,
            3.0,
            None,
            10.0,
            axes,
            None,
        );
        assert_eq!((motion, found), (Vector::new(30.0, 20.0), None));
        let (motion, _) = snap_move(
            Vector::new(33.0, 18.0),
            &bases,
            &targets,
            vertex,
            3.0,
            None,
            10.0,
            axes,
            None,
        );
        assert_eq!(motion, Vector::new(33.0, 18.0));
    }

    #[test]
    fn the_base_says_which_point_lands_and_affect_whether_moves_snap() {
        let (program, a, _) = program();
        let mut snapper = Snapper::new(core::slice::from_ref(&program), &|object| object == a);
        let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
        let view = SnapView {
            reach: 3.5,
            grid: None,
        };
        let bases = Bases {
            pivot: Point::ORIGIN,
            median: Point::new(2.0, 0.0),
            active: Some(Point::new(-2.0, 0.0)),
        };
        let targets = SnapTargets::VERTEX.with(SnapTargets::EDGE_CENTER, true);
        let mut moved = |base, bases| {
            let settings = Snapping {
                enabled: true,
                targets,
                base,
                ..Snapping::default()
            };
            snapper.snap_move(
                &settings,
                bases,
                Vector::new(94.0, 0.0),
                view,
                false,
                axes,
                None,
            )
        };
        // Each base lands on `b`'s left middle (95, 0).
        assert_eq!(moved(SnapBase::Pivot, bases), Vector::new(95.0, 0.0));
        assert_eq!(moved(SnapBase::Median, bases), Vector::new(93.0, 0.0));
        assert_eq!(moved(SnapBase::Active, bases), Vector::new(97.0, 0.0));
        let inactive = Bases {
            active: None,
            ..bases
        };
        assert_eq!(moved(SnapBase::Active, inactive), Vector::new(93.0, 0.0));
        // The closest of `a`'s corners: (99, 5) onto the middle of `b`'s bottom side (100, 5).
        assert_eq!(moved(SnapBase::Closest, bases), Vector::new(95.0, 0.0));
        // The target engaged and the candidates near the pivot are marked, until unmarked.
        assert_eq!(
            snapper.snapped.map(|found| found.kind),
            Some(Kind::EdgeCenter)
        );
        assert!(snapper.candidates.contains(&Point::new(95.0, 5.0)));
        snapper.unmark();
        assert_eq!((snapper.snapped, snapper.candidates.len()), (None, 0));
        // Moves left out of *Affect*: the motion as it is, nothing marked.
        let settings = Snapping {
            enabled: true,
            targets,
            affect: SnapAffect::ALL.with(SnapAffect::MOVE, false),
            ..Snapping::default()
        };
        let motion = Vector::new(94.0, 0.0);
        assert_eq!(
            snapper.snap_move(&settings, bases, motion, view, false, axes, None),
            motion
        );
        assert_eq!(snapper.snapped, None);
    }

    #[test]
    fn a_point_lands_on_a_target_or_on_increments_of_the_world() {
        let (program, _, _) = program();
        // Nothing moves: both squares are targets.
        let mut snapper = Snapper::new(core::slice::from_ref(&program), &|_| false);
        let view = SnapView {
            reach: 3.0,
            grid: None,
        };
        let settings = Snapping {
            enabled: true,
            targets: SnapTargets::VERTEX.with(SnapTargets::INCREMENT, true),
            ..Snapping::default()
        };
        // Near `b`'s corner: on it, marked.
        let landed = snapper.snap_point(&settings, Point::new(103.0, 6.0), view, false);
        assert_eq!(landed, Point::new(105.0, 5.0));
        assert_eq!(snapper.snapped.map(|found| found.kind), Some(Kind::Vertex));
        // Away from both: increments of 10, or of 1 under Shift.
        let landed = snapper.snap_point(&settings, Point::new(43.0, -17.0), view, false);
        assert_eq!((landed, snapper.snapped), (Point::new(40.0, -20.0), None));
        let landed = snapper.snap_point(&settings, Point::new(43.4, -17.6), view, true);
        assert_eq!(landed, Point::new(43.0, -18.0));
        // Without increments in the set, the point itself.
        let corners = Snapping {
            targets: SnapTargets::VERTEX,
            ..settings
        };
        let point = Point::new(43.4, -17.6);
        assert_eq!(snapper.snap_point(&corners, point, view, false), point);
    }

    #[test]
    fn increments_round_values_and_motions_along_the_axes() {
        assert_eq!(increment(13.0, 5.0), 15.0);
        assert_eq!(increment(-12.4, 10.0), -10.0);
        assert_eq!(increment(7.0, 0.0), 7.0);
        let axes = [Vector::new(1.0, 0.0), Vector::new(0.0, 1.0)];
        assert_eq!(
            increment_along(Vector::new(14.0, 26.0), 10.0, axes),
            Vector::new(10.0, 30.0)
        );
        // Along turned axes: the motion rounds in their frame.
        let turned = [Vector::new(0.0, 1.0), Vector::new(-1.0, 0.0)];
        let rounded = increment_along(Vector::new(-26.0, 14.0), 10.0, turned);
        assert!((rounded - Vector::new(-30.0, 10.0)).length() < 1e-9);
    }
}
