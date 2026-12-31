//! The Outliner's context menus: the right button opens the menu of what lies under the
//! pointer and selects nothing; each choice is one undo step, and acts on the row
//! right-clicked, with the selected ones of its kind when it is one of them.

use koebi_doc::kinds::page;
use koebi_doc::transforms;
use koebi_ui::{
    MENU_CHOOSE, MENU_CLOSE, MENU_NEXT, MENU_OPEN_SUBMENU, PointerButton, TEXT_CANCEL, TEXT_CONFIRM,
};

use super::*;

/// The items of the menus, by index.
mod item {
    pub(super) const ADD_COLLECTION: usize = 1;
    pub(super) const RENAME: usize = 2;
    pub(super) const ICON_COLOR: usize = 3;
    pub(super) const DELETE_COLLECTION: usize = 5;
    pub(super) const DELETE_HIERARCHY: usize = 6;
    pub(super) const SELECT: usize = 1;
    pub(super) const DESELECT: usize = 2;
    pub(super) const COPY: usize = 5;
    pub(super) const DELETE: usize = 8;
    pub(super) const MOVE_TO: usize = 10;
    pub(super) const REMOVE: usize = 11;
    pub(super) const NEW_COLLECTION: usize = 12;
    pub(super) const UNPARENT: usize = 14;
    pub(super) const DEFINE_PREVIEW: usize = 1;
    pub(super) const PAGE_RENAME: usize = 2;
    pub(super) const RESIZE: usize = 3;
    pub(super) const CLIP: usize = 4;
    /// In *Icon Color*.
    pub(super) const RED: usize = 1;
    pub(super) const GREEN: usize = 4;
    /// In *Resize*.
    pub(super) const A4_PORTRAIT: usize = 1;
}

impl Harness {
    /// A right click at `at`.
    pub(super) fn right_click(&mut self, at: Vec2) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(at);
        self.frame();
        self.input.button(PointerButton::Secondary, true, at);
        self.frame();
        self.input.button(PointerButton::Secondary, false, at);
        self.frame();
    }

    /// A right click on the first row showing `target` (`None`: the empty space below the
    /// rows), then the item at `path` of the menu it opens, chosen with the keys.
    #[track_caller]
    pub(super) fn context(&mut self, target: Option<Target>, path: &[usize]) {
        let at = target.map_or_else(|| self.below(), |target| self.row(target, 0));
        self.right_click(at);
        assert!(self.view.menu.is_open(), "{target:?} opens a menu");
        self.choose(path);
    }

    /// Chooses the item at `path` of the open menu with the keys.
    #[track_caller]
    pub(super) fn choose(&mut self, path: &[usize]) {
        for (depth, &item) in path.iter().enumerate() {
            for _ in 0..24 {
                if self.view.menu.highlighted() == Some(item) {
                    break;
                }
                self.input.trigger(&MENU_NEXT);
                self.frame();
            }
            assert_eq!(self.view.menu.highlighted(), Some(item), "at depth {depth}");
            let key = if depth + 1 == path.len() {
                &MENU_CHOOSE
            } else {
                &MENU_OPEN_SUBMENU
            };
            self.input.trigger(key);
            self.frame();
        }
        // An option leaves the menu open: out of its submenu, then of the menu.
        for _ in 0..path.len() {
            if self.view.menu.is_open() {
                self.input.trigger(&MENU_CLOSE);
                self.frame();
            }
        }
        assert!(!self.view.menu.is_open());
        // The rows are built again: a collection added is renamed.
        self.frame();
    }

    /// The empty space below the rows.
    fn below(&self) -> Vec2 {
        Vec2::new(self.rect.center().x, self.rect.max.y - 4.0)
    }

    /// The undo steps since `steps`, oldest first.
    pub(super) fn steps_since(&self, steps: usize) -> Vec<&str> {
        self.document().undo_labels().skip(steps).collect()
    }

    /// The collection inside `parent` named `name`.
    fn collection_named(&self, parent: Option<CollectionId>, name: &str) -> CollectionId {
        self.document()
            .collections()
            .children(parent)
            .find(|collection| collection.name == name)
            .map(|collection| collection.id)
            .expect("such a collection")
    }

    /// Leaves the name being typed as it was.
    fn cancel_rename(&mut self) {
        self.input.trigger(&TEXT_CANCEL);
        self.frame();
        assert_eq!(self.view.current().renaming(), None);
    }

    /// The row being renamed, and the name it starts with.
    pub(super) fn renaming(&self) -> Option<(Target, &str)> {
        let key = self.view.current().renaming()?;
        let row = self.view.rows.of(key)?;
        Some((row.target, self.view.current().rename_text()))
    }
}

