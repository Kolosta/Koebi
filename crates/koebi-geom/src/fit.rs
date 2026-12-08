//! [`fit`]: the points a pointer drew, turned into cubic Béziers that pass within a tolerance of
//! every one of them.
//!
//! The drawing is first cut at its corners, where it turns sharply within a few tolerances, so
//! that they stay sharp rather than being rounded off by many small curves. Each run between
//! corners is then fitted as Schneider fits digitized curves ("An Algorithm for Automatically
//! Fitting Digitized Curves", Graphics Gems, 1990):
//!
//! - a cubic is fitted to the points by least squares, each point matched with a place on the
//!   cubic, first by its length along the drawing. Its handles are free at the drawing's ends
//!   and corners, and along one tangent where two cubics meet;
//! - Newton steps then move each place to where the cubic comes nearest to its point, and the
//!   handles move so that the points come nearer across the cubic: a step of tangent distance
//!   minimization (Wang, Pottmann and Liu, "Fitting B-spline curves to point clouds by
//!   curvature-based squared distance minimization", 2006), which converges in a few steps
//!   where Schneider's refitting crawls; again while that brings the cubic nearer;
//! - where the cubic still strays too far, the run is cut at the point farthest from it, and
//!   each half is fitted the same way, the halves meeting with one tangent.

use crate::path::{Anchor, HandleKind, Spline, Subpath};
use crate::{Point, Vector};

/// How sharply a drawing turns between the points [`REACH`] away on each side for the turn to be
/// a corner: more than 60°, whose cosine this is. Turns are compared by their cosines, worked out
/// with operations rounded the same way on every platform, so that a drawing finds the same
/// corners everywhere (an `atan2` of the platform's library may differ in its last bit).
const CORNER_COSINE: f64 = 0.5;

/// How far on each side of a point its turn and its tangent are measured, in tolerances: a hand
/// shaking less than that makes no corner.
const REACH: f64 = 4.0;

/// How many times a cubic is brought nearer to its points, at most.
const STEPS: usize = 8;

/// Newton steps moving the places matched with the points, each time.
const NEWTON_STEPS: usize = 3;

/// How much of the distance to its place counts beside the distance across the cubic, when the
/// handles move: a little, so that a straight cubic keeps its handles' lengths.
const ALONG_WEIGHT: f64 = 0.05;

/// Points closer than this to the one before, in tolerances, are left out.
const GAP: f64 = 1e-3;

