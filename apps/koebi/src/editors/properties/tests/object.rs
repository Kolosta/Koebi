//! The Object tab's header, Transform and Compositing panels: renaming, the kind shown, the
//! placement's fields, Apply Scale, the eye, the opacity, the blend mode and a group's clip,
//! a driven opacity, steady frames, labels in every language and the panels' images.

use super::super::Tab;
use super::*;

#[test]
fn nothing_active_says_so() {
    let (mut document, _) = document(0);
    document.select(Selection::default(), "Select");
    let mut harness = Harness::new(document);
    harness.frame();
    assert!(harness.scene.glyph_count() > 0);
    assert!(harness.state.widget_rect(ID.with(ids::NAME)).is_none());
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame with nothing active allocates nothing"
    );
}

#[test]
fn the_name_is_edited_in_place_in_one_step() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.type_in(ID.with(ids::NAME), "Tile");
    let name = |harness: &Harness| {
        harness
            .document()
            .graph()
            .node(square)
            .unwrap()
            .name
            .clone()
    };
    assert_eq!(name(&harness), "Tile");
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Rename"));
    // A name of spaces alone changes nothing.
    harness.type_in(ID.with(ids::NAME), "   ");
    assert_eq!(name(&harness), "Tile");
    assert_eq!(harness.steps(), steps + 1);
    // Renamed elsewhere, the field shows the new name.
    harness
        .session
        .run("Rename", |document| ops::rename(document, square, "Slab"))
        .unwrap();
    harness.frame();
    assert_eq!(harness.view.name.text, "Slab");
}

#[test]
fn the_header_follows_the_active_object_even_through_an_edit() {
    let (document, [square, group]) = document(0);
    let mut harness = Harness::new(document);
    // Another window makes the group active: the header shows its name.
    harness.activate(group);
    assert_eq!(harness.view.name.text, harness.name(group));
    // The square becomes active again while the group's name is edited: the field shows the
    // square's name, and confirming it renames nothing.
    harness.click(ID.with(ids::NAME));
    harness.input.typed("Star");
    harness.frame();
    harness.activate(square);
    assert_eq!(harness.view.name.text, "Square");
    let steps = harness.steps();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    assert_eq!(harness.name(square), "Square");
    assert_ne!(harness.name(group), "Star");
    assert_eq!(harness.steps(), steps);
    // Nothing active while its name is edited, then the group: the field shows the group's.
    harness.click(ID.with(ids::NAME));
    harness.input.typed("Star");
    harness.frame();
    harness
        .session
        .select(Owner(99), Selection::default())
        .expect("no gesture runs");
    harness.frame();
    harness.activate(group);
    assert_eq!(harness.view.name.text, harness.name(group));
}

#[test]
fn the_header_shows_the_object_s_kind_as_the_outliner_does() {
    let (document, [square, group]) = document(0);
    let harness = Harness::new(document);
    let kind = |object| kind_of(&harness.session, object);
    assert_eq!(kind(square), (koebi_icons::shapes::RECTANGLE, "Rectangle"));
    assert_eq!(kind(group), (koebi_icons::objects::SHAPE_CATEGORY, "Group"));
}

#[test]
fn the_transform_fields_edit_the_placement_in_millimetres() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.type_in(field(0), "25");
    assert!((harness.local(square).location.x - 25.0).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Move"));
    harness.type_in(field(2), "90");
    assert!((harness.local(square).rotation - 90_f64.to_radians()).abs() < 1e-9);
    assert_eq!(harness.last_step(), Some("Rotate"));
    assert_eq!(harness.steps(), steps + 2);
    // A drag is one gesture of the editor, kept as one step.
    let at = harness.rect_of(field(1)).center();
    harness.input.pointer_moved(at);
    harness.frame();
    harness.input.primary_button(true, at);
    harness.frame();
    for step in 1..=5 {
        // As the window feeds it: the position, and the motion a locked pointer reports alone.
        harness.input.pointer_moved_by(Vec2::new(12.0, 0.0));
        harness
            .input
            .pointer_moved(at + Vec2::new(12.0 * step as f32, 0.0));
        harness.frame();
    }
    harness
        .input
        .primary_button(false, at + Vec2::new(60.0, 0.0));
    harness.frame();
    assert!(harness.local(square).location.y > 30.0);
    assert_eq!(harness.steps(), steps + 3);
    assert_eq!(harness.session.owner(), None);
}

