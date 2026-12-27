//! The document's node groups in the Add menu ([`super`]): a section of their own after the
//! kinds', while the document has some, each row adding a use of its group, named after it.
//!
//! - **Which:** the groups of the document's top graph, by their names as shown, letters
//!   compared without their case.
//! - **Dimmed:** a group whose use would hold the graph shown, directly or through the groups it
//!   uses: evaluating it would evaluate itself, and the document refuses it (ADR 0036).
//! - **Searching** finds them by name too, under their section's title, after the kinds.
//!
//! Which groups a use of can lie where, and their order, are found again only when the
//! document, its revision, the language or the graph shown changes: a frame showing the menu
//! allocates nothing.

use std::cmp::Ordering;

use koebi_doc::{Document, Graph, GroupId};
use koebi_i18n::{nc_, trc};
use koebi_ui::{MenuItem, MenuState};

use crate::editors::node_names;

/// The title of their section (a message to translate in the context of nodes' names).
pub(super) const TITLE: &str = nc_!("node", "Groups");

/// The document's node groups the Add menu lists, kept between frames.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Groups {
    /// What they were listed for: the editor's generation of the document, its revision and
    /// the language, which names them; `None` before the first time.
    made_for: Option<(u64, u64, &'static str)>,
    /// And the address of the graph shown.
    path: Vec<GroupId>,
    /// The top graph's groups, by name, each with whether a use of it can lie in the graph
    /// shown.
    listed: Vec<(GroupId, bool)>,
    /// The places in `listed` of those the last search found.
    found: Vec<usize>,
}

impl Groups {
    /// Lists the groups of `document`, the editor's `generation`, again when it, its revision,
    /// the language or the address `path` of the graph shown changed.
    pub(super) fn refresh(&mut self, (document, generation): (&Document, u64), path: &[GroupId]) {
        let language = koebi_i18n::language().code();
        let made_for = Some((generation, document.revision(), language));
        if self.made_for == made_for && self.path == path {
            return;
        }
        self.made_for = made_for;
        self.path.clear();
        self.path.extend_from_slice(path);
        let top = document.graph();
        self.listed.clear();
        self.listed.extend(top.groups().map(|(id, _)| {
            let is_held = path.iter().any(|&inside| top.group_reaches(id, inside));
            (id, !is_held)
        }));
        self.listed.sort_unstable_by(|a, b| by_name(top, a.0, b.0));
        self.found.clear();
    }

    /// The rows of their section, named from `top`, the document's top graph: enabled when
    /// `is_free` and a use can lie in the graph shown.
    pub(super) fn items<'a>(
        &'a self,
        top: &'a Graph,
        is_free: bool,
    ) -> impl Iterator<Item = MenuItem<'a>> + 'a {
        (self.listed.iter()).map(move |&(id, is_usable)| row(top, id, is_free && is_usable))
    }

    /// The group of row `index` of their section, when a use of it can lie in the graph shown.
    pub(super) fn at(&self, index: usize) -> Option<GroupId> {
        let &(id, is_usable) = self.listed.get(index)?;
        is_usable.then_some(id)
    }

    /// Finds those whose name, from `top`, holds the text of the search of `menu`.
    pub(super) fn search(&mut self, menu: &MenuState, top: &Graph) {
        let listed = &self.listed;
        self.found.clear();
        self.found
            .extend((0..listed.len()).filter(|&index| menu.finds(name(top, listed[index].0))));
    }

    /// What the last search found: their section's title above their rows, enabled as in
    /// [`Self::items`]; nothing when it found none.
    pub(super) fn found<'a>(
        &'a self,
        top: &'a Graph,
        is_free: bool,
    ) -> impl Iterator<Item = MenuItem<'a>> + 'a {
        let title = (!self.found.is_empty()).then(|| MenuItem::Title(trc(node_names::NODE, TITLE)));
        let rows = (self.found.iter())
            .filter_map(|&index| self.listed.get(index))
            .map(move |&(id, is_usable)| row(top, id, is_free && is_usable));
        title.into_iter().chain(rows)
    }

    /// The group of row `index` of what the last search found, its title first, when a use of
    /// it can lie in the graph shown.
    pub(super) fn found_at(&self, index: usize) -> Option<GroupId> {
        let &listed = self.found.get(index.checked_sub(1)?)?;
        self.at(listed)
    }
}

/// The name group `id` of `top` shows: translated when the application gave it.
fn name(top: &Graph, id: GroupId) -> &str {
    top.group(id)
        .map_or("", |group| node_names::given_name(&group.name))
}

/// The row of group `id` of `top`.
fn row(top: &Graph, id: GroupId, is_enabled: bool) -> MenuItem<'_> {
    MenuItem::action(name(top, id)).enabled(is_enabled)
}

/// Groups `a` and `b` of `top` in the order of their names as shown, letters compared without
/// their case; by id when they read the same.
fn by_name(top: &Graph, a: GroupId, b: GroupId) -> Ordering {
    let folded = |id| name(top, id).chars().flat_map(char::to_lowercase);
    folded(a).cmp(folded(b)).then(a.cmp(&b))
}

