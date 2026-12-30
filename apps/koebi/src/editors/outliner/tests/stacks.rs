//! Dragging rows in Layers mode (#369): objects dropped above and below layers, into groups and
//! stacks of their own, back where they lay; drops refused before they fail; steady frames of a
//! drag.

use koebi_doc::SocketRef;
use koebi_doc::kinds::{instance_object, merge};
use koebi_doc::ops::{OpError, StackPlace};
use koebi_ui::DropPlace;

use super::super::stacks::{self, Moving};
use super::layers::{layers, layers_of, page_stack};
use super::parts::holders;
use super::*;

impl Harness {
    /// Presses the row at `from` and drags it to `to`.
    pub(super) fn drag_from(&mut self, from: Vec2, to: Vec2) {
        self.input
            .set_time(self.input.time() + Duration::from_secs(1));
        self.input.pointer_moved(from);
        self.frame();
        self.input.primary_button(true, from);
        self.frame();
        self.drag_on(to);
    }

    /// Drags the rows dragged on to `to`.
    fn drag_on(&mut self, to: Vec2) {
        self.input.pointer_moved(to);
        self.frame();
        self.frame();
    }

    /// Presses the row at `from`, drags it to `to` and drops it there.
    pub(super) fn drag_to(&mut self, from: Vec2, to: Vec2) {
        self.drag_from(from, to);
        self.drop_at(to);
    }

    /// Drops the rows dragged at `to`.
    fn drop_at(&mut self, to: Vec2) {
        self.input.primary_button(false, to);
        self.frame();
        self.frame();
    }

    /// The top edge of the first row showing `target`, or its bottom edge (`below`).
    pub(super) fn edge(&self, target: Target, below: bool) -> Vec2 {
        let offset = rows_height(&self.view, &self.design, &self.styles) * 0.4;
        let at = self.row(target, 0);
        Vec2::new(at.x, if below { at.y + offset } else { at.y - offset })
    }
}

#[test]
fn a_row_dropped_at_an_edge_goes_above_or_below_that_layer_in_one_step() {
    let sample = sample();
    let (sky, moon, sun, tree) = (sample.sky, sample.moon, sample.sun, sample.tree);
    let ground = ops::layers(&sample.document, page_stack(&sample.document))
        .nth(1)
        .map(|(_, layer)| layer)
        .expect("Ground, above Sky");
    let mut harness = Harness::new(sample.document).in_layers();
    let stack = page_stack(harness.document());
    let steps = harness.steps();
    // Sky, at the bottom, dropped on Moon's top edge: on top of the page.
    let (from, to) = (
        harness.row(Target::Object(sky), 0),
        harness.edge(Target::Object(moon), false),
    );
    harness.drag_to(from, to);
    assert_eq!(layers(harness.document(), stack).last(), Some(&sky));
    assert_eq!(harness.steps(), steps + 1);
    assert_eq!(
        harness.document().undo_labels().last(),
        Some("Move in Stack")
    );
    assert_eq!(outline(&harness.view.rows)[1], "  Sky");
    // Ground dropped on Tree's bottom edge: just below it. (Rows dragged up: those below the
    // row lifted rise into its place while it slides.)
    let (from, to) = (
        harness.row(Target::Object(ground), 0),
        harness.edge(Target::Object(tree), true),
    );
    harness.drag_to(from, to);
    let order = layers(harness.document(), stack);
    let at = |object| order.iter().position(|&layer| layer == object);
    assert_eq!(at(ground).map(|ground| ground + 1), at(tree));
    assert_eq!(order.last(), Some(&sky));
    // Each drop undoes in one step.
    harness.session.undo().unwrap();
    harness.session.undo().unwrap();
    harness.frame();
    let order = layers(harness.document(), stack);
    assert_eq!((order.first(), order.last()), (Some(&sky), Some(&moon)));
    assert_eq!(order[order.len() - 2], sun);
}

#[test]
fn a_row_dropped_on_a_group_goes_on_top_of_its_stack_where_it_lay() {
    let sample = sample();
    let (sky, clouds) = (sample.sky, sample.clouds);
    let mut harness = Harness::new(sample.document).in_layers();
    let world = koebi_doc::transforms::world(harness.document().graph(), sky);
    // Sky, from the bottom up to the group.
    let (from, to) = (
        harness.row(Target::Object(sky), 0),
        harness.row(Target::Object(clouds), 0),
    );
    harness.drag_to(from, to);
    let inside = ops::stack_in(harness.document(), clouds).unwrap();
    assert_eq!(layers(harness.document(), inside).last(), Some(&sky));
    let graph = harness.document().graph();
    assert!(koebi_doc::transforms::close(
        koebi_doc::transforms::world(graph, sky),
        world,
        1e-9
    ));
    // Its row lies in the group now.
    let rows = &harness.view.rows;
    let row = rows.of(key(rows, Target::Object(sky))).unwrap();
    assert_eq!(
        rows.at(row.container).unwrap().target,
        Target::Object(clouds)
    );
}

