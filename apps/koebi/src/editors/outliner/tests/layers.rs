//! The Outliner in Layers mode (#369): rows built from the graph's stacks, top first, groups
//! nesting theirs, nodes that are no objects as they are, nodes met again once more; the mode's
//! dropdown, each mode with its folds; the filter, the search and the sync; the Layers menu;
//! labels in every language; steady frames and the mode's image. Rows dragged: [`super::stacks`].

use koebi_doc::kinds::{blend, merge, path_object};
use koebi_doc::ops::StackPlace;
use koebi_doc::{BlendMode, SocketRef};
use koebi_ui::{MENU_CHOOSE, MENU_NEXT, MENU_OPEN_SUBMENU};

use super::super::bar;
use super::super::filter::{Filter, Kinds};
use super::super::rows::Kind;
use super::filter::{bar_part, listed_in};
use super::parts::holders;
use super::*;
use crate::editors::objects::ObjectKind;

impl Harness {
    /// The same Outliner in Layers mode.
    pub(super) fn in_layers(mut self) -> Self {
        self.view.mode = Mode::Layers;
        self.frame();
        self
    }
}

/// The places of the choices in an object's menu.
pub(super) mod item {
    pub(in super::super) const GROUP: usize = 4;
    pub(in super::super) const UNGROUP: usize = 5;
    pub(in super::super) const BLEND_MODE: usize = 6;
    pub(in super::super) const OPACITY: usize = 7;
    pub(in super::super) const RELEASE: usize = 9;
    pub(in super::super) const CLIP_TO_FIRST: usize = 10;
    pub(in super::super) const RESET: usize = 11;
    pub(in super::super) const RENAME: usize = 13;
    pub(in super::super) const DELETE: usize = 15;
}

/// The rows of `document` in Layers mode.
pub(super) fn layers_of(document: &Document) -> Rows {
    let mut rows = Rows::default();
    rows.build(document, Layout::Layers);
    rows
}

/// The layers of `stack`, bottom first.
pub(super) fn layers(document: &Document, stack: NodeId) -> Vec<NodeId> {
    ops::layers(document, stack)
        .map(|(_, layer)| layer)
        .collect()
}

/// The stack of the sample's page.
pub(super) fn page_stack(document: &Document) -> NodeId {
    let page = ops::pages(document).next().expect("a page");
    ops::stack_in(document, page).expect("its stack")
}

#[test]
fn layers_rows_show_each_page_s_stack_top_first_groups_nesting_theirs() {
    let mut sample = sample();
    let doc = &mut sample.document;
    let page = ops::add_page(doc).unwrap();
    ops::rename(doc, page.page, "Page 2").unwrap();
    let star = ops::add_shape(doc, page.stack, Shape::Rectangle(Vector::new(4.0, 4.0))).unwrap();
    ops::rename(doc, star, "Star").unwrap();
    let rows = layers_of(doc);
    assert_eq!(rows.layout(), Layout::Layers);
    // Parenting does not structure this view: Leaf lies in the page's stack beside Tree.
    assert_eq!(
        outline(&rows),
        [
            "Page 1",
            "  Moon",
            "  Sun",
            "  Clouds",
            "    Cloud B",
            "    Cloud A",
            "  Leaf",
            "  Tree",
            "  Hill",
            "  Ground",
            "  Sky",
            "Page 2",
            "  Star",
        ]
    );
    // Each row lies in the page's or the group's row: what a drop beside it goes into.
    let container = |target| {
        let row = rows.of(key(&rows, target)).unwrap();
        rows.at(row.container).unwrap().target
    };
    let clouds = sample.clouds;
    let first = ops::pages(doc).next().unwrap();
    assert_eq!(container(Target::Object(sample.leaf)), Target::Page(first));
    let [cloud_b, _] = ops::layers(doc, ops::stack_in(doc, clouds).unwrap())
        .rev()
        .map(|(_, layer)| layer)
        .collect::<Vec<_>>()[..]
    else {
        panic!("two clouds");
    };
    assert_eq!(container(Target::Object(cloud_b)), Target::Object(clouds));
    assert_eq!(container(Target::Object(star)), Target::Page(page.page));
}

