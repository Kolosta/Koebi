//! Paints across a selection: a paint's place, its family and its rank top first; reading an
//! input of the paints at a place, one value or mixed, from the paints of the lead's kind; and
//! setting, following a swatch, adding, removing, muting and moving at a place, each in one
//! step, leaving what holds another kind there alone.

use koebi_core::LinearRgba;
use koebi_doc::kinds::{self, fill, path_object};
use koebi_doc::ops::{
    self, NewPaint, OpError, PaintFamily, PaintPlace, PaintTargets, Shape, SharedInput,
};
use koebi_doc::{Document, Edit, KindRef, NodeId, SocketRef, SocketType, Value};
use koebi_geom::Vector;

const TEAL: LinearRgba = LinearRgba::new(0.0, 0.4, 0.5, 1.0);
const RED: LinearRgba = LinearRgba::new(0.8, 0.1, 0.1, 1.0);

/// The fills' top place.
const TOP_FILL: PaintPlace = PaintPlace {
    family: PaintFamily::Fills,
    rank: 0,
};

/// The strokes' top place.
const TOP_STROKE: PaintPlace = PaintPlace {
    family: PaintFamily::Strokes,
    rank: 0,
};

/// The fills' place `rank`.
const fn fills(rank: usize) -> PaintPlace {
    PaintPlace {
        family: PaintFamily::Fills,
        rank,
    }
}

/// The output of a fill passing its color through.
fn color_out(paint: NodeId) -> SocketRef {
    let index = fill::KIND.pass_through_of(fill::COLOR.index());
    SocketRef::new(paint, index.expect("a fill passes its color through"))
}

/// The color input of fill `paint`.
fn color_in(paint: NodeId) -> SocketRef {
    SocketRef::new(paint, fill::COLOR.index())
}

