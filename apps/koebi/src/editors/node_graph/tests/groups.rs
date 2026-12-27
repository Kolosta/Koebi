//! Node groups in the Node Graph (ADR 0036), through the application's keymap: Ctrl+G groups
//! the selected nodes and Ctrl+Alt+G ungroups them, each saying what it left or why it was
//! refused; Tab enters a group and leaves it, Ctrl+Tab leaves it, each level with its camera,
//! framed on the frame it is entered; the operations act in the graph shown, which the editor
//! under the pointer names; Delete keeps a group's input and output; the breadcrumb goes back
//! and fits its bar in every language; a group gone brings the editor back to the deepest
//! level still there; the names a group gives show translated; steady frames inside a group
//! allocate nothing; and the images of a group node and of the inside of a group.

use koebi_core::input::{Key, Modifiers};
use koebi_core::{Rect, Vec2};
use koebi_doc::kinds::{float, rectangle};
use koebi_doc::{Graph, GroupId, KindRef, NodeId, SocketRef, ops};

use super::super::{UNUSED_BUTTON, framing, rows};
use super::linking::numbers;
use super::{BAR, Harness, ID, PRIMARY, document};
use crate::editors::golden::assert_golden;
use crate::editors::node_names;
use crate::operations::Outcome;

/// The Node Graph menu's *Select All*.
const GRAPH_SELECT_ALL: usize = 3;

impl Harness {
    /// Groups the selected nodes with Ctrl+G: the use, selected alone and active.
    #[track_caller]
    fn group_selected(&mut self) -> NodeId {
        self.hold(PRIMARY);
        assert_eq!(self.press_running(Key::G), [Outcome::Done(None)]);
        self.hold(Modifiers::NONE);
        let selection = self.selection();
        assert_eq!(selection.nodes().len(), 1);
        selection.active_node().expect("the use, active")
    }

    /// The group `user`, a node of the top graph, uses.
    #[track_caller]
    fn group_of(&self, user: NodeId) -> GroupId {
        let node = self.session.document().graph().node(user);
        match node.map(koebi_doc::Node::kind) {
            Some(KindRef::Group { group, .. }) => *group,
            kind => panic!("a use of a group: {kind:?}"),
        }
    }

    /// The Float nodes of the graph at `path`.
    fn floats_in(&self, path: &[GroupId]) -> Vec<NodeId> {
        let graph = self.session.document().graph_at(path).expect("the graph");
        (graph.nodes())
            .filter(|node| node.kind().id() == float::KIND.id)
            .map(koebi_doc::Node::id)
            .collect()
    }

    /// The Group Input and the Group Output of `group`'s graph.
    #[track_caller]
    fn ends_of(&self, group: GroupId) -> [NodeId; 2] {
        let graph = self
            .session
            .document()
            .graph_at(&[group])
            .expect("the graph");
        let end = |is_input: bool| {
            (graph.nodes())
                .find(|node| match node.kind() {
                    KindRef::GroupInput(_) => is_input,
                    KindRef::GroupOutput(_) => !is_input,
                    _ => false,
                })
                .map(koebi_doc::Node::id)
                .expect("the group's end")
        };
        [end(true), end(false)]
    }

    /// Ungroups the selected nodes with Ctrl+Alt+G; what it said.
    fn ungroup_selected(&mut self) -> Vec<Outcome> {
        self.hold(PRIMARY.union(Modifiers::LEFT_ALT));
        let said = self.press_running(Key::G);
        self.hold(Modifiers::NONE);
        said
    }

    /// Presses Tab with `modifiers` held.
    pub(super) fn tab(&mut self, modifiers: Modifiers) {
        self.hold(modifiers);
        self.press(Key::Tab);
        self.hold(Modifiers::NONE);
    }
}

