//! The kinds the Add menu lists ([`super`]): every kind of node the application knows, by
//! section ([`Section`]), each a submenu, under their translated names; and what a search of
//! them finds. The document's output and pages are left out: a document has one output, and
//! pages come from the page tools. They follow from the application's kinds alone, so they are
//! found once ([`listed`]).

use std::sync::LazyLock;

use koebi_doc::{Family, NodeKind, kinds, ops};
use koebi_i18n::{nc_, trc};
use koebi_ui::{MenuItem, MenuState};

use super::{Adds, groups};
use crate::editors::node_names;

/// A section of the Add menu: a submenu of kinds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    /// Path, group and instance objects.
    Objects,
    /// Geometry from nothing: path data and shapes.
    Geometry,
    /// What changes a geometry it takes ([`ops::MODIFIERS`]).
    Modifiers,
    /// Copies of a layer.
    Instancing,
    /// Fills and strokes.
    Paints,
    /// Merges, blends, masks and coverages.
    Composition,
    /// Values given: constants, and values drawn at random.
    Values,
    /// What computes values from values.
    Math,
    /// What turns values of one type into another.
    Conversions,
    /// What decides between values: booleans, comparisons, switches.
    Logic,
    /// What shows a value.
    Inspection,
}

impl Section {
    /// Every section, in the menu's order.
    const ALL: [Self; 11] = [
        Self::Objects,
        Self::Geometry,
        Self::Modifiers,
        Self::Instancing,
        Self::Paints,
        Self::Composition,
        Self::Values,
        Self::Math,
        Self::Conversions,
        Self::Logic,
        Self::Inspection,
    ];

    /// Its title (a message to translate in the context of nodes' names, [`SECTION`]).
    const fn title(self) -> &'static str {
        match self {
            Self::Objects => nc_!("node", "Objects"),
            Self::Geometry => nc_!("node", "Geometry"),
            Self::Modifiers => nc_!("node", "Modifiers"),
            Self::Instancing => nc_!("node", "Instancing"),
            Self::Paints => nc_!("node", "Paints"),
            Self::Composition => nc_!("node", "Composition"),
            Self::Values => nc_!("node", "Values"),
            Self::Math => nc_!("node", "Math"),
            Self::Conversions => nc_!("node", "Conversions"),
            Self::Logic => nc_!("node", "Logic"),
            Self::Inspection => nc_!("node", "Inspection"),
        }
    }

    /// The section that lists `kind`; `None` for a kind the menu leaves out.
    fn of(kind: &NodeKind) -> Option<Self> {
        match kind.family {
            Family::Object => Some(Self::Objects),
            Family::Geometry if ops::MODIFIERS.iter().any(|modifier| modifier.id == kind.id) => {
                Some(Self::Modifiers)
            }
            Family::Geometry => Some(Self::Geometry),
            Family::Instancing => Some(Self::Instancing),
            Family::Paint => Some(Self::Paints),
            Family::Composition => Some(Self::Composition),
            Family::Value => Some(Self::Values),
            Family::Math => Some(Self::Math),
            Family::Conversion => Some(Self::Conversions),
            Family::Logic => Some(Self::Logic),
            Family::Inspection => Some(Self::Inspection),
            Family::Document | Family::Page | Family::Group => None,
        }
    }
}

/// The context of the sections' titles, the nodes' names' ([`node_names::NODE`]): apart from
/// the same words elsewhere ("Modifiers", the keys held).
const SECTION: &str = node_names::NODE;

/// How many sections of kinds the menu has: the document's node groups' comes after them.
pub(in crate::editors::node_graph) const SECTIONS: usize = Section::ALL.len();

/// The most kinds it lists: every kind of the application.
const MOST: usize = kinds::ALL.len();

/// The most rows a search lists: every kind, each section's title above its own.
const FOUND: usize = MOST + SECTIONS;

/// Whether the menu lists `kind`: a kind of no family, or the first of its family.
fn is_listed(kind: &NodeKind) -> bool {
    kinds::family_of(kind).is_none_or(|family| {
        family
            .kinds
            .first()
            .is_some_and(|&(_, first)| first.id == kind.id)
    })
}

/// The kinds the menu lists, found once: they follow from the application's kinds alone.
static LISTED: LazyLock<Listed> = LazyLock::new(Listed::new);

/// The kinds the menu lists, section after section ([`LISTED`]).
pub(super) fn listed() -> &'static Listed {
    &LISTED
}

