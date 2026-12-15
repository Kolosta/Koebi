//! Sidebars: a panel against the right side of an editor, its tabs standing in a column at the
//! outer edge, as a Viewport's N panel.
//!
//! - **Three stages** ([`SidebarStage`]): closed, a handle at the side; the tabs alone; open,
//!   the tabs beside the content of the tab shown. Going from one to another is animated
//!   (`sidebar.open.*`, `sidebar.close.*`): the content slides out from under the tabs, laid
//!   out at its whole width all along.
//! - **The handle** of a closed panel: a click opens it; a drag pulls it out as far as the
//!   pointer goes.
//! - **The tabs** read from top to bottom, turned a quarter clockwise. A click shows a tab, and
//!   on the tab shown folds the content back to the tabs. The tab shown is kept by its id, so
//!   that it comes back when tabs come and go.
//! - **The inner edge** resizes the content. Released narrower than `sidebar.width.min`, the
//!   panel folds back to its tabs; narrower than half the tabs, it closes. It is never wider than
//!   `sidebar.width.max-share` of its editor.
//! - **Its background** lets what lies under it show through (`sidebar.background.opacity`) and
//!   takes the pointer from it.

use core::time::Duration;

use koebi_core::input::CursorShape;
use koebi_core::{Color, Rect, Vec2};
use koebi_design::Resolve;
use koebi_design::value::Curve;
use koebi_render::RectPrimitive;
use koebi_tokens::component;

use crate::icon::icon_bounds;
use crate::id::WidgetId;
use crate::text::Turn;
use crate::ui::Ui;
use crate::widgets::parts::Tween;

#[cfg(test)]
mod tests;

/// Ids of the parts of a sidebar, under its own: a tab's is under `TABS`, by the tab's id.
const HANDLE: u64 = 0;
const GRIP: u64 = 1;
const TABS: u64 = 2;

/// Metrics, colors and motion of sidebars, from the `component.sidebar.*` tokens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarStyle {
    /// Width of the open panel's content, until resized.
    pub width: f32,
    /// The narrowest content: resized narrower, the panel folds back to its tabs.
    pub min_width: f32,
    /// The widest the panel gets, as a share of its editor's width.
    pub max_share: f32,
    /// Room around the content, and above the tabs and the handle.
    pub padding: f32,
    /// Background, its opacity applied.
    pub background: Color,
    /// Color of the inner edge.
    pub border: Color,
    /// Width of the inner edge.
    pub border_width: f32,
    /// Width of the column of tabs.
    pub tab_width: f32,
    /// Room before and after a tab's label, along it.
    pub tab_padding: f32,
    /// Gap between two tabs.
    pub tab_gap: f32,
    /// Corner radius of a tab.
    pub tab_radius: f32,
    /// Tab background: normal, hovered, shown.
    pub tab_background: [Color; 3],
    /// Tab label: normal, hovered, shown.
    pub tab_label: [Color; 3],
    /// Size of the handle of a closed panel.
    pub handle: Vec2,
    /// Handle color: normal, hovered.
    pub handle_color: [Color; 2],
    /// Color of the handle's chevron.
    pub handle_icon: Color,
    /// Width of the edge a drag resizes the panel from.
    pub grip_width: f32,
    /// Color of that edge: hovered, dragged.
    pub grip_color: [Color; 2],
    /// Duration and curve of the panel opening.
    pub open: (Duration, Curve),
    /// Duration and curve of the panel closing.
    pub close: (Duration, Curve),
}

