//! [`Layout::line`] grows a run along a line without allocating; here it is checked against the
//! plain definition of a run, by whole interval lists, on generated layouts and on a pinwheel.

mod common;

use common::Noise;
use koebi_workspace::{AreaId, GRID, GridRect, Layout, Line, Orientation, Side};

const SIDES: [Side; 4] = [Side::Left, Side::Right, Side::Top, Side::Bottom];

/// Sorts intervals and merges those that touch or overlap.
fn merge(mut spans: Vec<(u32, u32)>) -> Vec<(u32, u32)> {
    spans.sort_unstable();
    let mut merged: Vec<(u32, u32)> = Vec::with_capacity(spans.len());
    for (start, end) in spans {
        match merged.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => merged.push((start, end)),
        }
    }
    merged
}

/// The intersection of two sorted lists of disjoint intervals, merged.
fn intersect(a: &[(u32, u32)], b: &[(u32, u32)]) -> Vec<(u32, u32)> {
    let mut out = Vec::new();
    let (mut i, mut j) = (0, 0);
    while i < a.len() && j < b.len() {
        let start = a[i].0.max(b[j].0);
        let end = a[i].1.min(b[j].1);
        if start < end {
            out.push((start, end));
        }
        if a[i].1 < b[j].1 {
            i += 1;
        } else {
            j += 1;
        }
    }
    merge(out)
}

/// [`Layout::line`] by whole interval lists: the union of the spans ending on the line,
/// intersected with the union of those starting on it, then the run holding `area`.
fn reference_line(layout: &Layout, area: AreaId, side: Side) -> Option<Line> {
    let rect = layout.rect(area)?;
    let orientation = side.orientation();
    let position = rect.edge(side);
    if position == 0 || position == GRID {
        return None;
    }
    let (end_side, start_side) = match orientation {
        Orientation::Vertical => (Side::Right, Side::Left),
        Orientation::Horizontal => (Side::Bottom, Side::Top),
    };
    let spans = |edge_side: Side| {
        merge(
            layout
                .areas()
                .filter(|(_, other)| other.edge(edge_side) == position)
                .map(|(_, other)| other.span(orientation))
                .collect(),
        )
    };
    let (own_start, _) = rect.span(orientation);
    intersect(&spans(end_side), &spans(start_side))
        .into_iter()
        .find(|(start, end)| *start <= own_start && own_start < *end)
        .map(|(start, end)| Line {
            orientation,
            position,
            start,
            end,
        })
}

#[test]
fn intervals_merge_and_intersect() {
    assert_eq!(
        merge(vec![(5, 8), (0, 2), (2, 4), (7, 9)]),
        [(0, 4), (5, 9)]
    );
    assert_eq!(
        intersect(&[(0, 4), (5, 9)], &[(1, 6), (8, 12)]),
        [(1, 4), (5, 6), (8, 9)]
    );
    // Touching pieces of an intersection form one run.
    assert_eq!(intersect(&[(0, 10)], &[(0, 5), (5, 10)]), [(0, 10)]);
    assert_eq!(intersect(&[(0, 4)], &[(4, 8)]), []);
}

/// Compares every line of `layout` with its reference; returns how many were compared.
fn check_lines(layout: &Layout) -> usize {
    let mut checked = 0;
    for (area, _) in layout.areas() {
        for side in SIDES {
            assert_eq!(
                layout.line(area, side),
                reference_line(layout, area, side),
                "{area:?} {side:?} in {layout:?}"
            );
            checked += 1;
        }
    }
    checked
}

#[test]
fn lines_grow_to_the_same_runs_as_whole_interval_lists() {
    let mut noise = Noise(0x2545_F491_4F6C_DD1D);
    let mut checked = 0;
    for _ in 0..40 {
        let mut layout = Layout::new();
        for _ in 0..14 {
            let ids: Vec<AreaId> = layout.areas().map(|(id, _)| id).collect();
            let area = noise.pick(&ids);
            let orientation = noise.pick(&[Orientation::Vertical, Orientation::Horizontal]);
            // Positions on a coarse grid line up edges, making T and cross junctions.
            let position = u32::try_from(noise.below(9)).expect("below 9") * (GRID / 8);
            // A split refused (too small a part) leaves the layout as it was.
            layout.split(area, orientation, position, 1).ok();
        }
        checked += check_lines(&layout);
    }
    assert!(checked > 1000, "{checked} lines compared");
}

/// Five areas turning around a middle one: no line crosses the grid, and every run ends in a
/// T junction at both ends, which splits alone never make.
fn pinwheel() -> Layout {
    let u = GRID / 4;
    Layout::from_areas(&[
        (0, GridRect::new(0, 0, 3 * u, u)),
        (1, GridRect::new(3 * u, 0, GRID, 3 * u)),
        (2, GridRect::new(u, 3 * u, GRID, GRID)),
        (3, GridRect::new(0, u, u, GRID)),
        (4, GridRect::new(u, u, 3 * u, 3 * u)),
    ])
    .expect("a pinwheel tiles the grid")
}

#[test]
fn a_pinwheel_has_the_same_runs_as_whole_interval_lists_while_its_lines_move() {
    let mut layout = pinwheel();
    check_lines(&layout);
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    let mut moved = 0;
    for _ in 0..30 {
        let areas: Vec<AreaId> = layout.areas().map(|(id, _)| id).collect();
        let Some(line) = layout.line(noise.pick(&areas), noise.pick(&SIDES)) else {
            continue;
        };
        let target = u32::try_from(noise.below(16)).expect("below 16") * (GRID / 16);
        layout.move_line(&line, target, GRID / 32);
        check_lines(&layout);
        moved += 1;
    }
    assert!(moved >= 15, "{moved} lines moved");
}
