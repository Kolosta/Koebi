use koebi_doc::NodeId;

use super::*;

const STROKE: NodeId = NodeId(7);

fn mark(index: u32) -> MarkRef {
    MarkRef {
        stroke: STROKE,
        index,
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
fn boxes_select_the_marks_inside_alone_or_added_the_objects_staying() {
    let other = MarkRef {
        stroke: NodeId(8),
        index: 0,
    };
    let mut selection = Selection::default();
    selection.select(NodeId(3));
    selection.select_mark(mark(0));
    boxed(&mut selection, &[mark(1), other], false);
    assert_eq!(selection.marks(), [mark(1), other]);
    boxed(&mut selection, &[mark(0), mark(1)], true);
    assert_eq!(selection.marks(), [mark(0), mark(1), other]);
    // An empty box deselects them, unless it adds.
    boxed(&mut selection, &[], true);
    assert_eq!(selection.marks().len(), 3);
    boxed(&mut selection, &[], false);
    assert_eq!(selection.marks(), []);
    assert_eq!(selection.objects(), [NodeId(3)]);
}
