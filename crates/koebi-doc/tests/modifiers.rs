//! The geometry modifiers of path objects (`ops::add_modifier` and its kin): their chain, what
//! a Boolean and an Offset make, and what keeps them right as objects move, are applied, copied
//! and saved.

use koebi_doc::eval::Evaluator;
use koebi_doc::file::{self, DocumentFile, Meta, PreviewZone};
use koebi_doc::kinds::{boolean, offset, path_object, rectangle, transform_geometry};
use koebi_doc::ops::{self, Apply, OpError, Shape};
use koebi_doc::{Document, LinkStatus, NodeId, SocketRef, Value};
use koebi_geom::{Affine, BooleanOp, Rect, Vector};

/// A document of one page holding squares of `sides`, centered at their places, bottom first.
fn document(squares: &[(f64, f64)]) -> (Document, Vec<NodeId>) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let objects = squares
        .iter()
        .map(|&(x, side)| {
            let shape = Shape::Rectangle(Vector::new(side, side));
            let object = ops::add_shape(&mut doc, page.stack, shape).expect("a shape");
            ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
            object
        })
        .collect();
    doc.reset_history();
    (doc, objects)
}

/// The modifiers of `object`, in the order they apply.
fn modifiers(doc: &Document, object: NodeId) -> Vec<NodeId> {
    let mut out = Vec::new();
    ops::modifiers_into(doc, object, &mut out);
    out
}

/// The bounds of `object`'s geometry in its own space.
fn local(doc: &Document, object: NodeId) -> Option<Rect> {
    Evaluator::new().geometry_bounds(doc, object)
}

/// Whether `a` and `b` are the same rectangle within `tolerance`.
fn near(a: Option<Rect>, b: Rect, tolerance: f64) -> bool {
    a.is_some_and(|a| {
        (a.min.x - b.min.x).abs() <= tolerance
            && (a.min.y - b.min.y).abs() <= tolerance
            && (a.max.x - b.max.x).abs() <= tolerance
            && (a.max.y - b.max.y).abs() <= tolerance
    })
}

fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Rect {
    Rect::new(
        koebi_geom::Point::new(x0, y0),
        koebi_geom::Point::new(x1, y1),
    )
}

/// A Boolean on `host` with `operand`, of `op`.
fn cut(doc: &mut Document, host: NodeId, operand: NodeId, op: BooleanOp) -> NodeId {
    let modifier = ops::add_modifier(doc, host, boolean::KIND).expect("a boolean");
    ops::set_operand(doc, modifier, Some(operand)).expect("an operand");
    let value = Value::Enum(koebi_doc::EnumKind::BooleanOp, op_index(op));
    ops::set_property(doc, modifier, boolean::OPERATION.index(), value).expect("an operation");
    modifier
}

fn op_index(op: BooleanOp) -> u32 {
    match op {
        BooleanOp::Union => 0,
        BooleanOp::Intersect => 1,
        BooleanOp::Subtract => 2,
        BooleanOp::Xor => 3,
    }
}

#[test]
fn modifiers_are_added_last_and_listed_in_the_order_they_apply() {
    let (mut doc, objects) = document(&[(0.0, 100.0)]);
    let object = objects[0];
    assert_eq!(modifiers(&doc, object), []);
    let moved = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    assert_eq!(modifiers(&doc, object), [moved, grown]);
    assert!(ops::is_modifier(doc.graph(), moved) && ops::is_modifier(doc.graph(), grown));
    // Each one step, the chain canonical, the object still a rectangle.
    assert_eq!(doc.undo_labels().last(), Some("Add Modifier"));
    assert_eq!(ops::customization(&doc, object), []);
    assert_eq!(ops::type_of(&doc, object), Some(rectangle::KIND.id));
    // No modifier kind, no object of the right kind: refused, nothing changed.
    assert!(ops::add_modifier(&mut doc, object, rectangle::KIND).is_err());
    assert_eq!(
        ops::add_modifier(&mut doc, moved, offset::KIND),
        Err(OpError::WrongKind(moved))
    );
    assert!(doc.undo());
    assert_eq!(modifiers(&doc, object), [moved]);
}