#[cfg(test)]
mod tests {
    use koebi_doc::{Edit, Interface, KindRef, ops};

    use super::*;

    /// A document with the groups `names`, none used; their ids in that order.
    fn grouped(names: &[&str]) -> (Document, Vec<GroupId>) {
        let (mut document, _) = ops::new_document().expect("a document");
        let ids = (names.iter())
            .map(|name| document.add_group(name, Interface::default()))
            .collect::<Result<_, _>>()
            .expect("groups");
        (document, ids)
    }

    /// The names of the rows of `groups`, and whether each is enabled.
    fn rows<'a>(groups: &'a Groups, top: &'a Graph) -> Vec<(&'a str, bool)> {
        (groups.items(top, true))
            .map(|item| match item {
                MenuItem::Action(action) => (action.label, action.enabled),
                _ => panic!("a choice"),
            })
            .collect()
    }

    #[test]
    fn the_groups_are_listed_by_name_without_their_case_and_listed_again_on_a_change() {
        let (mut document, ids) = grouped(&["beta", "Alpha", "gamma"]);
        let mut groups = Groups::default();
        groups.refresh((&document, 1), &[]);
        let top = document.graph();
        assert_eq!(
            rows(&groups, top),
            [("Alpha", true), ("beta", true), ("gamma", true)]
        );
        assert_eq!(groups.at(0), Some(ids[1]));
        assert_eq!(groups.at(3), None);
        // Busy: every row dimmed.
        assert!(groups.items(top, false).all(|item| match item {
            MenuItem::Action(action) => !action.enabled,
            _ => false,
        }));
        // Another group: listed once the revision changed, between beta and gamma.
        let delta = document
            .add_group("Delta", Interface::default())
            .expect("a group");
        groups.refresh((&document, 1), &[]);
        assert_eq!(groups.at(2), Some(delta));
        // Renamed: listed again in its new place.
        let name = "zeta".to_owned();
        (document.apply(Edit::RenameGroup { id: delta, name })).expect("renamed");
        groups.refresh((&document, 1), &[]);
        assert_eq!(groups.at(3), Some(delta));
        // Undone twice, the renaming then the adding: the group went.
        assert!(document.undo() && document.undo());
        groups.refresh((&document, 1), &[]);
        let names: Vec<_> = rows(&groups, document.graph());
        assert_eq!(names, [("Alpha", true), ("beta", true), ("gamma", true)]);
        // Another document at the same revision, its editor's generation another: listed again.
        let (mut other, _) = grouped(&[]);
        while other.revision() < document.revision() {
            (other.add_group("Other", Interface::default())).expect("a group");
        }
        assert_eq!(other.revision(), document.revision());
        groups.refresh((&other, 2), &[]);
        let count = other.graph().groups().count();
        assert_eq!(rows(&groups, other.graph()), vec![("Other", true); count]);
    }

    #[test]
    fn a_search_finds_by_name_its_title_above_the_rows() {
        let (document, ids) = grouped(&["Bolt", "Nut", "Bolts"]);
        let mut groups = Groups::default();
        groups.refresh((&document, 1), &[]);
        // Before any search, and for a row past the list: nothing.
        assert_eq!(groups.found(document.graph(), true).count(), 0);
        assert_eq!(groups.found_at(0), None);
        // Every group is found by an empty search, under the title.
        groups.search(&MenuState::default(), document.graph());
        let found: Vec<MenuItem<'_>> = groups.found(document.graph(), true).collect();
        assert_eq!(found[0], MenuItem::Title(trc(node_names::NODE, TITLE)));
        assert_eq!(found.len(), 4);
        assert_eq!(groups.found_at(0), None);
        assert_eq!(groups.found_at(1), Some(ids[0]));
        assert_eq!(groups.found_at(2), Some(ids[2]));
        assert_eq!(groups.found_at(3), Some(ids[1]));
        assert_eq!(groups.found_at(4), None);
    }

    #[test]
    fn inside_a_group_the_groups_whose_use_would_hold_it_are_dimmed() {
        let (mut document, ids) = grouped(&["Inner", "Outer"]);
        let (inner, outer) = (ids[0], ids[1]);
        // Outer uses Inner: inside Inner, neither can be used; inside Outer, Inner can.
        let interface = document
            .graph()
            .group(inner)
            .expect("a group")
            .interface
            .clone();
        (document.add_node_in(
            &[outer],
            KindRef::Group {
                group: inner,
                interface,
            },
        ))
        .expect("a use");
        let mut groups = Groups::default();
        groups.refresh((&document, 1), &[inner]);
        assert_eq!(
            rows(&groups, document.graph()),
            [("Inner", false), ("Outer", false)]
        );
        assert_eq!(groups.at(0), None);
        groups.refresh((&document, 1), &[outer]);
        assert_eq!(
            rows(&groups, document.graph()),
            [("Inner", true), ("Outer", false)]
        );
        assert_eq!(groups.at(0), Some(inner));
        // At the top, every one.
        groups.refresh((&document, 1), &[]);
        assert!(rows(&groups, document.graph()).iter().all(|row| row.1));
    }
}
