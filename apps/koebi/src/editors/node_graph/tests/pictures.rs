//! The pictures of the nodes too small to edit (ADR 0041): recorded once, given again as the
//! view pans and zooms and where a node moves, recorded again for the node that changed alone
//! (its value, its name, its muting, a link into it, its selection, its group's interface, a
//! node added or gone), every one when the language, the units, the theme, the window's pixels
//! or what the fields may edit change; what nodes show of their sockets recorded again when it
//! changes; and drawn as an editor showing the same graph afresh draws it.

use koebi_doc::kinds::{float, math};
use koebi_doc::ops::Reach;
use koebi_doc::session::Owner;
use koebi_doc::{
    Document, Edit, GroupSocket, Interface, InterfaceChange, NodeId, Quantity, Selection, Setup,
    SocketRef, SocketType, UnitSystem, Value, ops,
};
use koebi_geom::Point;
use koebi_ui::Styles;

use super::detail::all_at;
use super::linking::VALUE;
use super::previews::previewed_number;
use super::{Harness, document};
use crate::operations::APPLICATION;

/// Far out, as a node's labels are too small to read.
const FAR: f64 = 0.2;

/// A harness showing every node of `document` far out, what was recorded on the way forgotten.
fn far(document: Document) -> Harness {
    let mut harness = Harness::new(document);
    all_at(&mut harness, FAR);
    harness.view.pictures.take_recorded();
    harness
}

/// Selects `node` alone in `harness`, as another editor would.
fn select(harness: &mut Harness, node: NodeId) {
    let mut selection = Selection::default();
    selection.select_node(node);
    (harness.session.select(APPLICATION, selection)).expect("selected");
}

/// How many nodes' pictures, then pictures of what they show of their sockets, the next frame
/// of `harness` records.
fn recorded(harness: &mut Harness) -> (usize, usize) {
    harness.frame();
    harness.view.pictures.take_recorded()
}

/// Asserts that `harness` drew what an editor showing its document afresh, from the same view,
/// with `selected` selected and what its nodes show of their sockets given, draws: the same
/// rectangles and glyphs, a glyph moved by its picture lying within a thousandth of a pixel of
/// where it was drawn.
#[track_caller]
fn assert_drawn_afresh(harness: &Harness, selected: Option<NodeId>) {
    let mut fresh = Harness::new(harness.session.document().clone());
    fresh.view.camera = harness.view.camera;
    if let Some(node) = selected {
        select(&mut fresh, node);
    }
    fresh.frame();
    fresh.give();
    fresh.frame();
    let (drawn, given) = (fresh.scene.glyphs(), harness.scene.glyphs());
    assert_eq!(drawn.len(), given.len());
    for (drawn, given) in drawn.iter().zip(given) {
        let near =
            (drawn.origin - given.origin).length() < 1e-3 && (drawn.size - given.size).abs() < 1e-3;
        let alike =
            (drawn.font, drawn.glyph, drawn.color) == (given.font, given.glyph, given.color);
        assert!(near && alike, "{drawn:?} is not {given:?}");
    }
    assert!(fresh.scene.rect_fills().eq(harness.scene.rect_fills()));
    assert_eq!(fresh.scene.rect_count(), harness.scene.rect_count());
}

#[test]
fn a_node_is_recorded_once_and_again_when_it_changes_alone() {
    let (document, _, number, _) = document();
    let mut harness = far(document);
    let count = harness.session.document().graph().nodes().count();
    assert_eq!(recorded(&mut harness), (0, 0));
    // Panned and zoomed out further: given again, moved and scaled.
    let center = harness.view.camera.center;
    harness.view.camera.center = Point::new(center.x + 37.5, center.y - 12.25);
    harness.view.camera.zoom = FAR * 0.6;
    assert_eq!(recorded(&mut harness), (0, 0));
    assert_drawn_afresh(&harness, None);
    // Moved: given again where it lies.
    harness.edit(|document| {
        let place = Some(Point::new(-310.5, 140.25));
        ops::place_nodes(document, &[], &[(number, place)]).expect("placed");
    });
    assert_eq!(recorded(&mut harness), (0, 0));
    assert_drawn_afresh(&harness, None);
    // Its value, its name.
    harness.edit(|document| {
        let value = Value::Float(12.5);
        let edit = Edit::SetInput {
            node: number,
            index: VALUE,
            value,
        };
        document.apply(edit).expect("a number");
    });
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
    harness.edit(|document| {
        ops::rename(document, number, "Radius").expect("renamed");
    });
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
    // A node added, then a link into it: the others moved at most.
    let mut other = None;
    harness.edit(|document| {
        other = Some(document.add_node(float::KIND).expect("a node"));
    });
    let other = other.expect("added");
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
    harness.edit(|document| {
        let (from, to) = (SocketRef::new(number, 0), SocketRef::new(other, VALUE));
        document.link(from, to).expect("a link");
    });
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
    // Selected.
    select(&mut harness, number);
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, Some(number));
    // Another language: every label.
    let language = (koebi_i18n::languages().iter())
        .find(|language| language.code() != koebi_i18n::language().code())
        .expect("another language");
    koebi_i18n::with_language(language, || {
        assert_eq!(recorded(&mut harness).0, count + 1);
    });
}

