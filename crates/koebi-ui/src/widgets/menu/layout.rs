//! The layout of menus: the columns of a panel (marks, icons, labels, shortcuts, submenu
//! arrows), its rows and its size; where each open level goes (the root beside its control or
//! at its point, each submenu beside its item, cascading the way the previous one went); and
//! the drawing of each row.

use crate::icon::icon_bounds;
use koebi_core::{Color, Rect, Vec2};
use koebi_render::{LinePrimitive, RectPrimitive};

use super::state::{Anchor, MAX_DEPTH};
use super::{MenuItem, MenuMark, MenuState, MenuStyle, around_pointer, at_point};
use crate::id::WidgetId;
use crate::text::Align;
use crate::ui::Ui;
use crate::widgets::checkbox::Checkbox;
use crate::widgets::parts::{ControlState, PanelAlign, Placed, Placement, Side};

/// One open level laid out for this frame.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Frame {
    pub(super) placed: Option<Placed>,
    pub(super) columns: Columns,
    /// How far the items reach past the panel: what the wheel can scroll.
    pub(super) overflow: f32,
    /// The height above the rows that does not scroll: a search field's, at the root.
    pub(super) head: f32,
}

impl Frame {
    pub(super) fn rect(&self) -> Rect {
        self.placed.map_or(Rect::ZERO, |placed| placed.rect)
    }
}

/// The gap between `menu` and `submenu` beside it, over the height they share; `None` when they
/// touch or lie over each other.
pub(super) fn between(menu: Rect, submenu: Rect) -> Option<Rect> {
    let gap = Rect::from_min_max(
        Vec2::new(menu.max.x.min(submenu.max.x), menu.min.y.max(submenu.min.y)),
        Vec2::new(menu.min.x.max(submenu.min.x), menu.max.y.min(submenu.max.y)),
    );
    (gap.max.x > gap.min.x && gap.max.y > gap.min.y).then_some(gap)
}

