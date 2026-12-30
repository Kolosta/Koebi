//! What objects hold (#360): an instance's linked data, a path object's paints top first and
//! their marks, listed under their objects and with them, folded at first, selecting their
//! objects (and marks), and the Linked Data menu.

use koebi_doc::kinds::{instance_object, path_object};
use koebi_doc::marks::{MarkObject, MarkShape, StrokeMark};
use koebi_doc::session::MarkRef;
use koebi_doc::{Selection, SocketRef};
use koebi_ui::PointerButton;

use super::super::filter::{Filter, Kinds, Listing, State};
use super::super::look::items;
use super::super::{Style, drag};
use super::*;

/// The items of the Linked Data menu, by index.
pub(super) const SELECT_ORIGINAL: usize = 1;
pub(super) const SELECT_LINKED: usize = 2;
pub(super) const MAKE_SINGLE: usize = 3;

/// What [`holders`] made, by name.
pub(super) struct Holders {
    pub(super) document: Document,
    /// The page's stack, where the objects lie.
    pub(super) stack: NodeId,
    pub(super) square: NodeId,
    pub(super) fill: NodeId,
    pub(super) stroke: NodeId,
    pub(super) dot: NodeId,
    pub(super) echo: NodeId,
}

impl Holders {
    /// The circle mark, then the empty one.
    pub(super) fn marks(&self) -> [MarkRef; 2] {
        [0, 1].map(|index| MarkRef {
            stroke: self.stroke,
            index,
        })
    }
}

/// A document whose Square holds its fill, a stroke on top of it with a circle mark and an
/// empty mark, and Dot, its child; Echo is an instance of Square.
pub(super) fn holders() -> Holders {
    let (mut document, page) = ops::new_document().unwrap();
    let doc = &mut document;
    let add = |doc: &mut Document, name: &str| {
        let object =
            ops::add_shape(doc, page.stack, Shape::Rectangle(Vector::new(10.0, 10.0))).unwrap();
        ops::rename(doc, object, name).unwrap();
        object
    };
    let square = add(doc, "Square");
    let dot = add(doc, "Dot");
    ops::parent(doc, dot, square).unwrap();
    let fill = ops::paints(doc, square).next().unwrap();
    let stroke = ops::add_stroke(doc, square).unwrap();
    let circle = StrokeMark {
        objects: vec![MarkObject::from_shape(MarkShape::Circle)],
        ..StrokeMark::default()
    };
    ops::add_mark(doc, stroke, circle).unwrap();
    let empty = StrokeMark {
        at: 0.5,
        ..StrokeMark::default()
    };
    ops::add_mark(doc, stroke, empty).unwrap();
    let echo = ops::duplicate_linked(doc, &[square], Vector::new(20.0, 0.0)).unwrap()[0].copy;
    ops::rename(doc, echo, "Echo").unwrap();
    ops::rename(doc, page.page, "Page 1").unwrap();
    Holders {
        document,
        stack: page.stack,
        square,
        fill,
        stroke,
        dot,
        echo,
    }
}

/// The labels of the rows listed, indented two spaces a level, as the list shows them.
fn labels(harness: &Harness) -> Vec<String> {
    let style = Style::resolve(&harness.design);
    let mut shown = Vec::new();
    let view = &harness.view;
    items(
        &view.rows,
        &view.listing,
        harness.document(),
        &style,
        false,
        &mut shown,
    );
    shown
        .iter()
        .map(|item| format!("{}{}", "  ".repeat(usize::from(item.depth)), item.label))
        .collect()
}

/// What `filter` and `search` list of `document`.
fn listed(document: &Document, filter: Filter, search: &str) -> Vec<Target> {
    let mut rows = Rows::default();
    rows.build(document, Mode::Collections.layout(filter.collections()));
    let mut listing = Listing::default();
    listing.list(&rows, document, (filter, search), None);
    listing
        .listed()
        .iter()
        .filter_map(|listed| rows.at(listed.row))
        .map(|row| row.target)
        .collect()
}