/// A document of one page holding `N` squares side by side, each with its fill.
fn document<const N: usize>() -> (Document, [NodeId; N]) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = core::array::from_fn(|index| {
        let shape = Shape::Rectangle(Vector::new(20.0, 20.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
        #[allow(clippy::cast_precision_loss, reason = "a few squares")]
        let x = 40.0 * index as f64;
        ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
        object
    });
    (doc, objects)
}

/// The paints of `object`, bottom first.
fn paints(doc: &Document, object: NodeId) -> Vec<NodeId> {
    ops::paints(doc, object).collect()
}

/// The paints at `place` in `targets`, as an editor keeps them.
fn found(doc: &Document, targets: &PaintTargets<'_>, place: PaintPlace) -> Vec<NodeId> {
    ops::paints_at(doc, targets, place)
        .map(|(_, paint)| paint)
        .collect()
}

/// The color fill `paint` holds as its own.
fn own_color(doc: &Document, paint: NodeId) -> Option<&Value> {
    doc.graph().node(paint)?.input(fill::COLOR.index())
}

/// The top fill of `object`.
fn top_fill(doc: &Document, object: NodeId) -> NodeId {
    ops::paint_at(doc, object, TOP_FILL).expect("a fill")
}

#[test]
fn a_place_is_a_rank_in_its_family_top_first_whatever_lies_between() {
    let (mut doc, [square]) = document();
    let bottom = paints(&doc, square)[0];
    let line = ops::add_stroke(&mut doc, square).unwrap();
    let top = ops::add_fill(&mut doc, square).unwrap();
    assert_eq!(paints(&doc, square), [bottom, line, top]);
    assert_eq!(ops::place_of(&doc, square, top), Some(fills(0)));
    assert_eq!(ops::place_of(&doc, square, bottom), Some(fills(1)));
    assert_eq!(ops::place_of(&doc, square, line), Some(TOP_STROKE));
    assert_eq!(ops::paint_at(&doc, square, fills(1)), Some(bottom));
    assert_eq!(ops::paint_at(&doc, square, fills(2)), None);
    assert_eq!(ops::family_len(&doc, square, PaintFamily::Fills), 2);
    // A paint feeding it twice counts twice, and shows at its top place.
    let output = SocketRef::new(bottom, fill::PAINT.index());
    doc.link(output, SocketRef::new(square, path_object::PAINTS.index()))
        .unwrap();
    assert_eq!(ops::family_len(&doc, square, PaintFamily::Fills), 3);
    assert_eq!(ops::place_of(&doc, square, bottom), Some(fills(0)));
    assert_eq!(ops::paint_at(&doc, square, fills(2)), Some(bottom));
    // What paints nothing has no family, nor place.
    assert_eq!(PaintFamily::of_node(&doc, square), None);
    assert_eq!(ops::place_of(&doc, square, square), None);
}

#[test]
fn every_kind_giving_a_paint_has_a_family() {
    // A Switch of paints passes on the paint it chooses, of whichever family that is.
    for kind in (kinds::ALL.iter()).filter(|kind| kinds::switch::FAMILY.type_of(kind).is_none()) {
        let paints = (0..kind.output_count())
            .any(|index| kind.output_type(index) == Some(SocketType::Paint));
        let family = PaintFamily::of(&KindRef::Static(kind));
        assert_eq!(family.is_some(), paints, "{}", kind.id);
    }
}

#[test]
fn an_input_reads_the_lead_s_value_and_whether_another_paint_of_its_kind_differs() {
    let (mut doc, [first, second, third]) = document();
    for object in [first, second] {
        let paint = top_fill(&doc, object);
        ops::set_property(&mut doc, paint, fill::COLOR.index(), Value::Color(TEAL)).unwrap();
    }
    // The third's top fill is of another kind: it is left out.
    ops::add_instanced_fill(&mut doc, third).unwrap();
    let objects = [first, second, third];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let color = fill::COLOR.index();
    let read = |doc: &Document, targets: &PaintTargets<'_>| {
        ops::input_of(doc, &found(doc, targets, TOP_FILL), color).expect("the lead's fill")
    };
    assert_eq!(
        read(&doc, &targets),
        SharedInput {
            value: Value::Color(TEAL),
            is_mixed: false,
            is_driven: false,
            followed: None,
        }
    );
    let pairs: Vec<_> = ops::paints_at(&doc, &targets, TOP_FILL).collect();
    let fill_of = |object| (object, top_fill(&doc, object));
    assert_eq!(pairs, [fill_of(first), fill_of(second)]);
    // Another color makes it mixed; the lead's shows.
    let paint = top_fill(&doc, second);
    ops::set_property(&mut doc, paint, color, Value::Color(RED)).unwrap();
    let mixed = read(&doc, &targets);
    assert_eq!((mixed.value, mixed.is_mixed), (Value::Color(TEAL), true));
    // The second leading, its own shows.
    let led = PaintTargets {
        lead: second,
        objects: &objects,
    };
    assert_eq!(read(&doc, &led).value, Value::Color(RED));
    // A link driving the lead's color: what it shows, and driven.
    let lead = top_fill(&doc, first);
    doc.link(color_out(paint), color_in(lead)).unwrap();
    let driven = read(&doc, &targets);
    assert_eq!(driven.value, Value::Color(RED));
    assert!(driven.is_driven && !driven.is_mixed);
    // The third leading, the instanced fill's kind decides: alone of it.
    let alone = PaintTargets {
        lead: third,
        objects: &objects,
    };
    assert_eq!(found(&doc, &alone, TOP_FILL).len(), 1);
    // A place the lead holds nothing at reads nothing.
    assert_eq!(found(&doc, &targets, fills(1)), []);
    assert_eq!(ops::input_of(&doc, &[], color), None);
}