/// The offset of the top of `item`'s row from the top of the items, and its height.
fn row_span(style: &MenuStyle, items: &[MenuItem<'_>], item: usize) -> (f32, f32) {
    let top = items
        .iter()
        .take(item)
        .map(|item| row_height(style, item))
        .sum();
    let height = items.get(item).map_or(0.0, |item| row_height(style, item));
    (top, height)
}

impl Ui<'_> {
    /// Lays every open level out: the root beside its control (at least as wide when above or
    /// below it) or at its point, each submenu beside its item, `menu.submenu.gap` from
    /// its menu, its first row level with the item, on the side the previous level went. Scrolls the level the keyboard moved in to
    /// show its highlight. A searching root's rows lie below its search field's band (`search`,
    /// [`Ui::search_head`]), and it keeps the size it opened with while what it lists changes:
    /// it neither shrinks nor moves.
    pub(super) fn menu_layout(
        &mut self,
        state: &mut MenuState,
        items: &[MenuItem<'_>],
        bounds: Rect,
        (moved, search): (Option<usize>, Option<Vec2>),
    ) -> [Frame; MAX_DEPTH] {
        // The narrowest a searching root is beside its field, and the band's height.
        let head = search.unwrap_or(Vec2::ZERO);
        let style = &self.styles().menu;
        let mut frames = [Frame::default(); MAX_DEPTH];
        // The open child's row, its panel and the side its panel went, for the next level.
        let mut parent: Option<(Rect, Rect, Side)> = None;
        let depth = state.depth;
        for (level, frame) in frames.iter_mut().enumerate().take(depth) {
            let Some(level_items) = state.items_at(items, level) else {
                state.close_below(level.saturating_sub(1));
                break;
            };
            let columns = measure(self, level_items);
            let content = columns.size.y;
            let (above, narrowest) = if level == 0 {
                (head.y, head.x)
            } else {
                (0.0, 0.0)
            };
            let mut size = Vec2::new(
                columns.size.x.max(narrowest),
                (above + content)
                    .min(style.max_height)
                    .min(bounds.height())
                    .max(0.0),
            );
            if level == 0 && search.is_some() {
                // Within what the bounds hold now.
                let room = Vec2::new(size.x.max(bounds.width()), size.y.max(bounds.height()));
                size = size.max(state.search.opened.min(room));
                state.search.opened = size;
            }
            let anchor = state.anchor.map(|anchor| anchor.in_window(state.space));
            let placed = match (level, anchor, parent) {
                (0, Some(Anchor::Point(point)), _) => Placed {
                    rect: at_point(point, size, bounds),
                    side: Side::Right,
                    align: PanelAlign::Start,
                },
                (0, Some(Anchor::Pointer(pointer)), _) => {
                    let item = state.item_under_pointer(level_items);
                    let (top, height) = row_span(style, level_items, item);
                    let middle =
                        style.border_width + above + style.rows_inset() + top + height * 0.5;
                    // Already scrolled to it in a long menu, highlighted, and not taken over by
                    // the pointer that has not moved.
                    let scroll =
                        (middle - size.y * 0.5).clamp(0.0, (above + content - size.y).max(0.0));
                    state.levels[0].scroll = scroll;
                    state.levels[0].highlighted = Some(item);
                    state.pointed = Some((0, item));
                    // From now on it stays there, and its items scroll under the pointer.
                    let origin =
                        pointer - Vec2::new(size.x * style.open_pointer_share, middle - scroll);
                    state.anchor = Some(Anchor::Origin(state.space.unmap_point(origin)));
                    Placed {
                        rect: around_pointer(origin, size, bounds),
                        side: Side::Right,
                        align: PanelAlign::Start,
                    }
                }
                (0, Some(Anchor::Origin(origin)), _) => Placed {
                    rect: around_pointer(origin, size, bounds),
                    side: Side::Right,
                    align: PanelAlign::Start,
                },
                (0, Some(Anchor::Control(control, placement)), _) => {
                    if placement.side.is_vertical() {
                        size.x = size.x.max(control.width());
                    }
                    let placed = placement.place(control, size, bounds);
                    state.placed = Some(placed);
                    placed
                }
                (_, _, Some((row, panel, side))) => {
                    let inset = style.border_width + style.rows_inset();
                    let control = Rect::from_min_max(
                        Vec2::new(panel.min.x - style.submenu_gap, row.min.y - inset),
                        Vec2::new(panel.max.x + style.submenu_gap, row.max.y + inset),
                    );
                    Placement::new(side).place(control, size, bounds)
                }
                _ => break,
            };
            let overflow = (above + content - placed.rect.height()).max(0.0);
            let visible = placed.rect.height() - 2.0 * style.border_width - above;
            let current = &mut state.levels[level];
            if moved == Some(level)
                && let Some(highlighted) = current.highlighted
            {
                let (top, height) = row_span(style, level_items, highlighted);
                let inset = style.rows_inset();
                let top = inset + top;
                // With the padding around it: the first and last items scroll to the ends.
                current.scroll = current
                    .scroll
                    .min(top - inset)
                    .max(top + height + inset - visible);
            }
            current.scroll = current.scroll.clamp(0.0, overflow);
            *frame = Frame {
                placed: Some(placed),
                columns,
                overflow,
                head: above,
            };
            parent = (level + 1 < depth).then(|| {
                let child = state.levels[level + 1].parent;
                let (offset, height) = row_span(style, level_items, child);
                let top = placed.rect.min.y + style.border_width + above + style.rows_inset()
                    - state.levels[level].scroll
                    + offset;
                let row = Rect::from_min_max(
                    Vec2::new(placed.rect.min.x, top),
                    Vec2::new(placed.rect.max.x, top + height),
                );
                // Submenus cascade the way the previous level went: left once one went left.
                let side = if placed.side == Side::Left {
                    Side::Left
                } else {
                    Side::Right
                };
                (row, placed.rect, side)
            });
        }
        frames
    }
}

/// The columns of a panel and its natural size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Columns {
    /// Room for boxes beside icons.
    pub(super) mark: bool,
    /// Room for icons.
    pub(super) icon: bool,
    /// Room for submenu arrows.
    pub(super) arrow: bool,
    /// The widest shortcut.
    pub(super) shortcut: f32,
    /// The panel's natural size, borders included.
    pub(super) size: Vec2,
}

/// The height of `item`'s row.
pub(super) fn row_height(style: &MenuStyle, item: &MenuItem<'_>) -> f32 {
    match item {
        MenuItem::Separator => style.padding_vertical + style.separator_width,
        _ => style.item_height,
    }
}

