//! The Viewport's sidebar (#311): N opens it over the canvas's right side and closes it from
//! over it; the canvas leaves the pointer and two fingers over it alone; the Item tab edits the
//! active object, a typed value as one undo step, a drag as one gesture that what every viewport
//! draws follows live and Escape puts back; its fields wait while the pen draws; a drag lost or
//! ended elsewhere; a padlock locking its group against the fields and G, as one undo step; no
//! label cut in any language; golden images of its stages.

use koebi_core::input::{Key, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::NodeId;
use koebi_doc::transforms::{self, Locks};
use koebi_geom::Vector;
use koebi_text::Fonts;
use koebi_ui::{Input, PropertyGroup, SidebarStage, Ui, UiState};

use super::edit_mode::{POINTS, click_on};
use super::edit_pen::{enter, path, pen};
use super::{Harness, Offscreen, assert_golden, click_at, local_of, with_a_selected_rectangle};
use crate::tools;

/// Frames until the sidebar's animation ends.
pub(super) fn rest(harness: &mut Harness) {
    harness.frame();
    let later = harness.input.time() + std::time::Duration::from_secs(1);
    harness.input.set_time(later);
    harness.frame();
}

/// N with the pointer over the canvas's left part, then frames until the sidebar rests.
pub(super) fn toggle(harness: &mut Harness) {
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    harness.frame();
    harness.press(Key::N);
    rest(harness);
}

/// The Item tab's fields as the open sidebar lays them out: location x and y, rotation, scale
/// x and y, dimensions x and y.
fn fields(harness: &Harness) -> [Rect; 7] {
    laid_out(harness, false).0
}

/// The same while a link drives the location: its source's row below it.
fn driven_fields(harness: &Harness) -> [Rect; 7] {
    laid_out(harness, true).0
}

/// The Item tab's padlocks as the open sidebar lays them out: location, rotation, scale.
fn padlocks(harness: &Harness) -> [Rect; 3] {
    laid_out(harness, false).1
}

/// The Item tab's fields and padlocks as the open sidebar lays them out, a row below the
/// location naming its source when `is_location_driven`.
fn laid_out(harness: &Harness, is_location_driven: bool) -> ([Rect; 7], [Rect; 3]) {
    laid_out_in(harness, false, is_location_driven)
}

/// The Item tab's fields while a link gives the object's space: its row above them.
fn spaced_fields(harness: &Harness) -> [Rect; 7] {
    laid_out_in(harness, true, false).0
}

/// [`laid_out`], the row of the object's space above the fields when `has_space`.
fn laid_out_in(
    harness: &Harness,
    has_space: bool,
    is_location_driven: bool,
) -> ([Rect; 7], [Rect; 3]) {
    let panel = harness.view.sidebar.covered().panel;
    let style = harness.styles.sidebar;
    let content = Rect::from_min_max(
        panel.min + Vec2::splat(style.padding),
        Vec2::new(
            panel.max.x - style.tab_width - style.padding,
            panel.max.y - style.padding,
        ),
    );
    let (mut scene, mut state, input) = (koebi_render::Scene::new(), UiState::new(), Input::new());
    state.set_fonts(Fonts::with_embedded());
    let mut ui = Ui::new(&mut scene, &harness.styles, &input, &mut state);
    let mut group = PropertyGroup::new(&ui, content).decorated();
    if has_space {
        group.spanning_row();
    }
    let [x, y] = group.vector(&mut ui, "Location", ["X", "Y"]);
    if is_location_driven {
        group.spanning_row();
    }
    let rotation = group.row(&mut ui, "Rotation");
    let [width, height] = group.vector(&mut ui, "Scale", ["X", "Y"]);
    let [across, down] = group.vector(&mut ui, "Dimensions", ["X", "Y"]);
    let padlocks = [x.union(&y), rotation, width.union(&height)].map(|rows| group.decorator(rows));
    ([x, y, rotation, width, height, across, down], padlocks)
}

/// A viewport over a rectangle at (100, 80), selected, the sidebar open on its Item tab.
fn item_tab() -> (Harness, NodeId) {
    let (mut harness, rectangle) = with_a_selected_rectangle();
    toggle(&mut harness);
    assert_eq!(harness.view.sidebar.stage(), SidebarStage::Open);
    (harness, rectangle)
}

/// Gives `object`'s Parent input a Transform node, its space, as a link from the Node Graph.
fn in_space(harness: &mut Harness, object: NodeId) {
    use koebi_doc::SocketRef;
    use koebi_doc::kinds::{path_object, transform};

    let document = harness.session.document_mut().expect("no gesture runs");
    let space = document.add_node(transform::KIND).expect("a transform");
    let from = SocketRef::new(space, transform::TRANSFORM.index());
    let to = SocketRef::new(object, path_object::PARENT.index());
    document.link(from, to).expect("a link");
    harness.frame();
    harness.frame();
}

/// Clicks the field `index`, types `text` and confirms it with Enter.
fn type_in(harness: &mut Harness, index: usize, text: &str) {
    let field = fields(harness)[index];
    type_at(harness, field, text);
}

/// Clicks the field laid out at `field`, types `text` and confirms it with Enter.
fn type_at(harness: &mut Harness, field: Rect, text: &str) {
    click_at(harness, field.center(), MouseButton::Left);
    harness.input.typed(text);
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
}

#[test]
fn n_opens_the_sidebar_over_the_canvas_and_closes_it_from_over_it() {
    let mut harness = Harness::new();
    let style = harness.styles.sidebar;
    let area = harness.area();
    // Closed, only its handle shows at the canvas's right side.
    let covered = harness.view.sidebar.covered();
    assert_eq!(covered.panel.width(), 0.0);
    let handle = covered.handle.expect("the handle of a closed sidebar");
    assert_eq!(handle.max.x, area.max.x);
    toggle(&mut harness);
    let covered = harness.view.sidebar.covered();
    assert_eq!(covered.panel.max.x, area.max.x);
    assert_eq!(covered.panel.width(), style.tab_width + style.width);
    assert_eq!(covered.shown, Some("item"));
    // Over the panel, N is still the viewport's: it closes the sidebar.
    harness.move_to(covered.panel.center());
    harness.frame();
    harness.press(Key::N);
    rest(&mut harness);
    assert_eq!(harness.view.sidebar.stage(), SidebarStage::Closed);
    assert_eq!(harness.view.sidebar.covered().panel.width(), 0.0);
    // A click on the handle opens it again.
    click_at(&mut harness, handle.center(), MouseButton::Left);
    rest(&mut harness);
    assert_eq!(harness.view.sidebar.stage(), SidebarStage::Open);
}

#[test]
fn the_canvas_leaves_the_pointer_over_the_sidebar_alone() {
    let (mut harness, rectangle) = item_tab();
    let panel = harness.view.sidebar.covered().panel;
    // Below the fields, on the panel's background.
    let over = Vec2::new(panel.center().x, panel.max.y - 20.0);
    harness.move_to(over);
    harness.frame();
    let zoom = harness.view.camera.zoom;
    harness.wheel(Vec2::new(0.0, 3.0));
    harness.frame();
    assert_eq!(
        harness.view.camera.zoom, zoom,
        "the wheel does not zoom there"
    );
    click_at(&mut harness, over, MouseButton::Left);
    assert_eq!(harness.session.selection().objects(), [rectangle]);
    harness.press(Key::G);
    harness.frame();
    assert!(harness.view.modal.is_none(), "G does not grab there");
    // Beside it, the canvas has the pointer again.
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    harness.frame();
    harness.wheel(Vec2::new(0.0, 3.0));
    harness.frame();
    assert_ne!(harness.view.camera.zoom, zoom);
}

#[test]
fn two_fingers_over_the_sidebar_leave_the_canvas_alone() {
    let (mut harness, _) = item_tab();
    let panel = harness.view.sidebar.covered().panel;
    let middle = Vec2::new(panel.center().x, panel.max.y - 60.0);
    let (a, b) = (middle - Vec2::new(30.0, 0.0), middle + Vec2::new(30.0, 0.0));
    harness.input.touched(1, a);
    harness.input.touched(2, b);
    harness.frame();
    let camera = harness.view.camera;
    harness.input.finger_moved(1, a + Vec2::new(-30.0, 20.0));
    harness.input.finger_moved(2, b + Vec2::new(30.0, 20.0));
    harness.frame();
    assert_eq!(harness.view.camera, camera);
    harness.input.lifted(1);
    harness.input.lifted(2);
    harness.frame();
}

#[test]
fn a_typed_value_is_one_undo_step() {
    let (mut harness, rectangle) = item_tab();
    let steps = harness.session.document().undo_labels().count();
    type_in(&mut harness, 0, "120");
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(120.0, 80.0)
    );
    type_in(&mut harness, 2, "30");
    let turned = local_of(&harness, rectangle).rotation;
    assert!((turned - 30_f64.to_radians()).abs() < 1e-12, "{turned}");
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    assert_eq!(labels.len(), steps + 2);
    assert_eq!(labels[steps..], ["Move", "Rotate"]);
    harness.session.undo().unwrap();
    harness.session.undo().unwrap();
    let local = local_of(&harness, rectangle);
    assert_eq!(local.location, Vector::new(100.0, 80.0));
    assert_eq!(local.rotation, 0.0);
}

