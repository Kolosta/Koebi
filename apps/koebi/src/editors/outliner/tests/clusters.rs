//! Customized clusters in the Outliner's Layers mode (#369): their objects' rows carry a badge,
//! and the menu's Reset to Automatic makes them canonical again in one undo step.

use koebi_doc::SocketRef;
use koebi_doc::kinds::path_object;
use koebi_ui::MENU_NEXT;

use super::super::look::items;
use super::layers::item;
use super::*;

/// The sample with Moon painted by Sun's own fill: both clusters customized.
fn shared_sample() -> Sample {
    let mut sample = sample();
    let doc = &mut sample.document;
    let paints = path_object::PAINTS.index();
    let sun = doc.graph().links_into(SocketRef::new(sample.sun, paints))[0];
    let fill = doc.graph().link_of(sun).unwrap().from;
    let moon = doc.graph().links_into(SocketRef::new(sample.moon, paints))[0];
    doc.apply(koebi_doc::Edit::Unlink(moon)).unwrap();
    doc.link(fill, SocketRef::new(sample.moon, paints)).unwrap();
    sample
}

/// Whether the row of `object` shows it customized.
fn customized(harness: &Harness, object: NodeId) -> bool {
    let rows = &harness.view.rows;
    rows.of(key(rows, Target::Object(object)))
        .is_some_and(|row| row.customized)
}

#[test]
fn customized_objects_are_badged_and_reset_from_the_layers_menu_in_one_step() {
    let sample = shared_sample();
    let (sun, moon, clouds) = (sample.sun, sample.moon, sample.clouds);
    let mut harness = Harness::new(sample.document).in_layers();
    assert!(customized(&harness, sun) && customized(&harness, moon));
    assert!(!customized(&harness, clouds));
    // Its badge's icon, after the badge of what it is to its holder.
    let style = Style::resolve(&harness.design);
    let mut shown = Vec::new();
    let view = &harness.view;
    items(
        &view.rows,
        &view.listing,
        harness.document(),
        &style,
        true,
        &mut shown,
    );
    let key = harness.key(Target::Object(moon));
    let item = shown.iter().find(|item| item.id == key).unwrap();
    assert_eq!(item.badges, [None, Some(koebi_icons::objects::CUSTOMIZED)]);
    // Reset on Moon: a fill of its own, Sun's to itself again; then the badges go.
    harness.select_elsewhere(&[moon]);
    let steps = harness.steps();
    harness.context(Some(Target::Object(moon)), &[item::RESET]);
    assert!(!ops::is_customized(harness.document(), moon));
    assert!(!ops::is_customized(harness.document(), sun));
    assert_eq!(harness.steps_since(steps), ["Reset to Automatic"]);
    harness.frame();
    assert!(!customized(&harness, sun) && !customized(&harness, moon));
    // Canonical, it has nothing to reset: the keys pass the entry by.
    let at = harness.row(Target::Object(moon), 0);
    harness.right_click(at);
    let mut highlighted = Vec::new();
    for _ in 0..24 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
        highlighted.extend(harness.view.menu.highlighted());
    }
    assert!(highlighted.contains(&item::RENAME) && !highlighted.contains(&item::RESET));
}
