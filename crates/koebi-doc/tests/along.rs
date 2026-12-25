//! Along Paths (`kinds::along_path`): in a path object's instancing chain, copies of another
//! object's own layer spread along the object's own path; where each distribution puts them,
//! how they lie on it or beside it, whose they are, and what bounds them.

mod common;

use std::sync::Arc;

use common::*;
use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::kinds::along_path;
use koebi_doc::ops::{self, Shape};
use koebi_doc::{
    AlongDistribution, AlongSide, BlendMode, LinkStatus, SocketEnum, SocketRef, SocketValue, Value,
};
use koebi_geom::{Path, Vector};

#[test]
fn an_along_path_follows_its_object_s_path_and_copies_another_s_own_layer() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let alone = drawn(&doc, object);
    let copies = ops::add_modifier(&mut doc, object, along_path::KIND).expect("added");
    assert_eq!(modifiers(&doc, object), [copies]);
    // It follows the object's own path; copying nothing, it shows what its chain gives.
    assert_eq!(
        feeding(&doc, SocketRef::new(copies, along_path::PATH.index())),
        Some(local_geometry(object))
    );
    assert_eq!(drawn(&doc, object), alone);
    assert_eq!(ops::copied_by(&doc, copies), None);
    assert_eq!(ops::customization(&doc, object), []);
    // The motif may be copied, not the object whose layer the copies make.
    assert_eq!(ops::contents(&doc, copies), [content]);
    // Five copies of the motif's own layer, from one end to the other: not where it lies.
    ops::set_copied(&mut doc, copies, Some(content)).expect("copied");
    assert_eq!(doc.undo_labels().last(), Some("Set Content"));
    assert_eq!(ops::copied_by(&doc, copies), Some(content));
    assert_eq!(
        feeding(&doc, SocketRef::new(copies, along_path::CONTENT.index())),
        Some(local_layer(content))
    );
    assert!(
        (doc.graph().links())
            .all(|link| matches!(doc.graph().status(link.id), Some(LinkStatus::Valid(_))))
    );
    assert_eq!(ops::customization(&doc, object), []);
    set(&mut doc, copies, along_path::COUNT.index(), Value::Int(5));
    assert!(near(drawn(&doc, object), rect(-1.0, -1.0, 41.0, 1.0), 1e-9));
    assert_eq!(draws(&doc), 1 + 1 + 5);
    // Moved, the motif's copies stay; reshaped, they change with it.
    ops::set_location(&mut doc, content, Vector::new(0.0, 300.0)).expect("moved");
    assert!(near(drawn(&doc, object), rect(-1.0, -1.0, 41.0, 1.0), 1e-9));
    let shape = Shape::Rectangle(Vector::new(4.0, 2.0));
    ops::reshape(&mut doc, content, shape).expect("reshaped");
    assert!(near(drawn(&doc, object), rect(-2.0, -1.0, 42.0, 1.0), 1e-9));
    // Copying nothing again.
    ops::set_copied(&mut doc, copies, None).expect("cleared");
    assert_eq!(ops::copied_by(&doc, copies), None);
    assert_eq!(drawn(&doc, object), alone);
}

#[test]
fn each_distribution_spreads_its_groups_along_each_subpath() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0), (40.0, 40.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    let base = 2;
    assert_eq!(draws(&doc), base + 3);
    // 80 long: centers 20 apart, the first in the middle of its cell.
    distribute(&mut doc, copies, AlongDistribution::Spacing);
    set(
        &mut doc,
        copies,
        along_path::SPACING.index(),
        Value::Float(20.0),
    );
    assert_eq!(draws(&doc), base + 4);
    // Edges 8 apart, each copy 1 either way: centers 10 apart.
    distribute(&mut doc, copies, AlongDistribution::Gap);
    set(&mut doc, copies, along_path::GAP.index(), Value::Float(8.0));
    assert_eq!(draws(&doc), base + 8);
    // Ten per hundred units.
    distribute(&mut doc, copies, AlongDistribution::Density);
    set(
        &mut doc,
        copies,
        along_path::DENSITY.index(),
        Value::Float(10.0),
    );
    assert_eq!(draws(&doc), base + 8);
    // One at each point, the corner too; in groups of two, those past an end left out.
    distribute(&mut doc, copies, AlongDistribution::Points);
    assert_eq!(draws(&doc), base + 3);
    assert!(near(
        drawn(&doc, object),
        rect(-1.0, -1.0, 41.0, 41.0),
        1e-9
    ));
    set(
        &mut doc,
        copies,
        along_path::GROUP_COUNT.index(),
        Value::Int(2),
    );
    assert_eq!(draws(&doc), base + 4);
    // Trimmed at the start, the first point is left out.
    set(
        &mut doc,
        copies,
        along_path::START_TRIM.index(),
        Value::Float(10.0),
    );
    assert_eq!(draws(&doc), base + 3);
}