/// The kinds the menu lists, section after section, each in the order the application declares
/// them.
#[derive(Debug)]
pub(super) struct Listed {
    kinds: [&'static NodeKind; MOST],
    /// Where each section's kinds start, and where the last one's end.
    starts: [usize; SECTIONS + 1],
}

impl Listed {
    /// Every kind the menu lists, by section.
    fn new() -> Self {
        let mut listed = [kinds::ALL[0]; MOST];
        let mut starts = [0; SECTIONS + 1];
        let mut len = 0;
        for (index, section) in Section::ALL.into_iter().enumerate() {
            starts[index] = len;
            // A family once, by its first kind (ADR 0039): a node takes the others' types.
            for &kind in (kinds::ALL.iter()).filter(|kind| is_listed(kind)) {
                if Section::of(kind) == Some(section) {
                    listed[len] = kind;
                    len += 1;
                }
            }
        }
        starts[SECTIONS] = len;
        Self {
            kinds: listed,
            starts,
        }
    }

    /// The kinds of the section at `index`, in its submenu's order.
    fn of(&self, index: usize) -> &[&'static NodeKind] {
        &self.kinds[self.starts[index]..self.starts[index + 1]]
    }

    /// The kind at `path` of the menu by sections: its section's index, then its own.
    pub(super) fn at(&self, path: &[usize]) -> Option<&'static NodeKind> {
        match *path {
            [section, kind] if section < SECTIONS => self.of(section).get(kind).copied(),
            _ => None,
        }
    }

    /// The items of every kind, section after section, enabled when `adds` adds it ([`Adds`]):
    /// what the sections' submenus ([`Self::sections`]) show.
    pub(super) fn items(&self, adds: Adds) -> [MenuItem<'static>; MOST] {
        let mut items = [MenuItem::Separator; MOST];
        let len = self.starts[SECTIONS];
        for (item, &kind) in items.iter_mut().zip(&self.kinds[..len]) {
            *item = MenuItem::action(node_names::kind_name(kind)).enabled(adds.adds(kind));
        }
        items
    }

    /// The sections, each a submenu of its kinds among `items` ([`Self::items`]), then the
    /// document's node groups' of `groups` unless it has none; and how many there are.
    pub(super) fn sections<'a>(
        &self,
        items: &'a [MenuItem<'a>],
        groups: &'a [MenuItem<'a>],
    ) -> ([MenuItem<'a>; SECTIONS + 1], usize) {
        let mut sections = [MenuItem::Separator; SECTIONS + 1];
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let kinds = &items[self.starts[index]..self.starts[index + 1]];
            sections[index] = MenuItem::submenu(trc(SECTION, section.title()), kinds);
        }
        if groups.is_empty() {
            return (sections, SECTIONS);
        }
        sections[SECTIONS] = MenuItem::submenu(trc(SECTION, groups::TITLE), groups);
        (sections, SECTIONS + 1)
    }

    /// What a search of `menu` finds: the kinds whose name holds its text, each section's under
    /// its title, enabled when `adds` adds them.
    pub(super) fn found(&self, menu: &MenuState, adds: Adds) -> Found {
        let mut found = Found {
            items: [MenuItem::Separator; FOUND],
            kinds: [None; FOUND],
            len: 0,
        };
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let mut is_titled = false;
            for &kind in self.of(index) {
                let name = node_names::kind_name(kind);
                if !menu.finds(name) {
                    continue;
                }
                if !is_titled {
                    found.push(MenuItem::Title(trc(SECTION, section.title())), None);
                    is_titled = true;
                }
                found.push(MenuItem::action(name).enabled(adds.adds(kind)), Some(kind));
            }
        }
        found
    }
}