/// Regression (#379): a location a link drives shows the link's value and is left as it is.
#[test]
fn a_driven_location_shows_the_link_s_value_and_is_not_edited() {
    let (mut harness, rectangle) = item_tab();
    let driven = Vector::new(40.0, 30.0);
    let location = koebi_doc::kinds::path_object::LOCATION.index();
    let own = |harness: &Harness| {
        let node = harness.session.document().graph().node(rectangle).unwrap();
        node.input(location).cloned()
    };
    let before = own(&harness);
    harness
        .session
        .run("Drive", |document| {
            let value = document.add_node(koebi_doc::kinds::vector::KIND)?;
            document.apply(koebi_doc::Edit::SetInput {
                node: value,
                index: koebi_doc::kinds::vector::VALUE.index(),
                value: koebi_doc::Value::Vector(driven),
            })?;
            document.link(
                koebi_doc::SocketRef::new(value, 0),
                koebi_doc::SocketRef::new(rectangle, location),
            )?;
            Ok::<_, koebi_doc::ops::OpError>(())
        })
        .unwrap();
    harness.frame();
    assert_eq!(local_of(&harness, rectangle).location, driven);
    let steps = harness.session.document().undo_labels().count();
    type_in(&mut harness, 0, "120");
    assert_eq!(local_of(&harness, rectangle).location, driven);
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    // The rotation is its own still, below the location's source; setting it keeps the
    // location's own value.
    let rotation = driven_fields(&harness)[2];
    type_at(&mut harness, rotation, "30");
    let turned = local_of(&harness, rectangle).rotation;
    assert!((turned - 30_f64.to_radians()).abs() < 1e-12, "{turned}");
    assert_eq!(own(&harness), before);
}

