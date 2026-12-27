//! The document's node groups in the Add menu (#421): a section after the kinds' while the
//! document has some, by name; a group chosen there, in the Node Graph menu's *Add* or found by
//! its name among kinds, adds a use named after it, one step; inside a group, those whose use
//! would hold it are dimmed, listed or found; labels in every language; steady frames.

use koebi_core::Vec2;
use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_doc::{Document, GroupId, Interface, KindRef, NodeId};

use super::super::adding::SECTIONS as GROUPS;
use super::Harness;
use crate::editors::node_names;

/// The Node Graph menu's *Add*.
const GRAPH_ADD: usize = 1;

/// A document of two node groups, *Rivets*, used once in the top graph, and *Bolts*, unused.
struct Grouped {
    document: Document,
    rivets: GroupId,
    bolts: GroupId,
    /// The use of *Rivets*.
    user: NodeId,
}

/// [`Grouped`]'s document.
fn grouped() -> Grouped {
    let mut document = Document::new();
    let rivets = (document.add_group("Rivets", Interface::default())).expect("a group");
    let bolts = (document.add_group("Bolts", Interface::default())).expect("a group");
    let user = document.use_group(rivets).expect("a use");
    Grouped {
        document,
        rivets,
        bolts,
        user,
    }
}

impl Harness {
    /// Opens the Add menu at `at`, then its section of node groups with the keys.
    #[track_caller]
    fn open_groups(&mut self, at: Vec2) {
        self.shift_a(at);
        for _ in 0..16 {
            if self.view.adding.menu().highlighted() == Some(GROUPS) {
                break;
            }
            self.press(Key::Down);
        }
        assert_eq!(self.view.adding.menu().highlighted(), Some(GROUPS));
        // Enter opens it: Right moves along the search field's text.
        self.press(Key::Enter);
        assert_eq!(self.view.adding.menu().depth(), 2);
        self.frame();
    }

    /// The group `node`, a node of the graph shown, uses, and its name.
    #[track_caller]
    fn used(&self, node: NodeId) -> (GroupId, String) {
        let node = self.shown_graph().node(node).expect("a node");
        let KindRef::Group { group, .. } = node.kind() else {
            panic!("a use of a group");
        };
        (*group, node.name.clone())
    }
}

#[test]
fn a_group_chosen_in_its_section_adds_a_use_named_after_it_in_one_step() {
    let Grouped {
        document, rivets, ..
    } = grouped();
    let mut harness = Harness::wiring(document);
    let (before, steps) = (harness.nodes(), harness.steps());
    harness.open_groups(harness.nowhere(0) + Vec2::new(40.0, 30.0));
    // By name: Bolts, then Rivets.
    assert_eq!(harness.view.adding.menu().highlighted(), Some(0));
    harness.press(Key::Down);
    harness.press(Key::Enter);
    assert!(!harness.view.adding.is_open());
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    assert_eq!(harness.used(added), (rivets, "Rivets".to_owned()));
    assert_eq!(harness.selection().nodes(), [added]);
    // Put down by a click: one step.
    harness.button(MouseButton::Left, true);
    harness.button(MouseButton::Left, false);
    assert_eq!(harness.steps()[steps.len()..], ["Add Node"]);
}

#[test]
fn a_group_found_by_its_name_is_added() {
    let Grouped {
        document, bolts, ..
    } = grouped();
    let mut harness = Harness::wiring(document);
    let before = harness.nodes();
    harness.shift_a(harness.nowhere(0) + Vec2::new(40.0, 30.0));
    // No kind holds the text: the section's title, then the group.
    harness.search("bolt");
    assert_eq!(harness.view.adding.menu().highlighted(), Some(1));
    harness.press(Key::Enter);
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    assert_eq!(harness.used(added), (bolts, "Bolts".to_owned()));
}