#[test]
fn apply_scale_runs_the_operation_of_the_apply_menu() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let stretched = Transform {
        scale: Vector::new(2.0, 3.0),
        ..harness.local(square)
    };
    harness
        .session
        .run("Scale", |document| {
            ops::set_transform(document, square, stretched)
        })
        .unwrap();
    harness.frame();
    harness.click(ID.with(ids::TRANSFORM).with(APPLY));
    let scale = harness.local(square).scale;
    assert!((scale - Vector::new(1.0, 1.0)).length() < 1e-9, "{scale:?}");
    assert_eq!(harness.last_step(), Some("Apply Scale"));
}

#[test]
fn the_compositing_panel_edits_in_one_step_each() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    harness.click(compositing(compositing_ids::VISIBLE));
    assert_eq!(
        ops::visibility(harness.document(), square).map(|v| v.visible),
        Some(false)
    );
    assert_eq!(harness.last_step(), Some("Hide"));
    harness.type_in(compositing(compositing_ids::OPACITY), "0.5");
    assert_eq!(
        ops::opacity(harness.document(), square).map(|o| o.value),
        Some(0.5)
    );
    assert_eq!(harness.last_step(), Some("Opacity"));
    harness.choose(compositing(compositing_ids::BLEND), 1);
    let blend = ops::entry_of(harness.document(), square).map(|entry| entry.blend);
    assert_eq!(blend, Some(BlendMode::Multiply));
    assert_eq!(harness.last_step(), Some("Blend Mode"));
    assert_eq!(harness.steps(), steps + 3);
    // A path object clips no first child.
    assert!(
        harness
            .state
            .widget_rect(compositing(compositing_ids::CLIP))
            .is_none()
    );
}

#[test]
fn a_group_clips_to_its_first_child_in_one_step() {
    let (document, [_, group]) = document(1);
    let mut harness = Harness::new(document);
    harness.click(compositing(compositing_ids::CLIP));
    assert!(ops::clips_to_first(harness.document(), group));
    assert_eq!(harness.last_step(), Some("Clip to First Child"));
}

#[test]
fn an_opacity_a_link_drives_is_not_edited() {
    let (mut document, [square, _]) = document(0);
    let value = document.add_node(koebi_doc::kinds::float::KIND).unwrap();
    document
        .link(
            SocketRef::new(value, 0),
            SocketRef::new(square, koebi_doc::kinds::path_object::OPACITY.index()),
        )
        .unwrap();
    let mut harness = Harness::new(document);
    let steps = harness.steps();
    // A field of its own value edits its text on a click; the driven one does not.
    harness.click(field(0));
    harness.frame();
    assert!(harness.state.is_editing_text());
    harness.input.trigger(&TEXT_CANCEL);
    harness.frame();
    harness.click(compositing(compositing_ids::OPACITY));
    harness.frame();
    assert!(
        !harness.state.is_editing_text(),
        "a driven field edits nothing"
    );
    harness.type_in(compositing(compositing_ids::OPACITY), "0.5");
    // It shows the link's value; its own stays.
    let own = harness.document().graph().node(square).unwrap();
    let own = own.input(koebi_doc::kinds::path_object::OPACITY.index());
    assert_eq!(own, Some(&koebi_doc::Value::Float(1.0)));
    assert_eq!(
        ops::opacity(harness.document(), square).map(|o| o.value),
        Some(0.0)
    );
    assert_eq!(harness.steps(), steps);
}