/// Fits cubic Béziers to `points`, a drawing in its order, so that every point lies within
/// `tolerance` of the curve; `closed` joins the drawing's end back to its start.
///
/// - **Ends and corners are kept:** the first and last points of an open drawing, and the points
///   where it turns by more than 60° between the points a few tolerances away on each side.
///   They are [`HandleKind::Corner`] anchors; the anchors between two cubics of a run are
///   [`HandleKind::Smooth`]: one tangent, each handle its own length.
/// - **Left out:** points that are not finite, and points closer than a thousandth of the
///   tolerance to the one before (or, when closed, the last points as close to the first).
/// - **Degenerate drawings:** no point gives an empty subpath, points all at one place a single
///   anchor; a closed drawing of fewer than three places is fitted open.
///
/// ```
/// use koebi_geom::{Point, fit};
///
/// // Points along a quarter of a circle of radius 100.
/// let points: Vec<Point> = (0..=90)
///     .map(|degree| f64::from(degree).to_radians())
///     .map(|angle| Point::new(100.0 * angle.cos(), 100.0 * angle.sin()))
///     .collect();
/// let quarter = fit(&points, 0.5, false);
/// assert_eq!(quarter.anchors.len(), 2);
/// assert_eq!(quarter.anchors[0].position, points[0]);
/// assert_eq!(quarter.anchors[1].position, points[90]);
/// ```
#[must_use]
pub fn fit(points: &[Point], tolerance: f64, closed: bool) -> Subpath {
    let tolerance = if tolerance > 0.0 {
        tolerance
    } else {
        f64::EPSILON
    };
    let gap = tolerance * GAP;
    let mut drawn: Vec<Point> = Vec::with_capacity(points.len() + 1);
    for &point in points {
        if point.is_finite() && drawn.last().is_none_or(|last| last.distance(point) > gap) {
            drawn.push(point);
        }
    }
    if closed {
        while drawn.len() > 1 && drawn[0].distance(drawn[drawn.len() - 1]) <= gap {
            drawn.pop();
        }
    }
    let closed = closed && drawn.len() >= 3;
    let mut subpath = Subpath {
        anchors: Vec::new(),
        closed,
        spline: Spline::Bezier,
    };
    if drawn.len() < 2 {
        subpath
            .anchors
            .extend(drawn.first().copied().map(Anchor::corner));
        return subpath;
    }
    let reach = tolerance * REACH;
    let corners = corners(&drawn, closed, reach);
    // Where the runs start and end, as indices into `drawn`.
    let mut cuts = Vec::with_capacity(corners.len() + 2);
    // The tangents at the ends of a closed drawing without corners: one tangent through its
    // start, which is also its end.
    let mut through = None;
    if closed {
        // The loop starts at its first corner, anywhere when it has none, and ends where it
        // starts.
        let start = corners.first().copied().unwrap_or(0);
        drawn.rotate_left(start);
        let count = drawn.len();
        if corners.is_empty() {
            through = Some(loop_tangent(&drawn, reach));
        }
        drawn.push(drawn[0]);
        cuts.extend(
            corners
                .iter()
                .map(|corner| (corner + count - start) % count),
        );
        if cuts.is_empty() {
            cuts.push(0);
        }
        cuts.push(count);
    } else {
        cuts.push(0);
        cuts.extend_from_slice(&corners);
        cuts.push(drawn.len() - 1);
    }
    let ends = through.map_or((End::Free, End::Free), |tangent| {
        (End::Along(tangent), End::Along(-tangent))
    });
    let mut cubics = Vec::new();
    let mut params = Vec::with_capacity(drawn.len());
    for run in cuts.windows(2).map(|cut| &drawn[cut[0]..=cut[1]]) {
        let first = cubics.len();
        fit_run(run, ends, tolerance, &mut params, &mut cubics);
        for cubic in &cubics[first..] {
            if subpath.anchors.is_empty() {
                subpath.anchors.push(Anchor::corner(cubic[0]));
            }
            if let Some(last) = subpath.anchors.last_mut() {
                last.handle_out = Some(cubic[1] - cubic[0]);
            }
            subpath.anchors.push(Anchor {
                position: cubic[3],
                handle_in: Some(cubic[2] - cubic[3]),
                handle_out: None,
                kind: HandleKind::Smooth,
                weight: 1.0,
            });
        }
        // The run ends at a corner, or where the drawing ends.
        if let Some(last) = subpath.anchors.last_mut() {
            last.kind = HandleKind::Corner;
        }
    }
    if closed && let Some(end) = subpath.anchors.pop() {
        // The last anchor is the first one again: it brings the handle coming in.
        if let Some(first) = subpath.anchors.first_mut() {
            first.handle_in = end.handle_in;
            if through.is_some() {
                first.kind = HandleKind::Smooth;
            }
        }
    }
    subpath
}

/// How a cubic leaves its first point or comes back to its last.
#[derive(Clone, Copy, Debug, PartialEq)]
enum End {
    /// Its handle is fitted with the rest: an end of the drawing, or a corner.
    Free,
    /// Its handle lies along a unit tangent pointing into the cubic: where it meets another.
    Along(Vector),
}

/// Fits `run` with cubics leaving its first point and coming back to its last as `ends` say,
/// each within `tolerance` of its points, appended to `cubics` in order. `params` is reused.
fn fit_run(
    run: &[Point],
    (start, end): (End, End),
    tolerance: f64,
    params: &mut Vec<f64>,
    cubics: &mut Vec<[Point; 4]>,
) {
    let reach = tolerance * REACH;
    // The pieces still to fit, the next one on top: their first and last indices into `run`,
    // and their end tangents.
    let mut pending = vec![(0, run.len() - 1, start, end)];
    while let Some((first, last, start, end)) = pending.pop() {
        match fit_cubic(&run[first..=last], (start, end), tolerance, params) {
            Ok(cubic) => cubics.push(cubic),
            Err(cut) => {
                let cut = first + cut;
                let back = cut_tangent(&run[first..=last], cut - first, reach);
                pending.push((cut, last, End::Along(-back), end));
                pending.push((first, cut, start, End::Along(back)));
            }
        }
    }
}

