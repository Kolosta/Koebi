//! The token editor and the color vision modes.
//!
//! The editor writes overrides in the chosen scope: every theme ([`Scope::Global`]) or the
//! active theme only. The accent is a palette made for each theme's background, so it writes
//! the overrides of each theme instead, as the settings do. It reads tokens without the color
//! vision transformation ([`Layers::DEFINITIONS`]), so that editing never bakes a simulation
//! into a value.

use core::ops::RangeInclusive;
use koebi_i18n::n_;
use koebi_i18n::tr;

use koebi_core::expr::PIXEL;
use koebi_core::{Color, Oklch, Rect, Vec2};
use koebi_design::kind::{Dimension, Kind};
use koebi_design::tier::Tier;
use koebi_design::{DesignSystem, Layers, Scope, ThemeId, Token};
use koebi_render::RectPrimitive;
use koebi_tokens::{component, palettes, semantic};
use koebi_ui::{
    BarMapping, Button, Dropdown, MenuChoice, MenuItem, MenuState, NumberField, PanelLevel, Tone,
    Ui, WidgetId,
};

use super::{Gallery, Metrics, PALETTE, cut_left, cut_top};
use crate::design_options::COLOR_VISION_MODES;

/// Rows of the token editor: the scope, three accent channels, three dimensions.
pub(super) const ROWS: u16 = 7;

/// The value of `token` in the active theme, without the color vision transformation.
fn definition<K: Kind, T: Tier>(design: &DesignSystem, token: Token<K, T>) -> K::Value {
    match design.view(design.active_theme(), Layers::DEFINITIONS) {
        Some(view) => view.get(token),
        None => design.get(token),
    }
}

/// Sets `token` to `value` in `scope`; the controls only produce valid values, so a refusal is
/// a bug worth a warning, not a crash.
fn set<K: Kind, T: Tier>(
    design: &mut DesignSystem,
    scope: Scope,
    token: Token<K, T>,
    value: K::Value,
) {
    if let Err(error) = design.set_value(scope, token, value) {
        koebi_core::warn!("cannot edit {}: {error}", token.id());
    }
}

/// Removes the override of `token` in `scope`.
fn reset(design: &mut DesignSystem, scope: Scope, token: impl Into<koebi_design::TokenId>) {
    if let Err(error) = design.reset(scope, token) {
        koebi_core::warn!("cannot reset a token: {error}");
    }
}

/// A channel of the accent color, edited by a number field beside a strip of its values.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Channel {
    Hue,
    Chroma,
    Lightness,
}

impl Channel {
    const ALL: [Self; 3] = [Self::Hue, Self::Chroma, Self::Lightness];

    /// The step of its field.
    fn step(self) -> f64 {
        match self {
            Self::Hue => 1.0,
            Self::Chroma | Self::Lightness => 0.01,
        }
    }

    /// The decimals its field shows.
    fn decimals(self) -> usize {
        match self {
            Self::Hue => 0,
            Self::Chroma | Self::Lightness => 3,
        }
    }

    fn range(self) -> RangeInclusive<f32> {
        match self {
            Self::Hue => 0.0..=360.0,
            // Beyond 0.33, no sRGB color is left at most hues.
            Self::Chroma => 0.0..=0.33,
            Self::Lightness => 0.2..=0.95,
        }
    }

    fn value(self, accent: &mut Oklch) -> &mut f32 {
        match self {
            Self::Hue => &mut accent.h,
            Self::Chroma => &mut accent.c,
            Self::Lightness => &mut accent.l,
        }
    }

    /// Paints the channel's values from one end of its range to the other, the other two
    /// channels staying those of `accent`.
    fn paint(self, ui: &mut Ui<'_>, rect: Rect, accent: Oklch, frame: Color) {
        const STEPS: u8 = 8;
        let range = self.range();
        let width = rect.width() / f32::from(STEPS);
        for step in 0..STEPS {
            let t = (f32::from(step) + 0.5) / f32::from(STEPS);
            let mut sample = accent;
            *self.value(&mut sample) = range.start() + (range.end() - range.start()) * t;
            let cell = Rect::from_origin_size(
                rect.min + Vec2::new(width * f32::from(step), 0.0),
                Vec2::new(width, rect.height()),
            );
            ui.scene()
                .push_rect(&RectPrimitive::new(cell, sample.to_color()));
        }
        ui.scene()
            .push_rect(&RectPrimitive::new(rect, Color::TRANSPARENT).with_border(1.0, frame));
    }
}

/// The override marker at the start of a row: a reset dot when the row's token is overridden
/// in the editor's scope. Clicking the dot removes the override.
fn badge(ui: &mut Ui<'_>, id: WidgetId, area: Rect, overridden: bool) -> bool {
    overridden && ui.reset_dot(id, area, tr("Reset")).clicked
}

