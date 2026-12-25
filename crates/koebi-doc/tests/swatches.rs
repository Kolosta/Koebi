//! Swatches: named colors of the document that color inputs follow through Swatch nodes, their
//! color the inputs' own value too, recolored with them in one step and evaluated again alone,
//! followed and freed in steps that undo whole, removed keeping what shows, carried by copies
//! at home and to other documents, and kept in the file.

use koebi_core::LinearRgba;
use koebi_doc::eval::{Evaluator, Step};
use koebi_doc::file::{self, DocumentFile, Issue, Meta, PreviewZone};
use koebi_doc::kinds::{color, fill, path_object, rectangle, swatch};
use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::{Document, Edit, NodeId, Session, Settings, SocketRef, SwatchId, Value};
use koebi_geom::Vector;

const TEAL: LinearRgba = LinearRgba::new(0.0, 0.4, 0.5, 1.0);
const RED: LinearRgba = LinearRgba::new(0.9, 0.1, 0.0, 1.0);
const BLACK: LinearRgba = LinearRgba::new(0.0, 0.0, 0.0, 1.0);

/// The bytes of `doc`'s file.
fn saved_bytes(doc: &Document) -> Vec<u8> {
    file::write(&DocumentFile {
        document: doc.clone(),
        meta: Meta::default(),
        zone: PreviewZone::FirstPage,
        preview: None,
        kept: Vec::new(),
    })
}

/// The bytes of `doc`'s file, and the document they hold.
fn saved(doc: &Document) -> (Vec<u8>, Document) {
    let bytes = saved_bytes(doc);
    let (opened, issues) = file::read(&bytes).expect("opened");
    assert_eq!(issues, []);
    (bytes, opened.document)
}

/// A document of one page holding two squares, and their fills.
fn document() -> (Document, NodeId, [NodeId; 2]) {
    let (mut doc, page) = ops::new_document().expect("a document");
    let fills = [0.0, 40.0].map(|x| {
        let shape = Shape::Rectangle(Vector::new(20.0, 20.0));
        let object = ops::add_shape(&mut doc, page.stack, shape).expect("a square");
        ops::set_location(&mut doc, object, Vector::new(x, 0.0)).expect("placed");
        fill_of(&doc, object)
    });
    (doc, page.page, fills)
}

/// The paint on top of `object`.
fn fill_of(doc: &Document, object: NodeId) -> NodeId {
    let paints = doc
        .graph()
        .links_into(SocketRef::new(object, path_object::PAINTS.index()));
    doc.graph().link_of(paints[0]).expect("a link").from.node
}

/// What the color of fill `paint` shows, as the property editors read it.
fn shown(doc: &Document, paint: NodeId) -> Option<LinearRgba> {
    let input = SocketRef::new(paint, fill::COLOR.index());
    match koebi_doc::transforms::input_value(doc.graph(), input) {
        Some(Value::Color(color)) => Some(color),
        _ => None,
    }
}

/// The colors the first page draws, bottom first.
fn drawn(evaluator: &mut Evaluator, doc: &Document) -> Vec<LinearRgba> {
    let programs = evaluator.programs(doc);
    let steps = programs[0].steps();
    steps
        .iter()
        .filter_map(|step| match step {
            Step::Draw(draw) => Some(draw.color),
            _ => None,
        })
        .collect()
}

/// The Swatch nodes of `doc`.
fn swatch_nodes(doc: &Document) -> Vec<NodeId> {
    let nodes = doc.graph().nodes();
    let swatches = nodes.filter(|node| node.kind().id() == swatch::KIND.id);
    swatches.map(koebi_doc::Node::id).collect()
}

/// The names of new swatches, as the interface gives them.
fn named(number: usize) -> String {
    format!("Swatch {number}")
}

fn steps(doc: &Document) -> usize {
    doc.undo_labels().count()
}

