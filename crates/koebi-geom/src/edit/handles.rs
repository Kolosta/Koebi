//! Handle kinds: what an anchor's handles become when its kind is set ([`set_handle_kind`]),
//! handles taken away ([`remove_handles`]), and the automatic kinds' handles, set from the
//! neighbours after every edit ([`Subpath::settle_handles`], through [`Path::settle`]).
//!
//! - **Automatic handles** depend on the neighbours' points only, never on their handles, so
//!   one pass sets them all, in any order.
//! - **A kind set by hand** first gives an anchor the handles it lacks: an anchor without any
//!   takes the automatic ones, a lone handle is mirrored. Then the handles are brought to what
//!   the kind keeps: on one line about the bisector of their directions for smooth and
//!   symmetric anchors, of their mean length for symmetric ones.

use super::junctions::joined;
use crate::path::{Anchor, HandleKind, KAPPA, Path, Spline, Subpath};
use crate::{Point, Vector};

/// The length of an automatic handle, as a share of the distance to its neighbour: four
/// automatic anchors at the corners of a square draw the closest cubic circle through them.
const AUTO: f64 = KAPPA / core::f64::consts::SQRT_2;

/// The length of a vector handle, as a share of the distance to its neighbour: a segment between
/// two vector anchors is straight and evenly drawn.
const VECTOR: f64 = 1.0 / 3.0;

/// The handles an automatic anchor at `at` takes between the points `before` and `after`.
fn auto_handles(
    at: Point,
    before: Option<Point>,
    after: Option<Point>,
) -> (Option<Vector>, Option<Vector>) {
    match (before, after) {
        (Some(before), Some(after)) => {
            let (back, ahead) = (at - before, after - at);
            let unit = |vector: Vector| vector.normalized().unwrap_or(Vector::ZERO);
            // Along the bisector of the two directions; across a turn back, along the chord.
            let Some(direction) = (unit(back) + unit(ahead))
                .normalized()
                .or_else(|| (after - before).normalized())
            else {
                return (None, None);
            };
            (
                Some(-direction * (back.length() * AUTO)),
                Some(direction * (ahead.length() * AUTO)),
            )
        }
        (Some(before), None) => (Some((before - at) * AUTO), None),
        (None, Some(after)) => (None, Some((after - at) * AUTO)),
        (None, None) => (None, None),
    }
}

/// The handles a vector anchor at `at` takes between the points `before` and `after`.
fn vector_handles(
    at: Point,
    before: Option<Point>,
    after: Option<Point>,
) -> (Option<Vector>, Option<Vector>) {
    (
        before.map(|before| (before - at) * VECTOR),
        after.map(|after| (after - at) * VECTOR),
    )
}

impl Subpath {
    /// The points of the anchors before and after the anchor `index`: across the closing
    /// segment of a closed subpath, none past the ends of an open one.
    pub(crate) fn neighbours(&self, index: usize) -> (Option<Point>, Option<Point>) {
        let count = self.anchors.len();
        let wraps = self.closed && count > 1;
        let at = |i: usize| self.anchors[i].position;
        let before = match index {
            0 if wraps => Some(at(count - 1)),
            0 => None,
            _ => Some(at(index - 1)),
        };
        let after = if index + 1 < count {
            Some(at(index + 1))
        } else if wraps {
            Some(at(0))
        } else {
            None
        };
        (before, after)
    }

    /// Sets the handles of its automatic anchors ([`HandleKind::Auto`],
    /// [`HandleKind::Vector`]) from their neighbours. Only Bézier subpaths have handles.
    pub fn settle_handles(&mut self) {
        if self.spline != Spline::Bezier {
            return;
        }
        for index in 0..self.anchors.len() {
            let anchor = self.anchors[index];
            let handles = match anchor.kind {
                HandleKind::Auto => auto_handles,
                HandleKind::Vector => vector_handles,
                HandleKind::Corner | HandleKind::Smooth | HandleKind::Symmetric => continue,
            };
            let (before, after) = self.neighbours(index);
            let (handle_in, handle_out) = handles(anchor.position, before, after);
            let anchor = &mut self.anchors[index];
            anchor.handle_in = handle_in;
            anchor.handle_out = handle_out;
        }
    }
}

impl Anchor {
    /// Gives the anchor the handles it lacks: the automatic ones between `before` and `after`
    /// when it has none, a lone handle mirrored.
    fn seed_handles(&mut self, before: Option<Point>, after: Option<Point>) {
        match (self.handle_in, self.handle_out) {
            (None, None) => {
                (self.handle_in, self.handle_out) = auto_handles(self.position, before, after);
            }
            (Some(handle), None) => self.handle_out = Some(-handle),
            (None, Some(handle)) => self.handle_in = Some(-handle),
            (Some(_), Some(_)) => {}
        }
    }