impl Harness {
    fn folded(&self, target: Target) -> bool {
        self.view.current().is_folded(self.key(target))
    }

    fn marks(&self) -> Vec<MarkRef> {
        self.document().selection().marks().to_vec()
    }
}

#[test]
fn what_an_object_holds_lists_under_it_top_first_before_its_children() {
    let holders = holders();
    let harness = Harness::new(holders.document);
    assert_eq!(
        labels(&harness),
        [
            "Project",
            "  Echo",
            "    Square",
            "  Square",
            "    Stroke",
            "      Circle",
            "      Empty Mark",
            "    Fill",
            "    Dot",
            "      Fill",
            "  Page 1",
        ]
    );
    // The linked data names what the instance shows.
    let linked = Target::Linked {
        instance: holders.echo,
        source: holders.square,
    };
    assert!(harness.view.rows.of(harness.key(linked)).is_some());
}

#[test]
fn objects_holding_rows_start_folded_then_keep_the_folds_asked() {
    let holders = holders();
    let (square, dot, echo) = (holders.square, holders.dot, holders.echo);
    let mut harness = Harness::new(holders.document);
    for object in [square, dot, echo] {
        assert!(harness.folded(Target::Object(object)), "{object:?}");
    }
    assert!(!harness.folded(Target::Project));
    let stroke = Target::Paint {
        object: square,
        paint: holders.stroke,
    };
    assert!(!harness.folded(stroke));
    // Unfolded, Square stays so while the rows are built again; Dot, met already, stays
    // folded; an object added starts folded.
    harness.unfold(Target::Object(square));
    let page = ops::pages(harness.document()).next().unwrap();
    let stack = ops::page_stack(harness.document(), page).unwrap();
    let late = harness
        .session
        .run("Add", |document| {
            ops::add_shape(document, stack, Shape::Rectangle(Vector::new(4.0, 4.0)))
        })
        .unwrap();
    harness.frame();
    assert!(!harness.folded(Target::Object(square)));
    assert!(harness.folded(Target::Object(dot)));
    assert!(harness.folded(Target::Object(late)));
}

#[test]
fn a_mark_coming_or_going_builds_the_rows_again() {
    let holders = holders();
    let stroke = holders.stroke;
    let mut harness = Harness::new(holders.document);
    let marks = |harness: &Harness| {
        let rows = harness.view.rows.rows();
        rows.iter()
            .filter(|row| matches!(row.target, Target::Mark { .. }))
            .count()
    };
    assert_eq!(marks(&harness), 2);
    harness
        .session
        .run("Add mark", |document| {
            ops::add_mark(document, stroke, StrokeMark::default())
        })
        .unwrap();
    harness.frame();
    assert_eq!(marks(&harness), 3);
    harness.session.undo().unwrap();
    harness.frame();
    assert_eq!(marks(&harness), 2);
}