/// Where the rows of `dragged` in `rows` of `document` go for the pointer at `at`.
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

#[test]
fn drops_where_layers_lie_already_or_among_what_an_object_holds_are_settled() {
    let holders = holders();
    let (square, dot) = (holders.square, holders.dot);
    let document = &holders.document;
    let rows = layers_of(document);
    let row = |target| key(&rows, target);
    let place = |dragged: &[NodeId], at| place_of(&rows, document, dragged, at);
    let order = layers(document, holders.stack);
    assert_eq!(order.first(), Some(&square));
    // Just above the layer below it, where it lies: it goes home, changing nothing.
    let at = order.iter().position(|&object| object == dot).unwrap();
    let below_dot = row(Target::Object(order[at - 1]));
    let home = DropPlace::Before(below_dot);
    assert_eq!(place(&[dot], home), Some(home));
    // On Square's middle, Dot would clip inside it: Dot draws from Square, its parent.
    assert_eq!(
        place(&[dot], DropPlace::Into(row(Target::Object(square)))),
        None
    );
    // Beside Square's fill: below Square, at the bottom.
    let fill = Target::Paint {
        object: square,
        paint: holders.fill,
    };
    assert_eq!(
        place(&[dot], DropPlace::Before(row(fill))),
        Some(DropPlace::After(row(Target::Object(square))))
    );
}

#[test]
fn a_row_dragged_away_and_back_to_where_it_lay_goes_home_in_no_step() {
    let sample = sample();
    let (tree, moon) = (sample.tree, sample.moon);
    let mut harness = Harness::new(sample.document).in_layers();
    let stack = page_stack(harness.document());
    let (order, steps) = (layers(harness.document(), stack), harness.steps());
    // Onto Moon's top edge, then back onto the top edge of its own place, where the row below
    // it rose: above that row, where it lay.
    let (from, away, back) = (
        harness.row(Target::Object(tree), 0),
        harness.edge(Target::Object(moon), false),
        harness.edge(Target::Object(tree), false),
    );
    harness.drag_from(from, away);
    assert!(harness.view.current().is_dragging());
    harness.drag_on(back);
    harness.drop_at(back);
    assert_eq!(layers(harness.document(), stack), order);
    assert_eq!(harness.steps(), steps);
    assert!(!harness.view.current().is_dragging());
}

#[test]
fn a_row_dropped_on_a_stack_of_its_own_goes_on_its_top() {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let [a, b] = ["A", "B"].map(|name| {
        let object = ops::add_shape(doc, page.stack, shape.clone()).unwrap();
        ops::rename(doc, object, name).unwrap();
        object
    });
    // A Merge on top of the page's stack, holding B.
    let inner = doc.add_node(merge::KIND).unwrap();
    doc.link(
        SocketRef::new(inner, merge::LAYER.index()),
        SocketRef::new(page.stack, merge::LAYERS.index()),
    )
    .unwrap();
    ops::move_to_stack(doc, &[b], StackPlace::Top(inner)).unwrap();
    let mut harness = Harness::new(document).in_layers();
    let steps = harness.steps();
    // A, at the bottom, up onto the Merge's row.
    let (from, to) = (
        harness.row(Target::Object(a), 0),
        harness.row(Target::Layer(inner), 0),
    );
    harness.drag_to(from, to);
    assert_eq!(layers(harness.document(), inner), [b, a]);
    assert_eq!(harness.steps(), steps + 1);
}