impl SidebarStyle {
    /// Reads the style from `tokens`.
    pub fn resolve(tokens: &impl Resolve) -> Self {
        use component as c;
        let opacity: f32 = tokens.get(c::SIDEBAR_BACKGROUND_OPACITY);
        let background: Color = tokens.get(c::SIDEBAR_BACKGROUND_COLOR);
        let handle: Color = tokens.get(c::SIDEBAR_HANDLE_COLOR_DEFAULT);
        let handle_hover: Color = tokens.get(c::SIDEBAR_HANDLE_COLOR_HOVER);
        let translucent = |color: Color| color.with_alpha(color.a * opacity);
        Self {
            width: tokens.get(c::SIDEBAR_WIDTH_DEFAULT),
            min_width: tokens.get(c::SIDEBAR_WIDTH_MIN),
            max_share: tokens.get(c::SIDEBAR_WIDTH_MAX_SHARE),
            padding: tokens.get(c::SIDEBAR_PADDING),
            background: translucent(background),
            border: tokens.get(c::SIDEBAR_BORDER_COLOR),
            border_width: tokens.get(c::SIDEBAR_BORDER_WIDTH),
            tab_width: tokens.get(c::SIDEBAR_TAB_WIDTH),
            tab_padding: tokens.get(c::SIDEBAR_TAB_PADDING),
            tab_gap: tokens.get(c::SIDEBAR_TAB_GAP),
            tab_radius: tokens.get(c::SIDEBAR_TAB_CORNER_RADIUS),
            tab_background: [
                tokens.get(c::SIDEBAR_TAB_BACKGROUND_COLOR_DEFAULT),
                tokens.get(c::SIDEBAR_TAB_BACKGROUND_COLOR_HOVER),
                tokens.get(c::SIDEBAR_TAB_BACKGROUND_COLOR_SELECTED),
            ],
            tab_label: [
                tokens.get(c::SIDEBAR_TAB_LABEL_COLOR_DEFAULT),
                tokens.get(c::SIDEBAR_TAB_LABEL_COLOR_HOVER),
                tokens.get(c::SIDEBAR_TAB_LABEL_COLOR_SELECTED),
            ],
            handle: Vec2::new(
                tokens.get(c::SIDEBAR_HANDLE_WIDTH),
                tokens.get(c::SIDEBAR_HANDLE_HEIGHT),
            ),
            handle_color: [translucent(handle), translucent(handle_hover)],
            handle_icon: tokens.get(c::SIDEBAR_HANDLE_ICON_COLOR),
            grip_width: tokens.get(c::SIDEBAR_GRIP_WIDTH),
            grip_color: [
                tokens.get(c::SIDEBAR_GRIP_COLOR_HOVER),
                tokens.get(c::SIDEBAR_GRIP_COLOR_PRESSED),
            ],
            open: (
                tokens.get(c::SIDEBAR_OPEN_DURATION),
                tokens.get(c::SIDEBAR_OPEN_CURVE),
            ),
            close: (
                tokens.get(c::SIDEBAR_CLOSE_DURATION),
                tokens.get(c::SIDEBAR_CLOSE_CURVE),
            ),
        }
    }
}

/// How much of a sidebar shows.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub enum SidebarStage {
    /// Only its handle, at the editor's side.
    #[default]
    Closed,
    /// Its tabs alone.
    Tabs,
    /// Its tabs and the content of the tab shown.
    Open,
}

impl SidebarStage {
    /// How much of the tabs and of the content show at this stage, from 0 to 1.
    const fn shares(self) -> (f32, f32) {
        match self {
            Self::Closed => (0.0, 0.0),
            Self::Tabs => (1.0, 0.0),
            Self::Open => (1.0, 1.0),
        }
    }
}

/// A tab of a sidebar: its id, which the sidebar keeps the tab shown by, and its label.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SidebarTab<'a> {
    /// Stable id: the tab shown is remembered by it.
    pub id: &'static str,
    /// What the tab reads.
    pub label: &'a str,
}

/// A drag of the handle or of the inner edge in progress.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Pull {
    /// How wide the panel showed at the press.
    from: f32,
    /// Where the pointer was across at the press, in local units.
    press: f32,
    /// How wide the pointer pulls the panel now: kept while the pointer is outside the window.
    pulled: f32,
    /// How much of the tabs and of the content that shows: where the animation goes on from
    /// when the drag ends without settling.
    shares: (f32, f32),
}

impl Pull {
    /// Follows the pointer at `pointer` across: the panel widens as it goes left.
    fn follow(&mut self, pointer: Option<f32>, widest: f32) -> f32 {
        if let Some(pointer) = pointer {
            self.pulled = (self.from + self.press - pointer).clamp(0.0, widest);
        }
        self.pulled
    }
}