/// The cubic from the first of `points` to the last, leaving and coming back as `ends` say,
/// within `tolerance` of every point; or, when none is found, the index of the point to cut
/// `points` at: the farthest from the nearest cubic found, never an end.
fn fit_cubic(
    points: &[Point],
    ends: (End, End),
    tolerance: f64,
    params: &mut Vec<f64>,
) -> Result<[Point; 4], usize> {
    let reach = tolerance * REACH;
    if points.len() == 2 {
        return Ok(thirds(points, ends, reach));
    }
    let limit = tolerance * tolerance;
    lengths(points, params);
    let mut cubic = least_squares(points, params, ends, reach);
    let (mut error, mut cut) = farthest(points, params, &cubic);
    for _ in 0..STEPS {
        if error <= limit && in_order(params) {
            return Ok(cubic);
        }
        for _ in 0..NEWTON_STEPS {
            newton(points, params, &cubic);
        }
        let Some(nearer) = nearer(points, params, ends, &cubic) else {
            break;
        };
        let (nearer_error, nearer_cut) = farthest(points, params, &nearer);
        if nearer_error >= error {
            break;
        }
        (cubic, error, cut) = (nearer, nearer_error, nearer_cut);
    }
    if error <= limit && in_order(params) {
        Ok(cubic)
    } else {
        Err(cut)
    }
}

/// Matches each of `points` with a place on a curve from 0 to 1, by its length along them.
fn lengths(points: &[Point], params: &mut Vec<f64>) {
    params.clear();
    let mut length = 0.0;
    params.push(length);
    for pair in points.windows(2) {
        length += pair[0].distance(pair[1]);
        params.push(length);
    }
    if length > 0.0 {
        for param in params.iter_mut() {
            *param /= length;
        }
    }
}

/// Whether the places matched with the points still follow their order.
fn in_order(params: &[f64]) -> bool {
    params.windows(2).all(|pair| pair[0] <= pair[1])
}

/// The cubic from the first of `points` to the last, its handles free or along the tangents
/// `ends` give, whose places `params` come nearest to the points in the least squares sense.
/// When that fails (too few points, a handle pointing backward, handles crossing over), its
/// handles are a third of the chord long (Wu and Barsky).
fn least_squares(
    points: &[Point],
    params: &[f64],
    (start, end): (End, End),
    reach: f64,
) -> [Point; 4] {
    let (first, last) = (points[0], points[points.len() - 1]);
    let chord = last - first;
    let (unknowns, count) = unknowns((start, end));
    let unknowns = &unknowns[..count];
    let (mut matrix, mut rhs) = ([[0.0; 4]; 4], [0.0; 4]);
    for (&point, &t) in points.iter().zip(params) {
        let s = 1.0 - t;
        let weights = [3.0 * s * s * t, 3.0 * s * t * t];
        let rest = (point - first) - chord * (weights[1] + t * t * t);
        let column = |(handle, direction): (usize, Vector)| direction * weights[handle];
        for ((row, target), &unknown) in matrix.iter_mut().zip(&mut rhs).zip(unknowns) {
            let along = column(unknown);
            *target += along.dot(rest);
            for (entry, &other) in row.iter_mut().zip(unknowns) {
                *entry += along.dot(column(other));
            }
        }
    }
    let handles = solve(matrix, rhs, count).and_then(|solution| {
        let mut handles = [Vector::ZERO; 2];
        for (&(handle, direction), amount) in unknowns.iter().zip(solution) {
            handles[handle] += direction * amount;
        }
        sound(handles, (start, end), chord).then_some(handles)
    });
    match handles {
        Some([out, back]) => [first, first + out, last + back, last],
        None => thirds(points, (start, end), reach),
    }
}

/// `cubic` with its handles moved so that `points` come nearer to it across it, each measured
/// along the normal at its place in `params` (with a little of the distance to the place
/// itself), the handles free or along the tangents `ends` give; `None` when they cannot move,
/// or would point backward or cross over.
fn nearer(
    points: &[Point],
    params: &[f64],
    (start, end): (End, End),
    cubic: &[Point; 4],
) -> Option<[Point; 4]> {
    let [p0, p1, p2, p3] = *cubic;
    let d = [(p1 - p0) * 3.0, (p2 - p1) * 3.0, (p3 - p2) * 3.0];
    let (unknowns, count) = unknowns((start, end));
    let unknowns = &unknowns[..count];
    let (mut matrix, mut rhs) = ([[0.0; 4]; 4], [0.0; 4]);
    for (&point, &t) in points.iter().zip(params) {
        let s = 1.0 - t;
        let weights = [3.0 * s * s * t, 3.0 * s * t * t];
        let speed = d[0] * (s * s) + d[1] * (2.0 * s * t) + d[2] * (t * t);
        let Some(normal) = speed.normalized().map(Vector::perpendicular) else {
            continue;
        };
        let away = eval(cubic, t) - point;
        let column = |(handle, direction): (usize, Vector)| direction * weights[handle];
        for ((row, target), &unknown) in matrix.iter_mut().zip(&mut rhs).zip(unknowns) {
            let moved = column(unknown);
            *target -= moved.dot(normal) * away.dot(normal) + ALONG_WEIGHT * moved.dot(away);
            for (entry, &other) in row.iter_mut().zip(unknowns) {
                let also = column(other);
                *entry += moved.dot(normal) * also.dot(normal) + ALONG_WEIGHT * moved.dot(also);
            }
        }
    }
    let steps = solve(matrix, rhs, count)?;
    let mut handles = [p1 - p0, p2 - p3];
    for (&(handle, direction), amount) in unknowns.iter().zip(steps) {
        handles[handle] += direction * amount;
    }
    sound(handles, (start, end), p3 - p0).then_some([p0, p0 + handles[0], p3 + handles[1], p3])
}