#[test]
fn the_rows_of_what_an_object_holds_select_it_and_a_mark_s_its_mark() {
    let holders = holders();
    let [circle, empty] = holders.marks();
    let (square, fill) = (holders.square, holders.fill);
    let mut harness = Harness::new(holders.document);
    harness.unfold(Target::Object(square));
    // A paint's row selects its object, whose rows show it.
    let fill = Target::Paint {
        object: square,
        paint: fill,
    };
    harness.click(harness.row(fill, 0), Modifiers::NONE);
    harness.frame();
    assert_eq!(harness.selected(), [square]);
    assert_eq!(harness.active(), Some(square));
    assert_eq!(harness.rows_selected(Target::Object(square)), [true]);
    assert_eq!(harness.rows_selected(fill), [false]);
    // A mark's row selects its mark too, and shows it; the primary modifier adds another.
    let [circle_row, empty_row] = [circle, empty].map(|mark| Target::Mark {
        object: square,
        mark,
    });
    harness.click(harness.row(circle_row, 0), Modifiers::NONE);
    harness.frame();
    assert_eq!(harness.marks(), [circle]);
    assert_eq!(harness.selected(), [square]);
    assert_eq!(harness.rows_selected(circle_row), [true]);
    harness.click(harness.row(empty_row, 0), PRIMARY);
    assert_eq!(harness.marks(), [circle, empty]);
    // The object's row deselected deselects it, with its marks.
    harness.click(harness.row(Target::Object(square), 0), PRIMARY);
    assert_eq!(harness.selected(), []);
    assert_eq!(harness.marks(), []);
    // What another editor selects shows: a mark's row with its object's.
    let mut selection = Selection::default();
    selection.select(square);
    selection.select_mark(empty);
    harness.session.select(Owner(1), selection).unwrap();
    harness.frame();
    assert_eq!(harness.rows_selected(empty_row), [true]);
    assert_eq!(harness.rows_selected(circle_row), [false]);
}

#[test]
fn what_an_object_holds_lists_with_it_and_no_search_finds_it() {
    let holders = holders();
    let document = &holders.document;
    let parts = |targets: &[Target]| targets.iter().filter(|t| t.part().is_some()).count();
    // Six: Echo's linked data, Square's stroke, two marks and fill, Dot's fill.
    assert_eq!(parts(&listed(document, Filter::default(), "")), 6);
    let objects = Filter {
        kinds: Kinds::ALL.with(Kinds::OBJECTS, false),
        ..Filter::default()
    };
    assert_eq!(parts(&listed(document, objects, "")), 0);
    // Only what the objects kept hold.
    let mut selected = document.clone();
    let mut selection = Selection::default();
    selection.select(holders.dot);
    selected.select(selection, "Select");
    let state = Filter {
        state: State::Selected,
        ..Filter::default()
    };
    let kept = listed(&selected, state, "");
    assert_eq!(parts(&kept), 1);
    assert!(kept.contains(&Target::Paint {
        object: holders.dot,
        paint: ops::paints(&selected, holders.dot).next().unwrap(),
    }));
    // Echo's linked data bears Square's name, which a search finds only on Square's row.
    let found = listed(document, Filter::default(), "square");
    assert_eq!(parts(&found), 0);
    assert!(found.contains(&Target::Object(holders.square)));
    assert!(!found.contains(&Target::Object(holders.echo)));
}

#[test]
fn the_rows_of_what_an_object_holds_rename_drag_and_switch_nothing() {
    let holders = holders();
    let (square, fill) = (holders.square, holders.fill);
    let mut harness = Harness::new(holders.document);
    harness.unfold(Target::Object(square));
    let fill = Target::Paint {
        object: square,
        paint: fill,
    };
    harness.double_click(harness.row(fill, 0));
    assert_eq!(harness.renaming(), None);
    assert!(!drag::can_drag(&harness.view.rows, harness.key(fill)));
    assert!(drag::can_drag(
        &harness.view.rows,
        harness.key(Target::Object(square))
    ));
    // No eye at its end: a click there selects the row, which is selected already.
    let steps = harness.steps();
    harness.click(harness.toggle(fill, 0.0), Modifiers::NONE);
    assert_eq!(harness.steps_since(steps), Vec::<&str>::new());
    assert_eq!(harness.selected(), [square]);
}