    /// Brings the handles to what the anchor's kind keeps: on one line about the bisector of
    /// their directions for a smooth or symmetric anchor, both of their mean length for a
    /// symmetric one.
    fn conform_handles(&mut self) {
        let symmetric = match self.kind {
            HandleKind::Smooth => false,
            HandleKind::Symmetric => true,
            HandleKind::Corner | HandleKind::Auto | HandleKind::Vector => return,
        };
        let (Some(handle_in), Some(handle_out)) = (self.handle_in, self.handle_out) else {
            return;
        };
        let unit = |vector: Vector| vector.normalized().unwrap_or(Vector::ZERO);
        // The bisector; for handles on the same side, the out handle's direction.
        let Some(direction) = (unit(handle_out) - unit(handle_in))
            .normalized()
            .or_else(|| handle_out.normalized())
            .or_else(|| (-handle_in).normalized())
        else {
            return;
        };
        let (mut back, mut ahead) = (handle_in.length(), handle_out.length());
        if symmetric {
            let mean = f64::midpoint(back, ahead);
            (back, ahead) = (mean, mean);
        }
        self.handle_in = Some(-direction * back);
        self.handle_out = Some(direction * ahead);
    }
}

/// Gives the anchors `selected` (by subpath and anchor index), and the members of their
/// junctions, the handle `kind`. NURBS subpaths have no handles and are left; a polyline with an
/// anchor selected itself becomes a Bézier subpath, its shape unchanged until handles grow, and
/// stays a polyline when only a junction reaches it. A corner, smooth or symmetric anchor first
/// takes the handles it lacks, then has them brought to what its kind keeps; automatic ones
/// follow their neighbours.
pub fn set_handle_kind(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool, kind: HandleKind) {
    let carried = joined(path, selected);
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        let count = subpath.anchors.len();
        let changed = match subpath.spline {
            Spline::Nurbs { .. } => false,
            Spline::Poly => (0..count).any(|a| selected(s, a)),
            Spline::Bezier => (0..count).any(|a| carried(s, a)),
        };
        if !changed {
            continue;
        }
        subpath.spline = Spline::Bezier;
        for a in 0..count {
            if !carried(s, a) {
                continue;
            }
            let (before, after) = subpath.neighbours(a);
            let anchor = &mut subpath.anchors[a];
            anchor.kind = kind;
            if !kind.is_automatic() {
                anchor.seed_handles(before, after);
                anchor.conform_handles();
            }
        }
        subpath.settle_handles();
    }
}

