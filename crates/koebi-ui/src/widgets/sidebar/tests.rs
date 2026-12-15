//! Tests of sidebars: stages and their animation, the handle, the tabs, drags of the handle and
//! of the edge and where they settle, the widest panel, the pointer taken from what lies under.

use koebi_render::Scene;
use koebi_text::Fonts;

use super::*;
use crate::{Input, Styles, UiState};

const ID: WidgetId = WidgetId::new("sidebar");

const TABS: [SidebarTab<'static>; 2] = [
    SidebarTab {
        id: "item",
        label: "Item",
    },
    SidebarTab {
        id: "marks",
        label: "Marks",
    },
];

fn area() -> Rect {
    Rect::from_origin_size(Vec2::ZERO, Vec2::new(800.0, 400.0))
}

/// A sidebar, its UI state and input, one frame at a time.
struct Harness {
    state: UiState,
    sidebar: SidebarState,
    input: Input,
    styles: Styles,
    now: Duration,
    area: Rect,
}

/// What a frame of the sidebar answered, and the content it asked for.
struct Frame {
    response: SidebarResponse,
    content: Option<(&'static str, Rect)>,
}

impl Harness {
    fn new() -> Self {
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        Self {
            state,
            sidebar: SidebarState::default(),
            input: Input::new(),
            styles: crate::test_styles(),
            now: Duration::from_secs(1),
            area: area(),
        }
    }

    fn style(&self) -> SidebarStyle {
        self.styles.sidebar
    }