/// Measures the panel of `items`: the columns its items need and its size.
pub(super) fn measure(ui: &mut Ui<'_>, items: &[MenuItem<'_>]) -> Columns {
    let styles = ui.styles();
    let style = &styles.menu;
    let (mut labels, mut columns) = (0.0_f32, Columns::default());
    for item in items {
        match item {
            MenuItem::Action(action) => {
                let indent = f32::from(action.indent) * (style.icon_size + style.icon_gap);
                labels = labels.max(indent + ui.text_width(action.label, &styles.text.label));
                if let Some(shortcut) = action.shortcut {
                    columns.shortcut = columns
                        .shortcut
                        .max(ui.text_width(shortcut, &styles.text.detail));
                }
                if let Some(caps) = action.caps {
                    columns.shortcut = columns.shortcut.max(ui.key_caps_width(&caps));
                }
                // A box takes an icon's place: a column of its own only beside its item's icon.
                let is_checkable = matches!(action.mark, MenuMark::Check(_));
                columns.mark |= is_checkable && action.icon.is_some();
                columns.icon |= is_checkable || action.icon.is_some();
            }
            MenuItem::Submenu(submenu) => {
                labels = labels.max(ui.text_width(submenu.label, &styles.text.label));
                columns.icon |= submenu.icon.is_some();
                columns.arrow = true;
            }
            MenuItem::Title(title) => {
                labels = labels.max(ui.text_width(title, &styles.text.detail));
            }
            MenuItem::Separator => {}
        }
    }
    let side = |present: bool| {
        if present {
            style.icon_size + style.icon_gap
        } else {
            0.0
        }
    };
    let shortcut = if columns.shortcut > 0.0 {
        style.column_gap + columns.shortcut
    } else {
        0.0
    };
    let arrow = if columns.arrow {
        style.icon_gap + style.chevron_size
    } else {
        0.0
    };
    let inset = style.border_width + style.item_margin + style.item_padding;
    let width = 2.0 * inset + side(columns.mark) + side(columns.icon) + labels + shortcut + arrow;
    let rows: f32 = items.iter().map(|item| row_height(style, item)).sum();
    let height = rows + 2.0 * (style.border_width + style.rows_inset());
    columns.size = Vec2::new(width.ceil(), height.ceil());
    columns
}

/// The rows of `items` that show in `content`, scrolled by `scroll`: their indices, items and
/// rectangles.
pub(super) fn rows<'a>(
    style: &MenuStyle,
    items: &'a [MenuItem<'a>],
    content: Rect,
    scroll: f32,
) -> impl Iterator<Item = (usize, &'a MenuItem<'a>, Rect)> {
    let mut bottom = content.min.y + style.rows_inset() - scroll;
    items
        .iter()
        .enumerate()
        .map(move |(index, item)| {
            let top = bottom;
            bottom += row_height(style, item);
            let row = Rect::from_min_max(
                Vec2::new(content.min.x, top),
                Vec2::new(content.max.x, bottom),
            );
            (index, item, row)
        })
        .filter(move |(_, _, row)| row.max.y > content.min.y && row.min.y < content.max.y)
}

/// The item `index` of `items` as it shows once the marked item `set` was chosen: an option
/// changed, or the choice of the radio items next to one another moved.
pub(super) fn settled<'a>(
    items: &[MenuItem<'a>],
    index: usize,
    set: Option<usize>,
) -> MenuItem<'a> {
    let item = items[index];
    let (Some(set), MenuItem::Action(action)) = (set, item) else {
        return item;
    };
    let is_radio = |item: &MenuItem<'_>| matches!(item, MenuItem::Action(action) if matches!(action.mark, MenuMark::Radio(_)));
    match action.mark {
        MenuMark::Check(on) if set == index => item.mark(MenuMark::Check(!on)),
        MenuMark::Radio(_) if items[index.min(set)..=index.max(set)].iter().all(is_radio) => {
            item.mark(MenuMark::Radio(set == index))
        }
        _ => item,
    }
}

/// How a row shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum RowLook {
    /// At rest.
    Normal,
    /// Under the pointer or the keyboard, or holding the open submenu.
    Highlighted,
    /// The current choice.
    Selected,
    /// The current choice, under the pointer or the keyboard.
    SelectedHighlighted,
}

