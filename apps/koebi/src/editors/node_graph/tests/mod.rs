//! Tests of the Node Graph editor (#405): a [`Harness`] showing one in a window of its own, under
//! its bar or not; the first framing and Frame All, the wheel and the middle button, the layout
//! beside what each node feeds and around placed nodes, links between their sockets, what lays the
//! nodes out again (another document, names, fonts, metrics) and an invalid link's tooltip. What
//! the nodes show ([`detail`]): fields, unused sockets, the same drawing at any scale, steady
//! frames, labels in every language and the editor's images. Editing their fields ([`edit`]),
//! selecting ([`select`], [`select_all`]), moving ([`moving`]), linking ([`linking`]), deleting
//! ([`deleting`]), muting ([`muting`]) them, hiding their unused sockets ([`sockets`]), showing
//! what their sockets give ([`previews`]), recording the nodes too small to edit ([`pictures`]),
//! cutting their links ([`cutting`]), the context menu ([`menus`]), adding nodes ([`adding`])
//! and uses of the document's groups ([`adding_groups`]), arranging them ([`arranging`]), node
//! groups ([`groups`]) and editing inside one ([`inside`]), through the application's keymap
//! ([`routed`]), and the nodes that move geometry ([`transforming`]). A large graph of 200 nodes
//! and the editor's rows of the performance baseline ([`large`]), and 2 000 nodes at three zooms
//! ([`far`]).

use std::time::Duration;

use koebi_core::input::Modifiers;
use koebi_core::{Rect, Vec2};
use koebi_design::value::{Definition, Value};
use koebi_design::{DesignSystem, Scope};
use koebi_doc::eval::Evaluator;
use koebi_doc::kinds::{float, path_object};
use koebi_doc::{Document, LinkId, NodeId, Session, SocketRef, ops};
use koebi_geom::{Point, Vector};
use koebi_input::{Context, Keymap};
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_tokens::component as c;
use koebi_ui::{Amount, BarLayout, Input, PointerButton, Styles, Ui, UiState, WidgetId};
use koebi_workspace::EditorId;

use super::actions::{PAN, ZOOM_IN};
use super::{FRAME_ALL, LINKS, Shown, View, links, show, style::Style, top_bar};
use crate::actions;
use crate::canvas::Previews;
use crate::editors::golden::Framed;
use crate::editors::picking::Picking;

mod adding;
mod adding_groups;
mod arranging;
mod colors;
mod conversions;
mod cutting;
mod deleting;
mod detail;
mod edit;
pub(crate) mod far;
mod groups;
mod inside;
pub(crate) mod large;
mod linking;
mod math;
mod menus;
mod moving;
mod muting;
mod objects;
mod pictures;
mod previews;
mod ranges;
mod regions;
mod routed;
mod select;
mod select_all;
mod sockets;
mod transforming;
mod types;

const ID: WidgetId = WidgetId::new("node graph");

/// The primary modifier Ctrl+I and Ctrl+G hold: Command on Apple's systems.
#[cfg(target_vendor = "apple")]
const PRIMARY: Modifiers = Modifiers::LEFT_GUI;
#[cfg(not(target_vendor = "apple"))]
const PRIMARY: Modifiers = Modifiers::LEFT_CTRL;

/// The height of the bar and the gap between its items.
const BAR: (f32, f32) = (28.0, 4.0);

/// A Node Graph in a window of its own, frame by frame.
struct Harness {
    session: Session,
    /// The document's generation: another document has another.
    generation: u64,
    view: View,
    design: DesignSystem,
    styles: Styles,
    state: UiState,
    input: Input,
    rect: Rect,
    /// Where its bar lies, if it shows one; the graph below it.
    bar: Option<Rect>,
    /// Where the graph lies when it fills only part of the window, whose menus go past it.
    graph: Option<Rect>,
    scene: Scene,
    previews: Previews,
    /// What gives the previews what the document gives, as the window's does.
    evaluator: Evaluator,
    /// The application's keymap and the contexts under the pointer, for what goes through it
    /// ([`select`]).
    keymap: Keymap,
    chain: Vec<Context>,
    /// The eyedropper's session, which the object fields start and read.
    picking: Picking,
    /// Where the pointer is, and the modifiers held, as the keymap was told.
    pointer: Vec2,
    modifiers: Modifiers,
    /// The operation the context menu chose on the last frame.
    chosen: Option<&'static str>,
}