#[test]
fn setting_an_input_sets_every_paint_there_in_one_step_and_leaves_a_driven_one() {
    let (mut doc, [first, second, third]) = document();
    let driver = ops::add_fill(&mut doc, third).unwrap();
    let driven = top_fill(&doc, second);
    let color = fill::COLOR.index();
    doc.link(color_out(driver), color_in(driven)).unwrap();
    // The lead among the others counts once.
    let objects = [second, first, third];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let before = own_color(&doc, top_fill(&doc, first)).cloned();
    let steps = doc.undo_labels().count();
    let red = Value::Color(RED);
    let set = ops::set_input_at(&mut doc, &targets, TOP_FILL, color, &red).unwrap();
    // The lead's, the third's top fill; the second's, driven, keeps its link and own value.
    assert_eq!(set, 2);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    assert_eq!(own_color(&doc, top_fill(&doc, first)), Some(&red));
    assert_eq!(own_color(&doc, driver), Some(&red));
    assert_eq!(doc.graph().links_into(color_in(driven)).len(), 1);
    assert!(doc.undo());
    assert_eq!(own_color(&doc, top_fill(&doc, first)).cloned(), before);
    // A value of another type changes nothing, and is no step.
    let steps = doc.undo_labels().count();
    let wrong = ops::set_input_at(&mut doc, &targets, TOP_FILL, color, &Value::Float(1.0));
    assert!(wrong.is_err());
    assert_eq!(own_color(&doc, top_fill(&doc, first)).cloned(), before);
    assert_eq!(doc.undo_labels().count(), steps);
    // Every input driven: nothing set, no step.
    let alone = PaintTargets {
        lead: second,
        objects: &[second],
    };
    let set = ops::set_input_at(&mut doc, &alone, TOP_FILL, color, &red).unwrap();
    assert_eq!((set, doc.undo_labels().count()), (0, steps));
}

#[test]
fn colors_following_one_swatch_recolor_it_and_others_are_freed() {
    let (mut doc, [first, second, third]) = document();
    let brand = ops::add_swatch(&mut doc, "Brand", TEAL).unwrap();
    let color = fill::COLOR.index();
    for object in [first, second] {
        let paint = top_fill(&doc, object);
        ops::follow_swatch(&mut doc, paint, color, brand).unwrap();
    }
    let objects = [first, second];
    let both = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let read = |doc: &Document, targets: &PaintTargets<'_>| {
        ops::input_of(doc, &found(doc, targets, TOP_FILL), color).expect("a fill")
    };
    // Followed, the color is edited: the swatch.
    let shared = read(&doc, &both);
    assert_eq!((shared.followed, shared.is_driven), (Some(brand), false));
    let red = Value::Color(RED);
    assert_eq!(
        ops::set_input_at(&mut doc, &both, TOP_FILL, color, &red),
        Ok(2)
    );
    assert_eq!(
        doc.swatches().get(brand).map(|swatch| swatch.color),
        Some(RED)
    );
    assert_eq!(read(&doc, &both).followed, Some(brand));
    // With the third, which follows none: each takes the color as its own.
    let all = [first, second, third];
    let targets = PaintTargets {
        lead: first,
        objects: &all,
    };
    assert_eq!(read(&doc, &targets).followed, None);
    let teal = Value::Color(TEAL);
    assert_eq!(
        ops::set_input_at(&mut doc, &targets, TOP_FILL, color, &teal),
        Ok(3)
    );
    assert_eq!(
        doc.swatches().get(brand).map(|swatch| swatch.color),
        Some(RED)
    );
    for object in all {
        let paint = top_fill(&doc, object);
        assert_eq!(ops::followed_swatch(&doc, paint, color), None);
        assert_eq!(own_color(&doc, paint), Some(&teal));
    }
    // Picked for all, in one step; freed all, in one step, keeping the swatch's color.
    let steps = doc.undo_labels().count();
    assert_eq!(
        ops::follow_swatch_at(&mut doc, &targets, TOP_FILL, color, brand),
        Ok(3)
    );
    assert_eq!(read(&doc, &targets).followed, Some(brand));
    assert_eq!(
        ops::free_colors_at(&mut doc, &targets, TOP_FILL, color),
        Ok(3)
    );
    assert_eq!(doc.undo_labels().count(), steps + 2);
    let shared = read(&doc, &targets);
    assert_eq!((shared.value, shared.followed), (Value::Color(RED), None));
}