#[test]
fn a_boolean_reads_its_operand_where_it_lies_in_the_world() {
    // A square of 100 around 0 and one around 50, both on the x axis.
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, cutter] = objects[..] else {
        unreachable!()
    };
    let modifier = cut(&mut doc, host, cutter, BooleanOp::Subtract);
    assert_eq!(ops::operand_of(&doc, modifier), Some(cutter));
    // Its space is the host's world transform, linked: no cycle.
    let space = doc
        .graph()
        .links_into(SocketRef::new(modifier, boolean::SPACE.index()))[0];
    assert!(matches!(
        doc.graph().status(space),
        Some(LinkStatus::Valid(_))
    ));
    assert!(near(local(&doc, host), rect(-50.0, -50.0, 0.0, 50.0), 1e-9));
    for (op, expected) in [
        (BooleanOp::Union, rect(-50.0, -50.0, 100.0, 50.0)),
        (BooleanOp::Intersect, rect(0.0, -50.0, 50.0, 50.0)),
        (BooleanOp::Xor, rect(-50.0, -50.0, 100.0, 50.0)),
    ] {
        let value = Value::Enum(koebi_doc::EnumKind::BooleanOp, op_index(op));
        ops::set_property(&mut doc, modifier, boolean::OPERATION.index(), value).expect("set");
        assert!(near(local(&doc, host), expected, 1e-9), "{op:?}");
    }
    let value = Value::Enum(
        koebi_doc::EnumKind::BooleanOp,
        op_index(BooleanOp::Subtract),
    );
    ops::set_property(&mut doc, modifier, boolean::OPERATION.index(), value).expect("set");
    // The host moved 20 to the right: the cut stays where the cutter lies, so 20 more of the
    // host's own square goes.
    ops::set_location(&mut doc, host, Vector::new(20.0, 0.0)).expect("moved");
    assert!(near(
        local(&doc, host),
        rect(-50.0, -50.0, -20.0, 50.0),
        1e-9
    ));
    // Turned a quarter: the cutter, read in the host's space, now lies above it.
    ops::set_location(&mut doc, host, Vector::new(0.0, 0.0)).expect("moved");
    let turn = Value::Float(core::f64::consts::FRAC_PI_2);
    ops::set_property(&mut doc, host, path_object::ROTATION.index(), turn).expect("turned");
    assert!(near(local(&doc, host), rect(-50.0, 0.0, 50.0, 50.0), 1e-9));
    // Muted, it passes the square on; without an operand, too.
    ops::set_muted(&mut doc, modifier, true).expect("muted");
    assert!(near(
        local(&doc, host),
        rect(-50.0, -50.0, 50.0, 50.0),
        1e-9
    ));
    ops::set_muted(&mut doc, modifier, false).expect("unmuted");
    ops::set_operand(&mut doc, modifier, None).expect("no operand");
    assert_eq!(ops::operand_of(&doc, modifier), None);
    assert!(near(
        local(&doc, host),
        rect(-50.0, -50.0, 50.0, 50.0),
        1e-9
    ));
}

#[test]
fn a_cutter_parented_to_its_host_moves_with_it() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, cutter] = objects[..] else {
        unreachable!()
    };
    cut(&mut doc, host, cutter, BooleanOp::Subtract);
    // Its world reads the host's world, which reads the host's placement alone: no cycle.
    ops::parent(&mut doc, cutter, host).expect("parented");
    let parent = doc
        .graph()
        .links_into(SocketRef::new(cutter, path_object::PARENT.index()))[0];
    assert!(matches!(
        doc.graph().status(parent),
        Some(LinkStatus::Valid(_))
    ));
    let before = local(&doc, host);
    assert!(near(before, rect(-50.0, -50.0, 0.0, 50.0), 1e-9));
    ops::set_location(&mut doc, host, Vector::new(30.0, 10.0)).expect("moved");
    assert_eq!(local(&doc, host), before);
}

#[test]
fn an_object_cannot_be_its_own_operand() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, other] = objects[..] else {
        unreachable!()
    };
    let modifier = ops::add_modifier(&mut doc, host, boolean::KIND).expect("a boolean");
    assert_eq!(ops::operands(&doc, modifier), [other], "the others only");
    let before = doc.content().0.clone();
    assert_eq!(
        ops::set_operand(&mut doc, modifier, Some(host)),
        Err(OpError::Cycle)
    );
    assert_eq!(doc.content().0, &before);
    // Nor one made from the boolean's own result.
    ops::set_operand(&mut doc, modifier, Some(other)).expect("an operand");
    let theirs = ops::add_modifier(&mut doc, other, boolean::KIND).expect("a boolean");
    assert_eq!(ops::operands(&doc, theirs), []);
    assert_eq!(
        ops::set_operand(&mut doc, theirs, Some(host)),
        Err(OpError::Cycle)
    );
    // An operand that is no path object, a modifier that is no Boolean: refused.
    let moved = ops::add_modifier(&mut doc, host, transform_geometry::KIND).expect("added");
    assert_eq!(
        ops::set_operand(&mut doc, moved, Some(other)),
        Err(OpError::WrongKind(moved))
    );
    assert_eq!(
        ops::set_operand(&mut doc, modifier, Some(moved)),
        Err(OpError::WrongKind(moved))
    );
}