/// `objects`, sorted.
fn sorted<const N: usize>(mut objects: [NodeId; N]) -> Vec<NodeId> {
    objects.sort_unstable();
    objects.to_vec()
}

#[test]
fn a_right_click_opens_the_menu_of_what_lies_there_and_selects_nothing() {
    let sample = sample();
    let (back, sun) = (sample.back, sample.sun);
    let page = ops::pages(&sample.document).next().unwrap();
    let mut harness = Harness::new(sample.document);
    let steps = harness.steps();
    for (target, title) in [
        (Some(Target::Collection(back)), "Collection"),
        (Some(Target::Object(sun)), "Object"),
        (Some(Target::Page(page)), "Page"),
        (Some(Target::Project), "Project"),
        (None, "Outliner"),
    ] {
        let at = target.map_or_else(|| harness.below(), |target| harness.row(target, 0));
        harness.right_click(at);
        assert_eq!(harness.view.menu.title(), Some(title), "{target:?}");
        assert!(harness.selected().is_empty() && harness.view.current().selected().count() == 0);
        // Escape closes it, choosing nothing.
        harness.input.trigger(&MENU_CLOSE);
        harness.frame();
        assert!(!harness.view.menu.is_open());
    }
    assert_eq!(harness.steps(), steps);
}

#[test]
fn a_menu_opens_over_what_its_own_kind_chose_last_only() {
    // Regression test: the menus shared their state, and the pointer opened over the item the
    // last one chose at the same place: Copy in an object's menu put it over a collection's
    // Delete.
    let sample = sample();
    let (back, sun) = (sample.back, sample.sun);
    let mut harness = Harness::new(sample.document);
    harness.context(Some(Target::Object(sun)), &[item::COPY]);
    harness.right_click(harness.row(Target::Collection(back), 0));
    harness.frame();
    assert_eq!(harness.view.menu.title(), Some("Collection"));
    assert_ne!(
        harness.view.menu.highlighted(),
        Some(item::DELETE_COLLECTION)
    );
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    // An object's menu opens over Copy again.
    harness.right_click(harness.row(Target::Object(sun), 0));
    harness.frame();
    assert_eq!(harness.view.menu.highlighted(), Some(item::COPY));
}

#[test]
fn a_collection_added_from_a_menu_is_named_at_once() {
    let sample = sample();
    let back = sample.back;
    let mut harness = Harness::new(sample.document).with_bar();
    let steps = harness.steps();
    harness.context(Some(Target::Collection(back)), &[item::ADD_COLLECTION]);
    assert_eq!(harness.steps_since(steps), ["Add Collection"]);
    let added = harness.collection_named(Some(back), "Collection 1");
    assert_eq!(
        harness.renaming(),
        Some((Target::Collection(added), "Collection 1"))
    );
    // The name typed is kept, in a step of its own.
    harness.input.typed("Mountains");
    harness.frame();
    harness.input.trigger(&TEXT_CONFIRM);
    harness.frame();
    assert_eq!(harness.collection_named(Some(back), "Mountains"), added);
    // The empty space and the project add at the top, numbered on.
    harness.context(None, &[item::ADD_COLLECTION]);
    harness.collection_named(None, "Collection 1");
    harness.cancel_rename();
    harness.context(Some(Target::Project), &[item::ADD_COLLECTION]);
    harness.collection_named(None, "Collection 2");
    assert_eq!(
        harness.steps_since(steps),
        [
            "Add Collection",
            "Rename Collection",
            "Add Collection",
            "Add Collection"
        ]
    );
}

