//! Editing a path's parts: the points and handles Edit mode picks, moves, turns and scales, the
//! kinds of their handles, and the edits that add, remove or join anchors ([ADR 0032]).
//!
//! - **A point carries its handles:** it goes where a map takes it, its handles turned and
//!   scaled by the map's linear part (a move leaves them as they are). An anchor whose two
//!   handles are both selected moves as its point does.
//! - **A handle alone** has its tip mapped; the other handle of its anchor follows as the
//!   anchor's kind says ([`Anchor::set_handle`]): a symmetric anchor mirrors it, a smooth one
//!   keeps it opposite at its own length, a corner leaves it. An automatic anchor moved by hand
//!   gives way to the kind it looks like ([`HandleKind::freed`]).
//! - **Maps apply to the path as it was** when an edit began ([`map_parts`]), so that nothing
//!   drifts however often the edit updates.
//! - **Junctions hold** ([`junctions`]): the members of a junction are one point, selected,
//!   moved and deleted together, put back together after every edit.
//! - **Automatic handles follow** ([`handles`]): every edit here ends by setting the handles of
//!   the automatic anchors from their neighbours ([`Path::settle`]).
//! - **Points are chosen and hidden by the path's shape** ([`select`]): neighbours along the
//!   subpaths, subpaths joined through junctions; hidden anchors stay out of Edit mode.
//! - **Segments and faces are made of points** ([`elements`]): what Edit mode's Segment and
//!   Face modes pick and show, selected when their points are.
//! - **A subpath's curve settings change in place** ([`curve`]): closed or open, a NURBS's
//!   order and knots, its control points' weights.
//! - **Edits that change the anchors** ([`topology`], [`spline`]) say where each anchor went
//!   ([`Remap`]), for the selection to follow.
//!
//! [ADR 0032]: https://github.com/Kolosta/Koebi/blob/develop/docs/adr/0032-editing-across-editors.md

mod curve;
mod elements;
mod extrude;
mod handles;
mod junctions;
mod select;
mod spline;
mod topology;

pub use curve::{MAX_ORDER, set_cyclic, set_nurbs, set_weight};
pub use elements::{SegmentAt, select_faces, select_segments, shown_faces, shown_segments};
pub use extrude::{Extrusion, extrude, extrusions};
pub use handles::{remove_handles, set_handle_kind};
pub use junctions::joined;
pub use select::{
    hide_points, reveal_points, select_less, select_linked, select_more, shown_points,
};
pub use spline::set_spline;
pub use topology::{
    Remap, delete_points, delete_segments, merge, merge_by_distance, toggle_cyclic,
};

use crate::path::{Anchor, HandleKind, Path};
use crate::{Affine, Point, Vector};

/// A part of an anchor: its point or one of its handles.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Part {
    /// The anchor's point.
    Point,
    /// Its incoming handle.
    In,
    /// Its outgoing handle.
    Out,
}

impl Part {
    /// Every part, in order: the point, then the handles.
    pub const ALL: [Self; 3] = [Self::Point, Self::In, Self::Out];
}

impl Anchor {
    /// The handle of `part`, relative to the point; `None` for the point itself or no handle.
    #[must_use]
    pub const fn handle(&self, part: Part) -> Option<Vector> {
        match part {
            Part::Point => None,
            Part::In => self.handle_in,
            Part::Out => self.handle_out,
        }
    }

    /// Where `part` lies: the point, or a handle's tip; `None` for no handle.
    #[must_use]
    pub fn at(&self, part: Part) -> Option<Point> {
        match part {
            Part::Point => Some(self.position),
            Part::In | Part::Out => self.handle(part).map(|handle| self.position + handle),
        }
    }

    /// Gives the handle of `part` (`In` or `Out`) the value `handle`, the other following as the
    /// anchor's kind says: mirrored for a symmetric anchor, opposite at its own length for a
    /// smooth one, left for a corner. An automatic anchor first takes the kind it looks like
    /// ([`HandleKind::freed`]). A handle of no length, or none, leaves the other; so does
    /// [`Part::Point`], which has no handle to set.
    pub fn set_handle(&mut self, part: Part, handle: Option<Vector>) {
        let (own, other) = match part {
            Part::Point => return,
            Part::In => (&mut self.handle_in, &mut self.handle_out),
            Part::Out => (&mut self.handle_out, &mut self.handle_in),
        };
        *own = handle;
        self.kind = self.kind.freed();
        let Some((handle, direction)) =
            handle.and_then(|handle| Some((handle, handle.normalized()?)))
        else {
            return;
        };
        match self.kind {
            // Automatic kinds were freed above.
            HandleKind::Corner | HandleKind::Vector => {}
            HandleKind::Symmetric => *other = Some(-handle),
            HandleKind::Smooth | HandleKind::Auto => {
                if let Some(length) = other.map(Vector::length) {
                    *other = Some(-direction * length);
                }
            }
        }
    }
}

