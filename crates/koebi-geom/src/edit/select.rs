//! Choosing Edit mode's points by the shape of their path, and hiding them.
//!
//! - **Neighbours run along the subpaths** ([`select_more`], [`select_less`]): the anchors
//!   before and after a point in its subpath, around a closed one. A junction's members are one
//!   point, whose neighbours are all of theirs.
//! - **Linked points** ([`select_linked`]) are those of every subpath a selected point lies on,
//!   and of the subpaths joined to those through junctions, as far as they go.
//! - **What comes back is shown** ([`shown_points`]): no hidden anchor, and a junction as its
//!   lead, the anchor Edit mode shows and picks for it; sorted, each once.
//! - **Hidden anchors** ([`hide_points`], [`reveal_points`]) stay in the path and draw as ever;
//!   Edit mode neither shows nor picks them, so they are never selected. A junction's members
//!   hide together ([`Path::settle`]).

use super::junctions::joined;
use crate::path::Path;

/// An anchor of a path: its subpath's index, and its own in it.
pub(super) type At = (usize, usize);

/// What stands for each anchor of a path in Edit mode: its junction's lead, or itself.
pub(super) struct Leads {
    /// The members of junctions that follow a lead, with it, sorted.
    followers: Vec<(At, At)>,
}

impl Leads {
    pub(super) fn new(path: &Path) -> Self {
        Self {
            followers: path.followers(),
        }
    }

    /// The anchor standing for `at`.
    fn of(&self, at: At) -> At {
        self.followers
            .binary_search_by_key(&at, |&(follower, _)| follower)
            .map_or(at, |index| self.followers[index].1)
    }

    /// Whether `at` stands for itself.
    fn is_lead(&self, at: At) -> bool {
        self.of(at) == at
    }
}

/// Every anchor of `path`, in its order.
fn anchors(path: &Path) -> impl Iterator<Item = At> + '_ {
    let each =
        |(s, subpath): (usize, &crate::Subpath)| (0..subpath.anchors.len()).map(move |a| (s, a));
    path.subpaths.iter().enumerate().flat_map(each)
}

/// Whether the anchor `at` of `path` is hidden.
pub(super) fn hidden(path: &Path, (s, a): At) -> bool {
    path.subpaths[s].anchors[a].hidden
}

/// The anchors before and after `at` in its subpath, around a closed one.
fn neighbours(path: &Path, (s, a): At) -> [Option<At>; 2] {
    let subpath = &path.subpaths[s];
    let count = subpath.anchors.len();
    let wraps = subpath.closed && count > 1;
    let before = match a {
        0 if wraps => Some(count - 1),
        0 => None,
        _ => Some(a - 1),
    };
    let after = if a + 1 < count {
        Some(a + 1)
    } else {
        wraps.then_some(0)
    };
    [before, after].map(|neighbour| neighbour.filter(|&b| b != a).map(|b| (s, b)))
}

/// The points shown of the anchors `ats`: each as its lead, hidden ones left out; sorted, once.
pub(super) fn points(path: &Path, leads: &Leads, ats: impl Iterator<Item = At>) -> Vec<At> {
    let mut points: Vec<At> = ats
        .map(|at| leads.of(at))
        .filter(|&at| !hidden(path, at))
        .collect();
    points.sort_unstable();
    points.dedup();
    points
}

/// The points of `path` Edit mode shows: every anchor neither hidden nor a junction's follower,
/// in the path's order.
#[must_use]
pub fn shown_points(path: &Path) -> Vec<At> {
    let leads = Leads::new(path);
    anchors(path)
        .filter(|&at| leads.is_lead(at) && !hidden(path, at))
        .collect()
}

/// The points shown once the points `selected` (by subpath and anchor index) take their
/// neighbours along the subpaths: Select More.
#[must_use]
pub fn select_more(path: &Path, selected: &dyn Fn(usize, usize) -> bool) -> Vec<At> {
    let carried = joined(path, selected);
    let grown = anchors(path)
        .filter(|&(s, a)| carried(s, a))
        .flat_map(|at| core::iter::once(at).chain(neighbours(path, at).into_iter().flatten()));
    points(path, &Leads::new(path), grown)
}