#[test]
fn ctrl_g_groups_tab_enters_and_ctrl_tab_leaves_each_level_with_its_camera() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    assert_eq!(harness.last_step().as_deref(), Some("Make Group"));
    // Zoomed out, the top graph's camera is not the one framing the group.
    harness.move_to(harness.header(user));
    harness.wheel(Vec2::new(0.0, -1.0));
    let camera = harness.view.camera;
    // Tab on the use: its group's graph, framed on that frame, nothing selected inside.
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path(), [group]);
    let framed = framing(harness.graph_rect(), &harness.view.shapes);
    assert_ne!(Some(camera), framed);
    assert_eq!(Some(harness.view.camera), framed);
    assert_eq!(harness.selection().node_graph(), [group]);
    assert_eq!(harness.selection().nodes(), []);
    let inside = harness.floats_in(&[group]);
    assert_eq!(inside.len(), 2);
    for node in &inside {
        assert!(harness.view.shapes.rect(*node).is_some(), "shown inside");
    }
    // Moved inside, its camera is kept for later.
    harness.wheel(Vec2::new(0.0, 1.0));
    let inner = harness.view.camera;
    assert_ne!(inner, camera);
    // Ctrl+Tab: back with the camera it had, the use selected alone and active.
    harness.tab(Modifiers::LEFT_CTRL);
    assert_eq!(harness.view.path(), []);
    assert_eq!(harness.view.camera, camera);
    assert_eq!(harness.selection().node_graph(), []);
    assert_eq!(harness.selection().nodes(), [user]);
    assert_eq!(harness.selection().active_node(), Some(user));
    // Entered again, it shows as it was left; Tab on nothing active inside leaves too.
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.camera, inner);
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path(), []);
    // Ctrl+Alt+G: the nodes back in their place, selected.
    assert_eq!(harness.ungroup_selected(), [Outcome::Done(None)]);
    assert_eq!(harness.last_step().as_deref(), Some("Ungroup"));
    assert!(harness.session.document().graph().node(user).is_none());
    assert!(harness.session.document().graph().group(group).is_none());
    assert_eq!(harness.selection().nodes().len(), 2);
}

#[test]
fn the_operations_act_in_the_graph_shown() {
    let (document, [a, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    harness.tab(Modifiers::NONE);
    // A click selects a node of the group's graph; X deletes it there, in one step.
    let inside = harness.floats_in(&[group]);
    harness.click_on(harness.header(inside[0]));
    assert_eq!(harness.selection().nodes(), [inside[0]]);
    assert_eq!(harness.press_running(Key::X), [Outcome::Done(None)]);
    assert_eq!(harness.floats_in(&[group]), [inside[1]]);
    assert!(harness.session.document().graph().node(a).is_some());
    assert_eq!(harness.session.undo(), Ok(true));
    harness.frame();
    assert_eq!(harness.floats_in(&[group]).len(), 2);
    // Grouped inside a group, the new group is the document's, used there.
    harness.click_on(harness.header(inside[0]));
    let inner_user = harness.group_selected();
    let graph = harness
        .session
        .document()
        .graph_at(&[group])
        .expect("the group");
    assert!(graph.node(inner_user).is_some());
    // Select All selects the nodes of the graph shown.
    assert_eq!(harness.press_running(Key::A), [Outcome::Done(None)]);
    let count = harness
        .session
        .document()
        .graph_at(&[group])
        .map(Graph::node_count);
    assert_eq!(Some(harness.selection().nodes().len()), count);
}

#[test]
fn the_operations_find_no_selected_node_in_another_graph() {
    let (document, [a, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    harness.click_on(harness.header(a));
    // Another Node Graph under the pointer shows the group: X there deletes nothing here.
    harness.session.context_mut().node_graph = vec![group];
    assert_eq!(harness.press_running(Key::X), []);
    assert!(harness.session.document().graph().node(a).is_some());
    assert_eq!(harness.selection().nodes(), [a]);
}

#[test]
fn the_breadcrumb_goes_back_and_a_group_gone_brings_the_editor_back() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::with_bar(document);
    harness.frame();
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path(), [group]);
    // The first crumb, at the bar's left, names the document's graph: a click goes back.
    let bar = harness.bar.expect("a bar");
    harness.click_on(Vec2::new(bar.min.x + 4.0, bar.center().y));
    assert_eq!(harness.view.path(), []);
    assert_eq!(harness.selection().nodes(), [user]);
    // Inside again, the grouping undone: the group went, the editor shows the top graph.
    harness.move_to(harness.graph_rect().center());
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path(), [group]);
    while harness.session.document().graph().group(group).is_some() {
        assert_eq!(harness.session.undo(), Ok(true));
    }
    harness.frame();
    assert_eq!(harness.view.path(), []);
    assert!(harness.view.shapes.rect(b).is_some());
}

/// A new document with a rectangle whose corner radius a number gives: its geometry and the
/// number.
fn rounded() -> (koebi_doc::Document, NodeId, NodeId) {
    let (mut document, page) = ops::new_document().expect("a document");
    let shape = ops::Shape::Rectangle(koebi_geom::Vector::new(40.0, 20.0));
    ops::add_shape(&mut document, page.stack, shape).expect("a shape");
    let geometry = (document.graph().nodes())
        .find(|node| node.kind().id() == rectangle::KIND.id)
        .map(koebi_doc::Node::id)
        .expect("its geometry");
    let number = document.add_node(float::KIND).expect("a node");
    let radius = SocketRef::new(geometry, rectangle::CORNER_RADIUS.index());
    (document.link(SocketRef::new(number, 0), radius)).expect("a link");
    (document, geometry, number)
}

impl Harness {
    /// Groups the rectangle's geometry of [`rounded`] with Ctrl+G: the use, selected.
    fn geometry_grouped(&mut self, geometry: NodeId) -> NodeId {
        self.click_on(self.header(geometry));
        let user = self.group_selected();
        self.frame();
        user
    }
}

#[test]
fn the_node_graph_group_node_golden() {
    // A use of a node group up close, deselected: its header in the groups' tint, the group's
    // name, its output and its input, the number linked into it.
    let (document, geometry, _) = rounded();
    let mut harness = Harness::new(document);
    let user = harness.geometry_grouped(geometry);
    harness.up_close(user, Vec2::new(60.0, 50.0));
    harness.click_on(harness.nowhere(0));
    assert_eq!(harness.selection().nodes(), []);
    assert_golden(&mut harness, "node_graph_group_node");
}

#[test]
fn the_node_graph_inside_a_group_golden() {
    // Inside a node group, under the bar: the breadcrumb, the document's graph then the group,
    // and the group's geometry between the group's input and output, up close.
    let (document, geometry, _) = rounded();
    let mut harness = Harness::with_bar(document);
    let user = harness.geometry_grouped(geometry);
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path(), [harness.group_of(user)]);
    let inside = (harness.shown_graph().nodes())
        .find(|node| node.kind().id() == rectangle::KIND.id)
        .map(koebi_doc::Node::id)
        .expect("the geometry, inside");
    harness.up_close(inside, Vec2::new(90.0, 60.0));
    harness.click_on(harness.nowhere(3));
    assert_golden(&mut harness, "node_graph_group_inside");
}

