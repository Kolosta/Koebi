//! Groups as objects in the Outliner (#517): what a group clips beside its own stack, rows
//! dropped inside a group with Alt held, its masks, its blend mode, an instance of it made
//! single.

use koebi_doc::BlendMode;
use koebi_doc::kinds::group_object;
use koebi_ui::DropPlace;

use super::super::rows::Badge;
use super::super::stacks::{self, Moving};
use super::layers::{item, layers, layers_of};
use super::parts::{MAKE_SINGLE, SELECT_LINKED, SELECT_ORIGINAL};
use super::*;

const ALT: Modifiers = Modifiers::LEFT_ALT;

/// The sample whose group, Clouds, clips Sun then Moon, and is masked by Tree.
fn clipping() -> Sample {
    let mut sample = sample();
    let doc = &mut sample.document;
    ops::clip_inside(doc, &[sample.sun, sample.moon], sample.clouds).unwrap();
    ops::use_as_mask(doc, &[sample.tree], sample.clouds).unwrap();
    sample
}

/// The rows under Clouds in `rows`, names and badges.
fn under_clouds(sample: &Sample, rows: &Rows) -> Vec<(String, Option<Badge>)> {
    let clouds = key(rows, Target::Object(sample.clouds));
    let at = rows.index_of(clouds).unwrap();
    let inside = |row: &&Row| row.container as usize == at && row.target.part().is_none();
    rows.rows()
        .iter()
        .filter(inside)
        .map(|row| (rows.name(row).to_owned(), row.badge))
        .collect()
}

/// Where the row of `dragged` goes for the pointer at `at`, and shows once dropped there.
fn drop_of(
    document: &Document,
    rows: &Rows,
    dragged: NodeId,
    (at, inside): (DropPlace, bool),
) -> Option<(DropPlace, DropPlace)> {
    let keys = [key(rows, Target::Object(dragged))];
    let place = stacks::place((rows, document), &mut Moving::default(), &keys, at, inside)?;
    let shows = stacks::landing(rows, place, inside).at?;
    Some((place, shows))
}

#[test]
fn a_group_shows_its_masks_then_what_it_clips_then_its_stack() {
    let sample = clipping();
    let rows = layers_of(&sample.document);
    let named = |name: &str, badge| (name.to_owned(), badge);
    assert_eq!(
        under_clouds(&sample, &rows),
        [
            named("Tree", Some(Badge::Mask)),
            named("Moon", Some(Badge::Clipped)),
            named("Sun", Some(Badge::Clipped)),
            named("Cloud B", None),
            named("Cloud A", None),
        ]
    );
}

#[test]
fn a_row_dropped_on_a_group_with_alt_held_clips_inside_it_in_one_step() {
    for (modifiers, step) in [(ALT, "Clip Inside"), (Modifiers::NONE, "Move in Stack")] {
        let sample = sample();
        let (sky, clouds) = (sample.sky, sample.clouds);
        let mut harness = Harness::new(sample.document).in_layers();
        let place = harness.document().graph();
        let place = koebi_doc::transforms::world(place, sky);
        let steps = harness.steps();
        let (from, to) = (
            harness.row(Target::Object(sky), 0),
            harness.row(Target::Object(clouds), 0),
        );
        harness.input.set_modifiers(modifiers);
        harness.drag_to(from, to);
        harness.input.set_modifiers(Modifiers::NONE);
        let doc = harness.document();
        let own = ops::stack_in(doc, clouds).unwrap();
        let clipped = ops::clip_stack(doc, clouds);
        if modifiers == ALT {
            assert_eq!(clipped.map(|stack| layers(doc, stack)), Some(vec![sky]));
            assert!(!layers(doc, own).contains(&sky));
        } else {
            assert_eq!(clipped, None);
            assert_eq!(layers(doc, own).last(), Some(&sky));
        }
        assert_eq!(harness.steps_since(steps), [step]);
        let world = koebi_doc::transforms::world(doc.graph(), sky);
        assert!(koebi_doc::transforms::close(world, place, 1e-9));
        // Both show it on top of what the group holds.
        let rows = &harness.view.rows;
        let row = rows.index_of(key(rows, Target::Object(sky))).unwrap();
        let group = rows.index_of(key(rows, Target::Object(clouds))).unwrap();
        assert_eq!(row, group + 1);
    }
}

#[test]
fn a_drop_beside_what_a_group_clips_or_holds_goes_in_the_stack_it_lies_in() {
    for beside_clipped in [true, false] {
        let sample = clipping();
        let (sky, sun, moon, clouds) = (sample.sky, sample.sun, sample.moon, sample.clouds);
        let own = ops::stack_in(&sample.document, clouds).unwrap();
        let members = layers(&sample.document, own);
        // Tall enough for every row.
        let mut harness = Harness::sized(sample.document, 640.0).in_layers();
        harness.unfold(Target::Object(clouds));
        // On the bottom edge of Moon, clipped, or of the group's topmost member. Alt, held,
        // changes nothing there.
        let beside = if beside_clipped { moon } else { members[1] };
        let (from, to) = (
            harness.row(Target::Object(sky), 0),
            harness.edge(Target::Object(beside), true),
        );
        harness.input.set_modifiers(ALT);
        harness.drag_to(from, to);
        let doc = harness.document();
        let clip = ops::clip_stack(doc, clouds).unwrap();
        let (clipped, held) = if beside_clipped {
            (vec![sun, sky, moon], members)
        } else {
            (vec![sun, moon], vec![members[0], sky, members[1]])
        };
        assert_eq!(layers(doc, clip), clipped, "{beside_clipped}");
        assert_eq!(layers(doc, own), held, "{beside_clipped}");
    }
}