#[test]
fn nodes_that_are_no_objects_show_as_the_layers_they_are_and_loops_stop_at_once() {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    ops::rename(doc, page.page, "Page 1").unwrap();
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let [a, b] = ["A", "B"].map(|name| {
        let object = ops::add_shape(doc, page.stack, shape.clone()).unwrap();
        ops::rename(doc, object, name).unwrap();
        object
    });
    // A stack of its own in the page's, holding B and, through a link kept invalid, itself,
    // which shows there again without its layers; a Blend on top.
    let inner = doc.add_node(merge::KIND).unwrap();
    let into = |stack: NodeId| SocketRef::new(stack, merge::LAYERS.index());
    doc.link(
        SocketRef::new(inner, merge::LAYER.index()),
        into(page.stack),
    )
    .unwrap();
    ops::move_to_stack(doc, &[b], StackPlace::Top(inner)).unwrap();
    doc.link(SocketRef::new(inner, merge::LAYER.index()), into(inner))
        .unwrap();
    let mix = doc.add_node(blend::KIND).unwrap();
    doc.link(SocketRef::new(mix, blend::LAYER.index()), into(page.stack))
        .unwrap();
    let rows = layers_of(doc);
    assert_eq!(
        outline(&rows),
        ["Page 1", "  Blend", "  Merge", "    Merge", "    B", "  A"]
    );
    let kind = |target| rows.of(key(&rows, target)).unwrap().kind;
    assert_eq!(kind(Target::Layer(inner)), Kind::Stack);
    assert_eq!(kind(Target::Layer(mix)), Kind::Layer);
    assert_eq!(kind(Target::Object(a)), Kind::Object(ObjectKind::Rectangle));
    // B lies in the Merge's stack: a drop beside it goes there.
    let row = rows.of(key(&rows, Target::Object(b))).unwrap();
    assert_eq!(rows.at(row.container).unwrap().target, Target::Layer(inner));
}

#[test]
fn a_node_met_again_shows_once_more_without_what_it_holds_its_key_its_link_s() {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    ops::rename(doc, page.page, "Page 1").unwrap();
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let a = ops::add_shape(doc, page.stack, shape).unwrap();
    ops::rename(doc, a, "A").unwrap();
    let into = |stack: NodeId| SocketRef::new(stack, merge::LAYERS.index());
    // A linked twice into the page's stack.
    doc.link(
        SocketRef::new(a, path_object::LAYER.index()),
        into(page.stack),
    )
    .unwrap();
    // A chain of Merges, each linked twice into the next, the last twice into the page's
    // stack: its rows would double at each Merge, were each shown whole every time.
    let chain: Vec<NodeId> = (0..12)
        .map(|_| doc.add_node(merge::KIND).unwrap())
        .collect();
    let targets = chain.iter().skip(1).copied().chain([page.stack]);
    for (&from, to) in chain.iter().zip(targets) {
        for _ in 0..2 {
            doc.link(SocketRef::new(from, merge::LAYER.index()), into(to))
                .unwrap();
        }
    }
    let rows = layers_of(doc);
    // The page; each Merge twice, the first time with its layers, each deeper; A twice, its
    // fill under the first alone.
    let merge = |depth: usize| format!("{}Merge", "  ".repeat(depth));
    let depths = 1..=chain.len();
    let expected: Vec<String> = ["Page 1".to_owned()]
        .into_iter()
        .chain(depths.clone().map(merge))
        .chain(depths.rev().map(merge))
        .chain(["  A", "  A"].map(String::from))
        .collect();
    assert_eq!(outline(&rows), expected);
    let parts = rows.rows().iter().filter(|row| row.target.part().is_some());
    assert_eq!(parts.count(), 1);
    // Every row has a key of its own: the link it enters by.
    let mut keys: Vec<u64> = rows.rows().iter().map(|row| row.key).collect();
    keys.sort_unstable();
    keys.dedup();
    assert_eq!(keys.len(), rows.rows().len());
}