#[test]
fn what_a_node_shows_of_a_socket_is_recorded_again_when_it_changes() {
    let (document, _, number, ..) = previewed_number();
    let mut harness = far(document);
    assert_eq!(recorded(&mut harness), (0, 0));
    // The value it was waiting for, once given.
    harness.give();
    assert_eq!(recorded(&mut harness), (0, 1));
    assert_eq!(recorded(&mut harness), (0, 0));
    assert_drawn_afresh(&harness, None);
    // Another value: the number's field and the Preview's value.
    harness.edit(|document| {
        let value = Value::Float(4.0);
        let edit = Edit::SetInput {
            node: number,
            index: VALUE,
            value,
        };
        document.apply(edit).expect("a number");
    });
    assert_eq!(recorded(&mut harness), (1, 0));
    harness.give();
    assert_eq!(recorded(&mut harness), (0, 1));
    assert_drawn_afresh(&harness, None);
}

#[test]
fn nodes_that_come_or_go_leave_the_others_pictures_as_they_were() {
    let (document, _, number, _) = document();
    let mut harness = far(document);
    // Nodes after the number, whose places among the nodes shift when it goes or comes back.
    let mut later = None;
    harness.edit(|document| {
        later = Some(document.add_node(math::KIND).expect("a node"));
        for _ in 0..2 {
            document.add_node(float::KIND).expect("a node");
        }
    });
    let later = later.expect("added");
    assert_eq!(recorded(&mut harness).0, 3);
    // The number gone: the rectangle loses the link from it.
    harness.edit(|document| {
        ops::remove_nodes(document, &[], &[number], Reach::Alone).expect("removed");
    });
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
    // Back with its link.
    assert!(harness.session.undo().expect("no gesture runs"));
    assert_eq!(recorded(&mut harness).0, 2);
    assert_drawn_afresh(&harness, None);
    // Muted.
    harness.edit(|document| {
        let muted = ops::mute_nodes(document, &[], &[later], true).expect("muted");
        assert_eq!(muted, 1);
    });
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
}

#[test]
fn a_use_is_recorded_again_when_its_group_s_interface_changes() {
    let socket = |name: &str| GroupSocket {
        name: name.into(),
        ty: SocketType::Float,
        quantity: Quantity::Scalar,
    };
    let mut document = Document::new();
    let interface = Interface {
        inputs: vec![socket("Width")],
        outputs: vec![socket("Area")],
    };
    let group = (document.add_group("Plates", interface)).expect("a group");
    document.use_group(group).expect("a use");
    document.add_node(float::KIND).expect("a node");
    let mut harness = far(document);
    harness.edit(|document| {
        let change = InterfaceChange {
            group,
            interface: Interface {
                inputs: vec![socket("Height")],
                outputs: vec![socket("Area")],
            },
            inputs: vec![Some(0)],
            outputs: vec![Some(0)],
        };
        (document.apply(Edit::SetInterface(Box::new(change)))).expect("renamed");
    });
    assert_eq!(recorded(&mut harness).0, 1);
    assert_drawn_afresh(&harness, None);
}

#[test]
fn every_node_is_recorded_again_when_what_they_all_show_changes() {
    let (document, ..) = document();
    let mut harness = far(document);
    let count = harness.session.document().graph().nodes().count();
    // Other units: the lengths of the fields.
    harness.edit(|document| {
        let setup = Setup {
            units: UnitSystem::Imperial,
            ..document.setup()
        };
        document.apply(Edit::SetSetup(setup)).expect("set up");
    });
    assert_eq!(recorded(&mut harness).0, count);
    assert_drawn_afresh(&harness, None);
    // A gesture of another editor's, which the fields show they wait for, then its end.
    let elsewhere = Owner(999);
    (harness.session.begin(elsewhere, "Elsewhere")).expect("begun");
    assert_eq!(recorded(&mut harness).0, count);
    assert!(harness.session.cancel(elsewhere));
    assert_eq!(recorded(&mut harness).0, count);
    // Another theme, and other pixels.
    let design = &mut harness.design;
    let active = design.active_theme();
    let other = (design.themes().map(|(theme, _)| theme))
        .find(|&theme| theme != active)
        .expect("another theme");
    design.set_active_theme(other).expect("a theme");
    harness.styles = Styles::resolve(&harness.design);
    assert_eq!(recorded(&mut harness).0, count);
    harness.state.set_scale_factor(1.5);
    assert_eq!(recorded(&mut harness).0, count);
    assert_eq!(recorded(&mut harness).0, 0);
}