/// The unknowns of a fit, `count` of them: how far a handle (0 leaving, 1 coming back) goes
/// along a direction; two axes for a free handle, its tangent otherwise.
fn unknowns((start, end): (End, End)) -> ([(usize, Vector); 4], usize) {
    let mut unknowns = [(0, Vector::ZERO); 4];
    let mut count = 0;
    for (handle, end) in [(0, start), (1, end)] {
        let directions = match end {
            End::Free => [Some(Vector::new(1.0, 0.0)), Some(Vector::new(0.0, 1.0))],
            End::Along(tangent) => [Some(tangent), None],
        };
        for direction in directions.into_iter().flatten() {
            unknowns[count] = (handle, direction);
            count += 1;
        }
    }
    (unknowns, count)
}

/// Whether `handles` (leaving, coming back) over `chord` make a sound cubic: each along its
/// tangent goes forward, and they do not cross over each other along the chord.
fn sound(handles: [Vector; 2], (start, end): (End, End), chord: Vector) -> bool {
    let length = chord.length();
    let floor = length * 1e-6;
    let forward =
        [(start, handles[0]), (end, handles[1])]
            .into_iter()
            .all(|(end, handle)| match end {
                End::Free => true,
                End::Along(tangent) => handle.dot(tangent) >= floor,
            });
    let crossing = (handles[0] - handles[1]).dot(chord) > length * length;
    handles.iter().all(|handle| handle.is_finite()) && forward && !crossing
}

/// The cubic from the first of `points` to the last whose handles are a third of the chord
/// long, along the tangents `ends` give, or toward the points `reach` away when free.
fn thirds(points: &[Point], (start, end): (End, End), reach: f64) -> [Point; 4] {
    let (first, last) = (points[0], points[points.len() - 1]);
    let third = first.distance(last) / 3.0;
    let out = match start {
        End::Free => leaving(points.iter(), reach),
        End::Along(tangent) => tangent,
    };
    let back = match end {
        End::Free => leaving(points.iter().rev(), reach),
        End::Along(tangent) => tangent,
    };
    [first, first + out * third, last + back * third, last]
}

/// Solves `matrix · x = rhs` for its first `size` unknowns, by Gaussian elimination with
/// partial pivoting; `None` when the matrix is singular.
fn solve(mut matrix: [[f64; 4]; 4], mut rhs: [f64; 4], size: usize) -> Option<[f64; 4]> {
    let scale = matrix
        .iter()
        .take(size)
        .flat_map(|row| row.iter().take(size))
        .fold(0.0_f64, |scale, entry| scale.max(entry.abs()));
    if scale.is_nan() || scale <= 0.0 {
        return None;
    }
    for column in 0..size {
        let pivot = (column..size)
            .max_by(|&a, &b| matrix[a][column].abs().total_cmp(&matrix[b][column].abs()))?;
        if matrix[pivot][column].abs() <= scale * 1e-12 {
            return None;
        }
        matrix.swap(column, pivot);
        rhs.swap(column, pivot);
        let (above, below) = matrix.split_at_mut(column + 1);
        let pivot_row = above[column];
        for (offset, row) in below.iter_mut().take(size - column - 1).enumerate() {
            let factor = row[column] / pivot_row[column];
            for (entry, &value) in row
                .iter_mut()
                .zip(&pivot_row)
                .skip(column)
                .take(size - column)
            {
                *entry -= factor * value;
            }
            rhs[column + 1 + offset] -= factor * rhs[column];
        }
    }
    let mut solution = [0.0; 4];
    for row in (0..size).rev() {
        let known: f64 = (row + 1..size).map(|k| matrix[row][k] * solution[k]).sum();
        solution[row] = (rhs[row] - known) / matrix[row][row];
    }
    solution
        .iter()
        .take(size)
        .all(|value| value.is_finite())
        .then_some(solution)
}