#[test]
fn a_steady_frame_allocates_nothing() {
    let (document, _) = document(0);
    let mut harness = Harness::new(document);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Object tab allocates nothing"
    );
}

#[test]
fn the_object_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let (document, _) = document(1);
            let mut harness = Harness::new(document);
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_transform_panel_golden() {
    // A path object, stretched and turned: the header, then the Transform panel.
    let (document, [square, _]) = document(0);
    let mut harness = Harness::sized(document, 240.0);
    let turned = Transform {
        rotation: 30_f64.to_radians(),
        scale: Vector::new(1.5, 1.0),
        ..harness.local(square)
    };
    harness
        .session
        .run("Rotate", |document| {
            ops::set_transform(document, square, turned)
        })
        .unwrap();
    for _ in 0..3 {
        harness.frame();
    }
    assert_golden(&mut harness, "properties_transform");
}

#[test]
fn the_compositing_panel_golden() {
    // A group half opaque, multiplied, clipping to its first child, its Transform folded.
    let (document, [_, group]) = document(1);
    let mut harness = Harness::sized(document, 240.0);
    harness
        .session
        .run("Compositing", |document| {
            ops::set_opacity(document, group, 0.5)?;
            ops::set_blend(document, group, BlendMode::Multiply)?;
            ops::set_clip_to_first(document, group, true)
        })
        .unwrap();
    harness.view.fold(Panel::Transform);
    for _ in 0..3 {
        harness.frame();
    }
    assert!(
        harness
            .state
            .widget_rect(compositing(compositing_ids::CLIP))
            .is_some()
    );
    assert_golden(&mut harness, "properties_compositing");
}

#[test]
fn every_tab_keeps_its_look_during_another_gesture() {
    for tab in [Tab::Object, Tab::Modifiers, Tab::Paint, Tab::Document] {
        let (document, _) = document(0);
        let mut harness = Harness::new(document);
        harness.view.tab = tab;
        harness.frame();
        let held = harness.hold_elsewhere();
        assert!(harness.session.cancel(held));
    }
}

#[test]
fn fields_take_no_press_during_another_gesture() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let (steps, placed) = (harness.steps(), harness.local(square));
    let controls = [
        field(0),
        ID.with(ids::NAME),
        compositing(compositing_ids::OPACITY),
        compositing(compositing_ids::BLEND),
        compositing(compositing_ids::VISIBLE),
        ID.with(ids::TRANSFORM).with(APPLY),
    ];
    let places = controls.map(|control| harness.rect_of(control).center());
    let held = harness.hold_elsewhere();
    let rest = format!("{:?}", harness.scene);
    for at in places {
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(1));
        harness.input.pointer_moved(at);
        harness.frame();
        harness.frame();
        assert!(
            format!("{:?}", harness.scene) == rest,
            "a control at {at:?} shows a hover"
        );
        harness.input.primary_button(true, at);
        harness.frame();
        harness.input.primary_button(false, at);
        harness.frame();
        harness.input.typed("7");
        harness.frame();
        harness.input.trigger(&TEXT_CONFIRM);
        harness.frame();
        assert!(
            format!("{:?}", harness.scene) == rest,
            "a control at {at:?} takes a press"
        );
    }
    assert_eq!((harness.steps(), harness.local(square)), (steps, placed));
    // The gesture over, the fields edit again.
    assert!(harness.session.cancel(held));
    harness.frame();
    harness.type_in(field(0), "50");
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn panels_fold_during_another_gesture() {
    let (document, _) = document(0);
    let mut harness = Harness::new(document);
    let header = harness.rect_of(ID.with(ids::COMPOSITING)).center();
    let held = harness.hold_elsewhere();
    harness.click_at(header);
    assert!(!harness.view.panels[Panel::Compositing.index()].is_open());
    assert!(harness.session.cancel(held));
}