#[test]
fn the_linked_data_s_menu_selects_the_original_what_shows_it_or_makes_it_single() {
    let holders = holders();
    let (square, echo) = (holders.square, holders.echo);
    let linked = Target::Linked {
        instance: echo,
        source: square,
    };
    let mut harness = Harness::new(holders.document);
    harness.unfold(Target::Object(echo));
    harness.right_click(harness.row(linked, 0));
    assert_eq!(harness.view.menu.title(), Some("Linked Data"));
    let steps = harness.steps();
    harness.choose(&[SELECT_ORIGINAL]);
    assert_eq!(harness.selected(), [square]);
    assert_eq!(harness.active(), Some(square));
    harness.context(Some(linked), &[SELECT_LINKED]);
    let mut both = vec![square, echo];
    both.sort_unstable();
    assert_eq!(harness.selected(), both);
    assert_eq!(harness.active(), Some(square));
    assert_eq!(harness.steps_since(steps), ["Select", "Select"]);
    // Made single, Echo draws its own copy: its linked data goes, its paints come.
    harness.context(Some(linked), &[MAKE_SINGLE]);
    assert_eq!(harness.steps_since(steps).last(), Some(&"Make Single"));
    let document = harness.document();
    assert!(
        document
            .graph()
            .typed::<path_object::PathObject>(echo)
            .is_some()
    );
    let rows = harness.view.rows.rows();
    assert!(!rows.iter().any(|row| row.target == linked));
    let paints = rows
        .iter()
        .filter(|row| matches!(row.target, Target::Paint { object, .. } if object == echo))
        .count();
    assert_eq!(paints, 2);
}

#[test]
fn make_single_makes_every_selected_instance_that_can_be_single_in_one_step() {
    let mut holders = holders();
    let (square, echo) = (holders.square, holders.echo);
    let doc = &mut holders.document;
    let [again, shifted] = [10.0, 20.0]
        .map(|y| ops::duplicate_linked(doc, &[square], Vector::new(0.0, y)).unwrap()[0].copy);
    // Shifted shows Square placed in the world: it cannot be made single as it shows.
    doc.link(
        SocketRef::new(square, path_object::LAYER.index()),
        SocketRef::new(shifted, instance_object::SOURCE.index()),
    )
    .unwrap();
    let mut harness = Harness::new(holders.document);
    harness.select_elsewhere(&[echo, again, shifted]);
    harness.unfold(Target::Object(echo));
    let steps = harness.steps();
    let linked = Target::Linked {
        instance: echo,
        source: square,
    };
    harness.context(Some(linked), &[MAKE_SINGLE]);
    assert_eq!(harness.steps_since(steps), ["Make Single"]);
    let graph = harness.document().graph();
    let single = |object| graph.typed::<path_object::PathObject>(object).is_some();
    assert!(single(echo) && single(again));
    assert!(!single(shifted));
}

#[test]
fn a_paint_s_or_a_mark_s_row_opens_its_object_s_menu() {
    let holders = holders();
    let square = holders.square;
    let [circle, _] = holders.marks();
    let mut harness = Harness::new(holders.document);
    harness.unfold(Target::Object(square));
    let rows = [
        Target::Paint {
            object: square,
            paint: holders.fill,
        },
        Target::Mark {
            object: square,
            mark: circle,
        },
    ];
    for row in rows {
        let at = harness.row(row, 0);
        harness.input.pointer_moved(at);
        harness.frame();
        for down in [true, false] {
            harness.input.button(PointerButton::Secondary, down, at);
            harness.frame();
        }
        assert_eq!(harness.view.menu.title(), Some("Object"), "{row:?}");
        // Select, on the object.
        harness.choose(&[1]);
        assert_eq!(harness.selected(), [square]);
        harness.select_elsewhere(&[]);
    }
}

#[test]
fn steady_frames_showing_what_objects_hold_allocate_nothing() {
    let holders = holders();
    let [circle, _] = holders.marks();
    let (square, echo) = (holders.square, holders.echo);
    let mut harness = Harness::new(holders.document);
    harness.unfold(Target::Object(square));
    harness.unfold(Target::Object(echo));
    let mark = Target::Mark {
        object: square,
        mark: circle,
    };
    harness.click(harness.row(mark, 0), Modifiers::NONE);
    harness.input.pointer_moved(harness.row(mark, 0));
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame showing marks allocates nothing");
}