#[test]
fn a_collection_menu_renames_and_colors_the_selected_collections_with_it() {
    let sample = sample();
    let (back, far, front) = (sample.back, sample.far, sample.front);
    let mut harness = Harness::new(sample.document);
    harness.context(Some(Target::Collection(front)), &[item::RENAME]);
    assert_eq!(
        harness.renaming(),
        Some((Target::Collection(front), "Front"))
    );
    harness.cancel_rename();
    let steps = harness.steps();
    harness.context(
        Some(Target::Collection(front)),
        &[item::ICON_COLOR, item::RED],
    );
    let color = |harness: &Harness, collection| {
        harness
            .document()
            .collections()
            .get(collection)
            .map(|c| c.color)
    };
    assert_eq!(color(&harness, front), Some(ColorTag::Red));
    // Front and Far selected: a right click on Far colors both, Back (unselected) aside.
    harness.click(harness.row(Target::Collection(front), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Collection(far), 0), PRIMARY);
    harness.context(
        Some(Target::Collection(far)),
        &[item::ICON_COLOR, item::GREEN],
    );
    assert_eq!(color(&harness, front), Some(ColorTag::Green));
    assert_eq!(color(&harness, far), Some(ColorTag::Green));
    assert_eq!(color(&harness, back), Some(ColorTag::Blue));
    // Selecting is a step of its own; each color is one.
    let colors = harness.steps_since(steps);
    assert_eq!(colors.first(), Some(&"Icon Color"));
    assert_eq!(colors.last(), Some(&"Icon Color"));
    // A right click on Back, not selected, colors it alone.
    harness.context(Some(Target::Collection(back)), &[item::ICON_COLOR, 0]);
    assert_eq!(color(&harness, back), Some(ColorTag::None));
    assert_eq!(color(&harness, front), Some(ColorTag::Green));
}

#[test]
fn deleting_a_collection_moves_up_what_it_holds_and_its_hierarchy_takes_it() {
    let sample = sample();
    let (back, far, front, sky) = (sample.back, sample.far, sample.front, sample.sky);
    let mut harness = Harness::new(sample.document);
    let hill = harness.members(far)[0];
    let ground = harness
        .members(back)
        .into_iter()
        .find(|&object| object != sky)
        .unwrap();
    let steps = harness.steps();
    harness.context(Some(Target::Collection(far)), &[item::DELETE_COLLECTION]);
    assert!(harness.document().collections().get(far).is_none());
    assert_eq!(harness.members(back), sorted([sky, ground, hill]));
    // Back and what only it holds go; Sky stays in Front.
    harness.context(Some(Target::Collection(back)), &[item::DELETE_HIERARCHY]);
    assert_eq!(
        harness.steps_since(steps),
        ["Delete Collection", "Delete Hierarchy"]
    );
    let graph = harness.document().graph();
    assert!(graph.node(ground).is_none() && graph.node(hill).is_none());
    assert!(graph.node(sky).is_some());
    assert!(harness.members(front).contains(&sky));
    // A selected collection deleted leaves the selection.
    harness.click(harness.row(Target::Collection(front), 0), Modifiers::NONE);
    assert_eq!(harness.document().selection().collections(), [front]);
    harness.context(Some(Target::Collection(front)), &[item::DELETE_COLLECTION]);
    assert_eq!(harness.document().selection().collections(), []);
    assert_eq!(harness.document().collections().iter().count(), 0);
}