/// The icon of a scope toggle: four squares for every theme, one for the active theme.
fn scope_icon(ui: &mut Ui<'_>, area: Rect, every_theme: bool, color: Color) {
    let side = (area.height() * 0.5).round();
    let icon = Rect::from_center_size(area.center(), Vec2::splat(side));
    let icon = Rect::from_origin_size(
        Vec2::new(icon.min.x.round(), icon.min.y.round()),
        icon.size(),
    );
    if every_theme {
        let cell = ((side - 2.0) * 0.5).max(1.0);
        for (column, row) in [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)] {
            let min = icon.min + Vec2::new(column, row) * (cell + 2.0);
            ui.scene().push_rect(
                &RectPrimitive::new(Rect::from_origin_size(min, Vec2::splat(cell)), color)
                    .with_corner_radius(1.0),
            );
        }
    } else {
        ui.scene()
            .push_rect(&RectPrimitive::new(icon, color).with_corner_radius(2.0));
    }
}

/// What a dimension row's preview shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Preview {
    /// A rounded square with the edited radius.
    Radius,
    /// A square with the edited border width.
    Border,
    /// A checked checkbox of the edited size.
    Checkbox,
}

/// The editing step of a dimension within `range`.
fn step_of(range: &koebi_design::value::Range) -> f32 {
    #[allow(
        clippy::cast_possible_truncation,
        reason = "token ranges are small numbers of pixels, exact in f32"
    )]
    let (span, step) = ((range.max() - range.min()) as f32, range.step() as f32);
    if step > 0.0 {
        step
    } else if span >= 16.0 {
        1.0
    } else {
        0.25
    }
}

/// A row editing a dimension token with a drag value, beside its override marker and a
/// preview of the value.
fn dimension_row<T: Tier>(
    ui: &mut Ui<'_>,
    design: &mut DesignSystem,
    scope: Scope,
    mut line: Rect,
    token: Token<Dimension, T>,
    preview: Preview,
    metrics: Metrics,
) {
    let id = WidgetId::new("dimension").with(token.id().index() as u64);
    let (row, gap) = (metrics.row, metrics.row_gap());
    let overridden = design.override_of(scope, token).is_some();
    if badge(ui, id.with(0), cut_left(&mut line, row, gap), overridden) {
        reset(design, scope, token);
    }
    let value = definition(design, token);
    let area = cut_left(&mut line, 3.0 * row, gap);
    let square = Rect::from_center_size(area.center(), Vec2::splat(row));
    let ink = design.get(semantic::TEXT_COLOR_SECONDARY_DEFAULT);
    let styles = ui.styles();
    match preview {
        Preview::Radius => ui.scene().push_rect(
            &RectPrimitive::new(square, Color::TRANSPARENT)
                .with_corner_radius(value)
                .with_border(styles.panel.border_width.max(1.0), ink),
        ),
        Preview::Border => ui
            .scene()
            .push_rect(&RectPrimitive::new(square, Color::TRANSPARENT).with_border(value, ink)),
        Preview::Checkbox => {
            let style = &styles.checkbox;
            let side = value.min(area.height()).max(0.0);
            let bounds = Rect::from_center_size(area.center(), Vec2::splat(side));
            ui.scene().push_rect(
                &RectPrimitive::new(bounds, style.background_checked.normal)
                    .with_corner_radius(style.corner_radius),
            );
            koebi_ui::draw_mark(
                ui.scene(),
                bounds,
                koebi_ui::Mark::Check,
                style.mark,
                style.mark_width,
            );
        }
    }
    let Some(range) = design.range(token) else {
        return;
    };
    #[allow(
        clippy::cast_possible_truncation,
        reason = "token ranges are small numbers of pixels, exact in f32"
    )]
    let (min, max) = (range.min() as f32, range.max() as f32);
    let step = step_of(&range);
    let mut edited = value;
    if NumberField::new(id.with(1), &mut edited)
        .range(min, max)
        .step(f64::from(step))
        .decimals(usize::from(step < 1.0))
        .unit(&PIXEL)
        .bar(BarMapping::Linear)
        .show(ui, line)
        .changed
    {
        set(design, scope, token, edited);
    }
}