#[test]
fn editing_a_vector_s_part_keeps_each_paint_s_other_part_in_one_step() {
    let (mut doc, [first, second]) = document();
    let spacing = kinds::instanced_fill::SPACING.index();
    let dots = [first, second].map(|object| ops::add_instanced_fill(&mut doc, object).unwrap());
    for (paint, y) in dots.into_iter().zip([10.0, 30.0]) {
        ops::set_property(&mut doc, paint, spacing, Value::Vector(Vector::new(5.0, y))).unwrap();
    }
    let objects = [first, second];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let steps = doc.undo_labels().count();
    let x_of = |value: &Value| match value {
        Value::Vector(vector) => Some(Value::Vector(Vector::new(8.0, vector.y))),
        _ => None,
    };
    let set = ops::edit_input_at(&mut doc, &targets, TOP_FILL, spacing, x_of).unwrap();
    assert_eq!((set, doc.undo_labels().count()), (2, steps + 1));
    let own = |paint: NodeId| doc.graph().node(paint).unwrap().input(spacing).cloned();
    assert_eq!(own(dots[0]), Some(Value::Vector(Vector::new(8.0, 10.0))));
    assert_eq!(own(dots[1]), Some(Value::Vector(Vector::new(8.0, 30.0))));
    // Nothing made of a value: nothing set, no step.
    let set = ops::edit_input_at(&mut doc, &targets, TOP_FILL, spacing, |_| None).unwrap();
    assert_eq!((set, doc.undo_labels().count()), (0, steps + 1));
}

#[test]
fn a_number_a_swatch_drives_is_driven_not_followed() {
    // Regression test (#399): a Swatch node driving a number counted as a swatch it followed,
    // so its field was edited, freeing it from a swatch it never followed.
    let (mut doc, [first, second]) = document();
    let brand = ops::add_swatch(&mut doc, "Brand", TEAL).unwrap();
    let paints = [first, second].map(|object| top_fill(&doc, object));
    ops::follow_swatch(&mut doc, paints[0], fill::COLOR.index(), brand).unwrap();
    // The Swatch node the first color follows drives both opacities, by its luminance.
    let link = doc.graph().links_into(color_in(paints[0]))[0];
    let from = doc.graph().link_of(link).expect("the swatch's link").from;
    let opacity = fill::OPACITY.index();
    for paint in paints {
        doc.link(from, SocketRef::new(paint, opacity)).unwrap();
    }
    assert_eq!(ops::followed_swatch(&doc, paints[0], opacity), None);
    let objects = [first, second];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let shared = ops::input_of(&doc, &found(&doc, &targets, TOP_FILL), opacity).unwrap();
    assert_eq!((shared.followed, shared.is_driven), (None, true));
    // Setting it leaves both links: nothing set, no step.
    let steps = doc.undo_labels().count();
    let half = Value::Float(0.5);
    let set = ops::set_input_at(&mut doc, &targets, TOP_FILL, opacity, &half).unwrap();
    assert_eq!((set, doc.undo_labels().count()), (0, steps));
    for paint in paints {
        let into = SocketRef::new(paint, opacity);
        assert_eq!(doc.graph().links_into(into).len(), 1);
    }
}

