//! The Node Graph's harness driven as a window drives an editor: its input routed through the
//! application's keymap, by the contexts under the pointer; and what the tests of selecting
//! ([`super::select`]) and moving ([`super::moving`]) ask of the graph shown.

use std::time::Instant;

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::{NodeId, Selection};
use koebi_geom::Point;
use koebi_input::{InputEvent, InputSettings};

use super::Harness;
use crate::actions;
use crate::operations::{self, Outcome, step_name};

/// How far a drag or a move goes in these tests, on screen.
pub(super) const MOTION: Vec2 = Vec2::new(36.0, 22.0);

impl Harness {
    /// Feeds `event` to the keymap, through the contexts at `position`, and triggers what it
    /// says.
    pub(super) fn send(&mut self, event: InputEvent, position: Vec2) {
        self.state.chain_at(Some(position), &mut self.chain);
        let triggers = self.keymap.handle(
            event,
            &self.chain,
            &InputSettings::default(),
            Instant::now(),
        );
        for triggered in triggers.iter() {
            self.input
                .trigger_by(triggered.action, actions::amount(triggered.gesture.kind));
        }
    }

    pub(super) fn hold(&mut self, modifiers: Modifiers) {
        self.modifiers = modifiers;
        self.input.set_modifiers(modifiers);
    }

    /// Moves the pointer to `position`, then draws a frame.
    pub(super) fn move_to(&mut self, position: Vec2) {
        // As the window feeds it: the position, and the motion that a locked pointer reports
        // alone.
        self.input.pointer_moved_by(position - self.pointer);
        self.pointer = position;
        self.input.pointer_moved(position);
        let modifiers = self.modifiers;
        let event = InputEvent::PointerMove {
            position,
            modifiers,
        };
        self.send(event, position);
        self.frame();
    }

    /// Presses or releases `button` where the pointer is, then draws a frame.
    pub(super) fn button(&mut self, button: MouseButton, down: bool) {
        let position = self.pointer;
        self.input.mouse_button(button, down);
        if let Some(pointer) = actions::pointer_button(button) {
            self.input.button(pointer, down, position);
        }
        let modifiers = self.modifiers;
        let event = InputEvent::Button {
            button,
            down,
            clicks: 1,
            position,
            modifiers,
        };
        self.send(event, position);
        self.frame();
    }

    /// Presses and releases `key` where the pointer is, through the keymap.
    fn stroke(&mut self, key: Key) {
        let position = self.pointer;
        let modifiers = self.modifiers;
        for down in [true, false] {
            self.input.key(key, down);
            let event = InputEvent::Key {
                key,
                down,
                repeat: false,
                modifiers,
            };
            self.send(event, position);
        }
    }

    /// Presses and releases `key`, then draws a frame.
    pub(super) fn press(&mut self, key: Key) {
        self.stroke(key);
        self.frame();
    }

    /// Presses and releases `key`, runs the operations it triggered as the window does, then
    /// draws a frame. Returns what they said.
    pub(super) fn press_running(&mut self, key: Key) -> Vec<Outcome> {
        self.stroke(key);
        let mut said = Vec::new();
        for operation in operations::all() {
            if self.input.triggered(operation.action()) && operation.poll(&self.session) {
                said.push(operation.run(&mut self.session));
            }
        }
        self.frame();
        said
    }

    /// Presses `key` with `modifiers` held, runs what it triggered, and draws a frame.
    pub(super) fn chord_running(&mut self, modifiers: Modifiers, key: Key) -> Vec<Outcome> {
        self.hold(modifiers);
        let said = self.press_running(key);
        self.hold(Modifiers::NONE);
        said
    }

    /// Turns the wheel by `delta` notches where the pointer is, then draws a frame.
    pub(super) fn wheel(&mut self, delta: Vec2) {
        let position = self.pointer;
        self.input.scrolled(delta);
        let modifiers = self.modifiers;
        let event = InputEvent::Wheel {
            delta,
            position,
            modifiers,
        };
        self.send(event, position);
        self.frame();
    }