#[test]
fn deleting_nested_collections_selected_together_takes_each_once() {
    for hierarchy in [false, true] {
        let sample = sample();
        let (back, far, front, sky) = (sample.back, sample.far, sample.front, sample.sky);
        let mut harness = Harness::new(sample.document);
        let hill = harness.members(far)[0];
        harness.click(harness.row(Target::Collection(far), 0), Modifiers::NONE);
        harness.click(harness.row(Target::Collection(back), 0), PRIMARY);
        let steps = harness.steps();
        let path = if hierarchy {
            [item::DELETE_HIERARCHY]
        } else {
            [item::DELETE_COLLECTION]
        };
        harness.context(Some(Target::Collection(far)), &path);
        assert_eq!(harness.steps(), steps + 1, "{hierarchy}");
        let document = harness.document();
        let left: Vec<CollectionId> = document.collections().iter().map(|c| c.id).collect();
        assert_eq!(left, [front], "{hierarchy}");
        assert_eq!(document.selection().collections(), []);
        // Moved up to the top, Hill lies in no collection; with the hierarchy, it is gone.
        assert_eq!(document.graph().node(hill).is_none(), hierarchy);
        assert!(document.graph().node(sky).is_some());
    }
}

#[test]
fn a_collection_added_inside_a_folded_one_unfolds_it_to_be_named() {
    let sample = sample();
    let (back, far) = (sample.back, sample.far);
    let mut harness = Harness::new(sample.document);
    for folded in [back, far] {
        let key = harness.key(Target::Collection(folded));
        harness.view.list.set_folded(key, true);
    }
    harness.frame();
    harness.context(Some(Target::Collection(back)), &[item::ADD_COLLECTION]);
    let added = harness.collection_named(Some(back), "Collection 1");
    assert_eq!(
        harness.renaming(),
        Some((Target::Collection(added), "Collection 1"))
    );
    let list = &harness.view.list;
    assert!(!list.is_folded(harness.key(Target::Collection(back))));
    assert!(!list.is_folded(harness.key(Target::Project)));
    // What it does not lie in stays folded.
    assert!(list.is_folded(harness.key(Target::Collection(far))));
}

#[test]
fn an_object_menu_selects_deselects_and_moves_the_object_or_the_selection() {
    let sample = sample();
    let (far, front, sky, sun, moon) = (
        sample.far,
        sample.front,
        sample.sky,
        sample.sun,
        sample.moon,
    );
    let mut harness = Harness::new(sample.document);
    harness.select_elsewhere(&[moon]);
    // Select adds it, the active one staying; Deselect takes it out.
    harness.context(Some(Target::Object(sun)), &[item::SELECT]);
    assert_eq!(harness.selected(), sorted([sun, moon]));
    assert_eq!(harness.active(), Some(moon));
    harness.context(Some(Target::Object(sun)), &[item::DESELECT]);
    assert_eq!(harness.selected(), [moon]);
    // Sun, not selected, moves alone into Far; Moon, selected, stays in none.
    let steps = harness.steps();
    harness.context(Some(Target::Object(sun)), &[item::MOVE_TO, 1]);
    let collections_of = |harness: &Harness, object| {
        let mut ids: Vec<CollectionId> = harness
            .document()
            .collections()
            .of(object)
            .map(|c| c.id)
            .collect();
        ids.sort_unstable();
        ids
    };
    assert_eq!(collections_of(&harness, sun), [far]);
    assert_eq!(collections_of(&harness, moon), []);
    // Sky and Sun selected: both leave every collection for Front.
    harness.select_elsewhere(&[sky, sun]);
    let steps_after_select = harness.steps();
    harness.context(Some(Target::Object(sky)), &[item::MOVE_TO, 2]);
    assert_eq!(collections_of(&harness, sky), [front]);
    assert_eq!(collections_of(&harness, sun), [front]);
    harness.context(Some(Target::Object(sun)), &[item::REMOVE]);
    assert!(collections_of(&harness, sky).is_empty() && collections_of(&harness, sun).is_empty());
    assert_eq!(
        harness.steps_since(steps_after_select),
        ["Move to Collection", "Remove from Collections"]
    );
    assert_eq!(harness.steps_since(steps)[0], "Move to Collection");
    // The selection stays as it was.
    assert_eq!(harness.selected(), sorted([sky, sun]));
}