#[test]
fn a_child_placed_by_the_object_may_be_its_operand() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, child] = objects[..] else {
        unreachable!()
    };
    // The child lies where its parent's world puts it, which no geometry of the host moves.
    ops::parent(&mut doc, child, host).expect("parented");
    let modifier = ops::add_modifier(&mut doc, host, boolean::KIND).expect("a boolean");
    assert_eq!(ops::operands(&doc, modifier), [child]);
    ops::set_operand(&mut doc, modifier, Some(child)).expect("an operand");
    // The parent's geometry is not the child's: the child may not take the host's.
    let theirs = ops::add_modifier(&mut doc, child, boolean::KIND).expect("a boolean");
    assert_eq!(ops::operands(&doc, theirs), []);
}

#[test]
fn an_offset_grows_or_shrinks_the_region() {
    let (mut doc, objects) = document(&[(0.0, 100.0)]);
    let object = objects[0];
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    let distance = |doc: &mut Document, value: f64| {
        ops::set_property(doc, grown, offset::DISTANCE.index(), Value::Float(value)).expect("set");
    };
    distance(&mut doc, 10.0);
    assert!(near(
        local(&doc, object),
        rect(-60.0, -60.0, 60.0, 60.0),
        1e-6
    ));
    distance(&mut doc, -10.0);
    assert!(near(
        local(&doc, object),
        rect(-40.0, -40.0, 40.0, 40.0),
        1e-6
    ));
    // Mitered, the corners stay square: the same bounds.
    let miter = Value::Enum(koebi_doc::EnumKind::StrokeJoin, 0);
    ops::set_property(&mut doc, grown, offset::JOIN.index(), miter).expect("set");
    distance(&mut doc, 10.0);
    assert!(near(
        local(&doc, object),
        rect(-60.0, -60.0, 60.0, 60.0),
        1e-6
    ));
}

#[test]
fn a_removed_modifier_leaves_its_chain_joined() {
    let (mut doc, objects) = document(&[(0.0, 100.0)]);
    let object = objects[0];
    let moved = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    ops::remove_modifier(&mut doc, object, moved).expect("removed");
    assert_eq!(modifiers(&doc, object), [grown]);
    assert!(doc.graph().node(moved).is_none());
    assert_eq!(ops::customization(&doc, object), []);
    assert!(near(
        local(&doc, object),
        rect(-55.0, -55.0, 55.0, 55.0),
        1e-6
    ));
    ops::remove_modifier(&mut doc, object, grown).expect("removed");
    assert_eq!(modifiers(&doc, object), []);
    assert!(near(
        local(&doc, object),
        rect(-50.0, -50.0, 50.0, 50.0),
        1e-9
    ));
    assert_eq!(ops::type_of(&doc, object), Some(rectangle::KIND.id));
    // Not in the chain: refused.
    assert!(ops::remove_modifier(&mut doc, object, grown).is_err());
    assert!(doc.undo() && doc.undo());
    assert_eq!(modifiers(&doc, object), [moved, grown]);
}

#[test]
fn a_shared_modifier_removed_from_one_object_stays_for_the_others() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (200.0, 40.0)]);
    let [object, other] = objects[..] else {
        unreachable!()
    };
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    // The other object's geometry is the offset too.
    let result = SocketRef::new(grown, offset::RESULT.index());
    let geometry = SocketRef::new(other, path_object::GEOMETRY.index());
    doc.link(result, geometry).expect("linked");
    ops::remove_modifier(&mut doc, object, grown).expect("removed");
    assert_eq!(modifiers(&doc, object), []);
    assert_eq!(modifiers(&doc, other), [grown]);
    // Shared, the chain cannot be reordered.
    let moved = ops::add_modifier(&mut doc, other, transform_geometry::KIND).expect("added");
    let shared = SocketRef::new(moved, transform_geometry::RESULT.index());
    doc.link(
        shared,
        SocketRef::new(object, path_object::GEOMETRY.index()),
    )
    .expect("linked");
    assert_eq!(
        ops::move_modifier(&mut doc, other, moved, 0),
        Err(OpError::Shared)
    );
}

