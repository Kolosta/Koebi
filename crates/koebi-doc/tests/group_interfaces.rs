//! Node group interfaces set by edits (ADR 0036): the links and values on them renumbered inside
//! the group and on every use, in every graph; interfaces that do not fit refused; each step
//! undone and redone, and gestures across them undone exactly.

mod tint;

use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::path_object;
use koebi_doc::ops;
use koebi_doc::{
    Document, Edit, EditError, Interface, InterfaceChange, KindRef, MergeEntry, Settings,
    SocketRef, SocketType, Value,
};
use std::sync::Arc;
use tint::{RED, drawn, ends, painted, socket, square, tint};

#[test]
fn an_interface_set_renumbers_the_links_and_values_on_it() {
    let (mut doc, object, paint) = square();
    let (group, _) = tint(&mut doc);
    let (user, _) = painted(&mut doc, (object, paint), group);
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    let before = doc.graph().clone();
    // Opacity first, then Color, then a new input; the output stays.
    let swapped = Interface {
        inputs: vec![
            socket("Opacity", SocketType::Float),
            socket("Color", SocketType::Color),
            socket("Scale", SocketType::Float),
        ],
        outputs: vec![socket("Paint", SocketType::Paint)],
    };
    doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
        group,
        interface: swapped,
        inputs: vec![Some(1), Some(0)],
        outputs: vec![Some(0)],
    })))
    .expect("set");
    let graph = doc.graph();
    let node = graph.node(user).expect("the use");
    assert_eq!(node.kind().input_count(), 3);
    assert_eq!(node.input(0), Some(&Value::Float(0.5)));
    assert_eq!(graph.links_into(SocketRef::new(user, 1)).len(), 1);
    assert_eq!(graph.links_into(SocketRef::new(user, 0)), []);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
}

#[test]
fn an_interface_that_does_not_fit_changes_nothing() {
    let (mut doc, object, paint) = square();
    let (group, _) = tint(&mut doc);
    painted(&mut doc, (object, paint), group);
    let before = doc.graph().clone();
    let old = doc
        .graph()
        .group(group)
        .expect("the group")
        .interface
        .as_ref()
        .clone();
    let change = |interface: Interface, inputs: Vec<Option<usize>>| {
        Edit::SetInterface(Box::new(InterfaceChange {
            group,
            interface,
            inputs,
            outputs: vec![Some(0)],
        }))
    };
    let refused = [
        // The color, linked inside and on the use, goes.
        change(
            Interface {
                inputs: vec![socket("Opacity", SocketType::Float)],
                ..old.clone()
            },
            vec![None, Some(0)],
        ),
        // The opacity, linked inside, becomes a color.
        change(
            Interface {
                inputs: vec![
                    socket("Color", SocketType::Color),
                    socket("Opacity", SocketType::Color),
                ],
                ..old.clone()
            },
            vec![Some(0), Some(1)],
        ),
        // Two to one place.
        change(old.clone(), vec![Some(0), Some(0)]),
        // A mapping of another length.
        change(old.clone(), vec![Some(0)]),
    ];
    for edit in refused {
        assert_eq!(doc.apply(edit), Err(EditError::Interface(group)));
    }
    assert_eq!(*doc.graph(), before);
}

#[test]
fn a_socket_that_goes_must_hold_no_value_of_its_own() {
    let (mut doc, _, _) = square();
    let interface = Interface {
        inputs: vec![socket("Amount", SocketType::Float)],
        outputs: Vec::new(),
    };
    let group = doc.add_group("Amount", interface).expect("a group");
    let user = doc.use_group(group).expect("a use");
    let gone = |doc: &mut Document| {
        doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
            group,
            interface: Interface::default(),
            inputs: vec![None],
            outputs: Vec::new(),
        })))
    };
    doc.apply(Edit::SetInput {
        node: user,
        index: 0,
        value: Value::Float(0.7),
    })
    .expect("set");
    // Its value would be lost to undo: set back to zero first, it goes.
    assert_eq!(gone(&mut doc), Err(EditError::Interface(group)));
    doc.apply(Edit::SetInput {
        node: user,
        index: 0,
        value: Value::Float(0.0),
    })
    .expect("set");
    let before = doc.graph().clone();
    gone(&mut doc).expect("gone");
    assert_eq!(
        doc.graph()
            .node(user)
            .expect("the use")
            .kind()
            .input_count(),
        0
    );
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
}