#[test]
fn steady_frames_inside_a_group_allocate_nothing() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::with_bar(document);
    harness.frame();
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    harness.group_selected();
    harness.tab(Modifiers::NONE);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame inside a group allocates");
}

#[test]
fn grouping_leaves_objects_where_they_are_and_says_so() {
    let (document, rectangle, number, _) = document();
    let mut harness = Harness::wiring(document);
    let kept = "The selected nodes that cannot go into a group stay where they are.";
    harness.click_on(harness.header(number));
    harness.shift_click_on(harness.header(rectangle));
    harness.hold(PRIMARY);
    assert_eq!(
        harness.press_running(Key::G),
        [Outcome::Done(Some(kept.to_owned()))]
    );
    let graph = harness.session.document().graph();
    assert!(graph.node(rectangle).is_some());
    assert!(graph.node(number).is_none());
    // The object alone: refused, with why.
    harness.hold(Modifiers::NONE);
    harness.click_on(harness.header(rectangle));
    harness.hold(PRIMARY);
    let said = harness.press_running(Key::G);
    harness.hold(Modifiers::NONE);
    let [Outcome::Refused(why)] = &said[..] else {
        panic!("refused: {said:?}");
    };
    assert!(
        why.starts_with("None of the selected nodes can go into a group"),
        "{why}"
    );
}

#[test]
fn ungrouping_says_why_it_changes_nothing() {
    let (document, [a, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    // No use selected.
    harness.click_on(harness.header(a));
    let none = "None of the selected nodes uses a node group.";
    assert_eq!(
        harness.ungroup_selected(),
        [Outcome::Refused(none.to_owned())]
    );
    // A muted use gives what its inputs take: ungrouped, the document would draw otherwise.
    harness.click_on(harness.header(user));
    assert_eq!(harness.press_running(Key::M), [Outcome::Done(None)]);
    let said = harness.ungroup_selected();
    let [Outcome::Refused(why)] = &said[..] else {
        panic!("refused: {said:?}");
    };
    assert!(
        why.starts_with("Ungrouping would change what the document draws"),
        "{why}"
    );
    assert!(harness.session.document().graph().node(user).is_some());
}

#[test]
fn deleting_inside_a_group_keeps_its_input_and_output_and_says_so() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    harness.tab(Modifiers::NONE);
    let [input, output] = harness.ends_of(group);
    let kept = "The group's input and output stay: the group needs them.";
    // The Group Input alone: refused, with why.
    harness.click_on(harness.header(input));
    assert_eq!(
        harness.press_running(Key::X),
        [Outcome::Refused(kept.to_owned())]
    );
    // With a number: the number goes, and the Info editor says what stayed.
    let inside = harness.floats_in(&[group]);
    harness.shift_click_on(harness.header(output));
    harness.shift_click_on(harness.header(inside[0]));
    assert_eq!(
        harness.press_running(Key::X),
        [Outcome::Done(Some(kept.to_owned()))]
    );
    assert_eq!(harness.floats_in(&[group]), [inside[1]]);
    assert_eq!(harness.ends_of(group), [input, output]);
}

#[test]
fn the_editor_under_the_pointer_names_its_graph_for_the_operations() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::with_bar(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.session.context().node_graph, [group]);
    // Over its bar, the pointer is another editor's: what that one named stays.
    let bar = harness.bar.expect("a bar");
    harness.move_to(Vec2::new(bar.max.x - BAR.0 * 2.0, bar.center().y));
    harness.session.context_mut().node_graph.clear();
    harness.frame();
    assert_eq!(harness.session.context().node_graph, []);
    // Back over the graph, it names its own again.
    harness.move_to(harness.graph_rect().center());
    assert_eq!(harness.session.context().node_graph, [group]);
    // Its context menu is its own: what another editor names while it is open leaves where
    // its operations act.
    harness.right_click(harness.nowhere(3));
    assert!(harness.view.context.is_open());
    harness.session.context_mut().node_graph.clear();
    harness.frame();
    assert_eq!(harness.choose(GRAPH_SELECT_ALL), [Outcome::Done(None)]);
    assert_eq!(harness.selection().node_graph(), [group]);
    let count = harness
        .session
        .document()
        .graph_at(&[group])
        .map(Graph::node_count);
    assert_eq!(Some(harness.selection().nodes().len()), count);
}

