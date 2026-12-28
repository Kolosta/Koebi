//! Resizing runs every frame of a drag: finding the lines, their limits and moving one, and the
//! copy of the layout the interface keeps, never allocate (CLAUDE.md, *Hot paths*; ADR 0026
//! counts it).

use koebi_workspace::{AreaId, GRID, Layout, Orientation, Side};

#[global_allocator]
static ALLOCATOR: koebi_testkit::CountingAllocator = koebi_testkit::CountingAllocator;

const MIN: u32 = GRID / 20;

/// Left half, and the right half split in two rows: a T junction on the middle line.
fn tee() -> (Layout, AreaId, AreaId) {
    let mut layout = Layout::new();
    let left = AreaId::from_saved(0);
    let right = layout
        .split(left, Orientation::Vertical, GRID / 2, MIN)
        .expect("the whole grid splits in halves");
    layout
        .split(right, Orientation::Horizontal, GRID / 2, MIN)
        .expect("a half splits in two rows");
    (layout, left, right)
}

#[test]
fn resizing_a_line_allocates_nothing() {
    let (mut layout, left, right) = tee();
    let (count, landed) = koebi_testkit::allocations(|| {
        let mut landed = 0;
        for step in 0..50 {
            let line = layout.line(left, Side::Right).expect("the middle line");
            let _ = layout.line_limits(&line, MIN);
            landed = layout.move_line(&line, GRID / 2 + step * 10, MIN);
            let _ = layout.line(right, Side::Bottom);
        }
        landed
    });
    assert_eq!(count, 0);
    assert_eq!(landed, GRID / 2 + 490);
    let line = layout.line(left, Side::Right).unwrap();
    assert_eq!((line.position, line.start, line.end), (landed, 0, GRID));
}

#[test]
fn copying_into_a_kept_layout_allocates_nothing() {
    let (mut layout, left, _) = tee();
    let mut kept = layout.clone();
    let (count, ()) = koebi_testkit::allocations(|| {
        for step in 0..50 {
            let line = layout.line(left, Side::Right).expect("the middle line");
            layout.move_line(&line, GRID / 2 + step * 10, MIN);
            kept.clone_from(&layout);
        }
    });
    assert_eq!(count, 0);
    assert_eq!(kept, layout);
}