/// How far, squared, the point of `points` farthest from its place on `cubic` lies, and its
/// index; the ends, on the cubic, are never the farthest.
fn farthest(points: &[Point], params: &[f64], cubic: &[Point; 4]) -> (f64, usize) {
    let mut worst = (0.0, points.len() / 2);
    let inner = points.len().saturating_sub(2);
    for (index, (&point, &t)) in points.iter().zip(params).enumerate().skip(1).take(inner) {
        let error = eval(cubic, t).distance_squared(point);
        if error > worst.0 {
            worst = (error, index);
        }
    }
    worst
}

/// Moves each place in `params` by a Newton step toward the place of `cubic` nearest to its
/// point: where the distance's derivative vanishes.
fn newton(points: &[Point], params: &mut [f64], cubic: &[Point; 4]) {
    let [p0, p1, p2, p3] = *cubic;
    let d = [(p1 - p0) * 3.0, (p2 - p1) * 3.0, (p3 - p2) * 3.0];
    let dd = [(d[1] - d[0]) * 2.0, (d[2] - d[1]) * 2.0];
    for (&point, t) in points.iter().zip(params.iter_mut()) {
        let s = 1.0 - *t;
        let away = eval(cubic, *t) - point;
        let first = d[0] * (s * s) + d[1] * (2.0 * s * *t) + d[2] * (*t * *t);
        let second = dd[0] * s + dd[1] * *t;
        let slope = first.dot(first) + away.dot(second);
        if slope.abs() > f64::EPSILON {
            *t = (*t - away.dot(first) / slope).clamp(0.0, 1.0);
        }
    }
}

/// The point of `cubic` at `t`.
fn eval(cubic: &[Point; 4], t: f64) -> Point {
    let [p0, p1, p2, p3] = *cubic;
    let s = 1.0 - t;
    p0 + (p1 - p0) * (3.0 * s * s * t) + (p2 - p0) * (3.0 * s * t * t) + (p3 - p0) * (t * t * t)
}

/// The unit tangent leaving the first of `points` along them: toward the first point at least
/// `reach` away, the last one when none is.
fn leaving<'a>(mut points: impl Iterator<Item = &'a Point>, reach: f64) -> Vector {
    let Some(&from) = points.next() else {
        return Vector::new(1.0, 0.0);
    };
    let mut toward = from;
    for &point in points {
        toward = point;
        if point.distance(from) >= reach {
            break;
        }
    }
    (toward - from)
        .normalized()
        .unwrap_or_else(|| Vector::new(1.0, 0.0))
}

/// The unit tangent through `points[at]`, pointing back toward the first point: along the chord
/// between the points at least `reach` away on each side (the ends when none is), or between
/// its neighbors.
fn cut_tangent(points: &[Point], at: usize, reach: f64) -> Vector {
    let here = points[at];
    let away = |point: &&Point| point.distance(here) >= reach;
    let before = points[..at].iter().rev().find(away).unwrap_or(&points[0]);
    let after = points[at + 1..]
        .iter()
        .find(away)
        .unwrap_or(&points[points.len() - 1]);
    (*before - *after)
        .normalized()
        .or_else(|| (points[at - 1] - points[at + 1]).normalized())
        .unwrap_or_else(|| Vector::new(-1.0, 0.0))
}

/// The unit tangent through the first of `points`, a loop, pointing forward: along the chord
/// between the points at least `reach` away on each side, or between its neighbors.
fn loop_tangent(points: &[Point], reach: f64) -> Vector {
    let here = points[0];
    let others = &points[1..];
    let away = |point: &&Point| point.distance(here) >= reach;
    let (first, last) = (others[0], others[others.len() - 1]);
    let after = others.iter().find(away).copied().unwrap_or(first);
    let before = others.iter().rev().find(away).copied().unwrap_or(last);
    (after - before)
        .normalized()
        .or_else(|| (first - last).normalized())
        .unwrap_or_else(|| Vector::new(1.0, 0.0))
}