#[test]
fn inside_a_group_its_own_is_dimmed_and_another_is_added_there() {
    let Grouped {
        document,
        rivets,
        bolts,
        user,
    } = grouped();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(user));
    harness.tab(Modifiers::NONE);
    assert_eq!(harness.view.path, [rivets]);
    let before = harness.nodes();
    harness.open_groups(harness.nowhere(0) + Vec2::new(40.0, 30.0));
    // Rivets, which would hold itself, takes no highlight: the keys stay on Bolts.
    assert_eq!(harness.view.adding.menu().highlighted(), Some(0));
    harness.press(Key::Down);
    assert_eq!(harness.view.adding.menu().highlighted(), Some(0));
    harness.press(Key::Enter);
    let [added] = harness.added(&before)[..] else {
        panic!("one node added inside the group");
    };
    assert_eq!(harness.used(added).0, bolts);
    // The top graph holds the use of Rivets alone.
    assert_eq!(harness.session.document().graph().node_count(), 1);
}

#[test]
fn steady_frames_with_the_groups_listed_or_found_allocate_nothing() {
    let Grouped { document, .. } = grouped();
    let mut harness = Harness::wiring(document);
    let at = harness.nowhere(0) + Vec2::new(40.0, 30.0);
    harness.open_groups(at);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(count, 0, "a steady frame listing the groups allocates");
    harness.press(Key::Escape);
    harness.press(Key::Escape);
    harness.shift_a(at);
    harness.search("rivet");
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of a search finding a group allocates"
    );
}

#[test]
fn a_group_found_among_kinds_is_added_from_its_own_row() {
    // A group whose name holds a kind's: the kinds' rows first, then the groups'.
    let Grouped { mut document, .. } = grouped();
    let offsets = (document.add_group("Offset rivets", Interface::default())).expect("a group");
    let mut harness = Harness::wiring(document);
    let before = harness.nodes();
    harness.shift_a(harness.nowhere(0) + Vec2::new(40.0, 30.0));
    harness.search("offset");
    // Modifiers and its Offset, then Groups and the group: Down skips the title.
    assert_eq!(harness.view.adding.menu().highlighted(), Some(1));
    harness.press(Key::Down);
    assert_eq!(harness.view.adding.menu().highlighted(), Some(3));
    harness.press(Key::Enter);
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    assert_eq!(harness.used(added).0, offsets);
}

#[test]
fn inside_a_group_its_own_found_by_name_adds_nothing() {
    let Grouped { document, user, .. } = grouped();
    let mut harness = Harness::wiring(document);
    harness.click_on(harness.header(user));
    harness.tab(Modifiers::NONE);
    let (before, steps) = (harness.nodes(), harness.steps());
    harness.shift_a(harness.nowhere(0) + Vec2::new(40.0, 30.0));
    harness.search("rivet");
    // Its title and its row, dimmed: nothing to highlight, Enter adds nothing.
    assert_eq!(harness.view.adding.menu().highlighted(), None);
    harness.press(Key::Enter);
    assert_eq!(harness.nodes(), before);
    assert_eq!(harness.steps(), steps);
}

#[test]
fn the_node_graph_menu_adds_a_group_from_its_add_submenu() {
    let Grouped {
        document, bolts, ..
    } = grouped();
    let mut harness = Harness::wiring(document);
    let before = harness.nodes();
    let at = harness.nowhere(0) + Vec2::new(20.0, 20.0);
    // Add ▸ Groups ▸ Bolts, with the keys.
    harness.right_click(at);
    while harness.view.context.highlighted() != Some(GRAPH_ADD) {
        harness.press(Key::Down);
    }
    harness.press(Key::Right);
    for _ in 0..GROUPS {
        harness.press(Key::Down);
    }
    harness.press(Key::Right);
    // Steady frames with the groups open there allocate nothing.
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Node Graph menu's groups allocates"
    );
    harness.press(Key::Enter);
    assert!(!harness.view.context.is_open());
    let [added] = harness.added(&before)[..] else {
        panic!("one node added");
    };
    assert_eq!(harness.used(added).0, bolts);
}

#[test]
fn the_groups_section_cuts_no_label_in_any_language() {
    // A group with the name the application gives one, translated, beside those of the user.
    let Grouped { mut document, .. } = grouped();
    (document.add_group(node_names::GROUP, Interface::default())).expect("a group");
    let mut harness = Harness::wiring(document);
    let at = harness.nowhere(0) + Vec2::new(20.0, 20.0);
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let code = language.code();
            harness.open_groups(at);
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert_eq!(cut, Vec::<&str>::new(), "{code}");
            harness.press(Key::Escape);
            harness.press(Key::Escape);
            assert!(!harness.view.adding.is_open(), "{code}");
        });
    }
}
