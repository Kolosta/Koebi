//! Masks and clips in the Outliner's Layers mode (#369): their rows under what holds them,
//! badged; the drops that clip inside an object, mask one and release them; the drops that
//! would loop, refused before the drop; the menu's Release and Clip to First Child. Each change
//! is one undo step.

use koebi_doc::SocketRef;
use koebi_doc::kinds::{layer_coverage, path_object};
use koebi_doc::ops::Held;
use koebi_ui::DropPlace;

use super::super::look::{badge_icon, items};
use super::super::rows::Badge;
use super::super::stacks::{self, Moving};
use super::layers::{item, layers, layers_of, page_stack};
use super::*;

/// The sample with Moon, shown, clipped inside Sun across its edge, Hill masking Sun's lower
/// part, and Clouds clipping to its first child, Cloud A.
fn held_sample() -> Sample {
    let mut sample = sample();
    let doc = &mut sample.document;
    let hill = named(doc, "Hill");
    let location = path_object::LOCATION.index();
    for (node, [x, y]) in [(sample.moon, [252.0, 40.0]), (hill, [240.0, 52.0])] {
        let value = koebi_doc::Value::Vector(Vector::new(x, y));
        let edit = koebi_doc::Edit::SetInput {
            node,
            index: location,
            value,
        };
        doc.apply(edit).unwrap();
    }
    ops::set_visible(doc, sample.moon, true).unwrap();
    ops::clip_inside(doc, &[sample.moon], sample.sun).unwrap();
    ops::use_as_mask(doc, &[hill], sample.sun).unwrap();
    ops::set_clip_to_first(doc, sample.clouds, true).unwrap();
    sample
}

/// The object named `name` in `document`.
fn named(document: &Document, name: &str) -> NodeId {
    document
        .graph()
        .nodes()
        .find(|node| node.name == name)
        .map(koebi_doc::Node::id)
        .expect("such an object")
}

/// The rows' names with their badges, those of what objects hold aside.
fn badges(rows: &Rows) -> Vec<(&str, Option<Badge>)> {
    rows.rows()
        .iter()
        .filter(|row| row.target.part().is_none())
        .map(|row| (rows.name(row), row.badge))
        .collect()
}

/// Where the rows of `dragged` go for the pointer at `at`.
fn place_of(
    rows: &Rows,
    document: &Document,
    dragged: &[NodeId],
    at: DropPlace,
) -> Option<DropPlace> {
    let keys: Vec<u64> = dragged
        .iter()
        .map(|&object| key(rows, Target::Object(object)))
        .collect();
    stacks::place((rows, document), &mut Moving::default(), &keys, at, false)
}

impl Harness {
    /// A point on the preview of the first row showing `target`, `depth` deep: past the column
    /// of dots and the fold arrow's slot.
    pub(super) fn preview(&self, target: Target, depth: u16) -> Vec2 {
        let list = self.styles.list;
        let start = self.rect.min.x + list.padding + list.dot_slot;
        let x = start + list.indent * (f32::from(depth) + 1.0) + 8.0;
        Vec2::new(x, self.row(target, 0).y)
    }
}

#[test]
fn masks_and_what_objects_clip_show_under_them_badged() {
    let sample = held_sample();
    let (sun, moon, clouds) = (sample.sun, sample.moon, sample.clouds);
    let rows = layers_of(&sample.document);
    // Under Sun, its mask, then what it clips; above Clouds' first child, Cloud B clipped by it.
    assert_eq!(
        outline(&rows),
        [
            "Page 1",
            "  Sun",
            "    Hill",
            "    Moon",
            "  Clouds",
            "    Cloud B",
            "    Cloud A",
            "  Leaf",
            "  Tree",
            "  Ground",
            "  Sky",
        ]
    );
    let shown = badges(&rows);
    let badge = |name: &str| shown.iter().find(|(shown, _)| *shown == name).unwrap().1;
    assert_eq!(badge("Hill"), Some(Badge::Mask));
    assert_eq!(badge("Moon"), Some(Badge::Clipped));
    assert_eq!(badge("Cloud B"), Some(Badge::ClippedToFirst));
    for name in ["Sun", "Clouds", "Cloud A", "Tree", "Sky"] {
        assert_eq!(badge(name), None, "{name}");
    }
    // Each lies in Sun's row: what a drop beside it goes into.
    let hill = named(&sample.document, "Hill");
    for object in [hill, moon] {
        let row = rows.of(key(&rows, Target::Object(object))).unwrap();
        assert_eq!(rows.at(row.container).unwrap().target, Target::Object(sun));
    }
    // The list shows the badges' icons after the previews.
    let harness = Harness::new(sample.document).in_layers();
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
    let item = |target| {
        let key = harness.key(target);
        *shown.iter().find(|item| item.id == key).unwrap()
    };
    assert_eq!(
        item(Target::Object(hill)).badges,
        [Some(badge_icon(Badge::Mask)), None]
    );
    assert_eq!(
        item(Target::Object(moon)).badges,
        [Some(badge_icon(Badge::Clipped)), None]
    );
    assert_eq!(item(Target::Object(clouds)).badges, [None; 2]);
}