#[test]
fn copies_lie_on_the_path_or_beside_it_turned_scaled_and_composited() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(4.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 2);
    assert!(near(drawn(&doc, object), rect(-2.0, -1.0, 42.0, 1.0), 1e-9));
    // Left of the path, its nearest edge 3 from it; then right.
    let side = along_path::SIDE.index();
    set(&mut doc, copies, side, AlongSide::Left.into_value());
    set(
        &mut doc,
        copies,
        along_path::OFFSET.index(),
        Value::Float(3.0),
    );
    assert!(near(drawn(&doc, object), rect(-2.0, -5.0, 42.0, 0.0), 1e-9));
    set(&mut doc, copies, side, AlongSide::Right.into_value());
    assert!(near(drawn(&doc, object), rect(-2.0, 0.0, 42.0, 5.0), 1e-9));
    set(&mut doc, copies, side, AlongSide::Center.into_value());
    // Turned a quarter and twice as large.
    let quarter = std::f64::consts::FRAC_PI_2;
    set(
        &mut doc,
        copies,
        along_path::ROTATION.index(),
        Value::Float(quarter),
    );
    set(
        &mut doc,
        copies,
        along_path::SCALE.index(),
        Value::Float(2.0),
    );
    assert!(near(drawn(&doc, object), rect(-2.0, -4.0, 42.0, 4.0), 1e-9));
    // Down a path, aligned copies turn with it; the others keep the document's axes.
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (0.0, 40.0)]);
    let copies = along(&mut doc, object, content, 2);
    assert!(near(drawn(&doc, object), rect(-1.0, -2.0, 1.0, 42.0), 1e-9));
    set(
        &mut doc,
        copies,
        along_path::ALIGN.index(),
        Value::Bool(false),
    );
    assert!(near(drawn(&doc, object), rect(-2.0, -1.0, 2.0, 41.0), 1e-9));
    // Over what the chain gives, as their blend mode and opacity say.
    let multiply = BlendMode::Multiply.into_value();
    set(&mut doc, copies, along_path::BLEND.index(), multiply);
    set(
        &mut doc,
        copies,
        along_path::OPACITY.index(),
        Value::Float(0.5),
    );
    let program = Arc::clone(&Evaluator::new().programs(&doc)[0]);
    let is_blended = |opacity: f64| (opacity - 0.5).abs() < 1e-12;
    assert!(program.steps().iter().any(|step| {
        match step {
            Step::Merge(inputs) => inputs
                .iter()
                .any(|input| input.blend == BlendMode::Multiply && is_blended(input.opacity)),
            Step::Blend { mode, opacity, .. } => {
                *mode == BlendMode::Multiply && is_blended(*opacity)
            }
            _ => false,
        }
    }));
}

#[test]
fn a_kept_evaluator_shows_the_copies_as_their_path_and_content_change() {
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 3);
    let mut evaluator = Evaluator::new();
    assert!(near(
        evaluator.bounds(&doc, object),
        rect(-1.0, -1.0, 41.0, 1.0),
        1e-9
    ));
    ops::reshape(
        &mut doc,
        object,
        Shape::Path(polyline(&[(0.0, 0.0), (80.0, 0.0)])),
    )
    .expect("reshaped");
    assert!(near(
        evaluator.bounds(&doc, object),
        rect(-1.0, -1.0, 81.0, 1.0),
        1e-9
    ));
    ops::reshape(&mut doc, content, Shape::Rectangle(Vector::new(2.0, 6.0))).expect("reshaped");
    assert!(near(
        evaluator.bounds(&doc, object),
        rect(-1.0, -3.0, 81.0, 3.0),
        1e-9
    ));
    // Fewer copies: those no longer laid out are let go. The motif itself draws last.
    let before = outlines(&mut evaluator, &doc);
    let last = Arc::downgrade(&before[before.len() - 2]);
    drop(before);
    set(&mut doc, copies, along_path::COUNT.index(), Value::Int(2));
    assert_eq!(outlines(&mut evaluator, &doc).len(), 2 + 2);
    assert!(
        last.upgrade().is_none(),
        "a copy no longer laid out is kept"
    );
}