impl Harness {
    /// A Node Graph of `document`, 320 by 240.
    fn new(document: Document) -> Self {
        Self::sized(document, Vec2::new(320.0, 240.0))
    }

    /// A Node Graph of `document`, `size` large.
    fn sized(document: Document, size: Vec2) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut input = Input::new();
        input.set_time(Duration::from_secs(1));
        let mut harness = Self {
            session: Session::new(document),
            generation: 1,
            view: View::default(),
            styles: Styles::resolve(&design),
            design,
            state,
            input,
            rect: Rect::from_origin_size(Vec2::ZERO, size),
            bar: None,
            graph: None,
            scene: Scene::new(),
            previews: Previews::default(),
            evaluator: Evaluator::new(),
            keymap: Keymap::new(&actions::GROUPS).expect("the default shortcuts do not conflict"),
            chain: Vec::new(),
            picking: Picking::default(),
            pointer: Vec2::ZERO,
            modifiers: Modifiers::NONE,
            chosen: None,
        };
        harness.frame();
        harness
    }

    /// A Node Graph of `document`, 320 by 240, under its bar.
    fn with_bar(document: Document) -> Self {
        let mut harness = Self::new(document);
        harness.bar = Some(Rect::from_origin_size(Vec2::ZERO, Vec2::new(320.0, BAR.0)));
        // Framed anew for the graph below the bar.
        harness.view.is_framed = false;
        harness.frame();
        harness
    }

    fn frame(&mut self) {
        self.scene.clear();
        self.state.set_window(self.rect);
        self.previews.begin_frame();
        let graph = self.graph_rect();
        {
            let mut ui = Ui::new(&mut self.scene, &self.styles, &self.input, &mut self.state);
            let shown = Shown {
                editor: EditorId::from_saved(5),
                session: &mut self.session,
                generation: self.generation,
                window: self.rect,
                previews: &mut self.previews,
                picking: &mut self.picking,
            };
            self.chosen = show(&mut ui, ID, graph, &self.design, &mut self.view, shown);
            // As the window draws them: the bar after the editor.
            if let Some(bar) = self.bar {
                let mut layout = BarLayout::new(bar, BAR.1);
                let shown = (&mut self.session, EditorId::from_saved(5));
                top_bar(&mut ui, ID, &mut self.view, &mut layout, shown);
            }
        }
        self.input.end_frame();
    }

    /// Where the graph lies: the part of the window set apart for it, or below the bar if it
    /// shows one.
    fn graph_rect(&self) -> Rect {
        if let Some(graph) = self.graph {
            return graph;
        }
        self.bar.map_or(self.rect, |bar| {
            Rect::from_min_max(Vec2::new(self.rect.min.x, bar.max.y), self.rect.max)
        })
    }

    /// Clicks at `at` with the left button, a frame for the press and one for the release.
    fn click(&mut self, at: Vec2) {
        self.input.pointer_moved(at);
        self.frame();
        self.input.button(PointerButton::Primary, true, at);
        self.frame();
        self.input.button(PointerButton::Primary, false, at);
        self.frame();
    }

    /// Shows `node` at its size, the middle of the view on its top-left corner moved by
    /// `offset`.
    #[track_caller]
    fn up_close(&mut self, node: NodeId, offset: Vec2) {
        let rect = self.view.shapes.rect(node).expect("laid out");
        let at = rect.min + offset;
        self.view.camera.zoom = 1.0;
        self.view.camera.center = Point::new(f64::from(at.x), f64::from(at.y));
        self.frame();
    }

    /// Moves the clock by `delay` and draws a frame.
    fn later(&mut self, delay: Duration) {
        self.input.set_time(self.input.time() + delay);
        self.frame();
    }

    fn style(&self) -> Style {
        Style::resolve(&self.design)
    }

    /// Where graph point `point` lies on screen.
    fn screen(&self, point: Vec2) -> Vec2 {
        let point = Point::new(f64::from(point.x), f64::from(point.y));
        self.view.camera.screen(self.graph_rect(), point)
    }

    /// The graph point under screen point `point`.
    fn graph(&self, point: Vec2) -> Point {
        self.view.camera.document(self.graph_rect(), point)
    }

    /// Where `node` lies on screen.
    #[track_caller]
    fn on_screen(&self, node: NodeId) -> Rect {
        let rect = self.view.shapes.rect(node).expect("a node laid out");
        Rect::from_min_max(self.screen(rect.min), self.screen(rect.max))
    }

    /// Where the invalid link `link` into the paints of `object` ends, on screen, just left of
    /// its input, past the reach of its socket, which a press would link.
    fn end_of(&self, object: NodeId, link: LinkId) -> Vec2 {
        let order = self
            .session
            .document()
            .graph()
            .position_of(link)
            .unwrap_or(0);
        let end = self
            .view
            .shapes
            .input(object, path_object::PAINTS.index(), order, &self.style())
            .expect("an input");
        let reach = super::linking::reach(&self.style(), self.view.camera.zoom);
        self.screen(end - Vec2::new(reach + 2.0, 0.0))
    }

    /// Edits the document with `edit`, as another editor would.
    fn edit(&mut self, edit: impl FnOnce(&mut Document)) {
        edit(self.session.document_mut().expect("no gesture runs"));
    }

    /// Opens `document` in place of the one shown.
    fn open(&mut self, document: Document) {
        self.session = Session::new(document);
        self.generation += 1;
    }

    /// The width of `node`, in graph units.
    #[track_caller]
    fn width(&self, node: NodeId) -> f32 {
        self.view.shapes.rect(node).expect("laid out").width()
    }
}