/// The indices of `points` where the drawing turns by more than 60° ([`CORNER_COSINE`]) between
/// the points at least `reach` away on each side, in order. Of turns less than `reach` apart
/// along the drawing, the sharpest is kept; an open drawing has no corner nearer an end than
/// `reach`.
fn corners(points: &[Point], closed: bool, reach: f64) -> Vec<usize> {
    let count = points.len();
    let mut along = Vec::with_capacity(count);
    let mut length = 0.0;
    for (index, &point) in points.iter().enumerate() {
        if let Some(before) = index.checked_sub(1) {
            length += points[before].distance(point);
        }
        along.push(length);
    }
    if closed {
        length += points[count - 1].distance(points[0]);
    }
    // The index `offset` places away from `index`, forward or backward.
    let step = |index: usize, offset: usize, forward: bool| -> Option<usize> {
        if closed {
            Some(if forward {
                (index + offset) % count
            } else {
                (index + count - offset % count) % count
            })
        } else if forward {
            Some(index + offset).filter(|&next| next < count)
        } else {
            index.checked_sub(offset)
        }
    };
    let mut turns = Vec::new();
    for (index, &here) in points.iter().enumerate() {
        let away = |forward: bool| {
            (1..count)
                .map_while(|offset| step(index, offset, forward))
                .map(|other| points[other])
                .find(|point| point.distance(here) >= reach)
        };
        let (Some(before), Some(after)) = (away(false), away(true)) else {
            continue;
        };
        let (coming, going) = (here - before, after - here);
        // The cosine of the turn: the sharper, the smaller.
        let cosine = coming.dot(going) / (coming.length() * going.length());
        if cosine < CORNER_COSINE {
            turns.push((cosine, index));
        }
    }
    turns.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut kept: Vec<usize> = Vec::new();
    for (_, index) in turns {
        let apart = |other: &usize| {
            let gap = (along[index] - along[*other]).abs();
            let gap = if closed { gap.min(length - gap) } else { gap };
            gap >= reach
        };
        if kept.iter().all(apart) {
            kept.push(index);
        }
    }
    kept.sort_unstable();
    kept
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Path;

    /// How far `point` lies from `subpath`.
    fn distance(subpath: &Subpath, point: Point) -> f64 {
        Path {
            subpaths: vec![subpath.clone()],
        }
        .contours()
        .distance(point)
    }

    /// Asserts that every one of `points` lies within `tolerance` of `subpath`.
    fn assert_within(subpath: &Subpath, points: &[Point], tolerance: f64) {
        for &point in points {
            let distance = distance(subpath, point);
            assert!(
                distance <= tolerance + 1e-9,
                "{point:?} lies {distance} from the curve, beyond {tolerance}"
            );
        }
    }

    /// Asserts that the handles of every smooth anchor of `subpath` lie on one line, opposite.
    fn assert_smooth_joins(subpath: &Subpath) {
        for anchor in &subpath.anchors {
            if anchor.kind != HandleKind::Smooth {
                continue;
            }
            let (Some(handle_in), Some(handle_out)) = (anchor.handle_in, anchor.handle_out) else {
                panic!("a smooth anchor has both handles: {anchor:?}");
            };
            let (handle_in, handle_out) = (
                handle_in.normalized().unwrap(),
                handle_out.normalized().unwrap(),
            );
            assert!(handle_in.cross(handle_out).abs() < 1e-9, "{anchor:?}");
            assert!(handle_in.dot(handle_out) < 0.0, "{anchor:?}");
        }
    }

    /// `count + 1` points of the cubic `[p0, p1, p2, p3]`, evenly in its parameter.
    fn cubic_points(cubic: [Point; 4], count: u32) -> Vec<Point> {
        (0..=count)
            .map(|step| eval(&cubic, f64::from(step) / f64::from(count)))
            .collect()
    }

    /// Points along `corners`, a polygon, `spacing` apart on each side; the last corner is
    /// included, and joined back to the first when `closed`.
    fn polygon_points(corners: &[Point], spacing: f64, closed: bool) -> Vec<Point> {
        let mut points = Vec::new();
        let mut sides: Vec<(Point, Point)> = corners.windows(2).map(|w| (w[0], w[1])).collect();
        if closed {
            sides.push((corners[corners.len() - 1], corners[0]));
        }
        for (from, to) in sides {
            let steps = (from.distance(to) / spacing).ceil().max(1.0);
            #[allow(clippy::cast_possible_truncation, reason = "a few hundred steps")]
            #[allow(clippy::cast_sign_loss, reason = "positive")]
            let steps = steps as u32;
            for step in 0..steps {
                points.push(from.lerp(to, f64::from(step) / f64::from(steps)));
            }
        }
        if !closed {
            points.push(corners[corners.len() - 1]);
        }
        points
    }

    #[test]
    fn no_points_fit_nothing_and_points_at_one_place_fit_one_anchor() {
        assert_eq!(fit(&[], 1.0, false).anchors, []);
        let here = Point::new(3.0, 4.0);
        let one = fit(&[here, here, Point::new(f64::NAN, 0.0), here], 1.0, true);
        assert_eq!(one.anchors, [Anchor::corner(here)]);
        assert!(!one.closed);
    }

    #[test]
    fn a_closed_drawing_of_two_places_is_fitted_open() {
        let (a, b) = (Point::new(0.0, 0.0), Point::new(10.0, 0.0));
        let line = fit(&[a, b, a], 0.5, true);
        assert!(!line.closed);
        let positions: Vec<Point> = line.anchors.iter().map(|anchor| anchor.position).collect();
        assert_eq!(positions, [a, b]);
    }

    #[test]
    fn a_straight_drawing_shaking_less_than_the_tolerance_fits_one_cubic() {
        let points: Vec<Point> = (0..=100)
            .map(|step| {
                let x = f64::from(step);
                Point::new(x, if step % 2 == 0 { 0.2 } else { -0.2 })
            })
            .collect();
        let line = fit(&points, 0.5, false);
        assert_eq!(line.anchors.len(), 2);
        assert_eq!(line.anchors[0].position, points[0]);
        assert_eq!(line.anchors[1].position, points[100]);
        assert_within(&line, &points, 0.5);
        for anchor in &line.anchors {
            assert_eq!(anchor.kind, HandleKind::Corner);
        }
    }

    #[test]
    fn a_cubic_is_found_again_from_its_points() {
        let cubic = [
            Point::new(0.0, 0.0),
            Point::new(30.0, 60.0),
            Point::new(90.0, -40.0),
            Point::new(120.0, 20.0),
        ];
        let points = cubic_points(cubic, 60);
        let found = fit(&points, 0.05, false);
        assert_eq!(found.anchors.len(), 2, "{found:?}");
        assert_within(&found, &points, 0.05);
        let [start, end] = [&found.anchors[0], &found.anchors[1]];
        let out = start.handle_out.unwrap().normalized().unwrap();
        let back = end.handle_in.unwrap().normalized().unwrap();
        assert!(out.cross((cubic[1] - cubic[0]).normalized().unwrap()).abs() < 0.02);
        assert!(
            back.cross((cubic[2] - cubic[3]).normalized().unwrap())
                .abs()
                < 0.02
        );
    }

    #[test]
    fn every_point_lies_within_the_tolerance_and_joins_are_smooth() {
        // A spiral and a wave, at several tolerances.
        let spiral: Vec<Point> = (0..=720)
            .map(|step| {
                let angle = f64::from(step).to_radians() * 2.0;
                let radius = 40.0 + f64::from(step) * 0.1;
                Point::new(radius * angle.cos(), radius * angle.sin())
            })
            .collect();
        let wave: Vec<Point> = (0..=400)
            .map(|step| {
                let x = f64::from(step) * 0.5;
                Point::new(x, 20.0 * (x / 25.0).sin())
            })
            .collect();
        for points in [&spiral, &wave] {
            for tolerance in [0.05, 0.25, 1.0, 4.0] {
                let fitted = fit(points, tolerance, false);
                assert_within(&fitted, points, tolerance);
                assert_smooth_joins(&fitted);
                assert_eq!(fitted.anchors[0].position, points[0]);
                assert_eq!(
                    fitted.anchors.last().unwrap().position,
                    points[points.len() - 1]
                );
                assert!(
                    fitted
                        .anchors
                        .iter()
                        .skip(1)
                        .take(fitted.anchors.len() - 2)
                        .all(|anchor| anchor.kind == HandleKind::Smooth),
                    "no corner on a smooth drawing at {tolerance}"
                );
            }
        }
        // A looser tolerance takes fewer cubics.
        assert!(fit(&spiral, 4.0, false).anchors.len() < fit(&spiral, 0.05, false).anchors.len());
    }

    #[test]
    fn a_shaking_hand_still_gives_a_few_smooth_cubics() {
        // A wave drawn by a hand shaking by up to a third of the tolerance, at a sample a unit.
        let mut rng = crate::Rng::new(7);
        let points: Vec<Point> = (0..=300)
            .map(|step| {
                let x = f64::from(step);
                let shake = Vector::new(rng.symmetric(), rng.symmetric()) * (1.0 / 3.0);
                Point::new(x, 20.0 * (x / 25.0).sin()) + shake
            })
            .collect();
        let fitted = fit(&points, 1.0, false);
        assert_within(&fitted, &points, 1.0);
        assert_smooth_joins(&fitted);
        // About two cubics a period, and no corner.
        assert!(
            fitted.anchors.len() <= 8,
            "{} anchors",
            fitted.anchors.len()
        );
        let inner = &fitted.anchors[1..fitted.anchors.len() - 1];
        assert!(inner.iter().all(|anchor| anchor.kind == HandleKind::Smooth));
    }

    #[test]
    fn corners_stay_sharp() {
        let corner = Point::new(50.0, 0.0);
        let points = polygon_points(
            &[Point::new(0.0, 40.0), corner, Point::new(100.0, 40.0)],
            1.0,
            false,
        );
        let fitted = fit(&points, 0.5, false);
        let positions: Vec<Point> = fitted
            .anchors
            .iter()
            .map(|anchor| anchor.position)
            .collect();
        assert_eq!(positions, [points[0], corner, points[points.len() - 1]]);
        assert_eq!(fitted.anchors[1].kind, HandleKind::Corner);
        assert_within(&fitted, &points, 0.5);
        // The handles of the corner follow its two sides.
        let coming = fitted.anchors[1].handle_in.unwrap().normalized().unwrap();
        let going = fitted.anchors[1].handle_out.unwrap().normalized().unwrap();
        assert!(
            coming
                .cross(Vector::new(-50.0, 40.0).normalized().unwrap())
                .abs()
                < 1e-6
        );
        assert!(
            going
                .cross(Vector::new(50.0, 40.0).normalized().unwrap())
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn a_closed_square_keeps_its_four_corners() {
        let square = [
            Point::new(0.0, 0.0),
            Point::new(80.0, 0.0),
            Point::new(80.0, 80.0),
            Point::new(0.0, 80.0),
        ];
        // Drawn from the middle of a side, ending back there.
        let mut points = polygon_points(&square, 0.5, true);
        points.rotate_left(80);
        points.push(points[0]);
        let fitted = fit(&points, 0.5, true);
        assert!(fitted.closed);
        let mut positions: Vec<(i64, i64)> = fitted
            .anchors
            .iter()
            .map(|anchor| {
                #[allow(clippy::cast_possible_truncation, reason = "small coordinates")]
                let rounded = (
                    anchor.position.x.round() as i64,
                    anchor.position.y.round() as i64,
                );
                rounded
            })
            .collect();
        positions.sort_unstable();
        assert_eq!(positions, [(0, 0), (0, 80), (80, 0), (80, 80)]);
        for anchor in &fitted.anchors {
            assert_eq!(anchor.kind, HandleKind::Corner);
            assert!(square.contains(&anchor.position));
        }
        assert_within(&fitted, &points, 0.5);
    }

    #[test]
    fn a_closed_circle_is_smooth_all_round() {
        let points: Vec<Point> = (0..360)
            .map(|degree| f64::from(degree).to_radians())
            .map(|angle| Point::new(60.0 * angle.cos(), 60.0 * angle.sin()))
            .collect();
        let fitted = fit(&points, 0.25, true);
        assert!(fitted.closed);
        assert!((2..=8).contains(&fitted.anchors.len()), "{fitted:?}");
        assert!(
            fitted
                .anchors
                .iter()
                .all(|anchor| anchor.kind == HandleKind::Smooth)
        );
        assert_smooth_joins(&fitted);
        assert_within(&fitted, &points, 0.25);
        // Its start is where the drawing started.
        assert_eq!(fitted.anchors[0].position, points[0]);
    }

    #[test]
    fn repeated_points_are_left_out() {
        let mut points = cubic_points(
            [
                Point::new(0.0, 0.0),
                Point::new(20.0, 40.0),
                Point::new(60.0, 40.0),
                Point::new(80.0, 0.0),
            ],
            40,
        );
        let once = fit(&points, 0.1, false);
        let doubled: Vec<Point> = points.iter().flat_map(|&point| [point, point]).collect();
        points.insert(10, Point::new(f64::INFINITY, 0.0));
        assert_eq!(fit(&doubled, 0.1, false), once);
        assert_eq!(fit(&points, 0.1, false), once);
    }
}