/// The points shown of those `selected` whose shown neighbours are all selected: Select Less,
/// the selection's edge left out.
#[must_use]
pub fn select_less(path: &Path, selected: &dyn Fn(usize, usize) -> bool) -> Vec<At> {
    let carried = joined(path, selected);
    let leads = Leads::new(path);
    let unselected = |&(s, a): &At| !carried(s, a) && !hidden(path, (s, a));
    let mut edge: Vec<At> = anchors(path)
        .filter(|&(s, a)| carried(s, a))
        .filter(|&at| neighbours(path, at).iter().flatten().any(unselected))
        .map(|at| leads.of(at))
        .collect();
    edge.sort_unstable();
    let inner = anchors(path)
        .filter(|&(s, a)| carried(s, a))
        .filter(|&at| edge.binary_search(&leads.of(at)).is_err());
    points(path, &leads, inner)
}

/// The points shown of every subpath a point `selected` lies on, and of the subpaths joined to
/// those through junctions: Select Linked.
#[must_use]
pub fn select_linked(path: &Path, selected: &dyn Fn(usize, usize) -> bool) -> Vec<At> {
    let carried = joined(path, selected);
    // Subpaths sharing a junction are one piece: a union-find over the subpaths.
    let mut parent: Vec<usize> = (0..path.subpaths.len()).collect();
    let members = path.members();
    for group in members.chunk_by(|a, b| a.0 == b.0) {
        let (_, first, _) = group[0];
        for &(_, s, _) in &group[1..] {
            let (a, b) = (root(&mut parent, first), root(&mut parent, s));
            parent[a.max(b)] = a.min(b);
        }
    }
    let mut pieces: Vec<usize> = anchors(path)
        .filter(|&(s, a)| carried(s, a))
        .map(|(s, _)| root(&mut parent, s))
        .collect();
    pieces.sort_unstable();
    pieces.dedup();
    let linked: Vec<At> = anchors(path)
        .filter(|&(s, _)| pieces.binary_search(&root(&mut parent, s)).is_ok())
        .collect();
    points(path, &Leads::new(path), linked.into_iter())
}

/// The root of `i`'s set in a union-find, the path to it halved.
fn root(parent: &mut [usize], mut i: usize) -> usize {
    while parent[i] != i {
        parent[i] = parent[parent[i]];
        i = parent[i];
    }
    i
}

/// Hides the anchors `selected` (by subpath and anchor index) with their junctions, or every
/// other anchor when `others`: Hide, and Hide Unselected.
pub fn hide_points(path: &mut Path, selected: &dyn Fn(usize, usize) -> bool, others: bool) {
    let carried = joined(path, selected);
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        for (a, anchor) in subpath.anchors.iter_mut().enumerate() {
            if carried(s, a) != others {
                anchor.hidden = true;
            }
        }
    }
    path.settle();
}

/// Shows every hidden anchor of `path` again; returns the points that were hidden, for Edit
/// mode to select them, as Blender does.
pub fn reveal_points(path: &mut Path) -> Vec<At> {
    let leads = Leads::new(path);
    let mut revealed = Vec::new();
    for (s, subpath) in path.subpaths.iter_mut().enumerate() {
        for (a, anchor) in subpath.anchors.iter_mut().enumerate() {
            if anchor.hidden {
                anchor.hidden = false;
                revealed.push(leads.of((s, a)));
            }
        }
    }
    revealed.sort_unstable();
    revealed.dedup();
    revealed
}

#[cfg(test)]
mod tests {
    use core::num::NonZeroU32;

    use super::*;
    use crate::Point;
    use crate::path::{Anchor, Junction, Spline, Subpath};

    /// An open line of five points along x, a closed square, and a branch from the line's third
    /// point; the branch's start a follower of the line's.
    fn paths() -> Path {
        let at = |x: f64, y: f64| Anchor::corner(Point::new(x, y));
        let junction = Some(Junction(NonZeroU32::MIN));
        let subpath = |anchors, closed| Subpath {
            anchors,
            closed,
            spline: Spline::Bezier,
        };
        let mut line: Vec<Anchor> = (0..5).map(|x| at(f64::from(x) * 10.0, 0.0)).collect();
        line[2].junction = junction;
        let mut fork = at(20.0, 0.0);
        fork.junction = junction;
        let square = vec![at(0.0, 50.0), at(10.0, 50.0), at(10.0, 60.0), at(0.0, 60.0)];
        Path {
            subpaths: vec![
                subpath(line, false),
                subpath(square, true),
                subpath(vec![fork, at(20.0, 10.0), at(20.0, 20.0)], false),
            ],
        }
    }

