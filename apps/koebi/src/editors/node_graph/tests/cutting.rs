//! Cutting the Node Graph's links (#405), through the application's keymap: Ctrl with the right
//! button dragged across links removes those it crosses as one step that undo brings back, at
//! any zoom; what cuts nothing (a line crossing no link or past the editor's edge, Escape and
//! Delete, another editor's gesture at the drag's start or at the release); steady frames and
//! the editor's image.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::session::Owner;
use koebi_doc::{NodeId, ops};
use koebi_geom::Point;

use super::Harness;
use super::linking::{LAYERS, numbers};
use crate::editors::golden::assert_golden;

impl Harness {
    /// A line down the graph at `x` on screen: from its top, through its middle, to its bottom.
    pub(super) fn down_at(&self, x: f32) -> [Vec2; 3] {
        let rect = self.graph_rect().inset(6.0);
        [rect.min.y, rect.center().y, rect.max.y].map(|y| Vec2::new(x, y))
    }

    /// Between the right edge of `left` and the left edge of `right`, on screen.
    pub(super) fn between(&self, left: NodeId, right: NodeId) -> f32 {
        f32::midpoint(self.on_screen(left).max.x, self.on_screen(right).min.x)
    }

    /// Presses the right button at `points`' first with Ctrl held and draws the line through the
    /// others, the button still held.
    pub(super) fn start_cut(&mut self, points: &[Vec2]) {
        self.hold(Modifiers::LEFT_CTRL);
        let mut points = points.iter();
        if let Some(&first) = points.next() {
            self.move_to(first);
        }
        self.button(MouseButton::Right, true);
        for &point in points {
            self.move_to(point);
        }
    }

    /// Releases the right button and Ctrl.
    pub(super) fn end_cut(&mut self) {
        self.button(MouseButton::Right, false);
        self.hold(Modifiers::NONE);
    }

    /// Draws a line through `points`, Ctrl and the right button held, then releases them.
    pub(super) fn cut_through(&mut self, points: &[Vec2]) {
        self.start_cut(points);
        self.end_cut();
    }

    /// How many links the Merge takes.
    fn merged(&self, merge: NodeId) -> usize {
        self.sources(merge, LAYERS).len()
    }
}

#[test]
fn a_line_drawn_across_links_cuts_them_in_one_step_that_undo_brings_back() {
    let (document, [a, b, _], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    // Between the first number and the others: its link alone.
    let line = harness.down_at(harness.between(a, b));
    harness.start_cut(&line);
    assert!(harness.view.cutting.is_cutting());
    // Nothing cut while the line is drawn.
    assert_eq!(harness.sources(merge, LAYERS), [a, b]);
    harness.end_cut();
    assert!(!harness.view.cutting.is_cutting());
    assert_eq!(harness.sources(merge, LAYERS), [b]);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.last_step().as_deref(), Some("Cut Links"));
    // The nodes as they were: not selected, not moved.
    assert_eq!(harness.selection().nodes(), []);
    assert_eq!(harness.placed(a), Some(Point::new(0.0, 0.0)));
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.sources(merge, LAYERS), [a, b]);
    // Before the Merge: both links, in one step.
    let line = harness.down_at(harness.between(b, merge));
    harness.cut_through(&line);
    assert_eq!(harness.merged(merge), 0);
    assert_eq!(harness.steps().len(), steps + 1);
    assert_eq!(harness.session.undo(), Ok(true));
    assert_eq!(harness.sources(merge, LAYERS), [a, b]);
}

