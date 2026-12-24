//! What an Outliner lists of its rows: its filter and its search ([`Listing`]).
//!
//! - **The filter** keeps objects, groups and pages or leaves them out, and keeps only the
//!   objects in a state (visible, selected, active, selectable), or only those out of it
//!   (*Invert*). Without collections, the rows are built without them ([`super::rows`]): every
//!   object lies at the top, once. Collections mean nothing in Layers mode, whose layers that
//!   are no objects the filter keeps.
//! - **What the filter leaves out gives its place** to what lies under it: the children of an
//!   object left out rise to its depth. What an object holds (its paints, marks and linked
//!   data) lists with it, or not at all.
//! - **The search** keeps the rows of objects, collections, pages and layers whose name holds
//!   the text, case left out, and the rows they lie under; they show as found. The project's row
//!   always shows.
//! - **A viewport synced** keeps only the pages it shows, and the objects on them: in Layers
//!   mode, the rows under their rows.
//!
//! Listing walks the rows at most three times (the filter, then the search from the end, then
//! the depths shown) and allocates nothing once its buffers have grown.

use koebi_doc::{Document, NodeId, ops, transforms};
use koebi_i18n::nc_;

use super::rows::{Kind, Layout, Row, Rows, Target};
use crate::editors::objects::ObjectKind;

/// The objects an Outliner keeps by their state.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum State {
    /// Every object.
    #[default]
    All,
    /// The objects shown: their eye open, no collection hiding them.
    Visible,
    /// The selected objects.
    Selected,
    /// The active object.
    Active,
    /// The objects that can be selected ([`ops::selectable`]).
    Selectable,
}

impl State {
    /// Every state, in the order the filter lists them.
    pub(crate) const ALL: [Self; 5] = [
        Self::All,
        Self::Visible,
        Self::Selected,
        Self::Active,
        Self::Selectable,
    ];

    /// The context of the states' names: they name objects (*Selected* ones).
    pub(crate) const CONTEXT: &'static str = "object state";

    /// The state's name, to translate in [`State::CONTEXT`].
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::All => nc_!("object state", "All"),
            Self::Visible => nc_!("object state", "Visible"),
            Self::Selected => nc_!("object state", "Selected"),
            Self::Active => nc_!("object state", "Active"),
            Self::Selectable => nc_!("object state", "Selectable"),
        }
    }

    /// Whether `object`, shown by `row`, is in this state in `doc`.
    fn holds(self, doc: &Document, row: &Row, object: NodeId) -> bool {
        match self {
            Self::All => true,
            Self::Visible => !row.hidden && !doc.collections().hides(object),
            Self::Selected => doc.selection().contains(object),
            Self::Active => doc.selection().active() == Some(object),
            Self::Selectable => ops::selectable(doc, object),
        }
    }
}

/// Kinds of rows a filter keeps: a set of flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Kinds(u8);

impl Kinds {
    /// Objects other than groups.
    pub(crate) const OBJECTS: Self = Self(1);
    /// Groups.
    pub(crate) const GROUPS: Self = Self(1 << 1);
    /// Pages.
    pub(crate) const PAGES: Self = Self(1 << 2);
    /// Collections: without them, every object lies at the top, once.
    pub(crate) const COLLECTIONS: Self = Self(1 << 3);
    /// Every kind.
    pub(crate) const ALL: Self = Self(0b1111);
    /// No kind.
    pub(crate) const NONE: Self = Self(0);

    /// Whether every kind of `kinds` is kept.
    pub(crate) const fn contains(self, kinds: Self) -> bool {
        self.0 & kinds.0 == kinds.0
    }

    /// The same kinds, with `kinds` kept or not.
    #[must_use]
    pub(crate) const fn with(self, kinds: Self, kept: bool) -> Self {
        if kept {
            Self(self.0 | kinds.0)
        } else {
            Self(self.0 & !kinds.0)
        }
    }
}

/// What an Outliner keeps of its rows, besides its search.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Filter {
    /// The kinds of rows kept.
    pub(crate) kinds: Kinds,
    /// The state the objects kept are in.
    pub(crate) state: State,
    /// Keeps the objects out of [`Filter::state`] instead.
    pub(crate) invert: bool,
}

impl Default for Filter {
    fn default() -> Self {
        Self {
            kinds: Kinds::ALL,
            state: State::All,
            invert: false,
        }
    }
}

impl Filter {
    /// Whether collections are listed: the rows are built without them otherwise.
    pub(crate) const fn collections(self) -> bool {
        self.kinds.contains(Kinds::COLLECTIONS)
    }

    /// Whether it leaves something out of rows built as `layout` says: the filter's button shows
    /// it.
    pub(crate) fn filters(self, layout: Layout) -> bool {
        // *Invert* means nothing while every state is kept, collections nothing in Layers mode.
        let collections = self.collections() || layout == Layout::Layers;
        let plain = Self {
            invert: self.invert && self.state != State::All,
            kinds: self.kinds.with(Kinds::COLLECTIONS, collections),
            ..self
        };
        plain != Self::default()
    }