    /// A selection of the anchors `ats`.
    fn of(ats: &[At]) -> impl Fn(usize, usize) -> bool + '_ {
        |s, a| ats.contains(&(s, a))
    }

    #[test]
    fn the_points_shown_leave_hidden_anchors_and_followers_out() {
        let mut path = paths();
        let all = shown_points(&path);
        assert_eq!(all.len(), 5 + 4 + 2);
        assert!(!all.contains(&(2, 0)));
        hide_points(&mut path, &of(&[(1, 2)]), false);
        assert!(!shown_points(&path).contains(&(1, 2)));
        assert_eq!(shown_points(&path).len(), 10);
    }

    #[test]
    fn more_takes_the_neighbours_around_closed_subpaths_and_through_junctions() {
        let path = paths();
        assert_eq!(select_more(&path, &of(&[(0, 0)])), [(0, 0), (0, 1)]);
        assert_eq!(select_more(&path, &of(&[(1, 0)])), [(1, 0), (1, 1), (1, 3)]);
        // The fork's neighbours: the line's and the branch's.
        let grown = select_more(&path, &of(&[(0, 2)]));
        assert_eq!(grown, [(0, 1), (0, 2), (0, 3), (2, 1)]);
        // From the branch, the fork stands as the line's point.
        assert_eq!(select_more(&path, &of(&[(2, 1)])), [(0, 2), (2, 1), (2, 2)]);
    }

    #[test]
    fn less_leaves_the_selections_edge_out() {
        let path = paths();
        let line = [(0, 0), (0, 1), (0, 2), (0, 3), (0, 4)];
        // The ends of an open line have no neighbour on their outer side: they stay; the fork
        // has the branch's point unselected beside it.
        assert_eq!(
            select_less(&path, &of(&line)),
            [(0, 0), (0, 1), (0, 3), (0, 4)]
        );
        // With the branch's point beside it, the fork is inside.
        let around = [(0, 1), (0, 2), (0, 3), (2, 1)];
        assert_eq!(select_less(&path, &of(&around)), [(0, 2)]);
        let square = [(1, 0), (1, 1), (1, 2), (1, 3)];
        assert_eq!(select_less(&path, &of(&square)), square);
        assert_eq!(select_less(&path, &of(&square[..3])), [(1, 1)]);
        assert_eq!(select_less(&path, &of(&[(1, 0)])), []);
    }

    #[test]
    fn linked_takes_whole_subpaths_and_the_ones_joined_to_them() {
        let path = paths();
        let from_branch = select_linked(&path, &of(&[(2, 2)]));
        assert_eq!(from_branch.len(), 5 + 2);
        assert!(from_branch.iter().all(|&(s, _)| s != 1));
        assert_eq!(select_linked(&path, &of(&[(1, 1)])).len(), 4);
        assert_eq!(select_linked(&path, &of(&[])), []);
    }

    #[test]
    fn hidden_points_hide_with_their_junction_and_come_back_selected() {
        let mut path = paths();
        // Hide Unselected: all but the fork and the square's first point.
        hide_points(&mut path, &of(&[(0, 2), (1, 0)]), true);
        assert_eq!(shown_points(&path), [(0, 2), (1, 0)]);
        assert!(!path.subpaths[2].anchors[0].hidden);
        // Nothing hidden is chosen.
        assert_eq!(select_more(&path, &of(&[(0, 2)])), [(0, 2)]);
        assert_eq!(select_linked(&path, &of(&[(1, 0)])), [(1, 0)]);
        // Hiding the fork hides the branch's start with it.
        hide_points(&mut path, &of(&[(0, 2)]), false);
        assert!(path.subpaths[2].anchors[0].hidden);
        let revealed = reveal_points(&mut path);
        assert_eq!(revealed.len(), 5 + 3 + 2);
        assert!(!revealed.contains(&(2, 0)));
        assert!(!revealed.contains(&(1, 0)));
        assert_eq!(path, paths());
    }
}
