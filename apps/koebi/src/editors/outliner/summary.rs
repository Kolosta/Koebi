//! What a folded row of the Outliner shows of what it holds, as Carto's did: an icon for each
//! kind of row right under it, in a fixed order, with how many when more than one, on the
//! selected rows' background when one of them is selected ([`Summaries`]).
//!
//! - **The kinds:** collections, groups, shapes, instances; an instance's linked data; fills,
//!   strokes, marks; pages; in Layers mode, layers that are no objects. An object counts its
//!   strokes' marks too: they are its own.
//! - **What is listed counts:** what the filter and the search leave out does not.
//! - **Worked out again** only when the rows listed or the selection change, into buffers kept
//!   from frame to frame: a steady frame reads them.

use koebi_doc::{NodeId, Selection};
use koebi_icons::IconId;
use koebi_ui::RowSummary;

use super::filter::Listing;
use super::rows::{Kind, Rows, Target};
use crate::editors::objects::ObjectKind;

/// The kinds a summary counts, in the order it shows them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Category {
    Collections,
    Groups,
    Shapes,
    Instances,
    Linked,
    Fills,
    Strokes,
    Marks,
    Pages,
    Layers,
}

/// How many kinds a summary counts.
const CATEGORIES: usize = 10;

impl Category {
    /// Every kind, in the order a summary shows them.
    const ALL: [Self; CATEGORIES] = [
        Self::Collections,
        Self::Groups,
        Self::Shapes,
        Self::Instances,
        Self::Linked,
        Self::Fills,
        Self::Strokes,
        Self::Marks,
        Self::Pages,
        Self::Layers,
    ];

    /// The kind of a row of `kind`; `None` for the project.
    const fn of(kind: Kind) -> Option<Self> {
        Some(match kind {
            Kind::Project => return None,
            Kind::Collection(_) => Self::Collections,
            Kind::Object(ObjectKind::Group) => Self::Groups,
            Kind::Object(ObjectKind::Instance) => Self::Instances,
            Kind::Object(
                ObjectKind::Rectangle
                | ObjectKind::Ellipse
                | ObjectKind::Polygon
                | ObjectKind::Path,
            ) => Self::Shapes,
            Kind::Linked => Self::Linked,
            Kind::Fill | Kind::PatternFill | Kind::InstancedFill => Self::Fills,
            Kind::Stroke => Self::Strokes,
            Kind::Mark => Self::Marks,
            Kind::Page => Self::Pages,
            Kind::Stack | Kind::Layer => Self::Layers,
        })
    }

    /// The kind of row whose icon shows this one.
    const fn shown_as(self) -> Kind {
        match self {
            Self::Collections => Kind::Collection(koebi_doc::ColorTag::None),
            Self::Groups => Kind::Object(ObjectKind::Group),
            Self::Shapes => Kind::Object(ObjectKind::Path),
            Self::Instances => Kind::Object(ObjectKind::Instance),
            Self::Linked => Kind::Linked,
            Self::Fills => Kind::Fill,
            Self::Strokes => Kind::Stroke,
            Self::Marks => Kind::Mark,
            Self::Pages => Kind::Page,
            Self::Layers => Kind::Layer,
        }
    }
}

/// How many rows of a kind a row holds, and whether one of them is selected.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Count {
    count: u32,
    selected: bool,
}

/// What each listed row holds, by kind: the summaries of the rows that show folded.
#[derive(Clone, Debug, Default)]
pub(super) struct Summaries {
    /// For each row (by its index in the rows), the kinds it holds.
    counts: Vec<[Count; CATEGORIES]>,
    /// Scratch space: the last row listed at each depth, `u32::MAX` for none.
    above: Vec<u32>,
    /// Scratch space: the selected objects, sorted.
    selected: Vec<NodeId>,
}

impl Summaries {
    /// Counts what each row `listing` lists of `rows` holds, `selection` saying which are
    /// selected.
    pub(super) fn count(&mut self, rows: &Rows, listing: &Listing, selection: &Selection) {
        self.counts.clear();
        self.counts
            .resize(rows.rows().len(), [Count::default(); CATEGORIES]);
        self.above.clear();
        self.selected.clear();
        self.selected.extend_from_slice(selection.objects());
        self.selected.sort_unstable();
        for listed in listing.listed() {
            // A level no row stands for, were the listing to skip one, holds nothing.
            let depth = usize::from(listed.depth);
            self.above.resize(depth, u32::MAX);
            if let Some(row) = rows.at(listed.row)
                && let Some(category) = Category::of(row.kind)
            {
                let selected = match row.target {
                    Target::Object(object) => self.selected.binary_search(&object).is_ok(),
                    Target::Collection(collection) => selection.contains_collection(collection),
                    Target::Mark { mark, .. } => selection.contains_mark(mark),
                    Target::Project
                    | Target::Page(_)
                    | Target::Paint { .. }
                    | Target::Linked { .. }
                    | Target::Layer(_) => false,
                };
                // Its parent's, and a mark its object's too, past its stroke.
                let marks = usize::from(category == Category::Marks);
                for holder in (1..=1 + marks).filter_map(|up| {
                    depth
                        .checked_sub(up)
                        .and_then(|at| self.above.get(at).copied())
                }) {
                    if let Some(counts) = self.counts.get_mut(holder as usize) {
                        let count = &mut counts[category as usize];
                        count.count += 1;
                        count.selected |= selected;
                    }
                }
            }
            self.above.push(listed.row);
        }
    }

    /// Counts into `summary` what the row of key `key` holds, each kind by the icon of
    /// `icon_of`.
    pub(super) fn summarize(
        &self,
        rows: &Rows,
        key: u64,
        icon_of: impl Fn(Kind) -> IconId,
        summary: &mut RowSummary,
    ) {
        let Some(counts) = rows.index_of(key).and_then(|at| self.counts.get(at)) else {
            return;
        };
        for (category, count) in Category::ALL.iter().zip(counts) {
            let icon = icon_of(category.shown_as());
            let rows = count.count as usize;
            if count.selected {
                summary.add_selected(icon, rows);
            } else {
                summary.add(icon, rows);
            }
        }
    }
}
