//! Dragging rows in Collections mode: objects move into collections or out to the project,
//! linked with the primary modifier; collections move into collections, never inside
//! themselves; a drop that changes nothing is refused. Each drop is one undo step.

use koebi_ui::{DropPlace, Landing, RowSummary, SummaryPart};

use super::super::drag;
use super::super::rows::Kind;
use super::*;
use crate::editors::objects::ObjectKind;

impl Harness {
    /// Presses the row at `from`, drags it to `to`, `modifiers` held from then on, and drops
    /// it there.
    fn drag(&mut self, from: Vec2, to: Vec2, modifiers: Modifiers) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(from);
        self.frame();
        self.input.primary_button(true, from);
        self.frame();
        self.input.set_modifiers(modifiers);
        self.input.pointer_moved(to);
        self.frame();
        self.frame();
        self.input.primary_button(false, to);
        self.frame();
        self.input.set_modifiers(Modifiers::NONE);
        self.frame();
    }

    /// The objects collection `id` holds.
    pub(super) fn members(&self, id: CollectionId) -> Vec<NodeId> {
        let collection = self
            .document()
            .collections()
            .get(id)
            .expect("the collection");
        collection.members.iter().copied().collect()
    }

    /// The collection collection `id` lies in.
    fn parent(&self, id: CollectionId) -> Option<CollectionId> {
        let collection = self
            .document()
            .collections()
            .get(id)
            .expect("the collection");
        collection.parent
    }

    /// The label of the last undo step.
    fn last_step(&self) -> Option<&str> {
        self.document().undo_labels().last()
    }
}

/// The rows of `document` in Collections mode, and the key of the `nth` row showing a target.
fn rows_of(document: &Document) -> (Rows, impl Fn(&Rows, Target, usize) -> u64) {
    let mut rows = Rows::default();
    rows.build(document, Layout::Collections);
    let key = |rows: &Rows, target: Target, nth: usize| {
        rows.rows()
            .iter()
            .filter(|row| row.target == target)
            .nth(nth)
            .expect("such a row")
            .key
    };
    (rows, key)
}