impl Framed for Harness {
    fn frame(&mut self) {
        Harness::frame(self);
    }

    fn parts(&mut self) -> (&Document, &mut Previews) {
        (self.session.document(), &mut self.previews)
    }

    fn scene(&self) -> &Scene {
        &self.scene
    }

    fn design(&self) -> &DesignSystem {
        &self.design
    }
}

/// A new document with a rectangle, and a number linked into the rectangle's paints: a link
/// whose types do not connect.
fn document() -> (Document, NodeId, NodeId, LinkId) {
    linked_into(path_object::PAINTS.index())
}

/// A new document with a rectangle, and a number linked into the rectangle's input `input`.
fn linked_into(input: usize) -> (Document, NodeId, NodeId, LinkId) {
    let (mut document, page) = ops::new_document().expect("a document");
    let rectangle = ops::add_shape(
        &mut document,
        page.stack,
        ops::Shape::Rectangle(Vector::new(40.0, 20.0)),
    )
    .expect("a shape");
    let number = document.add_node(float::KIND).expect("a node");
    let link = document
        .link(SocketRef::new(number, 0), SocketRef::new(rectangle, input))
        .expect("a link");
    (document, rectangle, number, link)
}

#[test]
fn a_new_document_shows_every_node_framed() {
    let (document, ..) = document();
    let nodes: Vec<_> = document.graph().nodes().map(koebi_doc::Node::id).collect();
    let harness = Harness::new(document);
    let all = harness.view.shapes.bounds().expect("nodes");
    let shown = Rect::from_min_max(harness.screen(all.min), harness.screen(all.max));
    assert!(harness.rect.inset(-0.5).contains(shown.min), "{shown:?}");
    assert!(harness.rect.inset(-0.5).contains(shown.max), "{shown:?}");
    // Each node apart from the others.
    for (index, node) in nodes.iter().enumerate() {
        let rect = harness.on_screen(*node);
        for other in &nodes[..index] {
            let other = harness.on_screen(*other);
            let overlap = rect.intersection(&other).filter(|both| !both.is_empty());
            assert_eq!(overlap, None, "{node:?} at {rect:?} covers {other:?}");
        }
    }
}

#[test]
fn the_wheel_zooms_around_the_pointer_and_the_middle_button_drags() {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let at = Vec2::new(200.0, 90.0);
    harness.input.pointer_moved(at);
    harness.frame();
    let (held, zoom) = (harness.graph(at), harness.view.camera.zoom);
    harness.input.trigger_by(&ZOOM_IN, Amount::Notches(1.0));
    harness.frame();
    let step = harness.style().zoom_step;
    assert!((harness.view.camera.zoom - zoom * step).abs() < 1e-9);
    assert!((harness.graph(at) - held).length() < 1e-6);
    // The middle button: what lies under the press follows the pointer.
    harness.input.button(PointerButton::Middle, true, at);
    harness.input.trigger(&PAN);
    harness.frame();
    // The pointer locked, its motion moves the canvas.
    let to = Vec2::new(150.0, 120.0);
    harness.input.pointer_moved_by(to - at);
    harness.frame();
    assert!((harness.graph(to) - held).length() < 1e-4);
    harness.input.button(PointerButton::Middle, false, to);
    harness.frame();
    let camera = harness.view.camera;
    harness.input.pointer_moved(at);
    harness.frame();
    assert_eq!(harness.view.camera, camera);
}