#[test]
fn inputs_following_a_swatch_recolor_with_it_in_one_step_and_alone() {
    let (mut doc, _, fills) = document();
    assert_eq!(ops::new_swatch_name(&doc, named), "Swatch 1");
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    assert_eq!(ops::new_swatch_name(&doc, named), "Swatch 1");
    for paint in fills {
        ops::follow_swatch(&mut doc, paint, fill::COLOR.index(), teal).unwrap();
        assert_eq!(
            ops::followed_swatch(&doc, paint, fill::COLOR.index()),
            Some(teal)
        );
    }
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [TEAL, TEAL]);
    assert_eq!(fills.map(|paint| shown(&doc, paint)), [Some(TEAL); 2]);
    // Recolored: one step; the swatch's nodes, one for each input, and the two fills again,
    // no geometry, no outline.
    let before = steps(&doc);
    evaluator.reset_stats();
    ops::set_swatch_color(&mut doc, teal, RED).unwrap();
    assert_eq!(steps(&doc), before + 1);
    assert_eq!(drawn(&mut evaluator, &doc), [RED, RED]);
    assert_eq!(evaluator.stats.of(swatch::KIND.id), 2);
    assert_eq!(evaluator.stats.of(fill::KIND.id), 2);
    assert_eq!(evaluator.stats.of(rectangle::KIND.id), 0);
    assert_eq!(evaluator.stats.outlines, 0);
    // The same color again: no step.
    ops::set_swatch_color(&mut doc, teal, RED).unwrap();
    assert_eq!(steps(&doc), before + 1);
    // Undone, it and its inputs are teal again.
    assert!(doc.undo());
    assert_eq!(
        doc.swatches().get(teal).map(|swatch| swatch.color),
        Some(TEAL)
    );
    assert_eq!(drawn(&mut evaluator, &doc), [TEAL, TEAL]);
    // A follower's row recolors the swatch, and so the other.
    ops::set_color(&mut doc, fills[0], fill::COLOR.index(), BLACK).unwrap();
    assert_eq!(drawn(&mut evaluator, &doc), [BLACK, BLACK]);
    // Within a gesture, recoloring again and again is one step, undone to where it began.
    let before = steps(&doc);
    doc.begin("Drag the color");
    for color in [TEAL, RED, BLACK, RED] {
        ops::set_swatch_color(&mut doc, teal, color).unwrap();
    }
    doc.commit();
    assert_eq!(steps(&doc), before + 1);
    assert!(doc.undo());
    assert_eq!(drawn(&mut evaluator, &doc), [BLACK, BLACK]);
    // Renamed, it keeps its color; a name taken leaves the next one free.
    ops::rename_swatch(&mut doc, teal, "Swatch 1").unwrap();
    assert_eq!(ops::new_swatch_name(&doc, named), "Swatch 2");
    assert_eq!(drawn(&mut evaluator, &doc), [BLACK, BLACK]);
}

