//! Edit mode's selection keys over a viewport: A, Alt+A, Ctrl+I, Ctrl and the keypad's plus and
//! minus, Ctrl+L; H, Shift+H and Alt+H, a hidden point no longer picked.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers};
use koebi_doc::NodeId;
use koebi_doc::session::Part;
use koebi_geom::Point;

use super::edit_mode::{POINTS, anchors, at, click_on, edited, element, tab};
use super::{Harness, PRIMARY};

/// `key` with `modifiers` held, the pointer over the canvas: the operation it triggers runs,
/// as the window runs it; then a frame.
pub(super) fn chord(harness: &mut Harness, modifiers: Modifiers, key: Key) {
    harness.move_to(at(harness, Point::new(150.0, 160.0)));
    harness.frame();
    harness.hold(modifiers);
    harness.press(key);
    harness.operate();
    harness.hold(Modifiers::NONE);
    harness.frame();
}

/// The selected points of `object`, by anchor.
fn points(harness: &Harness, object: NodeId) -> Vec<u32> {
    let elements = harness.session.selection().elements_of(object);
    let points = elements
        .iter()
        .filter(|element| element.part == Part::Point);
    points.map(|element| element.anchor).collect()
}

#[test]
fn the_selection_keys_choose_the_points_of_the_paths_edited() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    let first = at(&harness, POINTS[0]);
    chord(&mut harness, Modifiers::NONE, Key::A);
    assert_eq!(points(&harness, curve), [0, 1, 2]);
    chord(&mut harness, Modifiers::LEFT_ALT, Key::A);
    assert_eq!(points(&harness, curve), [0_u32; 0]);
    click_on(&mut harness, POINTS[0]);
    chord(&mut harness, PRIMARY, Key::KeypadPlus);
    assert_eq!(points(&harness, curve), [0, 1]);
    chord(&mut harness, PRIMARY, Key::KeypadMinus);
    assert_eq!(points(&harness, curve), [0]);
    chord(&mut harness, PRIMARY, Key::L);
    assert_eq!(points(&harness, curve), [0, 1, 2]);
    chord(&mut harness, PRIMARY, Key::I);
    assert_eq!(points(&harness, curve), [0_u32; 0]);
    // Ctrl and the keypad's plus and minus chose points: the view did not zoom.
    assert_eq!(at(&harness, POINTS[0]), first);
}

#[test]
fn h_hides_the_selected_points_and_alt_h_shows_them_again_selected() {
    let (mut harness, [curve, ..]) = edited(Vec2::new(800.0, 600.0));
    tab(&mut harness);
    click_on(&mut harness, POINTS[1]);
    chord(&mut harness, Modifiers::NONE, Key::H);
    assert!(anchors(&harness, curve)[1].hidden);
    assert_eq!(points(&harness, curve), [0_u32; 0]);
    // Hidden, the point is not picked: a click there selects nothing.
    click_on(&mut harness, POINTS[1]);
    assert_eq!(harness.session.selection().elements_of(curve), []);
    // Shift+H hides every other point.
    click_on(&mut harness, POINTS[0]);
    chord(&mut harness, Modifiers::LEFT_SHIFT, Key::H);
    assert!(anchors(&harness, curve)[2].hidden);
    assert!(!anchors(&harness, curve)[0].hidden);
    chord(&mut harness, Modifiers::LEFT_ALT, Key::H);
    assert!(anchors(&harness, curve).iter().all(|anchor| !anchor.hidden));
    assert_eq!(points(&harness, curve), [0, 1, 2]);
    assert_eq!(
        harness.session.selection().active_element(),
        Some(element(curve, 0, Part::Point))
    );
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Reveal Hidden")
    );
}