#[test]
fn a_heavy_content_lays_out_fewer_copies() {
    // A motif of ten thousand subpaths, ten thousand times: fewer are laid out.
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let squares = Path {
        subpaths: (0..10_000)
            .map(|at| {
                let x = f64::from(at % 100) * 3.0;
                let y = f64::from(at / 100) * 3.0;
                Path::rectangle(rect(x, y, x + 1.0, y + 1.0))
                    .subpaths
                    .remove(0)
            })
            .collect(),
    };
    let content = ops::add_shape(&mut doc, stack, Shape::Path(squares)).expect("a path");
    along(&mut doc, object, content, 10_000);
    let program = Arc::clone(&Evaluator::new().programs(&doc)[0]);
    let draws = (program.steps().iter())
        .filter(|step| matches!(step, Step::Draw(_)))
        .count();
    assert!((2..=1 + 1 + 100).contains(&draws), "{draws} draws");
}

#[test]
fn the_copies_are_the_object_s_whose_path_they_follow() {
    // Picking a copy finds the object it lies along, not the motif, wherever that is.
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    along(&mut doc, object, content, 5);
    let program = Arc::clone(&Evaluator::new().programs(&doc)[0]);
    let owners: Vec<_> = (program.steps().iter())
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw.object),
            _ => None,
        })
        .collect();
    let copies = owners
        .iter()
        .filter(|owner| **owner == Some(object))
        .count();
    let motifs = owners
        .iter()
        .filter(|owner| **owner == Some(content))
        .count();
    assert_eq!((copies, motifs), (1 + 5, 1), "{owners:?}");
}

#[test]
fn numbers_typed_past_reason_lay_out_no_more_than_the_weight_allows() {
    // Ten thousand groups of ten thousand copies, a millionth apart, each way of spreading.
    let (mut doc, stack) = document();
    let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0), (40.0, 40.0)]);
    let content = motif(
        &mut doc,
        stack,
        Vector::new(2.0, 2.0),
        Vector::new(500.0, 0.0),
    );
    let copies = along(&mut doc, object, content, 10_000);
    set(
        &mut doc,
        copies,
        along_path::GROUP_COUNT.index(),
        Value::Int(10_000),
    );
    set(
        &mut doc,
        copies,
        along_path::GROUP_PITCH.index(),
        Value::Float(1e-6),
    );
    set(
        &mut doc,
        copies,
        along_path::SPACING.index(),
        Value::Float(1e-6),
    );
    for how in AlongDistribution::ALL {
        distribute(&mut doc, copies, *how);
        let count = draws(&doc);
        assert!(
            (3..=2 + 1_000_000 / 5).contains(&count),
            "{how:?}: {count} draws"
        );
    }
}

#[test]
fn copies_no_longer_laid_out_are_let_go_at_once() {
    // Copying nothing, then following no path: a kept evaluator holds none of its copies.
    for is_pathless in [false, true] {
        let (mut doc, stack) = document();
        let object = path_through(&mut doc, stack, &[(0.0, 0.0), (40.0, 0.0)]);
        let content = motif(
            &mut doc,
            stack,
            Vector::new(2.0, 2.0),
            Vector::new(500.0, 0.0),
        );
        let copies = along(&mut doc, object, content, 3);
        let mut evaluator = Evaluator::new();
        // The last copy: the first, placed as it lies, is the motif's very outline.
        let before = outlines(&mut evaluator, &doc);
        let copy = Arc::downgrade(&before[before.len() - 2]);
        drop(before);
        if is_pathless {
            let path = SocketRef::new(copies, along_path::PATH.index());
            let id = doc.graph().links_into(path)[0];
            doc.apply(koebi_doc::Edit::Unlink(id)).expect("unlinked");
        } else {
            ops::set_copied(&mut doc, copies, None).expect("cleared");
        }
        assert_eq!(outlines(&mut evaluator, &doc).len(), 2);
        assert!(copy.upgrade().is_none(), "pathless: {is_pathless}");
    }
}