#[test]
fn drops_that_would_loop_are_refused_before_the_drop_as_the_move_refuses_them() {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let [x, b] = ["X", "B"].map(|name| {
        let object = ops::add_shape(doc, page.stack, shape.clone()).unwrap();
        ops::rename(doc, object, name).unwrap();
        object
    });
    let group = ops::group(doc, &[x]).unwrap();
    // An instance showing the group, on the page; the group parented to B.
    let instance = doc.add_node(instance_object::KIND).unwrap();
    doc.link(
        SocketRef::new(group, koebi_doc::kinds::group_object::LAYER.index()),
        SocketRef::new(instance, instance_object::SOURCE.index()),
    )
    .unwrap();
    doc.link(
        SocketRef::new(instance, instance_object::LAYER.index()),
        SocketRef::new(page.stack, merge::LAYERS.index()),
    )
    .unwrap();
    ops::parent(doc, group, b).unwrap();
    let rows = layers_of(doc);
    let row = |object| key(&rows, Target::Object(object));
    let place = |dragged: NodeId, at| place_of(&rows, doc, &[dragged], at);
    // The instance into what it shows; B into the group under it, where it would lie under
    // itself.
    assert_eq!(place(instance, DropPlace::Into(row(group))), None);
    assert_eq!(place(instance, DropPlace::Before(row(x))), None);
    assert_eq!(place(b, DropPlace::Into(row(group))), None);
    assert_eq!(place(b, DropPlace::After(row(x))), None);
    // Elsewhere they go.
    let beside = DropPlace::Before(row(b));
    assert_eq!(place(instance, beside), Some(beside));
    let beside = DropPlace::After(row(instance));
    assert_eq!(place(b, beside), Some(beside));
    // As the move refuses them.
    let inside = ops::stack_in(doc, group).unwrap();
    for object in [instance, b] {
        let moved = ops::move_to_stack(doc, &[object], StackPlace::Top(inside));
        assert_eq!(moved, Err(OpError::Cycle), "{object:?}");
    }
}

#[test]
fn a_drop_under_itself_through_a_stack_a_page_and_a_group_share_is_refused() {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let [x, b] = [(), ()].map(|()| ops::add_shape(doc, page.stack, shape.clone()).unwrap());
    let group = ops::group(doc, &[x]).unwrap();
    ops::parent(doc, group, b).unwrap();
    // Another page's stack, drawn by that page first, is the group's content too: what enters
    // it lies under the group.
    let second = ops::add_page(doc).unwrap();
    doc.link(
        SocketRef::new(second.stack, merge::LAYER.index()),
        SocketRef::new(group, koebi_doc::kinds::group_object::CONTENT.index()),
    )
    .unwrap();
    let rows = layers_of(doc);
    let onto = DropPlace::Into(key(&rows, Target::Page(second.page)));
    assert_eq!(place_of(&rows, doc, &[b], onto), None);
    let moved = ops::move_to_stack(doc, &[b], StackPlace::Top(second.stack));
    assert_eq!(moved, Err(OpError::Cycle));
}

#[test]
fn what_a_drag_moves_is_worked_out_again_when_the_document_or_the_rows_change() {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
    let x = ops::add_shape(doc, page.stack, shape).unwrap();
    let group = ops::group(doc, &[x]).unwrap();
    let instance = doc.add_node(instance_object::KIND).unwrap();
    doc.link(
        SocketRef::new(instance, instance_object::LAYER.index()),
        SocketRef::new(page.stack, merge::LAYERS.index()),
    )
    .unwrap();
    let rows = layers_of(doc);
    let keys = [key(&rows, Target::Object(instance))];
    let into = DropPlace::Into(key(&rows, Target::Object(group)));
    // Worked out from rows built before: forgotten once they are built again.
    let mut moving = Moving::default();
    assert_eq!(
        stacks::place((&Rows::default(), doc), &mut moving, &keys, into, false),
        None
    );
    moving.forget();
    assert_eq!(
        stacks::place((&rows, doc), &mut moving, &keys, into, false),
        Some(into)
    );
    // The instance showing the group now, the same rows dragged: into the group it may not go.
    doc.link(
        SocketRef::new(group, koebi_doc::kinds::group_object::LAYER.index()),
        SocketRef::new(instance, instance_object::SOURCE.index()),
    )
    .unwrap();
    assert_eq!(
        stacks::place((&rows, doc), &mut moving, &keys, into, false),
        None
    );
}

#[test]
fn a_steady_frame_while_layers_are_dragged_allocates_nothing() {
    for selection in [false, true] {
        let sample = sample();
        let (sky, tree, moon) = (sample.sky, sample.tree, sample.moon);
        let mut harness = Harness::new(sample.document).in_layers();
        if selection {
            harness.select_elsewhere(&[sky, tree]);
            harness.frame();
        }
        let (from, to) = (
            harness.row(Target::Object(tree), 0),
            harness.edge(Target::Object(moon), false),
        );
        harness.drag_from(from, to);
        harness
            .input
            .set_time(harness.input.time() + Duration::from_secs(10));
        harness.frame();
        harness.frame();
        let list = harness.view.current();
        assert!(list.is_dragging());
        assert_eq!(list.dragged().len(), if selection { 2 } else { 1 });
        let (count, ()) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(
            count, 0,
            "a steady frame of a drag allocates nothing ({selection})"
        );
    }
}