#[test]
fn modifiers_move_within_their_chain() {
    let (mut doc, objects) = document(&[(0.0, 100.0)]);
    let object = objects[0];
    let moved = ops::add_modifier(&mut doc, object, transform_geometry::KIND).expect("added");
    let scale = Value::Transform(Affine::scale(2.0, 1.0));
    ops::set_property(
        &mut doc,
        moved,
        transform_geometry::TRANSFORM.index(),
        scale,
    )
    .expect("set");
    let grown = ops::add_modifier(&mut doc, object, offset::KIND).expect("added");
    // Scaled, then grown by 5.
    assert!(near(
        local(&doc, object),
        rect(-105.0, -55.0, 105.0, 55.0),
        1e-6
    ));
    ops::move_modifier(&mut doc, object, grown, 0).expect("moved");
    assert_eq!(modifiers(&doc, object), [grown, moved]);
    assert_eq!(doc.undo_labels().last(), Some("Move Modifier"));
    assert_eq!(ops::customization(&doc, object), []);
    // Grown by 5, then scaled.
    assert!(near(
        local(&doc, object),
        rect(-110.0, -55.0, 110.0, 55.0),
        1e-6
    ));
    // Where it is already, or past the end: last.
    let before = doc.undo_labels().count();
    ops::move_modifier(&mut doc, object, grown, 0).expect("unmoved");
    assert_eq!(doc.undo_labels().count(), before);
    ops::move_modifier(&mut doc, object, grown, 9).expect("moved");
    assert_eq!(modifiers(&doc, object), [moved, grown]);
}

#[test]
fn applying_a_transform_keeps_what_a_boolean_cuts() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, cutter] = objects[..] else {
        unreachable!()
    };
    let moved = ops::add_modifier(&mut doc, host, transform_geometry::KIND).expect("added");
    let turn = Value::Transform(Affine::rotate(0.3) * Affine::scale(1.5, 1.0));
    ops::set_property(&mut doc, moved, transform_geometry::TRANSFORM.index(), turn).expect("set");
    cut(&mut doc, host, cutter, BooleanOp::Subtract);
    ops::set_location(&mut doc, host, Vector::new(10.0, 5.0)).expect("moved");
    let scale = Value::Vector(Vector::new(2.0, 0.5));
    ops::set_property(&mut doc, host, path_object::SCALE.index(), scale).expect("scaled");
    let rotation = Value::Float(0.4);
    ops::set_property(&mut doc, host, path_object::ROTATION.index(), rotation).expect("turned");
    let drawn = Evaluator::new().bounds(&doc, host).expect("drawn");
    ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
    let applied = Evaluator::new().bounds(&doc, host);
    assert!(near(applied, drawn, 1e-6), "{applied:?} {drawn:?}");
    assert_eq!(ops::customization(&doc, host), []);
}

#[test]
fn a_duplicate_reads_its_boolean_in_its_own_space() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, cutter] = objects[..] else {
        unreachable!()
    };
    cut(&mut doc, host, cutter, BooleanOp::Subtract);
    let copies = ops::duplicate(&mut doc, &[host], Vector::new(0.0, 200.0)).expect("copied");
    let copy = copies[0].copy;
    let modifier = modifiers(&doc, copy)[0];
    assert_ne!(modifier, modifiers(&doc, host)[0]);
    let space = doc
        .graph()
        .links_into(SocketRef::new(modifier, boolean::SPACE.index()))[0];
    let from = doc.graph().link_of(space).expect("a link").from;
    assert_eq!(from, SocketRef::new(copy, path_object::WORLD.index()));
    assert_eq!(ops::operand_of(&doc, modifier), Some(cutter));
    assert_eq!(ops::customization(&doc, copy), []);
    // 200 below the cutter, the copy keeps its whole square.
    assert!(near(
        local(&doc, copy),
        rect(-50.0, -50.0, 50.0, 50.0),
        1e-9
    ));
}

#[test]
fn modifiers_are_saved_with_the_document() {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, cutter] = objects[..] else {
        unreachable!()
    };
    cut(&mut doc, host, cutter, BooleanOp::Intersect);
    ops::add_modifier(&mut doc, host, offset::KIND).expect("added");
    let saved = DocumentFile {
        document: doc,
        meta: Meta::default(),
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    };
    let (opened, issues) = file::read(&file::write(&saved)).expect("opened");
    assert_eq!(issues, []);
    assert_eq!(opened.document.content(), saved.document.content());
    assert_eq!(local(&opened.document, host), local(&saved.document, host));
}