/// What a search found: its rows, and the kind each one adds.
pub(super) struct Found {
    items: [MenuItem<'static>; FOUND],
    kinds: [Option<&'static NodeKind>; FOUND],
    len: usize,
}

impl Found {
    /// Its rows: each section's title above the kinds it found.
    pub(super) fn rows(&self) -> &[MenuItem<'static>] {
        &self.items[..self.len]
    }

    /// The kind row `index` adds; `None` for a title.
    pub(super) fn kind(&self, index: usize) -> Option<&'static NodeKind> {
        self.kinds[..self.len].get(index).copied().flatten()
    }

    /// Adds a row, adding `kind` when chosen.
    fn push(&mut self, item: MenuItem<'static>, kind: Option<&'static NodeKind>) {
        self.items[self.len] = item;
        self.kinds[self.len] = kind;
        self.len += 1;
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::KindRef;

    use super::*;

    #[test]
    fn every_kind_is_listed_once_in_its_section_but_documents_pages_and_a_family_s_others() {
        let listed = listed();
        let mut seen = Vec::new();
        for (index, section) in Section::ALL.into_iter().enumerate() {
            let kinds = listed.of(index);
            assert!(!kinds.is_empty(), "{section:?}");
            for kind in kinds {
                assert_eq!(Section::of(kind), Some(section), "{}", kind.id);
                seen.push(kind.id);
            }
        }
        // A family of kinds by its first, whose node's Type row gives the others (ADR 0039).
        let expected: Vec<&str> = (kinds::ALL.iter())
            .filter(|kind| !matches!(kind.family, Family::Document | Family::Page))
            .filter(|kind| is_listed(kind))
            .map(|kind| kind.id)
            .collect();
        for family in kinds::FAMILIES {
            let (first, others) = family.kinds.split_first().expect("a kind");
            assert!(expected.contains(&first.1.id), "{}", family.name);
            assert!(others.iter().all(|other| !expected.contains(&other.1.id)));
        }
        seen.sort_unstable();
        let mut sorted = expected.clone();
        sorted.sort_unstable();
        assert_eq!(seen, sorted);
        // Each section's kinds in the order the application declares them.
        for index in 0..SECTIONS {
            let kinds: Vec<&str> = listed.of(index).iter().map(|kind| kind.id).collect();
            let declared: Vec<&str> = (expected.iter().copied())
                .filter(|id| kinds.contains(id))
                .collect();
            assert_eq!(kinds, declared);
        }
        // The modifiers apart from the geometry they change.
        let modifiers: Vec<&str> = listed.of(2).iter().map(|kind| kind.id).collect();
        assert_eq!(
            modifiers,
            [
                kinds::transform_geometry::KIND.id,
                kinds::translate_geometry::KIND.id,
                kinds::rotate_geometry::KIND.id,
                kinds::scale_geometry::KIND.id,
                kinds::boolean::KIND.id,
                kinds::offset::KIND.id
            ]
        );
        assert_eq!(listed.at(&[2, 4]), Some(kinds::boolean::KIND));
        assert_eq!(listed.at(&[2, 6]), None);
        assert_eq!(listed.at(&[SECTIONS, 0]), None);
        assert_eq!(listed.at(&[0]), None);
    }

    #[test]
    fn the_sections_submenus_show_their_kinds_named_and_dimmed_while_busy() {
        let listed = listed();
        let busy = Adds {
            is_free: false,
            is_in_group: false,
        };
        let items = listed.items(busy);
        let (sections, len) = listed.sections(&items, &[]);
        assert_eq!(len, SECTIONS, "no groups, no section of groups");
        for (index, section) in sections[..len].iter().enumerate() {
            let MenuItem::Submenu(submenu) = section else {
                panic!("{index}: a submenu");
            };
            assert_eq!(submenu.label, trc(SECTION, Section::ALL[index].title()));
            assert_eq!(submenu.items.len(), listed.of(index).len());
            for (item, kind) in submenu.items.iter().zip(listed.of(index)) {
                let MenuItem::Action(action) = item else {
                    panic!("{}: a choice", kind.id);
                };
                assert_eq!(action.label, node_names::kind_name(kind));
                assert!(!action.enabled);
            }
        }
    }

    #[test]
    fn inside_a_node_group_the_kinds_its_graph_cannot_hold_are_dimmed() {
        let listed = listed();
        let inside = Adds {
            is_free: true,
            is_in_group: true,
        };
        let items = listed.items(inside);
        let len = listed.starts[SECTIONS];
        for (item, &kind) in items[..len].iter().zip(&listed.kinds[..len]) {
            let MenuItem::Action(action) = item else {
                panic!("{}: a choice", kind.id);
            };
            let can_lie = KindRef::Static(kind).can_lie_in_group();
            assert_eq!(action.enabled, can_lie, "{}", kind.id);
        }
        // Objects and swatch references are dimmed, the rest is not.
        assert!(!inside.adds(kinds::path_object::KIND));
        assert!(!inside.adds(kinds::swatch::KIND));
        assert!(inside.adds(kinds::boolean::KIND));
        let top = Adds {
            is_in_group: false,
            ..inside
        };
        assert!(top.adds(kinds::path_object::KIND));
        assert!(top.adds(kinds::swatch::KIND));
        // A search, which finds every kind while its text is empty, dims them as well.
        let found = listed.found(&MenuState::default(), inside);
        let rows = found.items[..found.len]
            .iter()
            .zip(&found.kinds[..found.len]);
        let mut dimmed = 0;
        for (item, kind) in rows.filter_map(|(item, kind)| Some((item, (*kind)?))) {
            let MenuItem::Action(action) = item else {
                panic!("{}: a choice", kind.id);
            };
            assert_eq!(
                action.enabled,
                KindRef::Static(kind).can_lie_in_group(),
                "{}",
                kind.id
            );
            dimmed += usize::from(!action.enabled);
        }
        assert!(dimmed > 0);
    }
}