#[test]
fn a_new_collection_from_the_selection_lies_beside_the_row_and_is_named_at_once() {
    let sample = sample();
    let (front, tree, sun) = (sample.front, sample.tree, sample.sun);
    let mut harness = Harness::new(sample.document);
    harness.select_elsewhere(&[tree, sun]);
    let steps = harness.steps();
    // Tree's row lies in Front: the new collection too, holding both, out of Front.
    harness.context(Some(Target::Object(tree)), &[item::NEW_COLLECTION]);
    assert_eq!(
        harness.steps_since(steps),
        ["New Collection from Selection"]
    );
    let added = harness.collection_named(Some(front), "Collection 1");
    assert_eq!(harness.members(added), sorted([tree, sun]));
    assert!(!harness.members(front).contains(&tree));
    assert_eq!(
        harness.renaming(),
        Some((Target::Collection(added), "Collection 1"))
    );
}

#[test]
fn unparenting_from_a_menu_keeps_each_object_in_its_place() {
    let sample = sample();
    let (tree, leaf) = (sample.tree, sample.leaf);
    let mut harness = Harness::new(sample.document);
    harness.unfold(Target::Object(tree));
    let world = |harness: &Harness| transforms::world(harness.document().graph(), leaf);
    let before = world(&harness);
    let steps = harness.steps();
    harness.context(Some(Target::Object(leaf)), &[item::UNPARENT]);
    assert_eq!(harness.steps_since(steps), ["Unparent"]);
    let graph = harness.document().graph();
    assert_eq!(transforms::parent(graph, leaf), None);
    assert!(graph.node(tree).is_some());
    assert_eq!(world(&harness), before);
}

#[test]
fn an_operation_of_the_selection_selects_an_object_right_clicked_alone_first() {
    let sample = sample();
    let (sun, moon, sky) = (sample.sun, sample.moon, sample.sky);
    let mut harness = Harness::new(sample.document);
    harness.select_elsewhere(&[sun]);
    let steps = harness.steps();
    // Moon is not selected: it is deleted, not Sun.
    harness.context(Some(Target::Object(moon)), &[item::DELETE]);
    assert_eq!(harness.steps_since(steps), ["Select", "Delete"]);
    let graph = harness.document().graph();
    assert!(graph.node(moon).is_none() && graph.node(sun).is_some());
    // Sun and Sky selected, a right click on Sky copies both, the selection as it was.
    harness.select_elsewhere(&[sun, sky]);
    let steps = harness.steps();
    harness.context(Some(Target::Object(sky)), &[item::COPY]);
    assert_eq!(harness.steps(), steps);
    assert!(harness.session.clipboard().objects().is_some());
    assert_eq!(harness.selected(), sorted([sun, sky]));
}

#[test]
fn what_the_menu_offers_on_the_selection_runs_once_the_object_is_selected_alone() {
    // The menu dims these as their operations would, once the object is selected alone:
    // they need only something selected in Object mode.
    let sample = sample();
    let sun = sample.sun;
    let mut session = Session::new(sample.document);
    let mut alone = session.selection().clone();
    alone.clear();
    alone.select(sun);
    session.select(Owner(1), alone).unwrap();
    for action in [
        &crate::operations::object::copies::CUT,
        &crate::operations::object::copies::COPY,
        &crate::operations::object::copies::DUPLICATE,
        &crate::operations::object::DELETE,
    ] {
        assert!(crate::operations::polls(action, &session), "{}", action.id);
    }
}

#[test]
fn a_page_menu_defines_the_preview_renames_resizes_and_clips() {
    let sample = sample();
    let page = ops::pages(&sample.document).next().unwrap();
    let mut harness = Harness::new(sample.document);
    harness.context(Some(Target::Page(page)), &[item::DEFINE_PREVIEW, 0]);
    assert_eq!(harness.zone, Some(PreviewZone::Page(page)));
    harness.context(Some(Target::Page(page)), &[item::PAGE_RENAME]);
    assert_eq!(harness.renaming(), Some((Target::Page(page), "Page 1")));
    harness.cancel_rename();
    let steps = harness.steps();
    harness.context(Some(Target::Page(page)), &[item::RESIZE, item::A4_PORTRAIT]);
    harness.context(Some(Target::Page(page)), &[item::CLIP]);
    assert_eq!(
        harness.steps_since(steps),
        ["Resize page", "Clip Contents to Page"]
    );
    let node = harness
        .document()
        .graph()
        .typed::<page::Page>(page)
        .unwrap();
    assert_eq!(node.get(page::SIZE), Vector::new(210.0, 297.0));
    assert!(node.get(page::CLIP));
}