/// A sidebar's stage, width and tab shown, and how far its animation has come. Keep one per
/// sidebar; it allocates nothing.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SidebarState {
    stage: SidebarStage,
    /// The stage [`SidebarState::toggle`] opens again: the last open one.
    reopen: SidebarStage,
    /// The content's width as last resized; `None` until then: the style's.
    width: Option<f32>,
    /// The tab shown, by id; `None` until one is chosen: the first.
    tab: Option<&'static str>,
    /// How much of the tabs shows now.
    tabs: Tween,
    /// How much of the content shows now.
    content: Tween,
    /// A drag in progress.
    pull: Option<Pull>,
}

impl Default for SidebarState {
    fn default() -> Self {
        Self::new(SidebarStage::Closed)
    }
}

impl SidebarState {
    /// A sidebar at rest at `stage`.
    pub const fn new(stage: SidebarStage) -> Self {
        let (tabs, content) = stage.shares();
        Self {
            stage,
            reopen: SidebarStage::Open,
            width: None,
            tab: None,
            tabs: Tween::new(tabs),
            content: Tween::new(content),
            pull: None,
        }
    }

    /// How much of it shows, or will once its animation ends.
    pub const fn stage(&self) -> SidebarStage {
        self.stage
    }

    /// Goes to `stage`, animated; a drag in progress ends where it left the panel, which moves
    /// on from there.
    pub fn set_stage(&mut self, stage: SidebarStage) {
        if stage != SidebarStage::Closed {
            self.reopen = stage;
        }
        // The part dragged may go away with the stage: the drag would never be released.
        if let Some(pull) = self.pull.take() {
            self.tabs.set(pull.shares.0);
            self.content.set(pull.shares.1);
        }
        self.stage = stage;
    }

    /// Closes it, or opens it again as it was: the N key.
    pub fn toggle(&mut self) {
        let next = match self.stage {
            SidebarStage::Closed => self.reopen,
            SidebarStage::Tabs | SidebarStage::Open => SidebarStage::Closed,
        };
        self.set_stage(next);
    }

    /// The tab chosen, by id; `None` until one is: the first tab shows.
    pub const fn tab(&self) -> Option<&'static str> {
        self.tab
    }

    /// Shows the tab `id`, opening the panel.
    pub fn show_tab(&mut self, id: &'static str) {
        self.tab = Some(id);
        self.set_stage(SidebarStage::Open);
    }

    /// The content's width as last resized; `None` until then.
    pub const fn width(&self) -> Option<f32> {
        self.width
    }

    /// Whether a drag of its handle or of its edge is in progress.
    pub const fn is_dragged(&self) -> bool {
        self.pull.is_some()
    }
}

/// What a sidebar covered this frame and what it showed.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SidebarResponse {
    /// The panel, tabs and content, as wide as it shows now; empty when closed.
    pub panel: Rect,
    /// The handle of a closed panel.
    pub handle: Option<Rect>,
    /// The edge that resizes an opened panel, half outside it.
    pub grip: Option<Rect>,
    /// The tab whose content showed.
    pub shown: Option<&'static str>,
}

impl SidebarResponse {
    /// Whether the sidebar covers `point`: what lies under it receives no pointer there.
    pub fn contains(&self, point: Vec2) -> bool {
        self.panel.contains(point)
            || [self.handle, self.grip]
                .into_iter()
                .flatten()
                .any(|part| part.contains(point))
    }
}

/// A sidebar, configured then shown with [`Sidebar::show`].
#[derive(Debug)]
pub struct Sidebar<'a> {
    id: WidgetId,
    tabs: &'a [SidebarTab<'a>],
    state: &'a mut SidebarState,
}

/// How wide each part shows, and where the content lies at its whole width.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Layout {
    /// The whole panel.
    panel: Rect,
    /// The column of tabs, its whole width.
    tabs: Rect,
    /// The content, its whole width.
    content: Rect,
    /// What shows of the content.
    shown: Rect,
}