#[test]
fn adding_removing_and_muting_at_a_place_edit_every_path_object_in_one_step() {
    let (mut doc, [first, second]) = document();
    let group = ops::group(&mut doc, &[second]).unwrap();
    let objects = [first, second, group];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let steps = doc.undo_labels().count();
    let place = ops::add_paints(&mut doc, &targets, NewPaint::Stroke).unwrap();
    assert_eq!(place, TOP_STROKE);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    let strokes: Vec<NodeId> = [first, second]
        .map(|object| ops::paint_at(&doc, object, TOP_STROKE).expect("a stroke"))
        .to_vec();
    assert_ne!(strokes[0], strokes[1]);
    // Muted then painted again, each in one step; muted already, no step.
    assert_eq!(
        ops::mute_paints_at(&mut doc, &targets, TOP_STROKE, true),
        Ok(2)
    );
    let is_muted = |doc: &Document, node| doc.graph().node(node).unwrap().is_muted();
    assert!(strokes.iter().all(|&node| is_muted(&doc, node)));
    assert_eq!(
        ops::mute_paints_at(&mut doc, &targets, TOP_STROKE, true),
        Ok(0)
    );
    assert_eq!(
        ops::mute_paints_at(&mut doc, &targets, TOP_STROKE, false),
        Ok(2)
    );
    assert_eq!(doc.undo_labels().count(), steps + 3);
    // Removed in one step, every node with them.
    assert_eq!(ops::remove_paints_at(&mut doc, &targets, TOP_STROKE), Ok(2));
    assert_eq!(doc.undo_labels().count(), steps + 4);
    assert!(strokes.iter().all(|&node| doc.graph().node(node).is_none()));
    let place = ops::add_paints(&mut doc, &targets, NewPaint::InstancedFill).unwrap();
    assert_eq!(place, TOP_FILL);
    // The lead holding nothing at a place, or no path object: nothing changes, no step.
    let steps = doc.undo_labels().count();
    assert_eq!(
        ops::remove_paints_at(&mut doc, &targets, TOP_STROKE),
        Err(OpError::WrongKind(first))
    );
    let led_by_group = PaintTargets {
        lead: group,
        objects: &objects,
    };
    assert_eq!(
        ops::add_paints(&mut doc, &led_by_group, NewPaint::Fill),
        Err(OpError::WrongKind(group))
    );
    let missing = NodeId(u64::MAX);
    let led_by_nothing = PaintTargets {
        lead: missing,
        objects: &objects,
    };
    assert_eq!(
        ops::mute_paints_at(&mut doc, &led_by_nothing, TOP_FILL, true),
        Err(OpError::NoNode(missing))
    );
    assert_eq!(doc.undo_labels().count(), steps);
}

#[test]
fn what_holds_another_kind_at_the_place_is_left_alone() {
    let (mut doc, [first, second]) = document();
    let dots = ops::add_instanced_fill(&mut doc, second).unwrap();
    let before = paints(&doc, second);
    let objects = [first, second];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    ops::add_fill(&mut doc, first).unwrap();
    assert_eq!(
        ops::mute_paints_at(&mut doc, &targets, TOP_FILL, true),
        Ok(1)
    );
    assert!(!doc.graph().node(dots).unwrap().is_muted());
    assert_eq!(ops::move_paints_at(&mut doc, &targets, TOP_FILL, 1), Ok(1));
    assert_eq!(paints(&doc, second), before);
    assert_eq!(ops::remove_paints_at(&mut doc, &targets, TOP_FILL), Ok(1));
    assert_eq!(paints(&doc, second), before);
}

#[test]
fn a_paint_two_objects_share_is_muted_once_and_removed_from_both() {
    let (mut doc, [first, second]) = document();
    let shared = top_fill(&doc, first);
    let paints_of = SocketRef::new(second, path_object::PAINTS.index());
    doc.apply(Edit::RemoveNode(top_fill(&doc, second))).unwrap();
    doc.link(SocketRef::new(shared, fill::PAINT.index()), paints_of)
        .unwrap();
    let objects = [first, second];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    assert_eq!(found(&doc, &targets, TOP_FILL), [shared, shared]);
    assert_eq!(
        ops::mute_paints_at(&mut doc, &targets, TOP_FILL, true),
        Ok(1)
    );
    assert_eq!(ops::remove_paints_at(&mut doc, &targets, TOP_FILL), Ok(2));
    assert!(doc.graph().node(shared).is_none());
    assert_eq!(ops::paints(&doc, second).count(), 0);
}

