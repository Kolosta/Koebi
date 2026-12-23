//! How the Outliner's rows look: the colors of its own parts from its tokens, the icons and
//! names of the rows, and the items the list draws from them.

use koebi_core::Color;
use koebi_design::Resolve;
use koebi_doc::session::MarkRef;
use koebi_doc::{ColorTag, Document, ops};
use koebi_i18n::tr;
use koebi_tokens::component;
use koebi_ui::{ListItem, TreeGuide};

use super::filter::Listing;
use super::rows::{Badge, Guide, Kind, Rows, Target};
use crate::editors::mark_shapes::shape_choice;

/// The colors and metrics of the Outliner's own parts, from its tokens.
#[derive(Clone, Copy, Debug)]
pub(super) struct Style {
    /// The height of a row in Layers mode.
    pub(super) layers_row_height: f32,
    /// A toggle's color.
    pub(super) toggle: Color,
    /// A toggle's color under the pointer.
    pub(super) toggle_hover: Color,
    /// A toggle's color when it is off.
    pub(super) toggle_off: Color,
    /// The colors of the collections' tags.
    tags: [Color; 8],
}

impl Style {
    /// The colors and metrics `tokens` give.
    pub(super) fn resolve(tokens: &impl Resolve) -> Self {
        Self {
            layers_row_height: tokens.get(component::OUTLINER_LAYERS_ROW_HEIGHT_DEFAULT),
            toggle: tokens.get(component::OUTLINER_TOGGLE_COLOR_DEFAULT),
            toggle_hover: tokens.get(component::OUTLINER_TOGGLE_COLOR_HOVER),
            toggle_off: tokens.get(component::OUTLINER_TOGGLE_COLOR_OFF),
            tags: [
                tokens.get(component::OUTLINER_COLLECTION_RED),
                tokens.get(component::OUTLINER_COLLECTION_ORANGE),
                tokens.get(component::OUTLINER_COLLECTION_YELLOW),
                tokens.get(component::OUTLINER_COLLECTION_GREEN),
                tokens.get(component::OUTLINER_COLLECTION_BLUE),
                tokens.get(component::OUTLINER_COLLECTION_VIOLET),
                tokens.get(component::OUTLINER_COLLECTION_PINK),
                tokens.get(component::OUTLINER_COLLECTION_BROWN),
            ],
        }
    }

    /// The color of `tag`; `None` for no tag.
    pub(super) fn tag(&self, tag: ColorTag) -> Option<Color> {
        let index = match tag {
            ColorTag::None => return None,
            ColorTag::Red => 0,
            ColorTag::Orange => 1,
            ColorTag::Yellow => 2,
            ColorTag::Green => 3,
            ColorTag::Blue => 4,
            ColorTag::Violet => 5,
            ColorTag::Pink => 6,
            ColorTag::Brown => 7,
        };
        self.tags.get(index).copied()
    }
}

/// The icon of a row of `kind`, and its color when it has one of its own. A mark's row shows
/// its shape instead ([`mark_look`]): marks of every shape show as marks in a summary.
pub(super) fn icon_of(kind: Kind, style: &Style) -> (koebi_icons::IconId, Option<Color>) {
    match kind {
        Kind::Project => (koebi_icons::objects::DOCUMENT, None),
        Kind::Collection(tag) => (koebi_icons::objects::FOLDER, style.tag(tag)),
        Kind::Group => (koebi_icons::objects::SHAPE_CATEGORY, None),
        Kind::Instance => (koebi_icons::actions::NEW_INSTANCE, None),
        Kind::Rectangle => (koebi_icons::shapes::RECTANGLE, None),
        Kind::Ellipse => (koebi_icons::shapes::ELLIPSE, None),
        Kind::Polygon => (koebi_icons::shapes::TRIANGLE, None),
        Kind::Path => (koebi_icons::curves::BEZIER, None),
        Kind::Page => (koebi_icons::objects::FRAME_FILLED, None),
        Kind::Fill => (koebi_icons::tools::COLORIZE, None),
        Kind::PatternFill => (koebi_icons::view::TEXTURE, None),
        Kind::InstancedFill => (koebi_icons::view::BACKGROUND_DOT_SMALL, None),
        Kind::Stroke => (koebi_icons::tools::DRAW, None),
        Kind::Mark => (koebi_icons::modes::LINE_MARK, None),
        Kind::Linked => (koebi_icons::actions::THREE_BALLS, None),
        Kind::Stack | Kind::Layer => (koebi_icons::objects::LAYER, None),
    }
}