impl<'a> Sidebar<'a> {
    /// A sidebar with `tabs`, its state in `state`.
    pub fn new(id: WidgetId, tabs: &'a [SidebarTab<'a>], state: &'a mut SidebarState) -> Self {
        Self { id, tabs, state }
    }

    /// The id of the tab `tab` of the sidebar `id`: where
    /// [`UiState::widget_rect`](crate::UiState::widget_rect) finds it.
    pub fn tab_id(id: WidgetId, tab: &str) -> WidgetId {
        id.with(TABS).with_text(tab)
    }

    /// Shows the sidebar against the right side of `area`, and calls `content` with the tab
    /// shown and the rectangle its content fills, inside the panel's padding and clipped to
    /// what shows of it.
    pub fn show(
        self,
        ui: &mut Ui<'_>,
        area: Rect,
        content: impl FnOnce(&mut Ui<'_>, &'static str, Rect),
    ) -> SidebarResponse {
        let style = ui.styles().sidebar;
        let Self { id, tabs, state } = self;
        let shown = tabs
            .iter()
            .find(|tab| Some(tab.id) == state.tab)
            .or_else(|| tabs.first())
            .map(|tab| tab.id);
        let widest = (area.width() * style.max_share).max(0.0);
        let width = content_width(state.width, &style, widest);
        let now = ui.input().time();
        // A drag in progress sets the width, not the animation: the panel follows the pointer.
        let pointer = ui.pointer().map(|pointer| pointer.x);
        let pulled = state.pull.as_mut().map(|pull| {
            let pulled = pull.follow(pointer, widest);
            pull.shares = shares(pulled, &style, width);
            pulled
        });
        if pulled.is_none() && animate(state, &style, now) {
            ui.request_redraw_at(now);
        }
        let layout = layout(area, &style, width, pulled, state);
        // The background takes the pointer from what lies under it, the parts on it react.
        if layout.panel.width() > 0.0 {
            ui.block(layout.panel);
            ui.scene()
                .push_rect(&RectPrimitive::new(layout.panel, style.background));
            let edge = Rect::from_min_max(
                layout.panel.min,
                Vec2::new(layout.panel.min.x + style.border_width, layout.panel.max.y),
            );
            ui.scene()
                .push_rect(&RectPrimitive::new(edge, style.border));
        }
        if let Some(tab) = shown.filter(|_| layout.shown.width() > 0.0) {
            let inside = layout.content.inset(style.padding);
            ui.clipped(layout.shown, |ui| content(ui, tab, inside));
        }
        let mut clicked = None;
        if layout.panel.width() > 0.0 {
            clicked = show_tabs(ui, id, tabs, shown, &style, layout);
        }
        if let Some(tab) = clicked {
            if Some(tab) == shown && state.stage == SidebarStage::Open {
                state.set_stage(SidebarStage::Tabs);
            } else {
                state.show_tab(tab);
            }
        }
        // The handle while closed, the edge while opened: a drag keeps its stage to its end.
        let closed = state.stage == SidebarStage::Closed;
        let part = if closed {
            Part::Handle(handle_rect(area, &style, layout.panel.min.x))
        } else {
            Part::Grip(grip_rect(&style, layout.panel))
        };
        let widths = Widths {
            shown: layout.panel.width(),
            content: width,
            widest,
        };
        pull(ui, id, state, &style, part, widths);
        let (handle, grip) = match part {
            Part::Handle(rect) => (Some(rect), None),
            Part::Grip(rect) => (None, Some(rect)),
        };
        SidebarResponse {
            panel: layout.panel,
            handle,
            grip,
            shown: shown.filter(|_| layout.shown.width() > 0.0),
        }
    }
}

/// The content's width: as resized, or the style's, within the panel's room.
fn content_width(chosen: Option<f32>, style: &SidebarStyle, widest: f32) -> f32 {
    let room = (widest - style.tab_width).max(0.0);
    chosen.unwrap_or(style.width).max(style.min_width).min(room)
}

