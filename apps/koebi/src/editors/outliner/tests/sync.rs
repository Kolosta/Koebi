//! The sync with a viewport: the bar's button, the wait and what ends it, the press that binds
//! the Outliner, and the rows following the pages the viewport shows.

use super::super::bar;
use super::super::sync::SYNC_CANCEL;
use super::filter::bar_part;
use super::window::{VIEWPORT, Window};
use super::*;
use crate::editors::EditorKind;
use crate::editors::viewport::RESET_VIEW;
use koebi_core::Color;
use koebi_tokens::component;

#[test]
fn the_bar_s_button_waits_for_a_viewport_and_escape_or_a_press_elsewhere_ends_the_wait() {
    let sample = sample();
    let sun = sample.sun;
    let mut harness = Harness::new(sample.document).with_bar();
    let button = bar_part(bar::SYNC_BUTTON);
    harness.click_widget(button);
    assert!(harness.view.waits());
    // Escape ends the wait.
    harness.frame();
    harness.trigger(&SYNC_CANCEL);
    assert!(!harness.view.waits());
    // A press on a row ends it too, and selects nothing.
    harness.click_widget(button);
    harness.frame();
    assert!(harness.view.waits());
    harness.click(harness.row(Target::Object(sun), 0), Modifiers::NONE);
    assert!(!harness.view.waits());
    assert_eq!(harness.selected(), []);
    // A press on the button while it waits ends the wait as well.
    harness.click_widget(button);
    harness.frame();
    harness.click_widget(button);
    assert!(!harness.view.waits());
    // Synced, the button ends the sync.
    harness.view.sync_with(Some(EditorId::from_saved(9)));
    harness.frame();
    harness.click_widget(button);
    assert_eq!(harness.view.synced(), None);
    assert!(!harness.view.waits());
}

#[test]
fn without_a_viewport_in_the_window_the_button_is_off_and_nothing_waits() {
    let mut harness = Harness::new(sample().document).with_bar();
    let button = bar_part(bar::SYNC_BUTTON);
    // A wait begun while a viewport showed ends when none is left.
    harness.click_widget(button);
    assert!(harness.view.waits());
    harness.viewports = false;
    harness.frame();
    assert!(!harness.view.waits());
    // The button then starts nothing.
    harness.click_widget(button);
    harness.frame();
    assert!(!harness.view.waits());
    assert_eq!(harness.view.synced(), None);
}

/// Whether the Outliner `editor` of `window` lists a row of `target`.
fn lists(window: &mut Window, editor: EditorId, target: Target) -> bool {
    let view = window.view(editor);
    view.listing.listed().iter().any(|listed| {
        view.rows
            .at(listed.row)
            .is_some_and(|row| row.target == target)
    })
}

#[test]
fn a_press_on_a_viewport_syncs_the_waiting_outliner_and_its_rows_follow_the_pages_shown() {
    // Whether the viewport's area draws before the Outliners' or after them.
    for viewport_last in [false, true] {
        syncs_and_follows(viewport_last);
    }
}

fn syncs_and_follows(viewport_last: bool) {
    let mut sample = sample();
    let sun = sample.sun;
    let document = &mut sample.document;
    let second = ops::add_page(document).unwrap();
    let star = ops::add_shape(
        document,
        second.stack,
        Shape::Rectangle(Vector::new(10.0, 10.0)),
    )
    .unwrap();
    let mut window = Window::new(sample.document);
    window.viewport_last = viewport_last;
    let [viewport, left, right] = Window::ids();
    window
        .session()
        .select(Owner(1), {
            let mut selection = koebi_doc::Selection::default();
            selection.select(sun);
            selection
        })
        .unwrap();
    let highlight: Color = window.design.get(component::OUTLINER_SYNC_HIGHLIGHT);
    let lit = |window: &Window| {
        let wanted = highlight.premultiplied();
        window
            .scene
            .rect_fills()
            .any(|fill| fill.iter().zip(wanted).all(|(a, b)| (a - b).abs() < 1e-6))
    };
    let elsewhere = window.sync_button(right) + Vec2::new(0.0, 200.0);
    // The bar's button waits; the viewport lights under the pointer, and only there.
    let button = window.sync_button(left);
    window.click_at(button);
    assert!(window.view(left).waits(), "{viewport_last}");
    window.input.pointer_moved(elsewhere);
    window.frame();
    assert!(!lit(&window));
    window.input.pointer_moved(VIEWPORT.center());
    window.frame();
    assert!(lit(&window), "{viewport_last}");
    // A press elsewhere, or a secondary press on the viewport, ends the wait.
    window.click_at(elsewhere);
    assert!(!window.view(left).waits());
    window.click_at(button);
    window.press_at(VIEWPORT.center(), true);
    assert!(!window.view(left).waits());
    assert_eq!(window.view(left).synced(), None);
    // A press on the viewport: the Outliner syncs with it, the canvas selects nothing.
    window.click_at(button);
    window.click_at(VIEWPORT.center());
    assert_eq!(window.view(left).synced(), Some(viewport));
    assert!(!window.view(left).waits());
    assert!(!lit(&window));
    assert_eq!(window.session().document().selection().objects(), [sun]);
    // The viewport framed both pages on its first frame.
    assert!(lists(&mut window, left, Target::Object(star)));
    // Synced, a steady frame of the window allocates nothing, nor asks for another.
    window.frame();
    let (count, ()) = koebi_testkit::allocations(|| window.frame());
    assert_eq!(
        count, 0,
        "a steady frame of a synced Outliner allocates nothing"
    );
    assert_eq!(window.state.redraw_at(), None, "{viewport_last}");
    // The first page at its real size: each frame the camera moves asks for the next, the last
    // one too, and the Outliner then lists the page it shows alone.
    window.input.pointer_moved(VIEWPORT.center());
    window.input.trigger(&RESET_VIEW);
    let mut shown = window.editors.entry(viewport).viewport.shown();
    let mut moves = 0;
    for _ in 0..120 {
        let time = window.input.time() + Duration::from_millis(16);
        window.input.set_time(time);
        window.frame();
        let now = window.editors.entry(viewport).viewport.shown();
        if now == shown {
            if moves > 0 {
                break;
            }
            continue;
        }
        assert!(window.state.redraw_at().is_some(), "{viewport_last}");
        (shown, moves) = (now, moves + 1);
    }
    assert!(moves > 1, "the camera moves over frames: {moves}");
    assert!(
        !lists(&mut window, left, Target::Object(star)),
        "{viewport_last}"
    );
    assert!(lists(&mut window, left, Target::Object(sun)));
    // The second page brought back in sight, then moved away: its rows follow, in the synced
    // Outliner and not in the other.
    window
        .session()
        .run("Move Page", |document| {
            ops::move_page(document, second.page, Vector::new(1.0e6, 0.0))
        })
        .unwrap();
    window.frame();
    assert!(!lists(&mut window, left, Target::Object(star)));
    assert!(!lists(&mut window, left, Target::Page(second.page)));
    assert!(lists(&mut window, left, Target::Object(sun)));
    assert!(lists(&mut window, right, Target::Object(star)));
    // The viewport showing something else ends the sync: every row again.
    window.editors.set(viewport, EditorKind::Info);
    window.frame();
    assert_eq!(window.view(left).synced(), None);
    assert!(lists(&mut window, left, Target::Object(star)));
}
