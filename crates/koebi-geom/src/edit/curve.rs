//! A subpath's curve settings, changed in place, its anchors where they are: closed or open
//! ([`set_cyclic`]), a NURBS's order and knots ([`set_nurbs`]), and its control points' weights
//! ([`set_weight`]). The Properties editor's Curve panel sets them.
//!
//! Each acts on the subpaths with an anchor `selected` (by subpath and anchor index), as Edit
//! mode's edits do, and says whether anything changed: an edit that changes nothing makes no
//! undo step.

use crate::nurbs::NurbsKnots;
use crate::path::{Path, Spline};
use crate::segment::MAX_DEGREE;

/// The highest order of a NURBS subpath: its degree + 1, the degree of the segments it draws
/// at most. The lowest is 2, straight spans.
pub const MAX_ORDER: u8 = 6;

const _: () = assert!(MAX_ORDER as usize == MAX_DEGREE + 1);

/// Closes (`closed`) or opens the subpaths with an anchor `selected`; a subpath of one anchor
/// stays as it is. Whether any changed.
pub fn set_cyclic(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool, closed: bool) -> bool {
    let mut changed = false;
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        let count = subpath.anchors.len();
        if count > 1 && subpath.closed != closed && (0..count).any(|a| selected(s, a)) {
            subpath.closed = closed;
            subpath.settle_handles();
            changed = true;
        }
    }
    changed
}

/// Changes the order and knots of the NURBS subpaths with an anchor `selected` by `change`,
/// the order kept from 2 to [`MAX_ORDER`]; other splines stay as they are. Whether any
/// changed.
pub fn set_nurbs(
    path: &mut Path,
    selected: &dyn Fn(usize, usize) -> bool,
    change: &dyn Fn(&mut u8, &mut NurbsKnots),
) -> bool {
    let mut changed = false;
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        let count = subpath.anchors.len();
        let Spline::Nurbs { order, knots } = &mut subpath.spline else {
            continue;
        };
        if !(0..count).any(|a| selected(s, a)) {
            continue;
        }
        let (mut new_order, mut new_knots) = (*order, *knots);
        change(&mut new_order, &mut new_knots);
        let new_order = new_order.clamp(2, MAX_ORDER);
        if (new_order, new_knots) != (*order, *knots) {
            (*order, *knots) = (new_order, new_knots);
            changed = true;
        }
    }
    changed
}

/// Gives the anchors `selected` of NURBS subpaths the weight `weight`, how strongly each
/// control point pulls the curve; other anchors keep theirs, and other splines have none. A
/// weight that is not positive and finite changes nothing. Whether any changed.
pub fn set_weight(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool, weight: f64) -> bool {
    if !(weight.is_finite() && weight > 0.0) {
        return false;
    }
    let mut changed = false;
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        if !matches!(subpath.spline, Spline::Nurbs { .. }) {
            continue;
        }
        for (a, anchor) in subpath.anchors.iter_mut().enumerate() {
            if selected(s, a) && anchor.weight.to_bits() != weight.to_bits() {
                anchor.weight = weight;
                changed = true;
            }
        }
    }
    changed
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::path::{Anchor, Subpath};
    use crate::{Point, SplineKind};

    /// An open subpath of `count` corners along x at height `y`, of `spline`.
    fn line(count: usize, y: f64, spline: Spline) -> Subpath {
        Subpath {
            anchors: (0..count)
                .map(|i| Anchor::corner(Point::new(i as f64 * 10.0, y)))
                .collect(),
            closed: false,
            spline,
        }
    }

    /// A Bézier subpath, a NURBS one and a NURBS of one anchor.
    fn sample() -> Path {
        Path {
            subpaths: vec![
                line(3, 0.0, Spline::Bezier),
                line(4, 10.0, Spline::NURBS),
                line(1, 20.0, Spline::NURBS),
            ],
        }
    }

    #[test]
    fn cyclic_closes_the_subpaths_selected_of_two_anchors_or_more() {
        let mut path = sample();
        let all = |_: usize, _: usize| true;
        assert!(set_cyclic(&mut path, &all, true));
        let closed: Vec<bool> = path.subpaths.iter().map(|s| s.closed).collect();
        assert_eq!(closed, [true, true, false]);
        // Again: nothing changes.
        assert!(!set_cyclic(&mut path, &all, true));
        // Only the second opens.
        assert!(set_cyclic(&mut path, &|s, a| s == 1 && a == 2, false));
        let closed: Vec<bool> = path.subpaths.iter().map(|s| s.closed).collect();
        assert_eq!(closed, [true, false, false]);
    }

    #[test]
    fn nurbs_settings_change_nurbs_subpaths_only_their_order_kept_in_range() {
        let mut path = sample();
        let all = |_: usize, _: usize| true;
        assert!(set_nurbs(&mut path, &all, &|order, knots| {
            *order = 9;
            knots.bezier = true;
        }));
        let splines: Vec<Spline> = path.subpaths.iter().map(|s| s.spline).collect();
        let nurbs = Spline::Nurbs {
            order: MAX_ORDER,
            knots: NurbsKnots {
                endpoint: true,
                bezier: true,
            },
        };
        assert_eq!(splines, [Spline::Bezier, nurbs, nurbs]);
        assert!(!set_nurbs(&mut path, &all, &|order, _| *order = 7));
        assert!(set_nurbs(&mut path, &|s, _| s == 1, &|order, _| *order = 0));
        assert_eq!(
            path.subpaths[1].spline,
            Spline::Nurbs {
                order: 2,
                knots: NurbsKnots {
                    endpoint: true,
                    bezier: true,
                },
            }
        );
        assert_eq!(path.subpaths[2].spline, nurbs);
        assert_eq!(path.subpaths[1].spline.kind(), SplineKind::Nurbs);
    }

    #[test]
    fn weights_go_to_the_selected_control_points_of_nurbs_subpaths() {
        let mut path = sample();
        let some = |s: usize, a: usize| a == 1 || s == 2;
        assert!(set_weight(&mut path, &some, 2.5));
        let weights: Vec<Vec<f64>> = (path.subpaths.iter())
            .map(|s| s.anchors.iter().map(|a| a.weight).collect())
            .collect();
        assert_eq!(
            weights,
            [vec![1.0, 1.0, 1.0], vec![1.0, 2.5, 1.0, 1.0], vec![2.5]]
        );
        assert!(!set_weight(&mut path, &some, 2.5));
        for weight in [0.0, -1.0, f64::NAN, f64::INFINITY] {
            assert!(!set_weight(&mut path, &some, weight), "{weight}");
        }
    }
}