#[test]
fn frame_all_moves_back_to_every_node_eased() {
    let (document, ..) = document();
    let mut harness = Harness::new(document);
    let framed = harness.view.camera;
    harness.input.pointer_moved(Vec2::new(100.0, 100.0));
    for _ in 0..4 {
        harness.input.trigger_by(&ZOOM_IN, Amount::Notches(1.0));
        harness.frame();
    }
    assert_ne!(harness.view.camera, framed);
    harness.input.trigger(&FRAME_ALL);
    harness.frame();
    harness.later(Duration::from_millis(50));
    assert_ne!(harness.view.camera, framed, "eased, not at once");
    harness.later(Duration::from_secs(2));
    assert!((harness.view.camera.center - framed.center).length() < 1e-6);
    assert!((harness.view.camera.zoom - framed.zoom).abs() < 1e-9);
}

#[test]
fn nodes_lie_left_of_what_they_feed_and_links_join_their_sockets() {
    let (document, rectangle, number, invalid) = document();
    let harness = Harness::new(document);
    let style = harness.style();
    let graph = harness.session.document().graph();
    let shapes = &harness.view.shapes;
    for link in graph.links() {
        let (from, to) = (
            shapes.rect(link.from.node).expect("laid out"),
            shapes.rect(link.to.node).expect("laid out"),
        );
        assert!(from.max.x < to.min.x, "{link:?}: {from:?} feeds {to:?}");
        let order = graph.position_of(link.id).unwrap_or(0);
        let output = shapes.output(link.from.node, link.from.index, &style);
        let input = shapes.input(link.to.node, link.to.index, order, &style);
        let (output, input) = (output.expect("an output"), input.expect("an input"));
        assert_eq!(output.x, from.max.x);
        assert_eq!(input.x, to.min.x);
        assert!(from.min.y < output.y && output.y < from.max.y, "{link:?}");
        assert!(to.min.y < input.y && input.y < to.max.y, "{link:?}");
    }
    // The rectangle's paints take two links at least, one below the other.
    let paints = SocketRef::new(rectangle, path_object::PAINTS.index());
    let ends = graph.links_into(paints);
    assert!(ends.contains(&invalid) && ends.len() >= 2, "{ends:?}");
    let at = |order| shapes.input(rectangle, paints.index, order, &style);
    assert!(at(0).expect("an end").y < at(1).expect("an end").y);
    // The number, whose link is invalid, still lies left of the rectangle.
    assert!(harness.on_screen(number).max.x < harness.on_screen(rectangle).min.x);
}

#[test]
fn the_layout_changes_with_the_graph_and_keeps_placed_nodes() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let before = harness.view.shapes.rect(number).expect("laid out");
    harness.frame();
    assert_eq!(harness.view.shapes.rect(number), Some(before));
    // Placed: it lies where it was put.
    harness.edit(|document| {
        ops::place_nodes(document, &[], &[(number, Some(Point::new(-900.0, 400.0)))])
            .expect("placed");
    });
    harness.frame();
    let rect = harness.view.shapes.rect(number).expect("laid out");
    assert_eq!(rect.min, Vec2::new(-900.0, 400.0));
    // Another node: laid out too, the document unchanged for it.
    let mut added = NodeId(0);
    harness.edit(|document| added = document.add_node(float::KIND).expect("a node"));
    harness.frame();
    assert!(harness.view.shapes.rect(added).is_some());
    let graph = harness.session.document().graph();
    let placed: Vec<_> = graph
        .nodes()
        .filter(|node| node.position.is_some())
        .map(koebi_doc::Node::id)
        .collect();
    assert_eq!(placed, [number]);
}