#[test]
fn freeing_an_input_or_removing_its_swatch_keeps_the_color_it_shows() {
    let (mut doc, _, fills) = document();
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    // One Swatch node feeding both fills, as the Node Graph may link it.
    ops::follow_swatch(&mut doc, fills[0], fill::COLOR.index(), teal).unwrap();
    let node = swatch_nodes(&doc)[0];
    doc.link(
        SocketRef::new(node, swatch::COLOR.index()),
        SocketRef::new(fills[1], fill::COLOR.index()),
    )
    .unwrap();
    ops::set_swatch_color(&mut doc, teal, RED).unwrap();
    // Freed, the first keeps red as its own; the node stays for the other.
    ops::free_color(&mut doc, fills[0], fill::COLOR.index()).unwrap();
    assert_eq!(
        ops::followed_swatch(&doc, fills[0], fill::COLOR.index()),
        None
    );
    let own = doc
        .graph()
        .node(fills[0])
        .unwrap()
        .input(fill::COLOR.index());
    assert_eq!(own, Some(&Value::Color(RED)));
    assert_eq!(swatch_nodes(&doc), [node]);
    ops::set_swatch_color(&mut doc, teal, TEAL).unwrap();
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [RED, TEAL]);
    // Freed in turn, the second's node goes with it; freeing again changes nothing.
    ops::free_color(&mut doc, fills[1], fill::COLOR.index()).unwrap();
    assert_eq!(swatch_nodes(&doc), []);
    let before = steps(&doc);
    ops::free_color(&mut doc, fills[1], fill::COLOR.index()).unwrap();
    assert_eq!(steps(&doc), before);
    // Removed, a swatch frees all that follow it, in one step that undoes whole.
    for paint in fills {
        ops::follow_swatch(&mut doc, paint, fill::COLOR.index(), teal).unwrap();
    }
    ops::set_swatch_color(&mut doc, teal, BLACK).unwrap();
    let before = (steps(&doc), doc.content().0.clone());
    ops::remove_swatch(&mut doc, teal).unwrap();
    assert!(doc.swatches().is_empty());
    assert_eq!(swatch_nodes(&doc), []);
    assert_eq!(drawn(&mut evaluator, &doc), [BLACK, BLACK]);
    assert_eq!(steps(&doc), before.0 + 1);
    assert_eq!(
        ops::remove_swatch(&mut doc, teal),
        Err(OpError::NoSwatch(teal))
    );
    assert!(doc.undo());
    assert_eq!(doc.content().0, &before.1);
    assert_eq!(
        ops::followed_swatch(&doc, fills[1], fill::COLOR.index()),
        Some(teal)
    );
}

#[test]
fn following_and_freeing_undo_whole_the_swatch_s_color_the_input_s_own_too() {
    let (mut doc, _, fills) = document();
    let input = fill::COLOR.index();
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    let red = ops::add_swatch(&mut doc, "Red", RED).unwrap();
    let own = |doc: &Document| doc.graph().node(fills[0]).unwrap().input(input).cloned();
    // Followed: a Swatch node of its own, the swatch's color its own value too.
    let before = doc.content().0.clone();
    ops::follow_swatch(&mut doc, fills[0], input, teal).unwrap();
    let followed = doc.content().0.clone();
    assert_eq!(own(&doc), Some(Value::Color(TEAL)));
    assert!(doc.undo());
    assert_eq!(doc.content().0, &before);
    assert!(doc.redo());
    assert_eq!(doc.content().0, &followed);
    // Following another: its node names it instead, in a step that undoes whole.
    let nodes = swatch_nodes(&doc);
    ops::follow_swatch(&mut doc, fills[0], input, red).unwrap();
    assert_eq!(
        (swatch_nodes(&doc), own(&doc)),
        (nodes, Some(Value::Color(RED)))
    );
    let renamed = doc.content().0.clone();
    assert!(doc.undo());
    assert_eq!(doc.content().0, &followed);
    assert!(doc.redo());
    assert_eq!(doc.content().0, &renamed);
    // Recolored, the swatch recolors its followers' own values: the link gone, they show it.
    ops::set_swatch_color(&mut doc, red, BLACK).unwrap();
    assert_eq!(own(&doc), Some(Value::Color(BLACK)));
    let mut unlinked = doc.clone();
    let link = unlinked.graph().links_into(SocketRef::new(fills[0], input))[0];
    unlinked.apply(Edit::Unlink(link)).unwrap();
    assert_eq!(shown(&unlinked, fills[0]), Some(BLACK));
    // Freed, in a step that undoes whole.
    let recolored = doc.content().0.clone();
    ops::free_color(&mut doc, fills[0], input).unwrap();
    let freed = doc.content().0.clone();
    assert_eq!(
        (swatch_nodes(&doc), shown(&doc, fills[0])),
        (vec![], Some(BLACK))
    );
    assert!(doc.undo());
    assert_eq!(doc.content().0, &recolored);
    assert!(doc.redo());
    assert_eq!(doc.content().0, &freed);
}