#[test]
fn applying_a_transform_leaves_a_chain_others_read_as_it_was() {
    // Applied at the chain's source, the scale moved what another object draws from it too.
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0), (300.0, 40.0)]);
    let [host, cutter, other] = objects[..] else {
        unreachable!()
    };
    let modifier = cut(&mut doc, host, cutter, BooleanOp::Subtract);
    // The other object's geometry is the Boolean's result too.
    let result = SocketRef::new(modifier, boolean::RESULT.index());
    let geometry = SocketRef::new(other, path_object::GEOMETRY.index());
    doc.link(result, geometry).expect("linked");
    let scale = Value::Vector(Vector::new(2.0, 2.0));
    ops::set_property(&mut doc, host, path_object::SCALE.index(), scale).expect("scaled");
    let seen = local(&doc, other);
    let drawn = Evaluator::new().bounds(&doc, host);
    assert_eq!(
        ops::apply_transform(&mut doc, host, Apply::All),
        Err(OpError::Shared)
    );
    assert_eq!(local(&doc, other), seen);
    assert_eq!(Evaluator::new().bounds(&doc, host), drawn);
}

/// A host square with an Offset growing it by 5, then a Boolean cutting a square out of it,
/// turned and scaled by `scale`: the document, the host and the Offset.
fn grown_and_cut(scale: Vector) -> (Document, NodeId, NodeId) {
    let (mut doc, objects) = document(&[(0.0, 100.0), (50.0, 100.0)]);
    let [host, cutter] = objects[..] else {
        unreachable!()
    };
    let grown = ops::add_modifier(&mut doc, host, offset::KIND).expect("added");
    cut(&mut doc, host, cutter, BooleanOp::Subtract);
    let scale = Value::Vector(scale);
    ops::set_property(&mut doc, host, path_object::SCALE.index(), scale).expect("scaled");
    let rotation = Value::Float(0.4);
    ops::set_property(&mut doc, host, path_object::ROTATION.index(), rotation).expect("turned");
    (doc, host, grown)
}

/// The distance of Offset `grown`.
fn distance(doc: &Document, grown: NodeId) -> Option<f64> {
    match doc.graph().node(grown)?.input(offset::DISTANCE.index()) {
        Some(Value::Float(distance)) => Some(*distance),
        _ => None,
    }
}

#[test]
fn applying_a_uniform_scale_keeps_what_an_offset_grows() {
    // Baked at the chain's source, the scale grew the region the Offset grows, not its distance.
    let (mut doc, host, grown) = grown_and_cut(Vector::new(2.0, 2.0));
    let drawn = Evaluator::new().bounds(&doc, host).expect("drawn");
    let unkept = ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
    assert_eq!(unkept.modifiers, 0);
    let applied = Evaluator::new().bounds(&doc, host);
    assert!(near(applied, drawn, 1e-6), "{applied:?} {drawn:?}");
    assert!((distance(&doc, grown).expect("a distance") - 10.0).abs() < 1e-9);
}

#[test]
fn an_offset_under_a_stretch_takes_the_mean_scale_and_is_told() {
    // No distance grows a stretched region as the stretch of the grown one: the mean scale.
    let (mut doc, host, grown) = grown_and_cut(Vector::new(2.0, 1.0));
    let unkept = ops::apply_transform(&mut doc, host, Apply::All).expect("applied");
    assert_eq!(unkept.modifiers, 1);
    let mean = 5.0 * 2.0_f64.sqrt();
    assert!((distance(&doc, grown).expect("a distance") - mean).abs() < 1e-9);
    // A link driving the distance keeps the object as it was.
    let (mut doc, host, grown) = grown_and_cut(Vector::new(2.0, 2.0));
    let number = doc
        .add_node(koebi_doc::kinds::float::KIND)
        .expect("a number");
    // Its value, passed through.
    let value = SocketRef::new(number, koebi_doc::kinds::float::VALUE.index());
    doc.link(value, SocketRef::new(grown, offset::DISTANCE.index()))
        .expect("linked");
    assert_eq!(
        ops::apply_transform(&mut doc, host, Apply::All),
        Err(OpError::Driven)
    );
}