#[test]
fn the_mode_s_dropdown_shows_layers_each_mode_keeping_its_folds() {
    let sample = sample();
    let clouds = sample.clouds;
    let mut harness = Harness::new(sample.document).with_bar();
    let steps = harness.steps();
    // The group starts folded in each mode's list.
    let folded = |harness: &Harness| {
        harness
            .view
            .current()
            .is_folded(harness.key(Target::Object(clouds)))
    };
    assert!(folded(&harness));
    let choose = |harness: &mut Harness, index: usize| {
        harness.click_widget(bar_part(bar::MODE_BUTTON));
        for _ in 0..=index {
            harness.input.trigger(&MENU_NEXT);
            harness.frame();
        }
        harness.input.trigger(&MENU_CHOOSE);
        harness.frame();
        harness.frame();
    };
    choose(&mut harness, 1);
    assert_eq!(harness.view.mode, Mode::Layers);
    assert_eq!(harness.view.rows.layout(), Layout::Layers);
    assert_eq!(outline(&harness.view.rows)[0], "Page 1");
    assert!(folded(&harness));
    harness.unfold(Target::Object(clouds));
    assert!(!folded(&harness));
    // Collections mode keeps its own: the group folded still; back in Layers mode, unfolded.
    choose(&mut harness, 0);
    assert_eq!(harness.view.mode, Mode::Collections);
    assert!(folded(&harness));
    choose(&mut harness, 1);
    assert!(!folded(&harness));
    // The bar's choices are the Outliner's own: no undo step.
    assert_eq!(harness.steps(), steps);
}

#[test]
fn the_filter_the_search_and_the_sync_keep_layers_rows_as_collections_rows() {
    let mut sample = sample();
    let doc = &mut sample.document;
    let page = ops::add_page(doc).unwrap();
    ops::rename(doc, page.page, "Page 2").unwrap();
    let star = ops::add_shape(doc, page.stack, Shape::Rectangle(Vector::new(4.0, 4.0))).unwrap();
    ops::rename(doc, star, "Star").unwrap();
    let inner = doc.add_node(merge::KIND).unwrap();
    doc.link(
        SocketRef::new(inner, merge::LAYER.index()),
        SocketRef::new(page.stack, merge::LAYERS.index()),
    )
    .unwrap();
    let listed = |filter: Filter, search: &str, pages: Option<&[NodeId]>| {
        listed_in(&sample.document, Mode::Layers, (filter, search), pages)
    };
    // Without groups, their layers rise to their place; collections mean nothing here.
    let filter = Filter {
        kinds: Kinds::ALL
            .with(Kinds::GROUPS, false)
            .with(Kinds::COLLECTIONS, false),
        ..Filter::default()
    };
    let shown = listed(filter, "", None);
    assert_eq!(shown[1..5], ["  Moon", "  Sun", "  Cloud B", "  Cloud A"]);
    assert!(filter.filters(Layout::Layers));
    let collections_off = Filter {
        kinds: Kinds::ALL.with(Kinds::COLLECTIONS, false),
        ..Filter::default()
    };
    assert!(!collections_off.filters(Layout::Layers));
    assert!(collections_off.filters(Layout::Collections));
    // The search finds layers by name, with what they lie under.
    assert_eq!(
        listed(Filter::default(), "cloud a", None),
        ["Page 1", "  Clouds", "    Cloud A *"]
    );
    assert_eq!(
        listed(Filter::default(), "merge", None),
        ["Page 2", "  Merge *"]
    );
    // A viewport synced on the second page keeps its rows alone, its stack's Merge with them.
    let second = [page.page];
    assert_eq!(
        listed(Filter::default(), "", Some(&second)),
        ["Page 2", "  Merge", "  Star"]
    );
}