#[test]
fn an_input_sharing_a_swatch_node_follows_another_swatch_on_its_own() {
    let (mut doc, _, fills) = document();
    let input = fill::COLOR.index();
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    let red = ops::add_swatch(&mut doc, "Red", RED).unwrap();
    ops::follow_swatch(&mut doc, fills[0], input, teal).unwrap();
    let shared = swatch_nodes(&doc)[0];
    doc.link(
        SocketRef::new(shared, swatch::COLOR.index()),
        SocketRef::new(fills[1], input),
    )
    .unwrap();
    // The second follows red through a node of its own; the first, teal still.
    ops::follow_swatch(&mut doc, fills[1], input, red).unwrap();
    assert_eq!(swatch_nodes(&doc).len(), 2);
    let followed = fills.map(|paint| ops::followed_swatch(&doc, paint, input));
    assert_eq!(followed, [Some(teal), Some(red)]);
    let mut evaluator = Evaluator::new();
    assert_eq!(drawn(&mut evaluator, &doc), [TEAL, RED]);
    // A row of an input a Swatch node following no swatch drives: its own value, hidden.
    let unbound = doc.add_node(swatch::KIND).unwrap();
    let link = doc.graph().links_into(SocketRef::new(fills[1], input))[0];
    doc.apply(Edit::Unlink(link)).unwrap();
    doc.link(SocketRef::new(unbound, 0), SocketRef::new(fills[1], input))
        .unwrap();
    ops::set_color(&mut doc, fills[1], input, BLACK).unwrap();
    let own = doc.graph().node(fills[1]).unwrap().input(input).cloned();
    assert_eq!(own, Some(Value::Color(BLACK)));
    assert_eq!(
        shown(&doc, fills[1]),
        Some(LinearRgba::new(1.0, 1.0, 1.0, 1.0))
    );
}

#[test]
fn copies_pasted_at_home_follow_their_swatch_as_it_is_now_or_bring_it_back() {
    let (mut doc, page, fills) = document();
    let input = fill::COLOR.index();
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    ops::follow_swatch(&mut doc, fills[0], input, teal).unwrap();
    let square = squares(&doc)[0];
    let mut session = Session::new(doc);
    let copied = ops::copy_objects(session.document(), &[square])
        .unwrap()
        .unwrap();
    session.clipboard_mut().copy_objects(copied);
    // Recolored since: the copy follows it in its color now, its own value too.
    session
        .run("Recolor", |doc| ops::set_swatch_color(doc, teal, RED))
        .unwrap();
    let pasted = session.paste_objects(page).unwrap();
    let doc = session.document();
    let copy = fill_of(doc, pasted[0].copy);
    assert_eq!(ops::followed_swatch(doc, copy, input), Some(teal));
    assert_eq!(shown(doc, copy), Some(RED));
    let own = doc.graph().node(copy).unwrap().input(input).cloned();
    assert_eq!(own, Some(Value::Color(RED)));
    // Removed since: it comes back as it was copied, under an id of its own.
    session
        .run("Remove", |doc| ops::remove_swatch(doc, teal))
        .unwrap();
    let pasted = session.paste_objects(page).unwrap();
    let doc = session.document();
    let copy = fill_of(doc, pasted[0].copy);
    let back = ops::followed_swatch(doc, copy, input).expect("the swatch back");
    let swatch = doc.swatches().get(back).unwrap();
    assert_ne!(back, teal);
    assert_eq!((swatch.name.as_str(), swatch.color), ("Teal", TEAL));
    assert_eq!(shown(doc, copy), Some(TEAL));
}