#[test]
fn a_level_gone_two_deep_brings_the_editor_back_to_the_one_still_there() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let outer = harness.group_of(user);
    harness.tab(Modifiers::NONE);
    // Grouped inside: a group of the document's, used in the outer group's graph.
    let inside = harness.floats_in(&[outer]);
    harness.click_on(harness.header(inside[0]));
    let inner_user = harness.group_selected();
    let graph = harness.session.document().graph_at(&[outer]);
    let inner = match graph
        .and_then(|graph| graph.node(inner_user))
        .map(koebi_doc::Node::kind)
    {
        Some(KindRef::Group { group, .. }) => *group,
        kind => panic!("a use of a group: {kind:?}"),
    };
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path(), [inner]);
    assert_eq!(harness.view.trail.len(), 2);
    // The inner grouping undone: back to the outer group, its camera as it was left.
    while harness.session.document().graph().group(inner).is_some() {
        assert_eq!(harness.session.undo(), Ok(true));
    }
    harness.frame();
    assert_eq!(harness.view.path(), [outer]);
    assert_eq!(harness.view.trail.len(), 1);
    assert!(harness.view.shapes.rect(inside[0]).is_some());
}

#[test]
fn the_names_a_group_gives_show_in_the_interface_s_language() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let group = harness.group_of(user);
    let [input, output] = harness.ends_of(group);
    let french = (koebi_i18n::languages().iter()).find(|language| language.code() == "fr");
    let french = french.expect("French");
    let document = harness.session.document();
    let titles = || {
        let top = document.graph().node(user).map(rows::title);
        let inside = document.graph_at(&[group]).expect("its graph");
        let ends = [input, output].map(|end| inside.node(end).map(rows::title));
        (top, ends)
    };
    // The catalog's French names, which differ from the English ones.
    let given = ["Group", "Group input", "Group output"];
    let french_names = koebi_i18n::with_language(french, || given.map(node_names::given_name));
    for (english, translated) in given.iter().zip(french_names) {
        assert_ne!(*english, translated);
    }
    let said = koebi_i18n::with_language(french, titles);
    let expected = (
        Some(french_names[0]),
        [Some(french_names[1]), Some(french_names[2])],
    );
    assert_eq!(said, expected);
    assert_eq!(
        titles(),
        (Some("Group"), [Some("Group input"), Some("Group output")])
    );
    // A name of the user's own shows as it is.
    let mut document = harness.session.document().clone();
    ops::rename(&mut document, user, "Mine").expect("renamed");
    let renamed = || document.graph().node(user).map(rows::title);
    assert_eq!(koebi_i18n::with_language(french, renamed), Some("Mine"));
}

#[test]
fn the_breadcrumb_fits_its_bar_in_every_language_beside_the_switch() {
    let (document, [_, b, c], _, _) = numbers();
    let mut harness = Harness::with_bar(document);
    harness.click_on(harness.header(b));
    harness.shift_click_on(harness.header(c));
    let user = harness.group_selected();
    let outer = harness.group_of(user);
    harness.tab(Modifiers::NONE);
    let inside = harness.floats_in(&[outer]);
    harness.click_on(harness.header(inside[0]));
    harness.group_selected();
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.trail.len(), 2);
    let switch = ID.with(UNUSED_BUTTON);
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert_eq!(cut, Vec::<&str>::new(), "{}", language.code());
            assert_eq!(harness.rect_of(switch).width(), BAR.0);
        });
    }
    // In a bar too narrow for the breadcrumb, the switch keeps its room.
    let bar = harness.bar.expect("a bar");
    harness.bar = Some(Rect::from_origin_size(bar.min, Vec2::new(90.0, BAR.0)));
    harness.frame();
    assert_eq!(harness.rect_of(switch).width(), BAR.0);
}