    /// One frame of the sidebar with `tabs`.
    fn frame_with(&mut self, tabs: &[SidebarTab<'_>]) -> Frame {
        self.input.set_time(self.now);
        let mut scene = Scene::new();
        let mut content = None;
        let response = {
            let mut ui = Ui::new(&mut scene, &self.styles, &self.input, &mut self.state);
            Sidebar::new(ID, tabs, &mut self.sidebar).show(&mut ui, self.area, |_, tab, rect| {
                content = Some((tab, rect));
            })
        };
        self.input.end_frame();
        Frame { response, content }
    }

    fn frame(&mut self) -> Frame {
        self.frame_with(&TABS)
    }

    /// Frames until the animation ends: the last one.
    fn rest(&mut self) -> Frame {
        self.frame();
        self.now += Duration::from_secs(1);
        self.frame()
    }

    /// How wide the panel shows once at rest.
    fn rest_width(&mut self) -> f32 {
        self.rest().response.panel.width()
    }

    /// A click at `at`, over three frames: hover, press, release.
    fn click(&mut self, at: Vec2) {
        self.input.pointer_moved(at);
        self.frame();
        self.input.primary_button(true, at);
        self.frame();
        self.input.primary_button(false, at);
        self.frame();
    }

    /// A drag from `from` to `to`: the frame with the pointer there, still held.
    fn drag(&mut self, from: Vec2, to: Vec2) -> Frame {
        self.input.pointer_moved(from);
        self.frame();
        self.input.primary_button(true, from);
        self.frame();
        self.input.pointer_moved(to);
        self.frame()
    }

    /// Releases a drag at `at`.
    fn release(&mut self, at: Vec2) -> Frame {
        self.input.primary_button(false, at);
        self.frame()
    }

    /// The middle of the tab `index`, as the column lays them out at rest.
    fn tab_center(&mut self, index: usize) -> Vec2 {
        let style = self.style();
        let font = self.styles.text.label.clone();
        let mut scene = Scene::new();
        let mut ui = Ui::new(&mut scene, &self.styles, &self.input, &mut self.state);
        let x = self.area.max.x - style.tab_width * 0.5;
        let mut top = self.area.min.y + style.padding;
        let mut center = Vec2::ZERO;
        for tab in TABS.iter().take(index + 1) {
            let length = ui.text_width(tab.label, &font) + 2.0 * style.tab_padding;
            center = Vec2::new(x, top + length * 0.5);
            top += length + style.tab_gap;
        }
        center
    }
}

#[test]
fn a_new_sidebar_is_closed_its_handle_against_the_side() {
    let mut harness = Harness::new();
    let style = harness.style();
    let frame = harness.frame();
    assert_eq!(harness.sidebar.stage(), SidebarStage::Closed);
    assert_eq!(frame.response.panel.width(), 0.0);
    assert_eq!(frame.response.grip, None);
    assert_eq!(frame.response.shown, None);
    assert_eq!(frame.content, None);
    let handle = frame
        .response
        .handle
        .expect("a closed sidebar shows its handle");
    assert_eq!(handle.max.x, 800.0);
    assert_eq!(handle.size(), style.handle);
    assert_eq!(handle.min.y, style.padding);
    assert!(frame.response.contains(handle.center()));
}

#[test]
fn n_opens_the_panel_as_it_was_and_closes_it_animated() {
    let mut harness = Harness::new();
    let style = harness.style();
    let open = style.tab_width + style.width;
    harness.sidebar.toggle();
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    // The animation starts from where the panel is, then ends open.
    assert_eq!(harness.frame().response.panel.width(), 0.0);
    harness.now += style.open.0 / 2;
    let half = harness.frame().response.panel.width();
    assert!(0.0 < half && half < open, "{half} is on its way to {open}");
    harness.now += style.open.0;
    let frame = harness.frame();
    assert_eq!(frame.response.panel.width(), open);
    assert_eq!(frame.response.shown, Some("item"));
    // The content fills the panel inside the tabs and the padding.
    let (tab, rect) = frame.content.expect("an open sidebar shows its content");
    assert_eq!(tab, "item");
    assert_eq!(rect.min.x, 800.0 - open + style.padding);
    assert_eq!(rect.max.x, 800.0 - style.tab_width - style.padding);
    assert_eq!(rect.min.y, style.padding);
    // Folded to its tabs, closed, then opened again as it was: its tabs alone.
    harness.sidebar.set_stage(SidebarStage::Tabs);
    assert_eq!(harness.rest_width(), style.tab_width);
    harness.sidebar.toggle();
    assert_eq!(harness.rest_width(), 0.0);
    harness.sidebar.toggle();
    assert_eq!(harness.sidebar.stage(), SidebarStage::Tabs);
    let frame = harness.rest();
    assert_eq!(frame.response.panel.width(), style.tab_width);
    assert_eq!(frame.response.shown, None);
    assert_eq!(frame.content, None);
}

#[test]
fn a_click_on_the_handle_opens_the_panel() {
    let mut harness = Harness::new();
    let handle = harness.frame().response.handle.expect("closed");
    harness.click(handle.center());
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    let frame = harness.rest();
    assert_eq!(frame.response.handle, None);
    assert!(frame.response.grip.is_some());
}

#[test]
fn a_click_on_a_tab_shows_it_and_on_the_tab_shown_folds_the_panel() {
    let mut harness = Harness::new();
    harness.sidebar.set_stage(SidebarStage::Open);
    harness.rest();
    // Its id finds it where the column laid it out (before a frame of its own measures it).
    let laid = harness.state.widget_rect(Sidebar::tab_id(ID, "marks"));
    let marks = harness.tab_center(1);
    assert!(laid.is_some_and(|rect| rect.contains(marks)), "{laid:?}");
    harness.click(marks);
    assert_eq!(harness.sidebar.tab(), Some("marks"));
    assert_eq!(harness.rest().content.map(|(tab, _)| tab), Some("marks"));
    harness.click(marks);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Tabs);
    assert_eq!(harness.rest().content, None);
    // From the tabs alone, a tab opens the panel on it.
    let item = harness.tab_center(0);
    harness.click(item);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    assert_eq!(harness.rest().content.map(|(tab, _)| tab), Some("item"));
}

#[test]
fn the_tab_shown_is_kept_by_its_id_while_tabs_come_and_go() {
    let mut harness = Harness::new();
    harness.sidebar.show_tab("marks");
    harness.rest();
    // Without its tab, the first one shows; the choice stays for when it comes back.
    let frame = harness.frame_with(&TABS[..1]);
    assert_eq!(frame.response.shown, Some("item"));
    assert_eq!(harness.sidebar.tab(), Some("marks"));
    assert_eq!(harness.frame().response.shown, Some("marks"));
}

#[test]
fn a_drag_of_the_handle_pulls_the_panel_with_the_pointer_and_settles_open() {
    let mut harness = Harness::new();
    let style = harness.style();
    let handle = harness.frame().response.handle.expect("closed");
    let from = handle.center();
    let to = from - Vec2::new(250.0, 0.0);
    let frame = harness.drag(from, to);
    assert!(harness.sidebar.is_dragged());
    // The panel follows the pointer the same frame, before its release.
    assert_eq!(frame.response.panel.width(), 250.0);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Closed);
    let frame = harness.release(to);
    assert!(!harness.sidebar.is_dragged());
    assert_eq!(frame.response.panel.width(), 250.0);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    assert_eq!(harness.sidebar.width(), Some(250.0 - style.tab_width));
    assert_eq!(harness.rest_width(), 250.0);
}

#[test]
fn released_narrow_the_panel_folds_to_its_tabs_or_closes() {
    let mut harness = Harness::new();
    let style = harness.style();
    harness.sidebar.set_stage(SidebarStage::Open);
    let open = harness.rest_width();
    let edge = Vec2::new(800.0 - open, 200.0);
    // Narrower than the narrowest content: the tabs alone, the width as it was.
    let narrow = Vec2::new(800.0 - style.tab_width - style.min_width + 10.0, 200.0);
    harness.drag(edge, narrow);
    harness.release(narrow);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Tabs);
    assert_eq!(harness.sidebar.width(), None);
    assert_eq!(harness.rest_width(), style.tab_width);
    // Narrower than half the tabs: closed.
    let edge = Vec2::new(800.0 - style.tab_width, 200.0);
    let gone = Vec2::new(800.0 - style.tab_width * 0.25, 200.0);
    harness.drag(edge, gone);
    harness.release(gone);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Closed);
    assert_eq!(harness.rest_width(), 0.0);
    // Opened again as it was before the drags: its tabs alone.
    harness.sidebar.toggle();
    assert_eq!(harness.sidebar.stage(), SidebarStage::Tabs);
}