/// Takes the handles of the anchors `selected` away: each becomes a corner, its segments
/// straight where they meet it.
pub fn remove_handles(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool) {
    let selected = joined(path, selected);
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        for (a, anchor) in subpath.anchors.iter_mut().enumerate() {
            if selected(s, a) {
                *anchor = Anchor {
                    weight: anchor.weight,
                    junction: anchor.junction,
                    hidden: anchor.hidden,
                    ..Anchor::corner(anchor.position)
                };
            }
        }
        subpath.settle_handles();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: Option<Vector>, b: Vector) -> bool {
        a.is_some_and(|a| (a - b).length() < 1e-12)
    }

    /// A closed square polyline of side 10, its corners from the top left, clockwise on screen.
    fn square() -> Path {
        let mut path = Path::rectangle(crate::Rect::new(
            Point::new(0.0, 0.0),
            Point::new(10.0, 10.0),
        ));
        path.subpaths[0].spline = Spline::Poly;
        path
    }

    #[test]
    fn auto_anchors_on_a_square_draw_the_closest_cubic_circle_and_vectors_point_a_third() {
        let mut path = square();
        set_handle_kind(&mut path, &|_, _| true, HandleKind::Auto);
        let subpath = &path.subpaths[0];
        assert_eq!(subpath.spline, Spline::Bezier);
        // Along the bisector, the chord's length times κ/√2: a circle's quarter handles.
        let first = subpath.anchors[0];
        let side = 10.0 * AUTO;
        let diagonal = Vector::new(1.0, -1.0) * core::f64::consts::FRAC_1_SQRT_2;
        assert!(close(first.handle_out, diagonal * side));
        assert!(close(first.handle_in, -diagonal * side));
        let radius = 5.0 * core::f64::consts::SQRT_2;
        assert!((first.handle_out.unwrap().length() - radius * KAPPA).abs() < 1e-12);
        // Vectors: a third of the way to each neighbour.
        set_handle_kind(&mut path, &|_, a| a == 1, HandleKind::Vector);
        let second = path.subpaths[0].anchors[1];
        assert!(close(second.handle_in, Vector::new(-10.0, 0.0) / 3.0));
        assert!(close(second.handle_out, Vector::new(0.0, 10.0) / 3.0));
    }

    #[test]
    fn auto_handles_at_open_ends_aim_at_the_one_neighbour_and_turn_backs_follow_the_chord() {
        let at = Point::new(0.0, 0.0);
        let ahead = Point::new(10.0, 0.0);
        assert_eq!(
            auto_handles(at, None, Some(ahead)),
            (None, Some(Vector::new(10.0 * AUTO, 0.0)))
        );
        assert_eq!(auto_handles(at, None, None), (None, None));
        // Going back where it came from, the handles lie along the chord.
        let (handle_in, handle_out) = auto_handles(at, Some(Point::new(4.0, 0.0)), Some(ahead));
        assert!(close(handle_out, Vector::new(10.0 * AUTO, 0.0)));
        assert!(close(handle_in, Vector::new(-4.0 * AUTO, 0.0)));
        // Three points on one spot have no direction: no handles.
        assert_eq!(auto_handles(at, Some(at), Some(at)), (None, None));
    }

    #[test]
    fn a_kind_set_by_hand_seeds_missing_handles_and_conforms_them() {
        let mut path = square();
        // Corners without handles take the automatic ones, kept as corners.
        set_handle_kind(&mut path, &|_, a| a == 0, HandleKind::Corner);
        let first = path.subpaths[0].anchors[0];
        assert_eq!(first.kind, HandleKind::Corner);
        assert!(first.handle_in.is_some() && first.handle_out.is_some());
        // A lone handle is mirrored.
        let anchor = &mut path.subpaths[0].anchors[1];
        (anchor.handle_in, anchor.handle_out) = (None, Some(Vector::new(2.0, 1.0)));
        set_handle_kind(&mut path, &|_, a| a == 1, HandleKind::Smooth);
        let second = path.subpaths[0].anchors[1];
        assert!(close(second.handle_in, Vector::new(-2.0, -1.0)));
        // Smooth: on the bisector, each its length; symmetric: their mean length too.
        let anchor = &mut path.subpaths[0].anchors[2];
        (anchor.handle_in, anchor.handle_out) =
            (Some(Vector::new(0.0, -2.0)), Some(Vector::new(4.0, 0.0)));
        set_handle_kind(&mut path, &|_, a| a == 2, HandleKind::Smooth);
        let third = path.subpaths[0].anchors[2];
        let bisector = Vector::new(1.0, 1.0) * core::f64::consts::FRAC_1_SQRT_2;
        assert!(close(third.handle_out, bisector * 4.0));
        assert!(close(third.handle_in, -bisector * 2.0));
        set_handle_kind(&mut path, &|_, a| a == 2, HandleKind::Symmetric);
        let third = path.subpaths[0].anchors[2];
        assert!(close(third.handle_out, bisector * 3.0));
        assert!(close(third.handle_in, -bisector * 3.0));
        // Handles on one side: the out handle's direction wins.
        let anchor = &mut path.subpaths[0].anchors[3];
        anchor.kind = HandleKind::Corner;
        (anchor.handle_in, anchor.handle_out) =
            (Some(Vector::new(2.0, 0.0)), Some(Vector::new(4.0, 0.0)));
        set_handle_kind(&mut path, &|_, a| a == 3, HandleKind::Smooth);
        let fourth = path.subpaths[0].anchors[3];
        assert_eq!(fourth.handle_in, Some(Vector::new(-2.0, 0.0)));
        assert_eq!(fourth.handle_out, Some(Vector::new(4.0, 0.0)));
    }

    #[test]
    fn nurbs_keep_their_points_and_removed_handles_leave_corners() {
        let mut nurbs = square();
        nurbs.subpaths[0].spline = Spline::NURBS;
        let was = nurbs.clone();
        set_handle_kind(&mut nurbs, &|_, _| true, HandleKind::Auto);
        assert_eq!(nurbs, was);
        // Removing handles: corners, straight sides, whatever the kind was.
        let mut path = square();
        set_handle_kind(&mut path, &|_, _| true, HandleKind::Auto);
        remove_handles(&mut path, &|_, a| a != 0);
        let anchors = &path.subpaths[0].anchors;
        assert!(
            anchors[1..]
                .iter()
                .all(|anchor| anchor.kind == HandleKind::Corner
                    && anchor.handle_in.is_none()
                    && anchor.handle_out.is_none())
        );
        assert_eq!(anchors[0].kind, HandleKind::Auto);
    }
}