#[test]
fn a_page_opens_no_menu_and_keeps_its_name_when_the_module_manages_the_pages() {
    let sample = sample();
    let (page, sun) = (ops::pages(&sample.document).next().unwrap(), sample.sun);
    let mut harness = Harness::new(sample.document);
    harness.capabilities = crate::modules::Capabilities {
        has_pages: false,
        ..crate::modules::Capabilities::CORE
    };
    harness.right_click(harness.row(Target::Page(page), 0));
    assert!(!harness.view.menu.is_open());
    harness.double_click(harness.row(Target::Page(page), 0));
    assert_eq!(harness.renaming(), None);
    // Its objects keep their menus.
    harness.right_click(harness.row(Target::Object(sun), 0));
    assert_eq!(harness.view.menu.title(), Some("Object"));
    harness.input.trigger(&MENU_CLOSE);
    harness.frame();
    // The person managing the pages renames it with a double click.
    harness.capabilities = crate::modules::Capabilities::CORE;
    harness.double_click(harness.row(Target::Page(page), 0));
    assert_eq!(harness.renaming(), Some((Target::Page(page), "Page 1")));
    harness.cancel_rename();
}

#[test]
fn nothing_runs_from_a_menu_while_another_editor_holds_a_gesture() {
    let sample = sample();
    let back = sample.back;
    let mut harness = Harness::new(sample.document);
    harness.session.begin(Owner(1), "Move").unwrap();
    harness.right_click(harness.row(Target::Collection(back), 0));
    assert!(harness.view.menu.is_open());
    // Every item is dimmed: the keys highlight none.
    for _ in 0..8 {
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
        assert_eq!(harness.view.menu.highlighted(), None);
    }
}

#[test]
fn a_steady_frame_with_a_menu_open_allocates_nothing() {
    let sample = sample();
    let sun = sample.sun;
    let mut harness = Harness::new(sample.document);
    harness.right_click(harness.row(Target::Object(sun), 0));
    // Move to Collection open, its collections listed.
    for _ in 0..24 {
        if harness.view.menu.highlighted() == Some(item::MOVE_TO) {
            break;
        }
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_OPEN_SUBMENU);
    harness.frame();
    harness.frame();
    assert!(harness.view.menu.is_open());
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of a menu allocates nothing");
}

#[test]
fn a_collection_s_menu_in_the_outliner_golden() {
    // Back's menu, Icon Color open: each tag's folder in its color, Back's blue chosen, the
    // rows under the menus as they were.
    let name = "outliner_collection_menu";
    let Some(gpu) = koebi_testkit::gpu_or_skip(name) else {
        return;
    };
    let mut offscreen = window::Offscreen::new(&gpu);
    let sample = sample();
    let back = sample.back;
    let mut harness = Harness::sized(sample.document, 240.0);
    harness.right_click(harness.row(Target::Collection(back), 0));
    for _ in 0..8 {
        if harness.view.menu.highlighted() == Some(item::ICON_COLOR) {
            break;
        }
        harness.input.trigger(&MENU_NEXT);
        harness.frame();
    }
    harness.input.trigger(&MENU_OPEN_SUBMENU);
    for _ in 0..2 {
        harness.frame();
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
    }
    assert!(harness.view.menu.is_open());
    let image = offscreen.render(&mut harness);
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    koebi_testkit::assert_golden_at(
        &root.join("tests").join("golden"),
        &std::env::temp_dir().join("koebi-golden-failures"),
        name,
        &image,
        koebi_testkit::Tolerance::new(3, 8),
    );
    gpu.assert_no_validation_errors();
}