/// The token editor: the scope, the accent color in OKLCH, and three dimensions.
pub(super) fn tokens(
    gallery: &mut Gallery,
    ui: &mut Ui<'_>,
    design: &mut DesignSystem,
    rect: Rect,
    metrics: Metrics,
) {
    const ID: WidgetId = WidgetId::new("token-editor");
    let mut content = ui.panel(rect, PanelLevel::First);
    let (row, gap) = (metrics.row, metrics.row_gap());

    // The scope: every theme or the active theme, and a button removing its overrides.
    let mut line = cut_top(&mut content, row, gap);
    for (index, scope) in [Scope::Global, Scope::ActiveTheme].into_iter().enumerate() {
        let area = cut_left(&mut line, row, gap);
        let selected = gallery.scope == scope;
        if Button::new(ID.with(index as u64))
            .selected(selected)
            .show(ui, area)
            .clicked
        {
            gallery.scope = scope;
        }
        let colors = ui.styles().button.colors(Tone::DEFAULT).content;
        let color = if gallery.scope == scope {
            colors.selected
        } else {
            colors.normal
        };
        scope_icon(ui, area, scope == Scope::Global, color);
    }
    let clear = Rect::from_origin_size(Vec2::new(line.max.x - row, line.min.y), Vec2::splat(row));
    if Button::new(ID.with(2))
        .icon(koebi_icons::interface::CLOSE)
        .show(ui, clear)
        .clicked
        && let Err(error) = design.reset_scope(gallery.scope)
    {
        koebi_core::warn!("cannot reset the overrides: {error}");
    }

    accent_rows(gallery, ui, design, &mut content, metrics);

    let scope = gallery.scope;
    let line = cut_top(&mut content, row, gap);
    dimension_row(
        ui,
        design,
        scope,
        line,
        semantic::RADIUS_CONTROL,
        Preview::Radius,
        metrics,
    );
    let line = cut_top(&mut content, row, gap);
    dimension_row(
        ui,
        design,
        scope,
        line,
        semantic::BORDER_WIDTH_THIN,
        Preview::Border,
        metrics,
    );
    let line = cut_top(&mut content, row, gap);
    let size = component::CHECKBOX_BOX_SIZE_DEFAULT;
    dimension_row(ui, design, scope, line, size, Preview::Checkbox, metrics);
}

/// Three number fields editing the accent in OKLCH: hue, chroma and lightness. The color is
/// the source of the accent palette, made again as Settings › Theme › Colors makes it
/// (`koebi_tokens::palettes::seed`): its 16 steps for each theme's background, so that every
/// state keeps its contrast. Every theme in the global scope, the active theme otherwise.
fn accent_rows(
    gallery: &mut Gallery,
    ui: &mut Ui<'_>,
    design: &mut DesignSystem,
    content: &mut Rect,
    metrics: Metrics,
) {
    const ID: WidgetId = WidgetId::new("accent");
    let (row, gap) = (metrics.row, metrics.row_gap());
    let Some(palette) = palettes::editable().find(|palette| palette.key == "accent") else {
        return;
    };
    // Its tokens, found once: frames read them without writing their paths.
    if gallery.accent_tokens.is_none() {
        gallery.accent_tokens = palette.tokens(design);
    }
    let Some(tokens) = gallery.accent_tokens else {
        return;
    };
    let active = design.active_theme();
    let every = gallery.scope == Scope::Global;
    // The themes a change applies to, listed only for a change.
    let themes = |design: &DesignSystem| -> Vec<ThemeId> {
        design
            .themes()
            .map(|(theme, _)| theme)
            .filter(|&theme| every || theme == active)
            .collect()
    };
    // Follow changes made elsewhere: a theme switch, a reset, the settings.
    let current = tokens.source(design, active).unwrap_or(Color::BLACK);
    if gallery.accent_source != Some(current) {
        gallery.accent = current.to_oklch();
        gallery.accent_source = Some(current);
    }
    let changed_palette = design
        .themes()
        .any(|(theme, _)| (every || theme == active) && tokens.is_changed(design, theme));
    let frame = design.get(semantic::BORDER_COLOR_DEFAULT);
    let mut accent = gallery.accent;
    let (mut changed, mut cleared) = (false, false);
    for (index, channel) in Channel::ALL.into_iter().enumerate() {
        let id = ID.with(index as u64);
        let mut line = cut_top(content, row, gap);
        cleared |= badge(
            ui,
            id.with(0),
            cut_left(&mut line, row, gap),
            changed_palette,
        );
        channel.paint(ui, cut_left(&mut line, 3.0 * row, gap), accent, frame);
        let range = channel.range();
        changed |= NumberField::new(id.with(1), channel.value(&mut accent))
            .range(*range.start(), *range.end())
            .step(channel.step())
            .decimals(channel.decimals())
            .bar(BarMapping::Linear)
            .show(ui, line)
            .changed;
    }
    let result = if cleared {
        themes(design)
            .into_iter()
            .try_for_each(|theme| palettes::reset(design, theme, &palette))
    } else if changed {
        gallery.accent = accent;
        themes(design)
            .into_iter()
            .try_for_each(|theme| palettes::seed(design, theme, &palette, accent.to_color()))
    } else {
        Ok(())
    };
    if let Err(error) = result {
        koebi_core::warn!("cannot make the accent palette: {error}");
    }
    if changed {
        // What the source holds now: the fields keep the channels they show.
        gallery.accent_source = tokens.source(design, active);
    }
}