#[test]
fn an_interface_set_moves_the_links_out_of_its_uses_and_into_its_output() {
    let (mut doc, object, _) = square();
    // A group passing a layer through, between the square and its page's stack.
    let pass = Interface {
        inputs: vec![socket("Layer", SocketType::Layer)],
        outputs: vec![socket("Layer", SocketType::Layer)],
    };
    let group = doc.add_group("Pass", pass.clone()).expect("a group");
    let (input, output) = ends(&doc, group);
    doc.link_in(
        &[group],
        SocketRef::new(input, 0),
        SocketRef::new(output, 0),
    )
    .expect("a link");
    let user = doc.use_group(group).expect("a use");
    let layer = SocketRef::new(object, path_object::LAYER.index());
    let held = *doc
        .graph()
        .links_from(layer)
        .next()
        .expect("the square's layer");
    let position = doc.graph().position_of(held.id).expect("its place");
    ops::link_into(&mut doc, &[], layer, SocketRef::new(user, 0), 0).expect("a link");
    let through =
        ops::link_into(&mut doc, &[], SocketRef::new(user, 0), held.to, position).expect("a link");
    doc.apply(Edit::Unlink(held.id)).expect("unlinked");
    // Its entry in the stack, half opaque.
    let stack = held.to.node;
    let mut settings = doc.graph().node(stack).expect("the stack").settings.clone();
    let Settings::Merge(entries) = &mut settings else {
        panic!("a stack merges");
    };
    let entry = MergeEntry {
        opacity: 0.5,
        ..MergeEntry::default()
    };
    entries.insert(through, entry);
    doc.apply(Edit::SetSettings {
        node: stack,
        settings: Box::new(settings),
    })
    .expect("set");
    let mut evaluator = Evaluator::new();
    let expected = drawn(&mut evaluator, &doc);
    assert_eq!(expected.len(), 1, "the square, through the group");
    let before = doc.graph().clone();
    // A new output first: the old one moves to the second place.
    let spare = Interface {
        outputs: vec![
            socket("Spare", SocketType::Layer),
            socket("Layer", SocketType::Layer),
        ],
        ..pass
    };
    doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
        group,
        interface: spare,
        inputs: vec![Some(0)],
        outputs: vec![Some(1)],
    })))
    .expect("set");
    let graph = doc.graph();
    let link = graph.link_of(through).expect("the same link");
    assert_eq!(link.from, SocketRef::new(user, 1));
    assert_eq!(graph.position_of(through), Some(position));
    assert_eq!(graph.merge_entry(through), Some(entry));
    let inside = &graph.group(group).expect("the group").graph;
    assert_eq!(inside.links_into(SocketRef::new(output, 0)), []);
    assert_eq!(inside.links_into(SocketRef::new(output, 1)).len(), 1);
    assert_eq!(drawn(&mut evaluator, &doc), expected);
    let after = doc.graph().clone();
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(drawn(&mut evaluator, &doc), expected);
    assert!(doc.redo());
    assert_eq!(*doc.graph(), after);
    assert_eq!(drawn(&mut evaluator, &doc), expected);
}

#[test]
fn an_interface_set_renumbers_the_uses_inside_other_groups() {
    let (mut doc, object, paint) = square();
    let (tinted, _) = tint(&mut doc);
    // An outer group of the same interface, the Tint used inside it.
    let interface = doc
        .graph()
        .group(tinted)
        .expect("a group")
        .interface
        .clone();
    let outer = doc
        .add_group("Outer", interface.as_ref().clone())
        .expect("a group");
    let (input, output) = ends(&doc, outer);
    let inner = doc
        .add_node_in(
            &[outer],
            KindRef::Group {
                group: tinted,
                interface: Arc::clone(&interface),
            },
        )
        .expect("a use");
    for (from, to) in [
        (SocketRef::new(input, 0), SocketRef::new(inner, 0)),
        (SocketRef::new(input, 1), SocketRef::new(inner, 1)),
        (SocketRef::new(inner, 0), SocketRef::new(output, 0)),
    ] {
        doc.link_in(&[outer], from, to).expect("a link");
    }
    painted(&mut doc, (object, paint), outer);
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    let before = doc.graph().clone();
    let swapped = Interface {
        inputs: vec![
            socket("Opacity", SocketType::Float),
            socket("Color", SocketType::Color),
        ],
        ..interface.as_ref().clone()
    };
    doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
        group: tinted,
        interface: swapped,
        inputs: vec![Some(1), Some(0)],
        outputs: vec![Some(0)],
    })))
    .expect("set");
    let inside = &doc.graph().group(outer).expect("the group").graph;
    let from = |index: usize| {
        let link = inside.links_into(SocketRef::new(inner, index))[0];
        inside.link_of(link).expect("a link").from
    };
    assert_eq!(from(0), SocketRef::new(input, 1));
    assert_eq!(from(1), SocketRef::new(input, 0));
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
    assert!(doc.redo());
    assert_eq!(drawn(&mut evaluator, &doc), [(RED, 0.5)]);
}

#[test]
fn a_gesture_setting_a_use_again_after_its_interface_changed_is_undone_exactly() {
    let (mut doc, _, _) = square();
    let interface = Interface {
        inputs: vec![socket("Amount", SocketType::Float)],
        outputs: Vec::new(),
    };
    let group = doc.add_group("Amount", interface).expect("a group");
    let user = doc.use_group(group).expect("a use");
    let before = doc.graph().clone();
    // Within one gesture: the amount set, replaced by a color, the color set.
    doc.begin("Gesture");
    let set = |doc: &mut Document, value: Value| {
        doc.apply(Edit::SetInput {
            node: user,
            index: 0,
            value,
        })
    };
    set(&mut doc, Value::Float(0.0)).expect("set");
    doc.apply(Edit::SetInterface(Box::new(InterfaceChange {
        group,
        interface: Interface {
            inputs: vec![socket("Tint", SocketType::Color)],
            outputs: Vec::new(),
        },
        inputs: vec![None],
        outputs: Vec::new(),
    })))
    .expect("set");
    set(&mut doc, Value::Color(RED)).expect("set");
    doc.commit();
    let after = doc.graph().clone();
    assert!(doc.undo());
    assert_eq!(*doc.graph(), before);
    assert!(doc.redo());
    assert_eq!(*doc.graph(), after);
    let node = doc.graph().node(user).expect("the use");
    assert_eq!(node.input(0), Some(&Value::Color(RED)));
    assert_eq!(
        set(&mut doc, Value::Float(1.0)),
        Err(EditError::BadInput(user, 0))
    );
}
