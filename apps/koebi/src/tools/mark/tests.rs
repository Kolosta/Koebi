use koebi_geom::{Point, Vector};

use super::*;

const STROKE: NodeId = NodeId(7);

fn mark(index: u32) -> MarkRef {
    MarkRef {
        stroke: STROKE,
        index,
    }
}

fn aim() -> Aim {
    Aim {
        object: NodeId(3),
        stroke: STROKE,
        contour: 0,
        at: 0.5,
        point: Point::new(50.0, 0.0),
        tangent: Vector::new(1.0, 0.0),
    }
}

#[test]
fn clicks_select_a_mark_alone_or_toggle_it_and_nothing_deselects_them_the_objects_staying() {
    let mut selection = Selection::default();
    selection.select(NodeId(3));
    picked(&mut selection, Some(mark(0)), false);
    assert_eq!(selection.marks(), [mark(0)]);
    // Shift adds a mark, then takes it away.
    picked(&mut selection, Some(mark(2)), true);
    assert_eq!(selection.marks(), [mark(0), mark(2)]);
    picked(&mut selection, Some(mark(0)), true);
    assert_eq!(selection.marks(), [mark(2)]);
    // A plain click selects one alone.
    picked(&mut selection, Some(mark(1)), true);
    picked(&mut selection, Some(mark(0)), false);
    assert_eq!(selection.marks(), [mark(0)]);
    // Shift over nothing changes nothing; a plain click there deselects every mark.
    picked(&mut selection, None, true);
    assert_eq!(selection.marks(), [mark(0)]);
    picked(&mut selection, None, false);
    assert_eq!(selection.marks(), []);
    assert_eq!(selection.objects(), [NodeId(3)]);
}

#[test]
fn a_placed_mark_goes_last_on_its_stroke_selected_alone_or_added() {
    let mut marks = vec![NewMark::tick(0, 0.1)];
    let mut selection = Selection::default();
    selection.select_mark(mark(0));
    let new = NewMark::default().mark(0, 0.5);
    placed(&mut marks, &mut selection, &aim(), new.clone(), false);
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[1], new);
    assert_eq!(selection.marks(), [mark(1)]);
    placed(&mut marks, &mut selection, &aim(), new, true);
    assert_eq!(selection.marks(), [mark(1), mark(2)]);
}

#[test]
fn ctrl_cycles_a_marks_phase_and_alt_deletes_it_the_selection_following() {
    let mut marks = vec![
        NewMark::tick(0, 0.1),
        NewMark::default().mark(0, 0.5),
        NewMark::tick(0, 0.9),
    ];
    assert_eq!(marks[1].phase, MarkPhase::Neutral);
    cycled(&mut marks, mark(1));
    assert_eq!(marks[1].phase, MarkPhase::Dash);
    cycled(&mut marks, mark(1));
    assert_eq!(marks[1].phase, MarkPhase::Gap);
    cycled(&mut marks, mark(1));
    assert_eq!(marks[1].phase, MarkPhase::Neutral);
    // A mark beyond the stroke's changes nothing.
    let before = marks.clone();
    cycled(&mut marks, mark(9));
    assert_eq!(marks, before);
    // Deleting the middle mark: the one after moves down a place, still selected; the one
    // deleted is deselected; another stroke's marks stay as they are.
    let other = MarkRef {
        stroke: NodeId(8),
        index: 2,
    };
    let mut selection = Selection::default();
    for selected in [mark(1), mark(2), other] {
        selection.select_mark(selected);
    }
    deleted(&mut marks, &mut selection, mark(1));
    assert_eq!(marks.len(), 2);
    assert!((marks[1].at - 0.9).abs() < f64::EPSILON);
    assert_eq!(selection.marks(), [mark(1), other]);
    deleted(&mut marks, &mut selection, mark(5));
    assert_eq!(marks.len(), 2);
}