#[test]
fn a_drag_of_the_edge_resizes_the_open_panel() {
    let mut harness = Harness::new();
    let style = harness.style();
    harness.sidebar.set_stage(SidebarStage::Open);
    let open = harness.rest_width();
    let edge = Vec2::new(800.0 - open, 200.0);
    let wider = edge - Vec2::new(60.0, 0.0);
    assert_eq!(
        harness.drag(edge, wider).response.panel.width(),
        open + 60.0
    );
    harness.release(wider);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    assert_eq!(harness.sidebar.width(), Some(style.width + 60.0));
    // A click on the edge changes nothing.
    harness.click(wider);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    assert_eq!(harness.rest_width(), open + 60.0);
}

#[test]
fn a_stage_set_during_a_drag_goes_on_from_where_the_drag_left_the_panel() {
    let mut harness = Harness::new();
    let style = harness.style();
    let handle = harness.frame().response.handle.expect("closed");
    let to = handle.center() - Vec2::new(250.0, 0.0);
    harness.drag(handle.center(), to);
    // N during the drag: the drag ends, and the panel moves on from where it was pulled.
    harness.sidebar.toggle();
    assert!(!harness.sidebar.is_dragged());
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    assert_eq!(harness.frame().response.panel.width(), 250.0);
    harness.release(to);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Open);
    assert_eq!(harness.sidebar.width(), None);
    assert_eq!(harness.rest_width(), style.tab_width + style.width);
}

#[test]
fn a_drag_released_in_a_narrower_editor_goes_on_from_where_it_left_the_panel() {
    let mut harness = Harness::new();
    let style = harness.style();
    harness.sidebar.set_stage(SidebarStage::Open);
    let open = harness.rest_width();
    // Resized wide, then the editor narrower than that.
    let edge = Vec2::new(800.0 - open, 200.0);
    let wide = Vec2::new(260.0, 200.0);
    harness.drag(edge, wide);
    harness.release(wide);
    assert_eq!(harness.sidebar.width(), Some(540.0 - style.tab_width));
    harness.area = Rect::from_origin_size(Vec2::ZERO, Vec2::new(500.0, 400.0));
    let open = harness.rest_width();
    assert_eq!(open, 500.0 * style.max_share);
    // Folded back to its tabs: it goes on from where it was released.
    let edge = Vec2::new(500.0 - open, 200.0);
    let narrow = Vec2::new(400.0, 200.0);
    harness.drag(edge, narrow);
    harness.release(narrow);
    assert_eq!(harness.sidebar.stage(), SidebarStage::Tabs);
    assert_eq!(harness.frame().response.panel.width(), 100.0);
    assert_eq!(harness.rest_width(), style.tab_width);
}

#[test]
fn the_panel_is_never_wider_than_its_share_of_the_editor() {
    let mut harness = Harness::new();
    let style = harness.style();
    let widest = 800.0 * style.max_share;
    let handle = harness.frame().response.handle.expect("closed");
    let far = Vec2::new(0.0, handle.center().y);
    assert_eq!(
        harness.drag(handle.center(), far).response.panel.width(),
        widest
    );
    harness.release(far);
    assert_eq!(harness.rest_width(), widest);
    // A narrower editor narrows the panel, its width kept for a wider one.
    harness.area = Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 400.0));
    assert_eq!(harness.rest_width(), 300.0 * style.max_share);
    harness.area = area();
    assert_eq!(harness.rest_width(), widest);
}

#[test]
fn the_panel_takes_the_pointer_from_what_lies_under_it() {
    let mut harness = Harness::new();
    harness.sidebar.set_stage(SidebarStage::Open);
    harness.rest();
    let under = WidgetId::new("canvas");
    let point = Vec2::new(700.0, 300.0);
    harness.input.pointer_moved(point);
    let mut hovered = true;
    for _ in 0..2 {
        harness.input.set_time(harness.now);
        let mut scene = Scene::new();
        let mut ui = Ui::new(
            &mut scene,
            &harness.styles,
            &harness.input,
            &mut harness.state,
        );
        hovered = ui.interact(under, area()).hovered;
        let response =
            Sidebar::new(ID, &TABS, &mut harness.sidebar).show(&mut ui, area(), |_, _, _| {});
        assert!(response.contains(point));
        drop(ui);
        harness.input.end_frame();
    }
    assert!(!hovered, "the canvas under the panel is not hovered");
}