/// Readable names of the color vision modes, in the order of [`COLOR_VISION_MODES`].
const COLOR_VISION_LABELS: [&str; 8] = [
    n_!("Normal vision"),
    n_!("Protanopia"),
    n_!("Deuteranopia"),
    n_!("Tritanopia"),
    n_!("Achromatopsia"),
    n_!("Protan correction"),
    n_!("Deutan correction"),
    n_!("Tritan correction"),
];

/// The entries of the modes `first..first + N`, the current one marked.
fn vision_items<const N: usize>(first: usize, current: Option<usize>) -> [MenuItem<'static>; N] {
    core::array::from_fn(|index| {
        let mode = first + index;
        MenuItem::action(tr(COLOR_VISION_LABELS[mode])).selected(current == Some(mode))
    })
}

/// The mode a choice of the dropdown picks: normal vision, then the simulations and the
/// corrections in their submenus.
fn vision_mode(choice: MenuChoice) -> Option<usize> {
    match choice.path() {
        [0] => Some(0),
        [2, index] => Some(1 + *index),
        [3, index] => Some(5 + *index),
        _ => None,
    }
}

/// The color vision modes: a dropdown, and one toggle each previewing the mode on four chart
/// colors.
pub(super) fn color_vision(
    ui: &mut Ui<'_>,
    design: &mut DesignSystem,
    rect: Rect,
    metrics: Metrics,
    menu: &mut MenuState,
    window: Rect,
) {
    const ID: WidgetId = WidgetId::new("color-vision");
    let mut content = ui.panel(rect, PanelLevel::First);
    let (row, gap) = (metrics.row, metrics.row_gap());
    let samples = [0, 1, 2, 3].map(|index| definition(design, PALETTE[index]));
    let current = design.color_vision();
    let current_index = COLOR_VISION_MODES
        .iter()
        .position(|(_, mode)| *mode == current);
    let simulations: [MenuItem<'_>; 4] = vision_items(1, current_index);
    let corrections: [MenuItem<'_>; 3] = vision_items(5, current_index);
    let items = [
        MenuItem::action(tr(COLOR_VISION_LABELS[0])).selected(current_index == Some(0)),
        MenuItem::Separator,
        MenuItem::submenu(tr("Simulate"), &simulations),
        MenuItem::submenu(tr("Correct"), &corrections),
    ];
    let label = current_index.map_or(tr("Custom"), |index| tr(COLOR_VISION_LABELS[index]));
    let dropdown = cut_left(&mut content, (row * 8.0).round(), gap);
    let picked = Dropdown::new(ID.with(100), menu, &items)
        .label(label)
        .show(ui, dropdown, window)
        .and_then(vision_mode)
        .map(|index| COLOR_VISION_MODES[index].1);
    // Normal, then four simulations, then three corrections, with a wider gap between groups.
    let count = COLOR_VISION_MODES.len() as f32;
    let width = ((content.width() - gap * (count + 1.0)) / count)
        .clamp(0.0, 3.0 * row)
        .round();
    let mut chosen = None;
    for (index, (_, mode)) in COLOR_VISION_MODES.into_iter().enumerate() {
        if index == 1 || index == 5 {
            cut_left(&mut content, 0.0, gap);
        }
        let area = cut_left(&mut content, width, gap);
        if Button::new(ID.with(index as u64))
            .selected(current == mode)
            .show(ui, area)
            .clicked
        {
            chosen = Some(mode);
        }
        let strip = area.inset((row * 0.25).round());
        if strip.is_empty() {
            continue;
        }
        let matrix = mode.matrix();
        let cell = strip.width() / samples.len() as f32;
        for (position, color) in samples.into_iter().enumerate() {
            let min = strip.min + Vec2::new(cell * position as f32, 0.0);
            ui.scene().push_rect(&RectPrimitive::new(
                Rect::from_origin_size(min, Vec2::new(cell, strip.height())),
                matrix.apply(color),
            ));
        }
    }
    if let Some(mode) = chosen.or(picked)
        && let Err(error) = design.set_color_vision(mode)
    {
        koebi_core::warn!("cannot change the color vision setting: {error}");
    }
}