    /// Clicks at `at` with the left button, through the keymap.
    pub(super) fn click_on(&mut self, at: Vec2) {
        self.move_to(at);
        self.button(MouseButton::Left, true);
        self.button(MouseButton::Left, false);
    }

    /// Clicks at `at` with Shift held.
    pub(super) fn shift_click_on(&mut self, at: Vec2) {
        self.hold(Modifiers::LEFT_SHIFT);
        self.click_on(at);
        self.hold(Modifiers::NONE);
    }

    /// Presses the left button at `from` and drags to `to`, through the middle, the button held.
    pub(super) fn drag_to(&mut self, from: Vec2, to: Vec2) {
        self.move_to(from);
        self.button(MouseButton::Left, true);
        self.move_to((from + to) * 0.5);
        self.move_to(to);
    }

    /// The middle of the header of `node`, on screen.
    #[track_caller]
    pub(super) fn header(&self, node: NodeId) -> Vec2 {
        let rect = self.on_screen(node);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a zoom between the editor's bounds"
        )]
        let height = self.style().header_height * self.view.camera.zoom as f32;
        Vec2::new(
            rect.center().x,
            rect.min.y + (height / 2.0).min(rect.height() / 2.0),
        )
    }

    /// A point of the graph near its corner `corner` (0 top left, 1 top right, 2 bottom left, 3
    /// bottom right) where no node lies.
    #[track_caller]
    pub(super) fn nowhere(&self, corner: usize) -> Vec2 {
        let rect = self.graph_rect().inset(6.0);
        let at = Vec2::new(
            if corner.is_multiple_of(2) {
                rect.min.x
            } else {
                rect.max.x
            },
            if corner < 2 { rect.min.y } else { rect.max.y },
        );
        assert_eq!(self.node_under(at), None, "a node lies at {at:?}");
        at
    }

    /// The node under `at`, on screen.
    pub(super) fn node_under(&self, at: Vec2) -> Option<NodeId> {
        let point = self.graph(at);
        #[allow(
            clippy::cast_possible_truncation,
            reason = "a point of the graph on screen"
        )]
        let point = Vec2::new(point.x as f32, point.y as f32);
        self.view.shapes.node_at(point, self.selection())
    }

    pub(super) fn selection(&self) -> &Selection {
        self.session.selection()
    }

    /// The graph the editor shows.
    pub(super) fn shown_graph(&self) -> &koebi_doc::Graph {
        self.view.graph(self.session.document())
    }

    /// Where `node`, a node of the graph shown, was placed, if it was.
    pub(super) fn placed(&self, node: NodeId) -> Option<Point> {
        let graph = self.shown_graph();
        graph.node(node).and_then(|node| node.position)
    }

    /// Where `node` lies, its top-left corner in graph units.
    #[track_caller]
    pub(super) fn laid(&self, node: NodeId) -> Point {
        let rect = self.view.shapes.rect(node).expect("laid out");
        Point::new(f64::from(rect.min.x), f64::from(rect.min.y))
    }

    /// The graph's motion for `motion` on screen.
    pub(super) fn graph_motion(&self, motion: Vec2) -> Point {
        let zoom = self.view.camera.zoom;
        Point::new(f64::from(motion.x) / zoom, f64::from(motion.y) / zoom)
    }

    /// The undo steps' names, in English, the last last.
    pub(super) fn steps(&self) -> Vec<String> {
        let document = self.session.document();
        let named = document.undo_labels().map(step_name);
        named.map(str::to_owned).collect()
    }

    /// The nodes of the graph shown the screen's `rect` crosses, in the graph's order.
    pub(super) fn crossed_by(&self, rect: Rect) -> Vec<NodeId> {
        let graph = self.shown_graph();
        graph
            .nodes()
            .map(koebi_doc::Node::id)
            .filter(|&node| {
                self.view.shapes.rect(node).is_some()
                    && self.on_screen(node).intersection(&rect).is_some()
            })
            .collect()
    }
}

/// Whether `point` lies within a thousandth of `expected`.
#[track_caller]
pub(super) fn assert_near(point: Option<Point>, expected: Point) {
    let point = point.expect("placed");
    assert!(
        (point - expected).length() < 1e-3,
        "{point:?} for {expected:?}"
    );
}