/// How much of the tabs and of the content show in a panel `pulled` wide, its content `width`
/// wide when whole.
fn shares(pulled: f32, style: &SidebarStyle, width: f32) -> (f32, f32) {
    let content = (pulled - style.tab_width).max(0.0);
    (
        (pulled / style.tab_width.max(1.0)).min(1.0),
        content / width.max(1.0),
    )
}

/// Moves the tabs and the content towards their stage's shares; whether they still move.
fn animate(state: &mut SidebarState, style: &SidebarStyle, now: Duration) -> bool {
    let (tabs, content) = state.stage.shares();
    let opening = tabs > state.tabs.value() || content > state.content.value();
    let (duration, curve) = if opening { &style.open } else { &style.close };
    let moving = state.tabs.advance(tabs, now, *duration, curve);
    state.content.advance(content, now, *duration, curve) || moving
}

/// Where the panel's parts lie: as wide as `pulled` during a drag, or as the animation has
/// come; the tabs at the outer edge, the content inside them.
fn layout(
    area: Rect,
    style: &SidebarStyle,
    width: f32,
    pulled: Option<f32>,
    state: &SidebarState,
) -> Layout {
    let (tabs, content) = match pulled {
        Some(pulled) => (
            pulled.min(style.tab_width),
            (pulled - style.tab_width).max(0.0),
        ),
        None => (
            state.tabs.value() * style.tab_width,
            state.content.value() * width,
        ),
    };
    let right = area.max.x;
    let inner = right - tabs;
    let left = inner - content;
    let column = |min: f32, max: f32| {
        Rect::from_min_max(Vec2::new(min, area.min.y), Vec2::new(max, area.max.y))
    };
    Layout {
        panel: column(left, right),
        tabs: column(inner, inner + style.tab_width),
        content: column(left, left + content.max(width)),
        shown: column(left, inner),
    }
}

/// Draws the tabs down the column and answers their clicks; the tab clicked.
fn show_tabs(
    ui: &mut Ui<'_>,
    id: WidgetId,
    tabs: &[SidebarTab<'_>],
    shown: Option<&'static str>,
    style: &SidebarStyle,
    layout: Layout,
) -> Option<&'static str> {
    let font = ui.styles().text.label.clone();
    let mut clicked = None;
    let mut top = layout.tabs.min.y + style.padding;
    // Inset from the column's sides as from its top: the tabs stand clear of the content.
    let inset = (style.tab_width - style.tab_width.min(style.handle.x + style.tab_gap)).max(0.0);
    let (left, right) = (
        layout.tabs.min.x + inset * 0.5,
        layout.tabs.max.x - inset * 0.5,
    );
    ui.clipped(layout.panel, |ui| {
        for tab in tabs {
            let length = ui.text_width(tab.label, &font) + 2.0 * style.tab_padding;
            let bottom = (top + length).min(layout.tabs.max.y);
            if bottom <= top {
                break;
            }
            let rect = Rect::from_min_max(Vec2::new(left, top), Vec2::new(right, bottom));
            let response =
                ui.interact_with_cursor(Sidebar::tab_id(id, tab.id), rect, CursorShape::Pointer);
            let selected = Some(tab.id) == shown;
            // Normal, hovered, shown: the background and the label on it.
            let state = match (selected, response.hovered) {
                (true, _) => 2,
                (false, true) => 1,
                (false, false) => 0,
            };
            ui.scene().push_rect(
                &RectPrimitive::new(rect, style.tab_background[state])
                    .with_corner_radius(style.tab_radius),
            );
            let label = style.tab_label[state];
            let text = Rect::from_min_max(
                Vec2::new(rect.min.x, rect.min.y + style.tab_padding),
                Vec2::new(rect.max.x, rect.max.y - style.tab_padding),
            );
            ui.label_turned(tab.label, text, &font, label, Turn::Clockwise);
            if response.clicked {
                clicked = Some(tab.id);
            }
            top = bottom + style.tab_gap;
        }
    });
    clicked
}

/// The handle of a closed panel, against the panel's edge at `edge`, below the top.
fn handle_rect(area: Rect, style: &SidebarStyle, edge: f32) -> Rect {
    let top = area.min.y + style.padding;
    Rect::from_min_max(
        Vec2::new(edge - style.handle.x, top),
        Vec2::new(edge, (top + style.handle.y).min(area.max.y)),
    )
}