#[test]
fn an_object_in_a_stack_and_among_another_s_masks_shows_under_each_selected_as_one() {
    let sample = sample();
    let (sun, tree) = (sample.sun, sample.tree);
    let mut document = sample.document;
    // Tree's layer feeds Sun's masks too, through a coverage linked in the graph.
    let coverage = document.add_node(layer_coverage::KIND).unwrap();
    for (from, to) in [
        (
            SocketRef::new(tree, path_object::LAYER.index()),
            SocketRef::new(coverage, layer_coverage::LAYER.index()),
        ),
        (
            SocketRef::new(coverage, layer_coverage::COVERAGE.index()),
            SocketRef::new(sun, path_object::MASKS.index()),
        ),
    ] {
        document.link(from, to).unwrap();
    }
    let rows = layers_of(&document);
    let shown: Vec<(&str, Option<Badge>)> = badges(&rows)
        .into_iter()
        .filter(|(name, _)| *name == "Tree")
        .collect();
    assert_eq!(shown, [("Tree", Some(Badge::Mask)), ("Tree", None)]);
    // A click on either row selects the object: both rows show it selected from the next
    // frame.
    let mut harness = Harness::new(document).in_layers();
    harness.unfold(Target::Object(sun));
    harness.click(harness.row(Target::Object(tree), 0), Modifiers::NONE);
    harness.frame();
    assert_eq!(harness.selected(), [tree]);
    assert_eq!(harness.rows_selected(Target::Object(tree)), [true, true]);
}

#[test]
fn a_row_dropped_on_an_object_s_middle_clips_inside_it_and_at_an_edge_goes_back() {
    let sample = sample();
    let (sky, sun, moon) = (sample.sky, sample.sun, sample.moon);
    let mut harness = Harness::new(sample.document).in_layers();
    let stack = page_stack(harness.document());
    let steps = harness.steps();
    // Sky, at the bottom, dropped on the middle of Sun's label: clipped inside it.
    let (from, to) = (
        harness.row(Target::Object(sky), 0),
        harness.row(Target::Object(sun), 0),
    );
    harness.drag_to(from, to);
    assert_eq!(ops::held(harness.document(), sky), Some(Held::Clipped(sun)));
    assert_eq!(harness.steps_since(steps), ["Clip Inside"]);
    assert_eq!(
        outline(&harness.view.rows)[1..4],
        ["  Moon", "  Sun", "    Sky"]
    );
    harness.unfold(Target::Object(sun));
    // Dropped on Moon's top edge: back in the page's stack, on top; Sun's clip stack goes.
    let steps = harness.steps();
    let (from, to) = (
        harness.row(Target::Object(sky), 0),
        harness.edge(Target::Object(moon), false),
    );
    harness.drag_to(from, to);
    assert_eq!(ops::held(harness.document(), sky), None);
    assert_eq!(layers(harness.document(), stack).last(), Some(&sky));
    assert_eq!(ops::clip_stack(harness.document(), sun), None);
    assert_eq!(harness.steps_since(steps), ["Move in Stack"]);
}

#[test]
fn a_row_dropped_onto_a_preview_masks_that_object_and_its_mask_s_edges_too() {
    let sample = sample();
    let (sky, sun, tree) = (sample.sky, sample.sun, sample.tree);
    let mut harness = Harness::new(sample.document).in_layers();
    let stack = page_stack(harness.document());
    let hill = named(harness.document(), "Hill");
    let steps = harness.steps();
    // Hill dropped onto Sun's preview: one of its masks.
    let (from, to) = (
        harness.row(Target::Object(hill), 0),
        harness.preview(Target::Object(sun), 1),
    );
    harness.drag_to(from, to);
    assert_eq!(ops::held(harness.document(), hill), Some(Held::Mask(sun)));
    assert_eq!(harness.steps_since(steps), ["Use as Mask"]);
    assert_eq!(outline(&harness.view.rows)[2..4], ["  Sun", "    Hill"]);
    harness.unfold(Target::Object(sun));
    // Onto the same preview again, it goes home: no step.
    let steps = harness.steps();
    let (from, to) = (
        harness.row(Target::Object(hill), 0),
        harness.preview(Target::Object(sun), 1),
    );
    harness.drag_to(from, to);
    assert_eq!(ops::held(harness.document(), hill), Some(Held::Mask(sun)));
    assert_eq!(harness.steps(), steps);
    // Beside a mask: onto the preview of what it masks.
    let (rows, document) = (&harness.view.rows, harness.document());
    let sun_row = key(rows, Target::Object(sun));
    for beside in [DropPlace::Before, DropPlace::After] {
        let at = beside(key(rows, Target::Object(hill)));
        assert_eq!(
            place_of(rows, document, &[tree], at),
            Some(DropPlace::OnPreview(sun_row))
        );
    }
    // Hill dropped on Sky's top edge: released there, above Sky. (Rows dragged down: those
    // below the row lifted rise into its place while it slides.)
    let height = rows_height(&harness.view, &harness.design, &harness.styles);
    let (from, to) = (
        harness.row(Target::Object(hill), 0),
        harness.edge(Target::Object(sky), false) - Vec2::new(0.0, height),
    );
    harness.drag_to(from, to);
    assert_eq!(ops::held(harness.document(), hill), None);
    assert_eq!(layers(harness.document(), stack)[..2], [sky, hill]);
    assert_eq!(harness.steps_since(steps), ["Move in Stack"]);
}