#[test]
fn moving_a_paint_keeps_the_other_family_s_places_in_one_step() {
    let (mut doc, [first, second]) = document();
    let f0 = paints(&doc, first)[0];
    let line = ops::add_stroke(&mut doc, first).unwrap();
    let f1 = ops::add_fill(&mut doc, first).unwrap();
    let f2 = ops::add_fill(&mut doc, first).unwrap();
    let g0 = paints(&doc, second)[0];
    let g1 = ops::add_fill(&mut doc, second).unwrap();
    let objects = [first, second];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let steps = doc.undo_labels().count();
    // The top fill to the third row: the second, holding two, moves its own to their bottom.
    assert_eq!(ops::move_paints_at(&mut doc, &targets, TOP_FILL, 2), Ok(2));
    assert_eq!(paints(&doc, first), [f2, line, f0, f1]);
    assert_eq!(paints(&doc, second), [g1, g0]);
    assert_eq!(doc.undo_labels().count(), steps + 1);
    // Where it is already, nothing moves, no step.
    assert_eq!(ops::move_paints_at(&mut doc, &targets, fills(2), 2), Ok(0));
    assert_eq!(doc.undo_labels().count(), steps + 1);
    // Up again, from the bottom to the top, past the stroke.
    let alone = PaintTargets {
        lead: first,
        objects: &[first],
    };
    assert_eq!(ops::move_paints_at(&mut doc, &alone, fills(2), 0), Ok(1));
    assert_eq!(paints(&doc, first), [f0, line, f1, f2]);
    assert!(doc.undo());
    assert!(doc.undo());
    assert_eq!(paints(&doc, first), [f0, line, f1, f2]);
    assert_eq!(paints(&doc, second), [g0, g1]);
}

#[test]
fn a_paint_feeding_its_object_twice_moves_as_its_row() {
    // Regression test (#399): a drag below a paint's lower place moved its top link alone,
    // which landed the row above the one it was dropped under.
    let (mut doc, [square]) = document();
    let c = paints(&doc, square)[0];
    let a = ops::add_fill(&mut doc, square).unwrap();
    let b = ops::add_fill(&mut doc, square).unwrap();
    let output = SocketRef::new(a, fill::PAINT.index());
    doc.link(output, SocketRef::new(square, path_object::PAINTS.index()))
        .unwrap();
    // Top first A, B, A, C: the rows A, B, C.
    assert_eq!(paints(&doc, square), [c, a, b, a]);
    let alone = PaintTargets {
        lead: square,
        objects: &[square],
    };
    // A under C: the rows B, C, A, its lower place keeping it.
    assert_eq!(ops::move_paints_at(&mut doc, &alone, TOP_FILL, 2), Ok(1));
    assert_eq!(paints(&doc, square), [a, a, c, b]);
    assert!(doc.undo());
    // C, at the bottom, to the top: the rows C, A, B.
    assert_eq!(ops::move_paints_at(&mut doc, &alone, fills(3), 0), Ok(1));
    assert_eq!(paints(&doc, square), [b, a, a, c]);
    assert!(doc.undo());
    // Asked by its lower place, A moves as its row: already first, nothing moves.
    assert_eq!(ops::move_paints_at(&mut doc, &alone, fills(2), 0), Ok(0));
    assert_eq!(paints(&doc, square), [c, a, b, a]);
}

#[test]
fn unlinking_at_a_place_frees_every_driven_paint_in_one_step() {
    let (mut doc, [first, second]) = document();
    let number = doc.add_node(kinds::float::KIND).unwrap();
    ops::set_property(&mut doc, number, 0, Value::Float(0.4)).unwrap();
    let opacity = fill::OPACITY.index();
    let fills = [first, second].map(|object| top_fill(&doc, object));
    for paint in fills {
        let into = SocketRef::new(paint, opacity);
        doc.link(SocketRef::new(number, 0), into).unwrap();
    }
    let objects = [first, second];
    let targets = PaintTargets {
        lead: first,
        objects: &objects,
    };
    let steps = doc.undo_labels().count();
    let unlinked = ops::unlink_inputs_at(&mut doc, &targets, TOP_FILL, opacity).unwrap();
    assert_eq!((unlinked, doc.undo_labels().count()), (2, steps + 1));
    for paint in fills {
        assert_eq!(doc.graph().links_into(SocketRef::new(paint, opacity)), []);
        let own = doc.graph().node(paint).unwrap().input(opacity).cloned();
        assert_eq!(own, Some(Value::Float(0.4)));
    }
    // Nothing driven any more: nothing unlinked, no step.
    let unlinked = ops::unlink_inputs_at(&mut doc, &targets, TOP_FILL, opacity).unwrap();
    assert_eq!((unlinked, doc.undo_labels().count()), (0, steps + 1));
}