#[test]
fn following_takes_a_color_input_no_other_node_drives() {
    let (mut doc, _, fills) = document();
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    let red = ops::add_swatch(&mut doc, "Red", RED).unwrap();
    let missing = SwatchId(u64::MAX);
    let input = fill::COLOR.index();
    assert_eq!(
        ops::follow_swatch(&mut doc, fills[0], input, missing),
        Err(OpError::NoSwatch(missing))
    );
    // Not a color: a fill's opacity.
    assert_eq!(
        ops::follow_swatch(&mut doc, fills[0], fill::OPACITY.index(), teal),
        Err(OpError::WrongKind(fills[0]))
    );
    // Driven by a Color node: left to it.
    let value = doc.add_node(color::KIND).unwrap();
    doc.link(SocketRef::new(value, 0), SocketRef::new(fills[1], input))
        .unwrap();
    assert_eq!(
        ops::follow_swatch(&mut doc, fills[1], input, teal),
        Err(OpError::Driven)
    );
    // Following the same swatch again: no step; another: its node names it instead.
    ops::follow_swatch(&mut doc, fills[0], input, teal).unwrap();
    let before = steps(&doc);
    ops::follow_swatch(&mut doc, fills[0], input, teal).unwrap();
    assert_eq!(steps(&doc), before);
    let node = swatch_nodes(&doc);
    ops::follow_swatch(&mut doc, fills[0], input, red).unwrap();
    assert_eq!(swatch_nodes(&doc), node);
    assert_eq!(ops::followed_swatch(&doc, fills[0], input), Some(red));
    assert_eq!(shown(&doc, fills[0]), Some(RED));
    // A Swatch node added in the Node Graph follows nothing, white until it does.
    let added = doc.add_node(swatch::KIND).unwrap();
    assert_eq!(
        doc.graph().node(added).unwrap().settings,
        Settings::Swatch {
            swatch: None,
            color: LinearRgba::new(1.0, 1.0, 1.0, 1.0),
        }
    );
}

#[test]
fn copies_follow_their_swatches_at_home_and_bring_them_to_another_document() {
    let (mut doc, page, fills) = document();
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    ops::follow_swatch(&mut doc, fills[0], fill::COLOR.index(), teal).unwrap();
    let square = squares(&doc)[0];
    let mut session = Session::new(doc);
    let copied = ops::copy_objects(session.document(), &[square])
        .unwrap()
        .unwrap();
    session.clipboard_mut().copy_objects(copied.clone());
    // At home: the copy follows the very swatch.
    let pasted = session.paste_objects(page).unwrap();
    let copy = fill_of(session.document(), pasted[0].copy);
    let input = fill::COLOR.index();
    assert_eq!(
        ops::followed_swatch(session.document(), copy, input),
        Some(teal)
    );
    assert_eq!(session.document().swatches().len(), 1);
    // Elsewhere, with no swatch: a copy of it comes along.
    let (other, new) = ops::new_document().unwrap();
    session.replace(other);
    let pasted = session.paste_objects(new.page).unwrap();
    let doc = session.document();
    let copy = fill_of(doc, pasted[0].copy);
    let brought = ops::followed_swatch(doc, copy, input).expect("a swatch brought");
    let swatch = doc.swatches().get(brought).unwrap();
    assert_eq!((swatch.name.as_str(), swatch.color), ("Teal", TEAL));
    // Pasted again, it follows the one brought.
    let again = session.paste_objects(new.page).unwrap();
    let doc = session.document();
    let copy = fill_of(doc, again[0].copy);
    assert_eq!(ops::followed_swatch(doc, copy, input), Some(brought));
    assert_eq!(doc.swatches().len(), 1);
    // Elsewhere with a Teal of another color: one of its own, in its color.
    let (mut third, new) = ops::new_document().unwrap();
    ops::add_swatch(&mut third, "Teal", RED).unwrap();
    session.replace(third);
    let pasted = session.paste_objects(new.page).unwrap();
    let doc = session.document();
    assert_eq!(doc.swatches().len(), 2);
    let copy = fill_of(doc, pasted[0].copy);
    let own = ops::followed_swatch(doc, copy, input).unwrap();
    assert_eq!(doc.swatches().get(own).unwrap().color, TEAL);
    assert_eq!(shown(doc, copy), Some(TEAL));
    // A Swatch node whose swatch was gone when copied names none elsewhere, in its color.
    let (mut lost, new) = ops::new_document().unwrap();
    let square = ops::add_shape(
        &mut lost,
        new.stack,
        Shape::Rectangle(Vector::new(5.0, 5.0)),
    );
    let square = square.unwrap();
    let paint = fill_of(&lost, square);
    let gone = ops::add_swatch(&mut lost, "Gone", RED).unwrap();
    ops::follow_swatch(&mut lost, paint, input, gone).unwrap();
    lost.apply(Edit::RemoveSwatch(gone)).unwrap();
    session.replace(lost);
    let copied = ops::copy_objects(session.document(), &[square])
        .unwrap()
        .unwrap();
    session.clipboard_mut().copy_objects(copied);
    let (other, new) = ops::new_document().unwrap();
    session.replace(other);
    let pasted = session.paste_objects(new.page).unwrap();
    let doc = session.document();
    assert!(doc.swatches().is_empty());
    let copy = fill_of(doc, pasted[0].copy);
    assert_eq!(shown(doc, copy), Some(RED));
    let nodes = swatch_nodes(doc);
    let settings = &doc.graph().node(nodes[0]).unwrap().settings;
    assert!(matches!(settings, Settings::Swatch { swatch: None, .. }));
}