/// The icon of a row's `badge`.
pub(super) const fn badge_icon(badge: Badge) -> koebi_icons::IconId {
    match badge {
        Badge::Clipped => koebi_icons::objects::CLIP,
        Badge::Mask => koebi_icons::objects::MASK,
    }
}

/// The name of a paint's row of `kind`, in the language shown.
fn paint_name(kind: Kind) -> &'static str {
    match kind {
        Kind::PatternFill => tr("Pattern Fill"),
        Kind::InstancedFill => tr("Instanced Fill"),
        Kind::Stroke => tr("Stroke"),
        _ => tr("Fill"),
    }
}

/// The name and icon of `mark`'s row: its first object's shape, in the language shown; an
/// empty mark's.
fn mark_look(document: &Document, mark: MarkRef) -> (&'static str, koebi_icons::IconId) {
    let first = ops::stroke_settings(document, mark.stroke)
        .and_then(|settings| settings.marks.get(usize::try_from(mark.index).ok()?))
        .and_then(|mark| mark.objects.first());
    match first {
        Some(object) => {
            let (_, name, icon) = shape_choice(object.shape);
            (tr(name), icon)
        }
        None => (tr("Empty Mark"), koebi_icons::marks::EMPTY),
    }
}

/// Fills `items` with the rows of `rows` that `listing` lists, from `document`: the active
/// object's carry a dot, those a search found show it, masks and what objects clip their
/// badges, objects' show previews when `previewed` (Layers mode). Paints and marks are named by their kinds and shapes, which their
/// settings may change without the rows being built again.
pub(super) fn items<'a>(
    rows: &'a Rows,
    listing: &Listing,
    document: &Document,
    style: &Style,
    previewed: bool,
    items: &mut Vec<ListItem<'a>>,
) {
    items.clear();
    let active = document.selection().active();
    items.extend(listing.listed().iter().filter_map(|listed| {
        let row = rows.at(listed.row)?;
        let guide = match row.guide {
            Guide::Line => TreeGuide::Line,
            Guide::Dotted => TreeGuide::Dotted,
            Guide::Tag(tag) => style.tag(tag).map_or(TreeGuide::Line, TreeGuide::Color),
        };
        // The project's row names it in the language shown.
        let (name, mark) = match row.target {
            Target::Project => (tr("Project"), None),
            Target::Paint { .. } => (paint_name(row.kind), None),
            Target::Mark { mark, .. } => {
                let (name, icon) = mark_look(document, mark);
                (name, Some(icon))
            }
            _ => (rows.name(row), None),
        };
        let item = ListItem::new(row.key, name)
            .with_depth(listed.depth)
            .with_guide(guide)
            .with_dimmed(row.dimmed)
            .with_found(listed.found)
            .with_badges([
                row.badge.map(badge_icon),
                row.customized.then_some(koebi_icons::objects::CUSTOMIZED),
            ])
            .with_dot(matches!(row.target, Target::Object(object) if Some(object) == active));
        if let Some(icon) = mark {
            return Some(item.with_icon(icon));
        }
        Some(match icon_of(row.kind, style) {
            (icon, _) if previewed && matches!(row.target, Target::Object(_)) => {
                item.with_preview(icon)
            }
            (icon, Some(color)) => item.with_tinted_icon(icon, color),
            (icon, None) => item.with_icon(icon),
        })
    }));
}