#[test]
fn the_layers_menu_groups_blends_renames_and_deletes_in_one_step_each() {
    let sample = sample();
    let (sun, moon, clouds) = (sample.sun, sample.moon, sample.clouds);
    let mut harness = Harness::new(sample.document).in_layers();
    let stack = page_stack(harness.document());
    // The empty space opens no menu in Layers mode.
    harness.right_click(Vec2::new(harness.rect.center().x, harness.rect.max.y - 4.0));
    assert!(!harness.view.menu.is_open());
    // Blend Mode ▸ Multiply, on Sun alone.
    let steps = harness.steps();
    harness.context(Some(Target::Object(sun)), &[item::BLEND_MODE, 1]);
    let entry = ops::entry_of(harness.document(), sun).unwrap();
    assert_eq!(entry.blend, BlendMode::Multiply);
    assert_eq!(harness.steps_since(steps), ["Blend Mode"]);
    // Group, on Sun and Moon selected.
    harness.select_elsewhere(&[sun, moon]);
    let steps = harness.steps();
    harness.context(Some(Target::Object(sun)), &[item::GROUP]);
    let top = *layers(harness.document(), stack).last().unwrap();
    assert_ne!(top, moon);
    assert_eq!(
        layers(
            harness.document(),
            ops::stack_in(harness.document(), top).unwrap()
        ),
        [sun, moon]
    );
    assert_eq!(harness.steps_since(steps), ["Group"]);
    // Ungroup on the group, Sun keeping its blend mode.
    harness.select_elsewhere(&[top]);
    harness.context(Some(Target::Object(top)), &[item::UNGROUP]);
    assert_eq!(layers(harness.document(), stack).last(), Some(&moon));
    assert_eq!(
        ops::entry_of(harness.document(), sun).map(|entry| entry.blend),
        Some(BlendMode::Multiply)
    );
    // Rename starts renaming the row; Delete deletes the object.
    harness.context(Some(Target::Object(clouds)), &[item::RENAME]);
    assert_eq!(harness.renaming(), Some((Target::Object(clouds), "Clouds")));
    harness.input.trigger(&koebi_ui::TEXT_CANCEL);
    harness.frame();
    // Moon, not selected, is selected alone first, a step of its own.
    let steps = harness.steps();
    harness.context(Some(Target::Object(moon)), &[item::DELETE]);
    assert!(harness.document().graph().node(moon).is_none());
    assert_eq!(harness.steps_since(steps).len(), 2);
}

#[test]
fn the_layers_menu_sets_the_opacity_of_the_selected_objects_no_link_drives() {
    let mut sample = sample();
    let (sun, moon, tree) = (sample.sun, sample.moon, sample.tree);
    let doc = &mut sample.document;
    let float = doc.add_node(koebi_doc::kinds::float::KIND).unwrap();
    let driven = SocketRef::new(tree, path_object::OPACITY.index());
    doc.link(SocketRef::new(float, 0), driven).unwrap();
    let mut harness = Harness::new(sample.document).in_layers();
    harness.select_elsewhere(&[sun, moon, tree]);
    let steps = harness.steps();
    harness.context(Some(Target::Object(sun)), &[item::OPACITY, 3]);
    let shown = |harness: &Harness, object| {
        ops::opacity(harness.document(), object).map(|opacity| opacity.value)
    };
    assert_eq!(shown(&harness, sun), Some(0.25));
    assert_eq!(shown(&harness, moon), Some(0.25));
    assert_eq!(shown(&harness, tree), Some(0.0), "the link's");
    assert_eq!(harness.steps_since(steps), ["Opacity"]);
    // A link driving it, the object right-clicked alone has none to set.
    harness.select_elsewhere(&[]);
    harness.right_click(harness.row(Target::Object(tree), 0));
    for _ in 0..24 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
        assert_ne!(harness.view.menu.highlighted(), Some(item::OPACITY));
    }
}

#[test]
fn a_layer_that_is_no_object_is_renamed_from_its_menu() {
    let (mut document, page) = ops::new_document().unwrap();
    let inner = document.add_node(merge::KIND).unwrap();
    document
        .link(
            SocketRef::new(inner, merge::LAYER.index()),
            SocketRef::new(page.stack, merge::LAYERS.index()),
        )
        .unwrap();
    let mut harness = Harness::new(document).in_layers();
    harness.context(Some(Target::Layer(inner)), &[1]);
    assert_eq!(harness.renaming(), Some((Target::Layer(inner), "Merge")));
}

#[test]
fn rename_in_the_menu_of_what_an_object_holds_renames_the_object() {
    let holders = holders();
    let (square, fill) = (holders.square, holders.fill);
    let mut harness = Harness::new(holders.document).in_layers();
    harness.unfold(Target::Object(square));
    // Over Square's fill: the Layers menu of Square, whose row is renamed.
    let paint = Target::Paint {
        object: square,
        paint: fill,
    };
    harness.context(Some(paint), &[item::RENAME]);
    assert_eq!(harness.renaming(), Some((Target::Object(square), "Square")));
}

/// The labels the last frame of `harness` cut.
fn cut(harness: &Harness) -> Vec<String> {
    harness
        .state
        .truncated_labels()
        .map(str::to_owned)
        .collect()
}

