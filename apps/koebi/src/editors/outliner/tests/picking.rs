//! The eyedropper over the Outliner (ADR 0032): the row of an object that may stand lights
//! under the pointer and a click on it picks the object for the row that asked, selecting
//! nothing; other rows pick nothing; the operation's cancel gives up.

use super::*;

#[test]
fn a_click_on_an_object_s_row_picks_it_for_the_eyedropper_selecting_nothing() {
    let sample = sample();
    let (sky, tree, front) = (sample.sky, sample.tree, sample.front);
    let mut harness = Harness::new(sample.document);
    let asker = harness.picking.asker(WidgetId::new("row"), sky);
    harness.picking.start(asker, &[tree]);
    harness.frame();
    let (steps, selected) = (harness.steps(), harness.selected());
    // Over the row of an object that may stand, it lights; over another, nothing does.
    harness
        .input
        .pointer_moved(harness.row(Target::Object(sky), 0));
    harness.frame();
    let unlit = harness.scene.rect_count();
    harness
        .input
        .pointer_moved(harness.row(Target::Object(tree), 0));
    harness.frame();
    assert_eq!(harness.scene.rect_count(), unlit + 1);
    // Steady frames of the session allocate nothing.
    harness.frame();
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a frame of the session allocated");
    // A click on a collection's row, or on the sky's, picks nothing and selects nothing.
    harness.click(harness.row(Target::Collection(front), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Object(sky), 0), Modifiers::NONE);
    assert!(harness.picking.is_picking());
    assert_eq!(harness.picking.take(asker), None);
    // On the tree's, it picks the tree.
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    assert!(!harness.picking.is_picking());
    assert_eq!(harness.picking.take(asker), Some(tree));
    assert_eq!((harness.steps(), harness.selected()), (steps, selected));
    // The session over, a click selects as it did.
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    assert_eq!(harness.selected(), [tree]);
    // The operation's cancel, a secondary press among its keys, gives up.
    harness.picking.start(asker, &[tree]);
    harness.frame();
    let at = harness.row(Target::Object(tree), 0);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.trigger(&koebi_ui::OPERATION_CANCEL);
    harness.frame();
    assert!(!harness.picking.is_picking());
    assert_eq!(harness.selected(), [tree]);
    assert_eq!(harness.picking.take(asker), None);
}