    /// Whether `row` passes, the search aside, `pages` (sorted) the only pages kept when given;
    /// `page` is the page whose row the row lies under in Layers mode.
    fn passes(
        self,
        doc: &Document,
        row: &Row,
        pages: Option<&[NodeId]>,
        page: Option<NodeId>,
    ) -> bool {
        let on = |page: Option<NodeId>| {
            pages.is_none_or(|pages| page.is_some_and(|page| pages.binary_search(&page).is_ok()))
        };
        match row.target {
            // What an object holds lists with it ([`Listing::list`]).
            Target::Project
            | Target::Collection(_)
            | Target::Paint { .. }
            | Target::Mark { .. }
            | Target::Linked { .. } => true,
            Target::Layer(_) => on(page),
            Target::Page(page) => self.kinds.contains(Kinds::PAGES) && on(Some(page)),
            Target::Object(object) => {
                let page = page.or_else(|| transforms::page_of(doc.graph(), object));
                if !on(page) {
                    return false;
                }
                let kind = if row.kind == Kind::Object(ObjectKind::Group) {
                    Kinds::GROUPS
                } else {
                    Kinds::OBJECTS
                };
                self.kinds.contains(kind)
                    && (self.state == State::All
                        || self.state.holds(doc, row, object) != self.invert)
            }
        }
    }
}

/// A row an Outliner lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Listed {
    /// Its index in the rows.
    pub(crate) row: u32,
    /// How deep it shows: rows left out above it lift it.
    pub(crate) depth: u16,
    /// Whether the search found it.
    pub(crate) found: bool,
}

/// The rows an Outliner lists, and what listing them reuses.
#[derive(Clone, Debug, Default)]
pub(crate) struct Listing {
    /// The rows listed, in order.
    listed: Vec<Listed>,
    /// For each row: whether it passes the filter, and whether the search found it.
    flags: Vec<(bool, bool)>,
    /// Scratch space: for each depth, whether a row found lies below the last row there.
    found_below: Vec<bool>,
    /// Scratch space: the depth a child of the last row at each depth shows at.
    depths: Vec<u16>,
    /// The search, lowercase.
    needle: String,
}

impl Listing {
    /// The rows listed, in order.
    pub(crate) fn listed(&self) -> &[Listed] {
        &self.listed
    }

    /// Lists the rows of `rows` that `filter` and `search` keep, `doc` saying what state objects
    /// are in; only the pages of `pages` (sorted) and their objects when it is given.
    pub(crate) fn list(
        &mut self,
        rows: &Rows,
        doc: &Document,
        (filter, search): (Filter, &str),
        pages: Option<&[NodeId]>,
    ) {
        let search = search.trim();
        self.needle.clear();
        self.needle
            .extend(search.chars().flat_map(char::to_lowercase));
        let searching = !self.needle.is_empty();
        let all = rows.rows();
        self.flags.clear();
        // Whether the last object passed: what it holds comes right after it. In Layers mode,
        // the page whose row the rows lie under.
        let mut object = true;
        let layers = rows.layout() == Layout::Layers;
        let mut page = None;
        self.flags.extend(all.iter().map(|row| {
            if let (true, Target::Page(shown)) = (layers, row.target) {
                page = Some(shown);
            }
            let passes = if row.target.part().is_some() {
                object
            } else {
                filter.passes(doc, row, pages, page)
            };
            let named = matches!(
                row.target,
                Target::Collection(_) | Target::Object(_) | Target::Page(_) | Target::Layer(_)
            );
            if matches!(row.target, Target::Object(_)) {
                object = passes;
            }
            let found = searching && passes && named && name_holds(rows.name(row), &self.needle);
            (passes, found)
        }));
        // From the end: a row stays while searching when it or a row below it was found.
        if searching {
            self.found_below.clear();
            for (row, flags) in all.iter().zip(&mut self.flags).rev() {
                let depth = usize::from(row.depth);
                if self.found_below.len() < depth + 2 {
                    self.found_below.resize(depth + 2, false);
                }
                let below = core::mem::take(&mut self.found_below[depth + 1]);
                let stays = flags.1 || below;
                self.found_below[depth] |= stays;
                flags.0 &= stays || row.target == Target::Project;
            }
        }
        // From the start: each row listed one level below the last listed row above it.
        self.listed.clear();
        self.depths.clear();
        for (index, (row, &(listed, found))) in all.iter().zip(&self.flags).enumerate() {
            let depth = usize::from(row.depth);
            self.depths.truncate(depth);
            let shown = depth
                .checked_sub(1)
                .and_then(|parent| self.depths.get(parent))
                .copied()
                .unwrap_or(0);
            // What lies under a row left out takes its place.
            self.depths.push(shown + u16::from(listed));
            if listed {
                self.listed.push(Listed {
                    row: u32::try_from(index).unwrap_or(u32::MAX),
                    depth: shown,
                    found,
                });
            }
        }
    }
}

/// Whether `name` holds `needle` (lowercase), case left out.
fn name_holds(name: &str, needle: &str) -> bool {
    name.char_indices().any(|(start, _)| {
        let mut rest = name[start..].chars().flat_map(char::to_lowercase);
        needle.chars().all(|wanted| rest.next() == Some(wanted))
    })
}

#[cfg(test)]
mod tests {
    use super::name_holds;

    #[test]
    fn names_hold_a_search_whatever_its_case() {
        assert!(name_holds("Cloud A", "cloud"));
        assert!(name_holds("Cloud A", "d a"));
        assert!(name_holds("ÉTOILE", "étoi"));
        assert!(name_holds("anything", ""));
        assert!(!name_holds("Cloud", "clouds"));
        assert!(!name_holds("", "a"));
    }
}