#[test]
fn the_pointer_resting_on_an_invalid_link_says_why() {
    let (document, rectangle, _, invalid) = document();
    let mut harness = Harness::new(document);
    let at = harness.end_of(rectangle, invalid);
    harness.input.pointer_moved(at);
    harness.frame();
    harness.frame();
    harness.later(harness.styles.input.tooltip_delay);
    let reason = harness
        .view
        .tip
        .as_ref()
        .map(|tip| (tip.link, tip.reason.as_str()));
    let why = "An output of type number does not connect to an input of type paint: the input \
               keeps its own value.";
    assert_eq!(reason, Some((invalid, why)));
    let link = ID.with(LINKS).with(invalid.0);
    assert_eq!(harness.state.tooltip_shown(), Some(link));
    // Away from it: no link.
    harness.input.pointer_moved(Vec2::new(2.0, 2.0));
    harness.frame();
    harness.frame();
    assert_eq!(harness.state.tooltip_shown(), None);
    assert_ne!(harness.state.hovered(), Some(link));
}

#[test]
fn a_link_under_a_node_says_nothing_there() {
    let (document, rectangle, _, invalid) = document();
    let mut harness = Harness::new(document);
    // Just inside the rectangle's node, where the link ends.
    let order = harness
        .session
        .document()
        .graph()
        .position_of(invalid)
        .unwrap_or(0);
    let end = harness
        .view
        .shapes
        .input(
            rectangle,
            path_object::PAINTS.index(),
            order,
            &harness.style(),
        )
        .expect("an input");
    let inside = harness.screen(end + Vec2::new(3.0, 0.0));
    assert!(harness.on_screen(rectangle).contains(inside));
    harness.input.pointer_moved(inside);
    harness.frame();
    harness.frame();
    harness.later(harness.styles.input.tooltip_delay);
    assert_eq!(harness.view.tip, None);
    assert_eq!(harness.state.tooltip_shown(), None);
}

#[test]
fn a_link_closing_a_cycle_says_so() {
    let (mut document, _) = ops::new_document().expect("a document");
    let first = document.add_node(float::KIND).expect("a node");
    let second = document.add_node(float::KIND).expect("a node");
    document
        .link(SocketRef::new(first, 0), SocketRef::new(second, 0))
        .expect("a link");
    let closing = document
        .link(SocketRef::new(second, 0), SocketRef::new(first, 0))
        .expect("a link");
    assert_eq!(
        links::reason(document.graph(), closing).as_deref(),
        Some("This link closes a cycle: the input keeps its own value.")
    );
}

#[test]
fn another_document_is_laid_out_anew_even_alike() {
    // The same edits, one link apart: the same structure's and document's revisions.
    let (first, ..) = linked_into(path_object::PAINTS.index());
    let masks = path_object::MASKS.index();
    let (second, rectangle, _, link) = linked_into(masks);
    assert_eq!(first.graph().structure(), second.graph().structure());
    assert_eq!(first.revision(), second.revision());
    let mut harness = Harness::new(first);
    let moved = harness.view.shapes.wire(link).expect("laid out");
    harness.open(second);
    harness.frame();
    let style = harness.style();
    let curve = harness.view.shapes.wire(link).expect("laid out");
    let end = harness.view.shapes.input(rectangle, masks, 0, &style);
    assert_eq!(Some(curve[3]), end);
    assert_ne!(curve, moved);
}

#[test]
fn names_fonts_and_metrics_measure_the_nodes_again() {
    let (document, _, number, _) = document();
    let mut harness = Harness::new(document);
    let style = harness.style();
    // A name of its own, wider than a node is at least.
    harness.edit(|document| {
        ops::rename(
            document,
            number,
            "A number with a name far wider than a node",
        )
        .expect("renamed");
    });
    harness.frame();
    let renamed = harness.width(number);
    assert!(renamed > style.min_width, "{renamed}");
    // Without fonts, the labels take no room; with them again, the node is as wide as before.
    harness.state.set_fonts(Fonts::new());
    harness.frame();
    assert_eq!(harness.width(number), style.min_width);
    harness.state.set_fonts(Fonts::with_embedded());
    harness.frame();
    assert_eq!(harness.width(number), renamed);
    // A wider padding, on each side.
    let padding = Definition::Value(Value::Dimension(style.padding + 10.0));
    harness
        .design
        .set_override(
            Scope::Global,
            c::NODE_BOX_PADDING_HORIZONTAL_DEFAULT.into(),
            padding,
        )
        .expect("a padding");
    harness.frame();
    assert_eq!(harness.width(number), renamed + 20.0);
    assert_eq!(harness.state.truncated_labels().count(), 0);
}
