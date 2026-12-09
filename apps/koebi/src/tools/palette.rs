//! The tool palette: a column of tool buttons over the top left corner of a Viewport's canvas,
//! the tools of the session's mode in registry order, in groups a gap apart, the tool in use
//! pressed. A click chooses a tool; its tooltip names it.
//!
//! A multi-tool's button shows the icon of its variant in use, with a mark in its corner. A
//! right click on it lists the variants, each with its icon, the one in use checked: a choice
//! makes it the variant and the tool in use. The tool's options follow, each checked while it
//! is on: a choice turns it on or off.

use koebi_core::{Color, Rect, Vec2};
use koebi_design::DesignSystem;
use koebi_doc::{Mode, Session};
use koebi_i18n::tr;
use koebi_tokens::{component, semantic};
use koebi_ui::{Button, MenuItem, MenuState, Placement, Ui, WidgetId};

use super::{Tool, choose, choose_variant, current, option, set_option, tools_of, variant_of};

/// How the palette looks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct PaletteStyle {
    /// The side of a tool button.
    pub(crate) button: f32,
    /// The space between the palette and the canvas's edges.
    pub(crate) inset: f32,
    /// The room between groups of tools.
    pub(crate) gap: f32,
    /// The mark of a tool with variants.
    pub(crate) mark: Color,
}

impl PaletteStyle {
    /// Reads the style from the design's tokens.
    pub(crate) fn resolve(design: &DesignSystem) -> Self {
        Self {
            button: design.get(component::TOOL_PALETTE_BUTTON_SIZE),
            inset: design.get(semantic::SPACING_EDITOR_INSET),
            gap: design.get(component::TOOL_PALETTE_GROUP_GAP),
            mark: design.get(component::TOOL_PALETTE_MARK_COLOR),
        }
    }
}

/// What a palette remembers between frames: the menu of a tool's variants.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct Palette {
    /// The menu of variants.
    menu: MenuState,
    /// Whose variants it lists: an index among the mode's tools.
    tool: usize,
}

impl Palette {
    /// Whether the menu of a tool's variants is open.
    #[cfg(test)]
    pub(crate) fn is_menu_open(&self) -> bool {
        self.menu.is_open()
    }

    /// The menu's item under the pointer or the keys, while it is open.
    #[cfg(test)]
    pub(crate) fn menu_item(&self) -> Option<usize> {
        self.menu.highlighted()
    }
}

/// The buttons of the tools of `mode` over `area`: each tool and where its button lies.
pub(crate) fn buttons(
    area: Rect,
    mode: Mode,
    style: PaletteStyle,
) -> impl Iterator<Item = (&'static dyn Tool, Rect)> {
    let min = area.min + Vec2::splat(style.inset);
    let mut top = min.y;
    let mut group = None;
    tools_of(mode).map(move |tool| {
        if group.is_some_and(|group| group != tool.group()) {
            top += style.gap;
        }
        group = Some(tool.group());
        let bounds = Rect::from_origin_size(Vec2::new(min.x, top), Vec2::splat(style.button));
        top += style.button;
        (tool, bounds)
    })
}

/// Where the palette of the tools of `mode` lies over `area`; empty without tools.
pub(crate) fn rect(area: Rect, mode: Mode, style: PaletteStyle) -> Rect {
    buttons(area, mode, style)
        .map(|(_, bounds)| bounds)
        .reduce(|column, bounds| column.union(&bounds))
        .unwrap_or(Rect::ZERO)
}