#[test]
fn a_drop_on_a_group_shows_where_it_lands() {
    let sample = clipping();
    let document = &sample.document;
    let rows = layers_of(document);
    let row = |object| key(&rows, Target::Object(object));
    let own = ops::stack_in(document, sample.clouds).unwrap();
    let top = *layers(document, own).last().unwrap();
    let into = DropPlace::Into(row(sample.clouds));
    // In its stack, below what it clips; inside it, above; below its mask in both.
    let landing = |inside| drop_of(document, &rows, sample.sky, (into, inside));
    assert_eq!(landing(false), Some((into, DropPlace::Before(row(top)))));
    let first = DropPlace::Before(row(sample.moon));
    assert_eq!(landing(true), Some((into, first)));
    // Its stack empty, after its last row: below what it clips still.
    let mut emptied = document.clone();
    for member in layers(document, own) {
        ops::delete(&mut emptied, member).unwrap();
    }
    let emptied_rows = layers_of(&emptied);
    let shows = drop_of(&emptied, &emptied_rows, sample.sky, (into, false));
    assert_eq!(shows, Some((into, into)));
    // A group clips neither itself nor what draws from it.
    let mine = drop_of(document, &rows, sample.clouds, (into, true));
    assert_eq!(mine, None);
    let member = DropPlace::Into(row(top));
    let mine = drop_of(document, &rows, sample.clouds, (member, true));
    assert_eq!(mine, None);
}

#[test]
fn a_steady_frame_dragging_over_a_group_that_clips_allocates_nothing() {
    for modifiers in [Modifiers::NONE, ALT] {
        let sample = clipping();
        let (sky, clouds) = (sample.sky, sample.clouds);
        let mut harness = Harness::sized(sample.document, 640.0).in_layers();
        harness.unfold(Target::Object(clouds));
        harness.input.set_modifiers(modifiers);
        let (from, to) = (
            harness.row(Target::Object(sky), 0),
            harness.row(Target::Object(clouds), 0),
        );
        harness.drag_from(from, to);
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
        harness.frame();
        harness.frame();
        assert!(harness.view.current().is_dragging());
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "{modifiers:?}");
    }
}

#[test]
fn a_group_composites_as_its_menu_says_and_takes_a_mask_on_its_preview() {
    let sample = sample();
    let (clouds, tree) = (sample.clouds, sample.tree);
    let mut harness = Harness::new(sample.document).in_layers();
    let steps = harness.steps();
    harness.context(Some(Target::Object(clouds)), &[item::BLEND_MODE, 1]);
    let entry = ops::entry_of(harness.document(), clouds).unwrap();
    assert_eq!(entry.blend, BlendMode::Multiply);
    // Opacity ▸ 50 %.
    harness.context(Some(Target::Object(clouds)), &[item::OPACITY, 2]);
    let opacity = ops::opacity(harness.document(), clouds).unwrap();
    assert_eq!(opacity.value.to_bits(), 0.5_f64.to_bits());
    let (from, to) = (
        harness.row(Target::Object(tree), 0),
        harness.preview(Target::Object(clouds), 1),
    );
    harness.drag_to(from, to);
    let masks: Vec<_> = ops::masks(harness.document(), clouds).collect();
    let mask = masks[0].1;
    assert_eq!(ops::mask_object(harness.document(), mask), Some(tree));
    assert_eq!(
        harness.steps_since(steps),
        ["Blend Mode", "Opacity", "Use as Mask"]
    );
}

#[test]
fn the_linked_data_of_a_group_s_instance_selects_and_makes_a_group_of_its_own() {
    let mut sample = sample();
    let clouds = sample.clouds;
    let shift = Vector::new(0.0, 60.0);
    let again = ops::duplicate_linked(&mut sample.document, &[clouds], shift).unwrap();
    let again = again[0].copy;
    let mut harness = Harness::new(sample.document);
    harness.unfold(Target::Object(again));
    let linked = Target::Linked {
        instance: again,
        source: clouds,
    };
    harness.context(Some(linked), &[SELECT_ORIGINAL]);
    assert_eq!(harness.selected(), [clouds]);
    harness.context(Some(linked), &[SELECT_LINKED]);
    assert_eq!(harness.selected().len(), 2);
    let steps = harness.steps();
    harness.context(Some(linked), &[MAKE_SINGLE]);
    assert_eq!(harness.steps_since(steps), ["Make Single"]);
    let doc = harness.document();
    assert!(
        doc.graph()
            .typed::<group_object::GroupObject>(again)
            .is_some()
    );
    // Its members are its own.
    let [own, theirs] = [again, clouds].map(|group| {
        let stack = ops::stack_in(doc, group).unwrap();
        layers(doc, stack)
    });
    assert_eq!((own.len(), theirs.len()), (2, 2));
    assert!(own.iter().all(|member| !theirs.contains(member)));
}