#[test]
fn swatches_keep_their_order_in_the_file_and_nodes_follow_them_there() {
    let (mut doc, _, fills) = document();
    // Without swatches, no SWAT section.
    let (plain, _) = saved(&doc);
    assert!(!plain.windows(4).any(|tag| tag == b"SWAT"));
    let teal = ops::add_swatch(&mut doc, "Teal", TEAL).unwrap();
    let red = ops::add_swatch(&mut doc, "Red", RED).unwrap();
    ops::follow_swatch(&mut doc, fills[0], fill::COLOR.index(), red).unwrap();
    let (bytes, opened) = saved(&doc);
    assert!(bytes.windows(4).any(|tag| tag == b"SWAT"));
    assert_eq!(opened.content(), doc.content());
    let order = |doc: &Document| -> Vec<SwatchId> {
        doc.swatches().iter().map(|swatch| swatch.id).collect()
    };
    assert_eq!(order(&opened), [teal, red]);
    // The first removed and back: in its place.
    ops::remove_swatch(&mut doc, teal).unwrap();
    assert!(doc.undo());
    assert_eq!(order(&doc), [teal, red]);
    // A node whose color the file gives otherwise takes its swatch's.
    let node = swatch_nodes(&doc)[0];
    doc.apply(Edit::SetSettings {
        node,
        settings: Box::new(Settings::Swatch {
            swatch: Some(red),
            color: BLACK,
        }),
    })
    .unwrap();
    assert_eq!(shown(&saved(&doc).1, fills[0]), Some(RED));
    // One whose swatch the file lacks keeps the color it had, following none, and says so.
    doc.apply(Edit::RemoveSwatch(red)).unwrap();
    let (opened, issues) = file::read(&saved_bytes(&doc)).expect("opened");
    assert_eq!(issues, [Issue::MissingSwatch(red.0)]);
    let opened = opened.document;
    assert_eq!(shown(&opened, fills[0]), Some(BLACK));
    assert_eq!(
        ops::followed_swatch(&opened, fills[0], fill::COLOR.index()),
        None
    );
}

/// The path objects of `doc`'s first page, bottom first.
fn squares(doc: &Document) -> Vec<NodeId> {
    let nodes = doc.graph().nodes();
    let objects = nodes.filter(|node| node.kind().id() == path_object::KIND.id);
    objects.map(koebi_doc::Node::id).collect()
}