#[test]
fn a_padlock_locks_its_group_against_fields_and_transforms_as_one_step() {
    let (mut harness, rectangle) = item_tab();
    let steps = harness.session.document().undo_labels().count();
    let locks =
        |harness: &Harness| transforms::locks(harness.session.document().graph(), rectangle);
    let padlock = padlocks(&harness)[0].center();
    click_at(&mut harness, padlock, MouseButton::Left);
    harness.frame();
    let location = Locks {
        location: true,
        ..Locks::default()
    };
    assert_eq!(locks(&harness), location);
    // Its fields turn read-only; the other groups' stay.
    type_in(&mut harness, 0, "120");
    type_in(&mut harness, 2, "30");
    let local = local_of(&harness, rectangle);
    assert_eq!(local.location, Vector::new(100.0, 80.0));
    assert!((local.rotation - 30_f64.to_radians()).abs() < 1e-12);
    // G leaves the location as it is.
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    harness.input.typed("5");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(100.0, 80.0)
    );
    // A move that moved nothing made no step: no redo panel offers to adjust it, which would
    // undo the step before it.
    assert!(harness.view.redo.last().is_none());
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    assert_eq!(labels[steps..], ["Lock Location", "Rotate"]);
    // Unlocked in one step too: the history names both.
    let padlock = padlocks(&harness)[0].center();
    click_at(&mut harness, padlock, MouseButton::Left);
    harness.frame();
    assert_eq!(locks(&harness), Locks::default());
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    assert_eq!(labels[steps], "Lock Location");
    assert_eq!(labels.last(), Some(&"Unlock Location"));
    // The scale's padlock locks the scale alone.
    let padlock = padlocks(&harness)[2].center();
    click_at(&mut harness, padlock, MouseButton::Left);
    harness.frame();
    let scale = Locks {
        scale: true,
        ..Locks::default()
    };
    assert_eq!(locks(&harness), scale);
}

#[test]
fn the_click_that_ends_a_transform_over_the_sidebar_does_nothing_else() {
    let (mut harness, rectangle) = item_tab();
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    harness.frame();
    harness.press(Key::G);
    harness.frame();
    // Over the location's padlock, a click confirms the move, and only that.
    let padlock = padlocks(&harness)[0].center();
    click_at(&mut harness, padlock, MouseButton::Left);
    assert!(harness.view.modal.is_none());
    assert_eq!(
        transforms::locks(harness.session.document().graph(), rectangle),
        Locks::default()
    );
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Move")
    );
}