/// The strip along the panel's inner edge that a drag resizes it from.
fn grip_rect(style: &SidebarStyle, panel: Rect) -> Rect {
    let half = style.grip_width * 0.5;
    Rect::from_min_max(
        Vec2::new(panel.min.x - half, panel.min.y),
        Vec2::new(panel.min.x + half, panel.max.y),
    )
}

/// The part a drag pulls a sidebar by.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Part {
    /// The handle of a closed panel: a click opens it.
    Handle(Rect),
    /// The inner edge of an opened panel.
    Grip(Rect),
}

/// How wide a sidebar shows now, its content opened, and at most.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Widths {
    shown: f32,
    content: f32,
    widest: f32,
}

/// Draws and answers `part`: a click on the handle opens the panel; a drag pulls the panel as
/// wide as the pointer goes, and its release settles on a stage.
fn pull(
    ui: &mut Ui<'_>,
    id: WidgetId,
    state: &mut SidebarState,
    style: &SidebarStyle,
    part: Part,
    widths: Widths,
) {
    let response = match part {
        Part::Handle(rect) => {
            let response = ui.interact_with_cursor(id.with(HANDLE), rect, CursorShape::Pointer);
            let color = style.handle_color[usize::from(response.hovered || response.held)];
            ui.scene().push_rect(
                &RectPrimitive::new(rect, color).with_corner_radius(style.handle.x * 0.5),
            );
            let side = style.handle.x.min(rect.height());
            ui.icon(
                icon_bounds(rect, side),
                koebi_icons::interface::CHEVRON_LEFT,
                style.handle_icon,
            );
            response
        }
        Part::Grip(rect) => {
            let response =
                ui.interact_with_cursor(id.with(GRIP), rect, CursorShape::ResizeHorizontal);
            let color = if response.held {
                Some(style.grip_color[1])
            } else {
                response.hovered.then_some(style.grip_color[0])
            };
            if let Some(color) = color {
                let half = style.border_width.max(1.0);
                let line = Rect::from_min_max(
                    Vec2::new(rect.center().x - half, rect.min.y),
                    Vec2::new(rect.center().x + half, rect.max.y),
                );
                ui.scene().push_rect(&RectPrimitive::new(line, color));
            }
            response
        }
    };
    if response.pressed
        && let Some(press) = ui.pointer()
    {
        state.pull = Some(Pull {
            from: widths.shown,
            press: press.x,
            pulled: widths.shown,
            shares: (state.tabs.value(), state.content.value()),
        });
    }
    let Some(mut pull) = state.pull else {
        return;
    };
    // The pointer's moves draw the frames that follow it.
    if response.held && !response.released {
        return;
    }
    state.pull = None;
    if !response.released {
        // The press went elsewhere: nothing to settle.
        return;
    }
    let dragged = response.drag_delta.x.abs() * ui.scale() > ui.styles().input.drag_threshold;
    if dragged {
        let pulled = pull.follow(ui.pointer().map(|pointer| pointer.x), widths.widest);
        settle(state, style, pulled, widths.content);
    } else if matches!(part, Part::Handle(_)) {
        state.toggle();
    }
}

/// Settles a drag released with the panel `pulled` wide, its content `width` wide when whole:
/// closed under half the tabs, the tabs alone under the narrowest content, else open that wide.
/// The animation goes on from there.
fn settle(state: &mut SidebarState, style: &SidebarStyle, pulled: f32, width: f32) {
    let content = pulled - style.tab_width;
    let (stage, width) = if pulled < style.tab_width * 0.5 {
        (SidebarStage::Closed, width)
    } else if content < style.min_width {
        (SidebarStage::Tabs, width)
    } else {
        state.width = Some(content);
        (SidebarStage::Open, content)
    };
    let (tabs, content) = shares(pulled, style, width);
    state.tabs.set(tabs);
    state.content.set(content);
    state.set_stage(stage);
}