#[test]
fn drops_that_would_loop_through_what_objects_hold_are_refused_before_the_drop() {
    let sample = held_sample();
    let (sun, moon, document) = (sample.sun, sample.moon, &sample.document);
    let hill = named(document, "Hill");
    let rows = layers_of(document);
    let row = |object| key(&rows, Target::Object(object));
    // Sun clipping Moon may neither clip inside Moon nor mask it; nor inside its own mask.
    for at in [
        DropPlace::Into(row(moon)),
        DropPlace::OnPreview(row(moon)),
        DropPlace::Into(row(hill)),
        DropPlace::OnPreview(row(hill)),
    ] {
        assert_eq!(place_of(&rows, document, &[sun], at), None, "{at:?}");
    }
    // Moon may mask Sun: it leaves what Sun clips.
    let at = DropPlace::OnPreview(row(sun));
    assert_eq!(place_of(&rows, document, &[moon], at), Some(at));
}

#[test]
fn release_and_clip_to_first_child_from_the_layers_menu_in_one_step_each() {
    let sample = held_sample();
    let (sun, moon, clouds) = (sample.sun, sample.moon, sample.clouds);
    let mut harness = Harness::new(sample.document).in_layers();
    let stack = page_stack(harness.document());
    harness.unfold(Target::Object(sun));
    // Release on Moon: back above Sun.
    let steps = harness.steps();
    harness.context(Some(Target::Object(moon)), &[item::RELEASE]);
    assert_eq!(ops::held(harness.document(), moon), None);
    let order = layers(harness.document(), stack);
    assert_eq!(order[order.len() - 2..], [sun, moon]);
    assert_eq!(harness.steps_since(steps), ["Release Layers"]);
    // Clip to First Child on Clouds, off then on again.
    assert!(ops::clips_to_first(harness.document(), clouds));
    let steps = harness.steps();
    harness.context(Some(Target::Object(clouds)), &[item::CLIP_TO_FIRST]);
    assert!(!ops::clips_to_first(harness.document(), clouds));
    harness.context(Some(Target::Object(clouds)), &[item::CLIP_TO_FIRST]);
    assert!(ops::clips_to_first(harness.document(), clouds));
    assert_eq!(
        harness.steps_since(steps),
        ["Clip to First Child", "Clip to First Child"]
    );
    // From a selected object that is no group, the selected group's all the same.
    harness.select_elsewhere(&[clouds, moon]);
    harness.frame();
    for clips in [false, true] {
        harness.context(Some(Target::Object(moon)), &[item::CLIP_TO_FIRST]);
        assert_eq!(ops::clips_to_first(harness.document(), clouds), clips);
    }
}

#[test]
fn the_layers_mode_with_masks_and_clips_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_layers_mode_with_masks_and_clips_golden")
    else {
        return;
    };
    let mut offscreen = window::Offscreen::new(&gpu);
    let sample = held_sample();
    let (sun, moon, clouds) = (sample.sun, sample.moon, sample.clouds);
    let bar = Styles::resolve(&DesignSystem::new(&koebi_tokens::KOEBI).expect("a schema"))
        .workspace
        .top_bar_height;
    let mut harness = Harness::sized(sample.document, 240.0 - bar)
        .with_bar()
        .in_layers();
    // Sun open on its mask, Hill, and what it clips, Moon; Clouds open on Cloud B, clipped by
    // Cloud A below it, out of sight. Moon selected.
    harness.unfold(Target::Object(sun));
    harness.unfold(Target::Object(clouds));
    harness.select_elsewhere(&[moon]);
    for _ in 0..2 {
        harness.frame();
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
    }
    let image = offscreen.render(&mut harness);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        "outliner_layers_masks",
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}