#[test]
fn a_drag_of_a_field_is_one_gesture_that_escape_puts_back() {
    let (mut harness, rectangle) = item_tab();
    let steps = harness.session.document().undo_labels().count();
    let field = fields(&harness)[3];
    // What every viewport draws: the programs of the session's pages.
    let drawn = |harness: &mut Harness| {
        let programs = harness.evaluator.programs(harness.session.document());
        super::drawn_bounds(&programs[0], rectangle).width()
    };
    let before = drawn(&mut harness);
    let drag = |harness: &mut Harness| {
        harness.move_to(field.center());
        harness.frame();
        harness.button(MouseButton::Left, true);
        harness.frame();
        for step in 1..=6 {
            harness.move_to(field.center() + Vec2::new(10.0 * step as f32, 0.0));
            harness.frame();
        }
    };
    drag(&mut harness);
    // The document follows the drag, every viewport with it; the gesture holds the session.
    let dragged = local_of(&harness, rectangle).scale.x;
    assert!(dragged > 1.0, "{dragged}");
    let during = drawn(&mut harness);
    assert!(during > before + 1.0, "drawn {before} wide, then {during}");
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    assert!(harness.session.run("Other", |_| Ok::<_, ()>(())).is_err());
    harness.button(MouseButton::Left, false);
    harness.frame();
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    assert_eq!(labels[steps..], ["Scale"]);
    assert_eq!(local_of(&harness, rectangle).scale.x, dragged);
    harness.session.undo().unwrap();
    assert_eq!(local_of(&harness, rectangle).scale, Vector::new(1.0, 1.0));
    // Escape during a drag puts everything back exactly, without a step.
    drag(&mut harness);
    assert!(local_of(&harness, rectangle).scale.x > 1.0);
    harness.press(Key::Escape);
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(local_of(&harness, rectangle).scale, Vector::new(1.0, 1.0));
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    assert!(harness.session.run("Other", |_| Ok::<_, ()>(())).is_ok());
}

#[test]
fn a_field_waits_while_the_pen_draws_in_the_same_viewport() {
    let (mut harness, curve) = pen("bezier");
    let steps = harness.session.document().undo_labels().count();
    click_on(&mut harness, POINTS[2]);
    click_on(&mut harness, koebi_geom::Point::new(220.0, 140.0));
    let location = local_of(&harness, curve).location;
    toggle(&mut harness);
    // A drag of a field leaves the curve being drawn alone, and changes nothing.
    let field = fields(&harness)[0];
    harness.move_to(field.center());
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.move_to(field.center() + Vec2::new(40.0, 0.0));
    harness.frame();
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(local_of(&harness, curve).location, location);
    assert_eq!(harness.session.document().undo_labels().count(), steps);
    assert!(matches!(harness.view.tools.drag, Some(tools::Drag::Pen(_))));
    // The curve goes on, and ends as one step of its own.
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    harness.frame();
    enter(&mut harness);
    assert_eq!(path(&harness, curve).subpaths[0].anchors.len(), 4);
    let labels: Vec<_> = harness.session.document().undo_labels().collect();
    assert_eq!(labels[steps..], ["Draw Bézier curve"]);
}

#[test]
fn a_drag_ends_kept_when_its_tab_no_longer_shows() {
    let (mut harness, rectangle) = item_tab();
    let field = fields(&harness)[0];
    harness.move_to(field.center());
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.move_to(field.center() + Vec2::new(40.0, 0.0));
    harness.frame();
    let moved = local_of(&harness, rectangle).location;
    assert_ne!(moved, Vector::new(100.0, 80.0));
    harness.view.sidebar.toggle();
    rest(&mut harness);
    harness.button(MouseButton::Left, false);
    harness.frame();
    assert_eq!(local_of(&harness, rectangle).location, moved);
    assert_eq!(
        harness.session.document().undo_labels().last(),
        Some("Move")
    );
    assert!(harness.session.run("Other", |_| Ok::<_, ()>(())).is_ok());
}

/// A frame of the window without the viewport: its editor shows something else.
fn frame_without(harness: &mut Harness) {
    let mut scene = koebi_render::Scene::new();
    drop(Ui::new(
        &mut scene,
        &harness.styles,
        &harness.input,
        &mut harness.state,
    ));
    harness.input.end_frame();
}

/// Presses on the field `index` and drags it 40 px to the right, still held.
fn drag_field(harness: &mut Harness, index: usize) {
    let field = fields(harness)[index];
    harness.move_to(field.center());
    harness.frame();
    harness.button(MouseButton::Left, true);
    harness.frame();
    harness.move_to(field.center() + Vec2::new(40.0, 0.0));
    harness.frame();
}