/// Draws the palette of the session's mode over `area`; a click chooses a tool, a right click
/// on a multi-tool lists its variants (within `window`). Returns where it lies, which clicks
/// on the canvas leave alone.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    (area, window): (Rect, Rect),
    session: &mut Session,
    palette: &mut Palette,
    style: PaletteStyle,
) -> Rect {
    let mode = session.mode();
    let in_use = current(session).map(Tool::id);
    for (index, (tool, bounds)) in buttons(area, mode, style).enumerate() {
        let button = id.with(index as u64);
        let variant = variant_of(tool, session);
        let response = Button::new(button)
            .icon(variant.map_or_else(|| tool.icon(), |variant| variant.icon))
            .selected(in_use == Some(tool.id()))
            .width(style.button)
            .height(style.button)
            .show(ui, bounds);
        if variant.is_some() {
            ui.icon(bounds, koebi_icons::tools::VARIANTS, style.mark);
        }
        let name = variant.map_or_else(|| tool.name(), |variant| variant.name);
        ui.tooltip(button, tr(name), bounds);
        if response.clicked {
            choose(session, tool);
        }
        if response.secondary_pressed && variant.is_some() {
            palette.tool = index;
            palette.menu.open_for(bounds, Placement::RIGHT);
        }
    }
    variants(ui, id.with(u64::MAX), window, session, palette);
    rect(area, mode, style)
}

/// The menu of a tool's variants and options, while it is open; a choice makes a variant the
/// one in use, or turns an option on or off, and makes the tool the one in use.
fn variants(
    ui: &mut Ui<'_>,
    id: WidgetId,
    window: Rect,
    session: &mut Session,
    palette: &mut Palette,
) {
    if !palette.menu.is_open() {
        return;
    }
    let Some(tool) = tools_of(session.mode()).nth(palette.tool) else {
        palette.menu.close();
        return;
    };
    let chosen = variant_of(tool, session).map(|variant| variant.id);
    let (variants, options) = (tool.variants(), tool.options());
    let mut items = [const { MenuItem::Separator }; MAX_ITEMS];
    for (item, variant) in items.iter_mut().zip(variants) {
        *item = MenuItem::action(tr(variant.name))
            .icon(variant.icon)
            .radio(chosen == Some(variant.id));
    }
    // A line, then the options.
    let first = variants.len() + 1;
    for (item, choice) in items.iter_mut().skip(first).zip(options) {
        *item = MenuItem::action(tr(choice.name))
            .tooltip(tr(choice.description))
            .checked(option(session, choice));
    }
    let count = if options.is_empty() {
        variants.len()
    } else {
        first + options.len()
    };
    let Some(choice) = ui.menu(
        id,
        &mut palette.menu,
        &items[..count.min(MAX_ITEMS)],
        window,
    ) else {
        return;
    };
    match choice
        .index()
        .checked_sub(first)
        .and_then(|index| options.get(index))
    {
        Some(chosen) => {
            let on = option(session, chosen);
            set_option(session, chosen, !on);
            choose(session, tool);
        }
        None => choose_variant(session, tool, choice.index()),
    }
}

/// The most variants and options a tool lists, with the line between them.
const MAX_ITEMS: usize = 12;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_palette_stacks_its_buttons_in_groups_inside_the_canvas_corner() {
        let area = Rect::from_min_max(Vec2::new(20.0, 30.0), Vec2::new(500.0, 400.0));
        let style = PaletteStyle {
            button: 32.0,
            inset: 8.0,
            gap: 6.0,
            mark: Color::WHITE,
        };
        let laid: Vec<Rect> = buttons(area, Mode::Object, style)
            .map(|(_, bounds)| bounds)
            .collect();
        // Select and the 2D Cursor, then the drawing tools a gap below.
        assert_eq!(laid.len(), 4);
        assert_eq!(laid[0].min, Vec2::new(28.0, 38.0));
        assert_eq!(laid[1].min, Vec2::new(28.0, 70.0));
        assert_eq!(laid[2].min, Vec2::new(28.0, 108.0));
        assert_eq!(laid[3].min, Vec2::new(28.0, 140.0));
        let column = rect(area, Mode::Object, style);
        assert_eq!(column.min, Vec2::new(28.0, 38.0));
        assert_eq!(column.size(), Vec2::new(32.0, 134.0));
        assert!(area.contains(column.max));
        // Line Mark mode has the Mark tool alone.
        let marks = rect(area, Mode::LineMark, style);
        assert_eq!(marks.min, Vec2::new(28.0, 38.0));
        assert_eq!(marks.size(), Vec2::splat(32.0));
    }
}