/// Draws `item` in `row`, the rectangle of its row inside the panel, shown enabled when
/// `active`: its highlight inside the row, leaving gaps between rows and margins at the panel's
/// sides. `toward_left` points the arrow of a submenu left, where it opens.
pub(super) fn draw_row(
    ui: &mut Ui<'_>,
    item: &MenuItem<'_>,
    row: Rect,
    columns: &Columns,
    look: RowLook,
    active: bool,
    toward_left: bool,
) {
    let styles = ui.styles();
    let style = &styles.menu;
    let inset = style.item_margin + style.item_padding;
    let text = Rect::from_min_max(
        Vec2::new(row.min.x + inset, row.min.y),
        Vec2::new((row.max.x - inset).max(row.min.x + inset), row.max.y),
    );
    match item {
        MenuItem::Separator => {
            let middle = row.center().y;
            ui.scene().push_line(&LinePrimitive::new(
                Vec2::new(text.min.x, middle),
                Vec2::new(text.max.x, middle),
                style.separator_width,
                style.separator_color,
            ));
        }
        MenuItem::Title(title) => {
            ui.label(
                title,
                text,
                &styles.text.detail,
                style.title_color,
                Align::Start,
            );
        }
        MenuItem::Action(_) | MenuItem::Submenu(_) => {
            let enabled = active;
            let background = match look {
                RowLook::Highlighted if enabled => Some(style.item_hover),
                RowLook::SelectedHighlighted if enabled => Some(style.item_selected_hover),
                RowLook::Selected | RowLook::SelectedHighlighted => Some(style.item_selected),
                _ => None,
            };
            if let Some(background) = background {
                let half_gap = style.item_gap * 0.5;
                let highlight = Rect::from_min_max(
                    Vec2::new(row.min.x + style.item_margin, row.min.y + half_gap),
                    Vec2::new(row.max.x - style.item_margin, row.max.y - half_gap),
                );
                ui.scene().push_rect(
                    &RectPrimitive::new(highlight, background)
                        .with_corner_radius(style.corner_radius),
                );
            }
            let (label_color, icon_color, hint_color) = if enabled {
                let label = match look {
                    RowLook::Normal => style.label,
                    RowLook::Highlighted => style.label_hover,
                    RowLook::Selected => style.label_selected,
                    RowLook::SelectedHighlighted => style.label_selected_hover,
                };
                (label, style.icon_color, style.shortcut_color)
            } else {
                (
                    style.label_disabled,
                    style.label_disabled,
                    style.label_disabled,
                )
            };
            let box_state = match look {
                _ if !enabled => ControlState::Disabled,
                RowLook::Highlighted | RowLook::SelectedHighlighted => ControlState::Hovered,
                RowLook::Normal | RowLook::Selected => ControlState::Normal,
            };
            draw_parts(
                ui,
                item,
                text,
                columns,
                Colors {
                    label: label_color,
                    icon: icon_color,
                    hint: hint_color,
                    mark: box_state,
                },
                toward_left,
            );
        }
    }
}

/// The colors of a row's parts, and the state of the box of its mark.
#[derive(Clone, Copy, Debug)]
struct Colors {
    label: Color,
    icon: Color,
    hint: Color,
    mark: ControlState,
}

/// The id of the boxes of marks, which react to nothing.
const MARK: WidgetId = WidgetId::new("menu-mark");

/// Draws the mark, icon, label, shortcut and arrow of an action or a submenu in `text`.
fn draw_parts(
    ui: &mut Ui<'_>,
    item: &MenuItem<'_>,
    text: Rect,
    columns: &Columns,
    colors: Colors,
    toward_left: bool,
) {
    let styles = ui.styles();
    let style = &styles.menu;
    let (label, icon, shortcut, caps, mark) = match item {
        MenuItem::Action(action) => (
            action.label,
            action.icon,
            action.shortcut,
            action.caps,
            action.mark,
        ),
        MenuItem::Submenu(submenu) => (submenu.label, submenu.icon, None, None, MenuMark::None),
        _ => return,
    };
    // A swatch keeps its color while the choice can be made.
    let (tint, indent) = match item {
        MenuItem::Action(action) => (action.tint.filter(|_| action.enabled), action.indent),
        _ => (None, 0),
    };
    let square = |x: f32, side: f32| {
        icon_bounds(
            Rect::from_min_max(Vec2::new(x, text.min.y), Vec2::new(x + side, text.max.y)),
            side,
        )
    };
    let slot = |x: f32| square(x, style.icon_size);
    let mut x = text.min.x;
    if let MenuMark::Check(mut on) = mark {
        // The row reacts, its box only shows.
        Checkbox::new(MARK, &mut on)
            .forced(colors.mark)
            .show(ui, slot(x));
    }
    if columns.mark {
        x += style.icon_size + style.icon_gap;
    }
    x += f32::from(indent) * (style.icon_size + style.icon_gap);
    if columns.icon {
        if let Some(icon) = icon {
            ui.icon(slot(x), icon, tint.unwrap_or(colors.icon));
        }
        x += style.icon_size + style.icon_gap;
    }
    let mut end = text.max.x;
    if columns.arrow {
        end -= style.chevron_size;
        if matches!(item, MenuItem::Submenu(_)) {
            let arrow = if toward_left {
                koebi_icons::interface::CHEVRON_LEFT
            } else {
                koebi_icons::interface::CHEVRON_RIGHT
            };
            ui.icon(square(end, style.chevron_size), arrow, colors.icon);
        }
        end -= style.icon_gap;
    }
    let body = Rect::from_min_max(Vec2::new(x, text.min.y), Vec2::new(end.max(x), text.max.y));
    if let Some(shortcut) = shortcut {
        ui.label(shortcut, body, &styles.text.detail, colors.hint, Align::End);
    }
    if let Some(caps) = caps {
        ui.key_caps(body, &caps, Align::End);
    }
    let label_end = if columns.shortcut > 0.0 {
        (end - columns.shortcut - style.column_gap).max(x)
    } else {
        end.max(x)
    };
    ui.label(
        label,
        Rect::from_min_max(Vec2::new(x, text.min.y), Vec2::new(label_end, text.max.y)),
        &styles.text.label,
        colors.label,
        Align::Start,
    );
}