/// Writes into `path` the path `original` with its selected parts mapped. `selected` tells
/// which parts are, by subpath and anchor index; `map` gives the map of an anchor's parts from
/// where its point was in `original` (one map for all, or each anchor its own about its point).
/// An anchor whose two handles are selected moves as its point, a junction's members with any
/// of their points; the automatic handles follow last.
///
/// `path` takes `original`'s shape, reusing what it holds.
pub fn map_parts(
    path: &mut Path,
    original: &Path,
    selected: &dyn Fn(usize, usize, Part) -> bool,
    map: &dyn Fn(Point) -> Affine,
) {
    path.clone_from(original);
    // A junction's members move as one point.
    let points = |s: usize, a: usize| selected(s, a, Part::Point);
    let carried = joined(original, &points);
    for (s, (subpath, from)) in path.subpaths.iter_mut().zip(&original.subpaths).enumerate() {
        for (a, (anchor, was)) in subpath.anchors.iter_mut().zip(&from.anchors).enumerate() {
            let [point, handle_in, handle_out] = Part::ALL.map(|part| selected(s, a, part));
            let point = point || carried(s, a);
            if !(point || handle_in || handle_out) {
                continue;
            }
            let affine = map(was.position);
            if point || (handle_in && handle_out) {
                anchor.position = affine.apply(was.position);
                anchor.handle_in = was.handle_in.map(|handle| affine.apply_vector(handle));
                anchor.handle_out = was.handle_out.map(|handle| affine.apply_vector(handle));
                continue;
            }
            // A handle's tip mapped, relative to the point again.
            let tip = |handle: Option<Vector>| {
                handle.map(|handle| affine.apply(was.position + handle) - was.position)
            };
            if handle_in {
                anchor.set_handle(Part::In, tip(was.handle_in));
            } else {
                anchor.set_handle(Part::Out, tip(was.handle_out));
            }
        }
    }
    path.settle();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::{Spline, Subpath};

    fn anchor(kind: HandleKind, handle_in: Vector, handle_out: Vector) -> Anchor {
        Anchor {
            handle_in: Some(handle_in),
            handle_out: Some(handle_out),
            kind,
            ..Anchor::corner(Point::new(10.0, 0.0))
        }
    }

    fn close(a: Option<Vector>, b: Vector) -> bool {
        a.is_some_and(|a| (a - b).length() < 1e-12)
    }

    #[test]
    fn a_handle_set_moves_the_other_as_the_anchor_kind_says() {
        let (back, ahead) = (Vector::new(-2.0, 0.0), Vector::new(4.0, 0.0));
        let up = Vector::new(0.0, -3.0);
        // A symmetric anchor mirrors the handle set.
        let mut symmetric = anchor(HandleKind::Symmetric, back, ahead);
        symmetric.set_handle(Part::Out, Some(up));
        assert_eq!(symmetric.handle_in, Some(-up));
        // A smooth one keeps the other opposite, at its own length.
        let mut smooth = anchor(HandleKind::Smooth, back, ahead);
        smooth.set_handle(Part::In, Some(up));
        assert!(close(smooth.handle_out, Vector::new(0.0, 4.0)));
        // A corner leaves it.
        let mut corner = anchor(HandleKind::Corner, back, ahead);
        corner.set_handle(Part::Out, Some(up));
        assert_eq!(
            (corner.handle_in, corner.handle_out),
            (Some(back), Some(up))
        );
        // A handle of no length, or none, leaves the other; the point has no handle to set.
        let mut symmetric = anchor(HandleKind::Symmetric, back, ahead);
        symmetric.set_handle(Part::Out, Some(Vector::ZERO));
        symmetric.set_handle(Part::In, None);
        assert_eq!(
            (symmetric.handle_in, symmetric.handle_out),
            (None, Some(Vector::ZERO))
        );
        symmetric.set_handle(Part::Point, Some(up));
        assert_eq!(symmetric.handle_out, Some(Vector::ZERO));
        // A smooth anchor without the other handle gets none.
        let mut lone = anchor(HandleKind::Smooth, back, ahead);
        lone.handle_in = None;
        lone.set_handle(Part::Out, Some(up));
        assert_eq!(lone.handle_in, None);
    }

    #[test]
    fn parts_lie_at_the_point_and_at_the_handles_tips() {
        let mut anchor = anchor(
            HandleKind::Corner,
            Vector::new(-2.0, 0.0),
            Vector::new(4.0, 1.0),
        );
        assert_eq!(anchor.at(Part::Point), Some(Point::new(10.0, 0.0)));
        assert_eq!(anchor.at(Part::In), Some(Point::new(8.0, 0.0)));
        assert_eq!(anchor.at(Part::Out), Some(Point::new(14.0, 1.0)));
        anchor.handle_out = None;
        assert_eq!(
            (anchor.handle(Part::Out), anchor.at(Part::Out)),
            (None, None)
        );
        assert_eq!(anchor.handle(Part::Point), None);
    }

    /// A subpath of three symmetric anchors along x, 10 apart, handles 3 long.
    fn wave() -> Path {
        let anchors = (0..3)
            .map(|i| Anchor::symmetric(Point::new(f64::from(i) * 10.0, 0.0), Vector::new(3.0, 0.0)))
            .collect();
        Path {
            subpaths: vec![Subpath {
                anchors,
                closed: false,
                spline: Spline::Bezier,
            }],
        }
    }

    #[test]
    fn a_point_carries_its_handles_turned_by_the_map() {
        let original = wave();
        let mut path = Path::default();
        // The middle point turned a quarter about itself: its handles turn, it stays.
        let turn = |about: Point| {
            Affine::translate(about - Point::ORIGIN)
                * Affine::rotate(core::f64::consts::FRAC_PI_2)
                * Affine::translate(Point::ORIGIN - about)
        };
        map_parts(
            &mut path,
            &original,
            &|_, a, part| a == 1 && part == Part::Point,
            &turn,
        );
        let middle = path.subpaths[0].anchors[1];
        assert!((middle.position - Point::new(10.0, 0.0)).length() < 1e-12);
        assert!(close(middle.handle_out, Vector::new(0.0, 3.0)));
        assert!(close(middle.handle_in, Vector::new(0.0, -3.0)));
        // A move carries the handles as they are; the other anchors stay.
        let shift = |_: Point| Affine::translate(Vector::new(5.0, 2.0));
        map_parts(
            &mut path,
            &original,
            &|_, a, part| a == 0 && part == Part::Point,
            &shift,
        );
        let (first, rest) = path.subpaths[0].anchors.split_first().unwrap();
        assert_eq!(first.position, Point::new(5.0, 2.0));
        assert_eq!(first.handle_out, Some(Vector::new(3.0, 0.0)));
        assert_eq!(rest, &original.subpaths[0].anchors[1..]);
    }

    #[test]
    fn a_handle_alone_maps_its_tip_the_other_following_and_both_move_the_point() {
        let original = wave();
        let mut path = Path::default();
        let lift = |_: Point| Affine::translate(Vector::new(0.0, -4.0));
        // The out handle of a symmetric anchor: its tip lifted, the in handle mirrored.
        map_parts(
            &mut path,
            &original,
            &|_, a, part| a == 1 && part == Part::Out,
            &lift,
        );
        let middle = path.subpaths[0].anchors[1];
        assert_eq!(middle.position, Point::new(10.0, 0.0));
        assert_eq!(middle.handle_out, Some(Vector::new(3.0, -4.0)));
        assert_eq!(middle.handle_in, Some(Vector::new(-3.0, 4.0)));
        // Both handles: the point moves with them, as if it were selected.
        map_parts(
            &mut path,
            &original,
            &|_, a, part| a == 1 && part != Part::Point,
            &lift,
        );
        let middle = path.subpaths[0].anchors[1];
        assert_eq!(middle.position, Point::new(10.0, -4.0));
        assert_eq!(middle.handle_out, Some(Vector::new(3.0, 0.0)));
        assert_eq!(middle.handle_in, Some(Vector::new(-3.0, 0.0)));
    }

    #[test]
    fn automatic_anchors_follow_their_neighbours_and_give_way_when_moved_by_hand() {
        let mut original = wave();
        for anchor in &mut original.subpaths[0].anchors {
            anchor.kind = HandleKind::Vector;
        }
        original.settle();
        let mut path = Path::default();
        // The last point lifted: the middle one's out handle still points at it.
        let lift = |_: Point| Affine::translate(Vector::new(0.0, -6.0));
        map_parts(
            &mut path,
            &original,
            &|_, a, part| a == 2 && part == Part::Point,
            &lift,
        );
        let middle = path.subpaths[0].anchors[1];
        assert!(close(middle.handle_out, Vector::new(10.0, -6.0) / 3.0));
        assert_eq!(middle.kind, HandleKind::Vector);
        // Its handle moved by hand: a corner, the other handle left.
        map_parts(
            &mut path,
            &original,
            &|_, a, part| a == 1 && part == Part::Out,
            &lift,
        );
        let middle = path.subpaths[0].anchors[1];
        assert_eq!(middle.kind, HandleKind::Corner);
        assert!(close(middle.handle_in, Vector::new(-10.0, 0.0) / 3.0));
    }

    #[test]
    fn maps_apply_to_the_original_so_that_updates_never_drift() {
        let original = wave();
        let mut path = Path::default();
        let all = |_: usize, _: usize, part: Part| part == Part::Point;
        for step in 1..=10 {
            let motion = Vector::new(f64::from(step), 0.0);
            map_parts(&mut path, &original, &all, &|_| Affine::translate(motion));
        }
        let xs: Vec<f64> = path.subpaths[0]
            .anchors
            .iter()
            .map(|a| a.position.x)
            .collect();
        assert_eq!(xs, [10.0, 20.0, 30.0]);
        // Nothing selected leaves the path as it was.
        map_parts(&mut path, &original, &|_, _, _| false, &|_| {
            Affine::translate(Vector::new(1.0, 1.0))
        });
        assert_eq!(path, original);
    }
}