#[test]
fn the_mode_s_dropdown_the_layers_menu_and_the_filter_cut_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            let sample = sample();
            let sun = sample.sun;
            let mut harness = Harness::new(sample.document).with_bar().in_layers();
            harness.click_widget(bar_part(bar::MODE_BUTTON));
            harness.frame();
            assert!(
                cut(&harness).is_empty(),
                "{code}, the modes: {:?}",
                cut(&harness)
            );
            // The Layers menu, its Blend Mode open.
            let mut harness = Harness::new(sample_document()).with_bar().in_layers();
            harness.right_click(harness.row(Target::Object(sun), 0));
            for _ in 0..24 {
                if harness.view.menu.highlighted() == Some(item::BLEND_MODE) {
                    break;
                }
                harness.input.trigger(&MENU_NEXT);
                harness.frame();
            }
            harness.input.trigger(&MENU_OPEN_SUBMENU);
            harness.frame();
            harness.frame();
            assert!(harness.view.menu.is_open());
            assert!(
                cut(&harness).is_empty(),
                "{code}, the menu: {:?}",
                cut(&harness)
            );
            // The filter's popup, without collections.
            let mut harness = Harness::new(sample_document()).with_bar().in_layers();
            harness.click_widget(bar_part(bar::FILTER_BUTTON));
            harness.frame();
            assert!(
                cut(&harness).is_empty(),
                "{code}, the filter: {:?}",
                cut(&harness)
            );
        });
    }
}

/// The sample's document alone.
fn sample_document() -> Document {
    sample().document
}

#[test]
fn the_rows_of_objects_in_sight_ask_for_their_previews_in_layers_mode() {
    let sample = sample();
    let (sun, moon, clouds) = (sample.sun, sample.moon, sample.clouds);
    // Three rows and a half of 48 in sight: the page's, the Moon's, the Sun's, the Clouds'.
    let harness = Harness::sized(sample.document, 168.0);
    assert_eq!(
        harness.previews.asked().count(),
        0,
        "Collections rows show icons"
    );
    let mut harness = harness.in_layers();
    let asked: Vec<NodeId> = harness.previews.asked().collect();
    assert_eq!(asked, [moon, sun, clouds]);
    // Unfolded, the Clouds' members lie below the view: theirs are not asked for.
    harness.unfold(Target::Object(clouds));
    harness.frame();
    let asked: Vec<NodeId> = harness.previews.asked().collect();
    assert_eq!(asked, [moon, sun, clouds]);
    // Back to Collections mode: none.
    harness.view.mode = Mode::Collections;
    harness.frame();
    assert_eq!(harness.previews.asked().count(), 0);
}

#[test]
fn steady_frames_in_layers_mode_allocate_nothing() {
    let sample = sample();
    let (sky, clouds) = (sample.sky, sample.clouds);
    let mut harness = Harness::new(sample.document).with_bar().in_layers();
    harness.unfold(Target::Object(clouds));
    harness.click(harness.row(Target::Object(sky), 0), Modifiers::NONE);
    harness
        .input
        .pointer_moved(harness.row(Target::Object(clouds), 0));
    for _ in 0..3 {
        harness.frame();
    }
    // Their previews drawn, as a window's GPU leaves them.
    harness
        .previews
        .pretend_drawn(koebi_render::ImageId::from_raw(1));
    harness.frame();
    assert!(
        harness.scene.image_count() > 0,
        "the rows show their previews"
    );
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of Layers mode allocates nothing");
}

#[test]
fn the_outliner_in_layers_mode_golden() {
    let Some(gpu) = koebi_testkit::gpu_or_skip("the_outliner_in_layers_mode_golden") else {
        return;
    };
    let mut offscreen = window::Offscreen::new(&gpu);
    let sample = sample();
    let (sky, tree, clouds) = (sample.sky, sample.tree, sample.clouds);
    let bar = Styles::resolve(&DesignSystem::new(&koebi_tokens::KOEBI).expect("a schema"))
        .workspace
        .top_bar_height;
    let mut harness = Harness::sized(sample.document, 240.0 - bar)
        .with_bar()
        .in_layers();
    // The page's stack top first, the Clouds open; Sky selected, Tree active with its dot.
    harness.unfold(Target::Object(clouds));
    harness.select_elsewhere(&[sky, tree]);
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
        "outliner_layers",
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}