#[test]
fn a_line_crossing_no_link_and_escape_cut_nothing() {
    let (document, [a, b, _], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    // Below every node and every link.
    let corner = harness.nowhere(2);
    harness.cut_through(&[corner, corner + Vec2::new(60.0, -12.0)]);
    assert!(!harness.view.cutting.is_cutting());
    assert_eq!(harness.merged(merge), 2);
    // Escape ends a line across both links: the release cuts nothing.
    let line = harness.down_at(harness.between(b, merge));
    harness.start_cut(&line);
    assert!(harness.view.cutting.is_cutting());
    harness.hold(Modifiers::NONE);
    harness.press(Key::Escape);
    assert!(!harness.view.cutting.is_cutting());
    harness.end_cut();
    assert_eq!(harness.sources(merge, LAYERS), [a, b]);
    // The right button alone draws no line.
    harness.move_to(line[0]);
    harness.button(MouseButton::Right, true);
    harness.move_to(line[1]);
    harness.move_to(line[2]);
    assert!(!harness.view.cutting.is_cutting());
    harness.button(MouseButton::Right, false);
    assert_eq!(harness.merged(merge), 2);
    assert_eq!(harness.steps().len(), steps);
}

#[test]
fn another_editor_s_gesture_at_the_drag_s_start_or_at_the_release_cuts_nothing() {
    let (document, [_, b, _], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    let line = harness.down_at(harness.between(b, merge));
    // At the drag's start: no line drawn.
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    harness.start_cut(&line);
    assert!(!harness.view.cutting.is_cutting());
    harness.end_cut();
    harness.session.cancel(Owner(1));
    assert_eq!(harness.merged(merge), 2);
    // Begun while the line is drawn: the release cuts nothing, and the line ends.
    harness.start_cut(&line);
    assert!(harness.view.cutting.is_cutting());
    harness
        .session
        .begin(Owner(1), "Other")
        .expect("no gesture runs");
    harness.end_cut();
    assert!(!harness.view.cutting.is_cutting());
    harness.session.cancel(Owner(1));
    assert_eq!(harness.merged(merge), 2);
    assert_eq!(harness.steps().len(), steps);
}

#[test]
fn a_line_cuts_at_any_zoom_and_not_past_the_editor_s_edge() {
    let (document, [a, b, _], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    let steps = harness.steps().len();
    let middle = Vec2::new(harness.between(b, merge), harness.graph_rect().center().y);
    let middle = harness.graph(middle);
    for zoom in [0.5, 2.0] {
        harness.view.camera.zoom = zoom;
        harness.view.camera.center = middle;
        harness.frame();
        let line = harness.down_at(harness.between(b, merge));
        harness.cut_through(&line);
        assert_eq!(harness.merged(merge), 0, "at {zoom}");
        assert_eq!(harness.session.undo(), Ok(true));
    }
    assert_eq!(harness.steps().len(), steps);
    // The first number's link out of sight above the editor: a line going there cuts nothing.
    harness.view.camera.zoom = 1.0;
    harness.frame();
    let link = harness.output_at(a, 0);
    let top = harness.graph_rect().min.y;
    let shift = link.y - top + 40.0;
    harness.view.camera.center.y += f64::from(shift);
    harness.frame();
    let x = harness.output_at(a, 0).x + 20.0;
    assert!(harness.output_at(a, 0).y < top);
    // The drag begins inside, then goes past the edge.
    harness.start_cut(&[Vec2::new(x, top + 30.0), Vec2::new(x, top + 4.0)]);
    assert!(harness.view.cutting.is_cutting());
    harness.move_to(Vec2::new(x, top - 200.0));
    harness.end_cut();
    assert_eq!(harness.sources(merge, LAYERS), [a, b]);
}

#[test]
fn delete_during_a_line_ends_it_and_deletes_no_node() {
    let (document, [_, b, c], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(c));
    let line = harness.down_at(harness.between(b, merge));
    harness.start_cut(&line);
    harness.hold(Modifiers::NONE);
    assert_eq!(harness.press_running(Key::Delete), []);
    assert!(!harness.view.cutting.is_cutting());
    harness.end_cut();
    let graph = harness.session.document().graph();
    assert!(graph.node(c).is_some());
    assert_eq!(harness.merged(merge), 2);
}

#[test]
fn steady_frames_of_a_line_drawn_allocate_nothing() {
    let (document, [_, b, _], merge, _) = numbers();
    let mut harness = Harness::wiring(document);
    let line = harness.down_at(harness.between(b, merge));
    harness.start_cut(&line);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame of a line drawn allocates");
    harness.hold(Modifiers::NONE);
    harness.press(Key::Escape);
    harness.end_cut();
}

#[test]
fn the_node_graph_cutting_golden() {
    // A line drawn across both links into the Merge, dashed over the nodes and links.
    let (mut document, [a, b, c], merge, _) = numbers();
    let places = [
        (a, Point::new(0.0, 0.0)),
        (b, Point::new(140.0, -90.0)),
        (c, Point::new(140.0, 90.0)),
        (merge, Point::new(380.0, 0.0)),
    ];
    ops::place_nodes(
        &mut document,
        &[],
        &places.map(|(node, at)| (node, Some(at))),
    )
    .expect("placed");
    let mut harness = Harness::new(document);
    harness.view.is_showing_unused = true;
    harness.view.is_framed = false;
    harness.frame();
    // Down the room between the numbers and the Merge, zigzagging.
    let x = harness.between(b, merge);
    let rect = harness.graph_rect();
    let heights = [0.12, 0.3, 0.48, 0.66, 0.84].map(|t| rect.min.y + rect.height() * t);
    let points: Vec<_> = (heights.into_iter().enumerate())
        .map(|(index, y)| {
            let side = if index % 2 == 0 { -6.0 } else { 6.0 };
            Vec2::new(x + side, y)
        })
        .collect();
    harness.start_cut(&points);
    assert!(harness.view.cutting.is_cutting());
    assert_golden(&mut harness, "node_graph_cutting");
}