#[test]
fn a_drag_the_field_loses_ends_kept_and_one_ended_elsewhere_is_forgotten() {
    let (mut harness, rectangle) = item_tab();
    let steps = harness.session.document().undo_labels().count();
    drag_field(&mut harness, 0);
    let moved = local_of(&harness, rectangle).location;
    assert_ne!(moved, Vector::new(100.0, 80.0));
    // The viewport not drawn for a frame: the field loses its drag, which ends kept.
    frame_without(&mut harness);
    harness.frame();
    assert_eq!(harness.session.owner(), None);
    assert_eq!(local_of(&harness, rectangle).location, moved);
    assert_eq!(harness.session.document().undo_labels().count(), steps + 1);
    harness.button(MouseButton::Left, false);
    harness.frame();
    // The editor turned into another kind during a drag: its gestures end, put back.
    drag_field(&mut harness, 1);
    assert_ne!(local_of(&harness, rectangle).location, moved);
    for owner in super::super::owners(koebi_workspace::EditorId::from_saved(1)) {
        harness.session.cancel(owner);
    }
    frame_without(&mut harness);
    harness.button(MouseButton::Left, false);
    frame_without(&mut harness);
    assert_eq!(local_of(&harness, rectangle).location, moved);
    // Back, the field starts nothing of its own, and the pen's gesture is not its.
    let owner = tools::owner(koebi_workspace::EditorId::from_saved(1));
    harness.session.begin(owner, "Draw").unwrap();
    harness.frame();
    harness.frame();
    assert_eq!(harness.session.owner(), Some(owner));
    harness.session.cancel(owner);
    assert_eq!(harness.session.document().undo_labels().count(), steps + 1);
}

#[test]
fn the_item_tab_names_the_space_a_link_gives_above_the_placement() {
    let (mut harness, rectangle) = item_tab();
    in_space(&mut harness, rectangle);
    // The location's fields lie a row lower: the first moves the rectangle along X.
    let location = spaced_fields(&harness)[0];
    type_at(&mut harness, location, "120");
    assert_eq!(
        local_of(&harness, rectangle).location,
        Vector::new(120.0, 80.0)
    );
}

#[test]
fn the_item_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (mut harness, rectangle) = item_tab();
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
            // In the space of a Transform node, which a row above its placement names.
            in_space(&mut harness, rectangle);
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
            // Without an active object, its sentence wraps.
            harness
                .session
                .select(
                    tools::owner(koebi_workspace::EditorId::from_saved(1)),
                    koebi_doc::Selection::default(),
                )
                .unwrap();
            harness.frame();
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn sidebar_stages_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("sidebar_stages_golden") else {
        return;
    };
    let mut offscreen = Offscreen::new(&gpu);
    let (mut harness, rectangle) = with_a_selected_rectangle();
    harness.rect = Rect::from_origin_size(Vec2::ZERO, Vec2::new(640.0, 360.0));
    let mut evaluator = koebi_doc::eval::Evaluator::new();
    offscreen.pages = evaluator.programs(harness.session.document()).to_vec();
    harness.view.framed = false;
    rest(&mut harness);
    assert_golden(&offscreen.settled(&mut harness), "viewport_sidebar_closed");
    toggle(&mut harness);
    // The rotation locked: its padlock closed, its row dimmed.
    let padlock = padlocks(&harness)[1].center();
    click_at(&mut harness, padlock, MouseButton::Left);
    let locked = transforms::locks(harness.session.document().graph(), rectangle);
    assert!(locked.rotation && !locked.location && !locked.scale);
    let left = harness.area().min + Vec2::splat(120.0);
    harness.move_to(left);
    assert_golden(&offscreen.settled(&mut harness), "viewport_sidebar_item");
    let tab = harness.view.sidebar.covered().panel.max.x - harness.styles.sidebar.tab_width * 0.5;
    let first = harness.area().min.y + harness.styles.sidebar.padding + 12.0;
    click_at(&mut harness, Vec2::new(tab, first), MouseButton::Left);
    rest(&mut harness);
    assert_eq!(harness.view.sidebar.stage(), SidebarStage::Tabs);
    assert_golden(&offscreen.settled(&mut harness), "viewport_sidebar_tabs");
    gpu.assert_no_validation_errors();
}

#[test]
fn the_controls_keep_their_look_during_another_gesture() {
    let (mut harness, ..) = item_tab();
    rest(&mut harness);
    let at_rest = format!("{:?}", harness.frame());
    let other = koebi_doc::session::Owner(99);
    harness.session.begin(other, "Hold").expect("none runs");
    rest(&mut harness);
    assert!(
        format!("{:?}", harness.frame()) == at_rest,
        "another gesture changes how the controls look"
    );
}