#[test]
fn an_object_dropped_on_a_row_moves_into_the_collection_that_row_lies_in() {
    let sample = sample();
    let (front, sun, leaf) = (sample.front, sample.sun, sample.leaf);
    let mut harness = Harness::new(sample.document);
    harness.unfold(Target::Object(sample.tree));
    let steps = harness.steps();
    // Sun, in no collection, dropped on Leaf, which lies under Tree in Front.
    let (from, to) = (
        harness.row(Target::Object(sun), 0),
        harness.row(Target::Object(leaf), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert!(harness.members(front).contains(&sun));
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(harness.last_step(), Some("Move to Collection"));
    // Its row is in Front, among its members by name; none is left at the top.
    let outline = outline(&harness.view.rows);
    let at = |name: &str| outline.iter().position(|row| row == name);
    let sun_row = at("    Sun").expect("Sun's row in Front");
    assert!(at("  Front") < Some(sun_row) && Some(sun_row) < at("    Tree"));
    assert_eq!(at("  Sun"), None);
    // One step undoes it.
    harness.session.undo().unwrap();
    harness.frame();
    assert!(!harness.members(front).contains(&sun));
}

#[test]
fn the_primary_modifier_links_and_the_object_stays_where_it_was() {
    let sample = sample();
    let (back, front, tree, sky) = (sample.back, sample.front, sample.tree, sample.sky);
    let mut harness = Harness::new(sample.document);
    let (from, to) = (
        harness.row(Target::Object(tree), 0),
        harness.row(Target::Collection(back), 0),
    );
    harness.drag(from, to, PRIMARY);
    assert!(harness.members(back).contains(&tree));
    assert!(harness.members(front).contains(&tree));
    assert_eq!(harness.last_step(), Some("Link to Collection"));
    // Without it, Sky dragged from Back into Front, which holds it already, leaves Back.
    let (from, to) = (
        harness.row(Target::Object(sky), 0),
        harness.row(Target::Collection(front), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert!(!harness.members(back).contains(&sky));
    assert!(harness.members(front).contains(&sky));
    assert_eq!(harness.last_step(), Some("Move to Collection"));
}

#[test]
fn an_object_dropped_in_the_project_leaves_the_collection_it_was_dragged_from() {
    let sample = sample();
    let (back, front, sky, sun) = (sample.back, sample.front, sample.sky, sample.sun);
    let mut harness = Harness::new(sample.document);
    // Sky's second row, in Front, dropped on Sun at the top.
    let (from, to) = (
        harness.row(Target::Object(sky), 1),
        harness.row(Target::Object(sun), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert!(!harness.members(front).contains(&sky));
    assert!(harness.members(back).contains(&sky));
    assert_eq!(harness.last_step(), Some("Move to Project"));
}

#[test]
fn collections_move_into_collections_or_to_the_top() {
    let sample = sample();
    let (back, far, front, sun) = (sample.back, sample.far, sample.front, sample.sun);
    let mut harness = Harness::new(sample.document);
    let steps = harness.steps();
    let (from, to) = (
        harness.row(Target::Collection(far), 0),
        harness.row(Target::Collection(front), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert_eq!(harness.parent(far), Some(front));
    assert_eq!(harness.last_step(), Some("Move Collection"));
    // Dropped among the objects in none, it goes to the top.
    let (from, to) = (
        harness.row(Target::Collection(far), 0),
        harness.row(Target::Object(sun), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert_eq!(harness.parent(far), None);
    assert_eq!(harness.parent(back), None);
    assert_eq!(harness.steps(), steps + 2);
}

#[test]
fn a_collection_never_goes_inside_itself_and_a_drop_changing_nothing_is_refused() {
    let sample = sample();
    let (back, far, front, sky, tree) = (
        sample.back,
        sample.far,
        sample.front,
        sample.sky,
        sample.tree,
    );
    let document = &sample.document;
    let (rows, key) = rows_of(document);
    let place = |dragged: Target, nth: usize, at: DropPlace| {
        drag::place(&rows, document, false, &[key(&rows, dragged, nth)], at)
    };
    let into = |target: Target| DropPlace::Into(key(&rows, target, 0));
    // Back into Far, which it holds; Far after Hill, in Far, or into itself.
    assert_eq!(
        place(Target::Collection(back), 0, into(Target::Collection(far))),
        None
    );
    let far_at = rows
        .index_of(key(&rows, Target::Collection(far), 0))
        .expect("Far's row");
    let hill = rows.rows()[far_at + 1];
    assert_eq!(rows.name(&hill), "Hill");
    assert_eq!(
        place(Target::Collection(far), 0, DropPlace::After(hill.key)),
        None
    );
    assert_eq!(
        place(Target::Collection(far), 0, into(Target::Collection(far))),
        None
    );
    // Far where it is already, in Back.
    assert_eq!(
        place(Target::Collection(far), 0, into(Target::Collection(back))),
        None
    );
    // Tree beside Sky, both in Front: nothing; Sky from Front into Back, which holds it too,
    // leaves Front; linked, it goes nowhere new.
    let sky_in_front = key(&rows, Target::Object(sky), 1);
    assert_eq!(
        place(Target::Object(tree), 0, DropPlace::Before(sky_in_front)),
        None
    );
    assert_eq!(
        place(Target::Object(sky), 1, into(Target::Collection(back))),
        Some(into(Target::Collection(back)))
    );
    assert_eq!(
        drag::place(
            &rows,
            document,
            true,
            &[sky_in_front],
            into(Target::Collection(back))
        ),
        None
    );
    // Nothing lies beside the project; a drop beside a row goes into what that row lies in.
    assert_eq!(
        place(
            Target::Object(tree),
            0,
            DropPlace::Before(key(&rows, Target::Project, 0))
        ),
        None
    );
    assert_eq!(
        place(
            Target::Object(sample.sun),
            0,
            DropPlace::After(sky_in_front)
        ),
        Some(into(Target::Collection(front)))
    );
}

#[test]
fn a_refused_drop_takes_no_step_and_pages_and_the_project_do_not_drag() {
    let sample = sample();
    let (sky, tree, front) = (sample.sky, sample.tree, sample.front);
    let mut harness = Harness::new(sample.document);
    let steps = harness.steps();
    // Tree onto Sky, both in Front.
    let (from, to) = (
        harness.row(Target::Object(tree), 0),
        harness.row(Target::Object(sky), 1),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert_eq!(harness.steps(), steps);
    assert!(!harness.view.current().is_dragging());
    let rows = &harness.view.rows;
    let page = rows
        .rows()
        .iter()
        .find(|row| matches!(row.target, Target::Page(_)))
        .map(|row| row.key)
        .expect("a page's row");
    assert!(!drag::can_drag(rows, page));
    assert!(!drag::can_drag(rows, harness.key(Target::Project)));
    assert!(drag::can_drag(rows, harness.key(Target::Object(tree))));
    assert!(drag::can_drag(rows, harness.key(Target::Collection(front))));
}

#[test]
fn a_dragged_selection_moves_every_object_it_carries_in_one_step() {
    let sample = sample();
    let (back, sun, moon) = (sample.back, sample.sun, sample.moon);
    let mut harness = Harness::new(sample.document);
    harness.click(harness.row(Target::Object(sun), 0), Modifiers::NONE);
    harness.click(harness.row(Target::Object(moon), 0), PRIMARY);
    let steps = harness.steps();
    let (from, to) = (
        harness.row(Target::Object(sun), 0),
        harness.row(Target::Collection(back), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert!(harness.members(back).contains(&sun));
    assert!(harness.members(back).contains(&moon));
    assert_eq!(harness.steps(), steps + 1);
    // The selection stays.
    let mut both = [sun, moon];
    both.sort_unstable();
    assert_eq!(harness.selected(), both);
}

#[test]
fn a_single_row_lands_where_its_name_and_what_it_lies_under_put_it() {
    let sample = sample();
    let document = &sample.document;
    let (rows, key) = rows_of(document);
    let into = |id: CollectionId| DropPlace::Into(key(&rows, Target::Collection(id), 0));
    let landing = |link: bool, dragged: Target, into: DropPlace| {
        drag::landing(&rows, document, link, key(&rows, dragged, 0), into)
    };
    // Sun into Front: between Sky and Tree, its row at the top leaving.
    assert_eq!(
        landing(false, Target::Object(sample.sun), into(sample.front)),
        Landing::moved(DropPlace::Before(key(
            &rows,
            Target::Object(sample.tree),
            0
        )))
    );
    // Far into Front, which holds no collection: before its first member.
    assert_eq!(
        landing(false, Target::Collection(sample.far), into(sample.front)),
        Landing::moved(DropPlace::Before(key(&rows, Target::Object(sample.sky), 1)))
    );
    // Leaf, under Tree, linked into Back: right in Back, after Far and Ground, before Sky;
    // its row under Tree stays.
    assert_eq!(
        landing(true, Target::Object(sample.leaf), into(sample.back)),
        Landing {
            at: Some(DropPlace::Before(key(&rows, Target::Object(sample.sky), 0))),
            leaves: false
        }
    );
    // Moved out of Front, Leaf's row under Tree stays too: Front still holds Tree.
    assert!(!landing(false, Target::Object(sample.leaf), into(sample.back)).leaves);
    // Into Front, which shows it already, Sky's row from Back opens no room.
    assert_eq!(
        landing(false, Target::Object(sample.sky), into(sample.front)).at,
        None
    );
}

#[test]
fn an_object_dragged_through_several_rows_leaves_each_of_their_collections() {
    let sample = sample();
    let (back, front, sky) = (sample.back, sample.front, sample.sky);
    let mut harness = Harness::new(sample.document);
    // Sky selected, both its rows go: dropped on Back, its row in Front leaves Front (#360).
    harness.click(harness.row(Target::Object(sky), 0), Modifiers::NONE);
    let steps = harness.steps();
    let (from, to) = (
        harness.row(Target::Object(sky), 0),
        harness.row(Target::Collection(back), 0),
    );
    harness.drag(from, to, Modifiers::NONE);
    assert!(harness.members(back).contains(&sky));
    assert!(!harness.members(front).contains(&sky));
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn a_drop_anywhere_on_a_collection_s_row_goes_into_it() {
    let sample = sample();
    let document = &sample.document;
    let (rows, key) = rows_of(document);
    let front = key(&rows, Target::Collection(sample.front), 0);
    let sun = key(&rows, Target::Object(sample.sun), 0);
    let far = key(&rows, Target::Collection(sample.far), 0);
    for place in [DropPlace::Before(front), DropPlace::After(front)] {
        assert_eq!(
            drag::place(&rows, document, false, &[sun], place),
            Some(DropPlace::Into(front))
        );
        assert_eq!(
            drag::place(&rows, document, false, &[far], place),
            Some(DropPlace::Into(front))
        );
    }
}

#[test]
fn a_row_shown_already_under_what_it_lies_under_opens_no_room() {
    let mut sample = sample();
    // Back holds Tree too, so Leaf, its child, shows under it there.
    ops::link_to_collection(&mut sample.document, sample.back, sample.tree).unwrap();
    let document = &sample.document;
    let (rows, key) = rows_of(document);
    let outline = outline(&rows);
    let at = |name: &str| outline.iter().position(|row| row == name);
    assert!(at("    Tree").is_some_and(|tree| at("      Leaf") == Some(tree + 1)));
    let into_back = DropPlace::Into(key(&rows, Target::Collection(sample.back), 0));
    let leaf = key(&rows, Target::Object(sample.leaf), 1);
    for link in [false, true] {
        assert_eq!(
            drag::landing(&rows, document, link, leaf, into_back).at,
            None
        );
    }
}

#[test]
fn a_loose_object_linked_into_a_collection_leaves_the_top() {
    let sample = sample();
    let document = &sample.document;
    let (rows, key) = rows_of(document);
    let into_front = DropPlace::Into(key(&rows, Target::Collection(sample.front), 0));
    let sun = key(&rows, Target::Object(sample.sun), 0);
    assert!(drag::landing(&rows, document, true, sun, into_front).leaves);
    // A member linked into another collection keeps its row.
    let sky = key(&rows, Target::Object(sample.sky), 0);
    assert!(!drag::landing(&rows, document, true, sky, into_front).leaves);
}

#[test]
fn the_pill_counts_by_kind_and_an_object_dragged_through_two_rows_once() {
    let sample = sample();
    let (rows, key) = rows_of(&sample.document);
    // Far, Sky through its rows in Back and Front, Tree and the Clouds, in display order.
    let dragged = [
        key(&rows, Target::Collection(sample.far), 0),
        key(&rows, Target::Object(sample.sky), 0),
        key(&rows, Target::Object(sample.sky), 1),
        key(&rows, Target::Object(sample.tree), 0),
        key(&rows, Target::Object(sample.clouds), 0),
    ];
    let icon_of = |kind| match kind {
        Kind::Collection(_) => koebi_icons::objects::FOLDER,
        Kind::Object(ObjectKind::Group) => koebi_icons::objects::SHAPE_CATEGORY,
        _ => koebi_icons::curves::BEZIER,
    };
    let (mut carried, mut summary) = (drag::Carried::new(), RowSummary::default());
    drag::summarize(&rows, &dragged, icon_of, (&mut carried, &mut summary));
    let part = |icon, count| SummaryPart {
        icon,
        count,
        selected: false,
    };
    assert_eq!(
        summary.parts().collect::<Vec<_>>(),
        [
            part(koebi_icons::objects::FOLDER, 1),
            part(koebi_icons::curves::BEZIER, 2),
            part(koebi_icons::objects::SHAPE_CATEGORY, 1),
        ]
    );
}

#[test]
fn a_steady_frame_while_a_row_is_dragged_allocates_nothing() {
    let sample = sample();
    let (back, sun) = (sample.back, sample.sun);
    let mut harness = Harness::new(sample.document);
    let (from, to) = (
        harness.row(Target::Object(sun), 0),
        harness.row(Target::Collection(back), 0),
    );
    harness.input.pointer_moved(from);
    harness.frame();
    harness.input.primary_button(true, from);
    harness.frame();
    harness.input.pointer_moved(to);
    harness.frame();
    // The row's place closes and the room opens where it lands.
    harness.frame();
    harness
        .input
        .set_time(harness.input.time() + Duration::from_secs(10));
    harness.frame();
    harness.frame();
    assert!(harness.view.current().is_dragging());
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of a drag allocates nothing");
    assert_eq!(harness.state.redraw_at(), None);
}

#[test]
fn a_steady_frame_while_a_selection_is_dragged_allocates_nothing() {
    let sample = sample();
    let (back, sky, tree) = (sample.back, sample.sky, sample.tree);
    let mut harness = Harness::new(sample.document);
    harness.select_elsewhere(&[sky, tree]);
    harness.frame();
    let (from, to) = (
        harness.row(Target::Object(tree), 0),
        harness.row(Target::Collection(back), 0),
    );
    harness.input.pointer_moved(from);
    harness.frame();
    harness.input.primary_button(true, from);
    harness.frame();
    harness.input.pointer_moved(to);
    harness.frame();
    harness.frame();
    // Sky's two rows and Tree's travel in the pill.
    assert_eq!(harness.view.current().dragged().len(), 3);
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of a drag allocates nothing");
}
