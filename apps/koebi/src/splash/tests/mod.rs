//! The splash screen's tests: its rows run by the pointer and the arrows, what closes it, the
//! page a new document gets, its labels in every language, steady frames and golden images;
//! its recent documents in [`recent`].

mod recent;

use std::time::Instant;

use koebi_core::input::{Key, Modifiers, MouseButton};
use koebi_design::DesignSystem;
use koebi_doc::UnitSystem;
use koebi_input::{Context, InputEvent, InputSettings, Keymap};
use koebi_render::Scene;
use koebi_text::Fonts;
use koebi_tokens::semantic;
use koebi_ui::{Input, StyleCache, UiState};

use super::*;
use crate::actions;
use crate::editors::lengths::Lengths;

/// The splash screen in a window of its own, its input routed through the keymap.
struct Harness {
    design: DesignSystem,
    styles: StyleCache,
    state: UiState,
    input: Input,
    keymap: Keymap,
    chain: Vec<Context>,
    splash: Splash,
    scene: Scene,
    window: Rect,
    pointer: Vec2,
    time: u64,
}

impl Harness {
    /// The splash screen in a window `size` big, its first frame drawn.
    fn new(size: Vec2) -> Self {
        Self::with(size, Vec::new())
    }

    /// The splash screen showing the `recent` documents in a window `size` big, its first frame
    /// drawn.
    fn with(size: Vec2, recent: Vec<RecentFile>) -> Self {
        let design = DesignSystem::new(&koebi_tokens::KOEBI).unwrap();
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut harness = Self {
            styles: StyleCache::new(&design),
            design,
            state,
            input: Input::new(),
            keymap: Keymap::new(&actions::GROUPS).unwrap(),
            chain: Vec::new(),
            // Their previews painted, no file opened.
            splash: Splash::with_previews(recent, RecentPreviews::new(previews::painted)),
            scene: Scene::new(),
            window: Rect::from_origin_size(Vec2::ZERO, size),
            pointer: Vec2::ZERO,
            time: 0,
        };
        harness.frame();
        harness
    }

    /// A large window: the splash screen at its own size.
    fn large() -> Self {
        Self::new(Vec2::new(960.0, 680.0))
    }

    /// Draws a frame; returns what the splash screen asked for.
    fn frame(&mut self) -> Option<SplashChoice> {
        self.scene.clear();
        self.time += 16;
        self.input
            .set_time(core::time::Duration::from_millis(self.time));
        let style = SplashStyle::resolve(&self.design);
        let styles = self.styles.update(&self.design, self.state.scale_factor());
        self.state.set_window(self.window);
        let mut ui = Ui::new(&mut self.scene, styles, &self.input, &mut self.state);
        let chosen = self.splash.show(&mut ui, self.window, &style);
        drop(ui);
        self.input.end_frame();
        chosen
    }

    /// Feeds `event` to the keymap, through the contexts at the pointer.
    fn send(&mut self, event: InputEvent) {
        self.state.chain_at(Some(self.pointer), &mut self.chain);
        let triggers = self.keymap.handle(
            event,
            &self.chain,
            &InputSettings::default(),
            Instant::now(),
        );
        for triggered in triggers.iter() {
            self.input
                .trigger_by(triggered.action, actions::amount(triggered.gesture.kind));
        }
    }

    /// Presses and releases `key`, then draws a frame; returns what it asked for.
    fn press(&mut self, key: Key) -> Option<SplashChoice> {
        for down in [true, false] {
            self.input.key(key, down);
            let event = InputEvent::Key {
                key,
                down,
                repeat: false,
                modifiers: Modifiers::NONE,
            };
            self.send(event);
        }
        self.frame()
    }

    /// Moves the pointer to `at`, then draws a frame.
    fn move_to(&mut self, at: Vec2) -> Option<SplashChoice> {
        self.pointer = at;
        self.input.pointer_moved(at);
        self.send(InputEvent::PointerMove {
            position: at,
            modifiers: Modifiers::NONE,
        });
        self.frame()
    }

    /// Presses or releases the left button where the pointer is, then draws a frame.
    fn button(&mut self, down: bool) -> Option<SplashChoice> {
        let position = self.pointer;
        self.input.mouse_button(MouseButton::Left, down);
        if let Some(pointer) = actions::pointer_button(MouseButton::Left) {
            self.input.button(pointer, down, position);
        }
        self.send(InputEvent::Button {
            button: MouseButton::Left,
            down,
            clicks: 1,
            position,
            modifiers: Modifiers::NONE,
        });
        self.frame()
    }

    /// Clicks at `at`; returns what the press or the release asked for.
    fn click(&mut self, at: Vec2) -> Option<SplashChoice> {
        self.move_to(at);
        let pressed = self.button(true);
        let released = self.button(false);
        pressed.or(released)
    }

    /// The panel, as the last frame laid it out.
    fn panel(&self) -> Rect {
        self.splash.panel
    }
}

#[test]
fn the_arrows_move_through_the_rows_and_enter_runs_the_one_highlighted() {
    let mut harness = Harness::large();
    assert_eq!(harness.splash.highlighted(), None);
    harness.press(Key::Down);
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Preset(Preset::General))
    );
    harness.press(Key::Down);
    harness.press(Key::Down);
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Preset(Preset::Data))
    );
    assert_eq!(
        harness.press(Key::Enter),
        Some(SplashChoice::New(Preset::Data, NEW_PAGE))
    );
    // From none, Up starts at the end; at an end, the arrows stop.
    let mut harness = Harness::large();
    harness.press(Key::Up);
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Link(Link::Documentation))
    );
    harness.press(Key::Down);
    assert_eq!(
        harness.press(Key::Enter),
        Some(SplashChoice::Open(Link::Documentation))
    );
    harness.press(Key::Up);
    assert_eq!(
        harness.press(Key::Enter),
        Some(SplashChoice::Open(Link::Repository))
    );
}

#[test]
fn enter_without_a_highlighted_row_does_nothing() {
    let mut harness = Harness::large();
    assert_eq!(harness.press(Key::Enter), None);
}

#[test]
fn a_click_on_a_row_runs_it_and_the_pointer_highlights_it() {
    let mut harness = Harness::large();
    let layout = harness.splash.laid(Row::Preset(Preset::Layout));
    harness.move_to(layout.center());
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Preset(Preset::Layout))
    );
    assert_eq!(
        harness.click(layout.center()),
        Some(SplashChoice::New(Preset::Layout, NEW_PAGE))
    );
    let repository = harness.splash.laid(Row::Link(Link::Repository));
    assert_eq!(
        harness.click(repository.center()),
        Some(SplashChoice::Open(Link::Repository))
    );
}

#[test]
fn a_still_pointer_leaves_the_highlight_to_the_arrows() {
    let mut harness = Harness::large();
    let general = harness.splash.laid(Row::Preset(Preset::General));
    harness.move_to(general.center());
    harness.press(Key::Down);
    harness.press(Key::Down);
    // The pointer rests on General: the arrows went on from it.
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Preset(Preset::Data))
    );
}

#[test]
fn escape_or_a_press_outside_closes_it_and_a_press_inside_does_not() {
    let mut harness = Harness::large();
    assert_eq!(harness.press(Key::Escape), Some(SplashChoice::Close));
    let mut harness = Harness::large();
    let panel = harness.panel();
    assert!(panel.width() > 0.0 && panel.height() > 0.0);
    // On the panel, off its rows and controls: nothing.
    let inside = Vec2::new(panel.max.x - 4.0, panel.max.y - 4.0);
    assert_eq!(harness.click(inside), None);
    assert_eq!(
        harness.click(Vec2::new(panel.min.x - 20.0, panel.min.y)),
        Some(SplashChoice::Close)
    );
}

#[test]
fn a_new_document_gets_the_page_size_chosen() {
    let mut harness = Harness::large();
    harness.click(harness.splash.sizes_at.center());
    assert!(harness.splash.sizes.is_open());
    // The menu's keys are its own: the second size is A4 portrait.
    harness.press(Key::Down);
    harness.press(Key::Down);
    assert_eq!(harness.press(Key::Enter), None);
    assert!(!harness.splash.sizes.is_open());
    assert_eq!(harness.splash.page(), PAGE_SIZES[1].1);
    assert_eq!(harness.splash.highlighted(), None);
    // The frame that closed the menu still held its keys: the next one gives them back.
    harness.frame();
    harness.press(Key::Down);
    assert_eq!(
        harness.press(Key::Enter),
        Some(SplashChoice::New(Preset::General, PAGE_SIZES[1].1))
    );
}

#[test]
fn custom_size_starts_from_the_size_chosen_until_then() {
    let mut harness = Harness::large();
    // A4 portrait, the second size.
    harness.click(harness.splash.sizes_at.center());
    harness.press(Key::Down);
    harness.press(Key::Down);
    harness.press(Key::Enter);
    harness.frame();
    // Custom Size, the last choice.
    harness.click(harness.splash.sizes_at.center());
    harness.press(Key::Up);
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(harness.splash.size, CUSTOM);
    assert_eq!(harness.splash.page(), PAGE_SIZES[1].1);
}

#[test]
fn a_width_typed_makes_the_size_custom_and_keeps_the_height_exactly() {
    let mut harness = Harness::large();
    let style = SplashStyle::resolve(&harness.design);
    let field = harness
        .styles
        .update(&harness.design, harness.state.scale_factor())
        .number_field
        .height;
    let menu = harness.splash.sizes_at;
    let width = Vec2::new(menu.center().x, menu.max.y + style.field_gap + field * 0.5);
    harness.click(width);
    harness.input.typed("150");
    harness.frame();
    harness.press(Key::Enter);
    harness.frame();
    assert_eq!(harness.splash.size, CUSTOM);
    let lengths = Lengths::system(UnitSystem::default());
    assert_eq!(
        harness.splash.page(),
        Vector::new(lengths.stored(150.0), NEW_PAGE.y)
    );
}

#[test]
fn it_shows_at_launch_when_on_and_no_document_is_given() {
    let document = Path::new("plan.koebi");
    assert!(shows_at_launch(None, true));
    assert!(!shows_at_launch(None, false));
    assert!(!shows_at_launch(Some(document), true));
    assert!(!shows_at_launch(Some(document), false));
}

#[test]
fn the_rows_are_the_presets_the_modules_then_the_links() {
    let splash = Splash::default();
    let mut rows = (0..splash.rows()).map(|index| splash.row_at(index));
    for preset in Preset::ALL {
        assert_eq!(rows.next(), Some(Some(Row::Preset(preset))));
    }
    for at in 0..crate::modules::ALL.len() {
        assert_eq!(rows.next(), Some(Some(Row::Module(at))));
    }
    for link in Link::ALL {
        assert_eq!(rows.next(), Some(Some(Row::Link(link))));
    }
    assert_eq!(rows.next(), None);
    assert_eq!(splash.row_at(splash.rows()), None);
    // Each row is found again at its place.
    for index in 0..splash.rows() {
        let row = splash.row_at(index).unwrap();
        assert_eq!(splash.index_of(row), Some(index));
    }
    assert_eq!(
        splash.index_of(Row::Module(crate::modules::ALL.len())),
        None
    );
}

#[test]
fn a_module_s_row_starts_a_document_in_it_and_closes_the_splash() {
    let mut harness = Harness::large();
    for _ in 0..=Preset::ALL.len() {
        harness.press(Key::Down);
    }
    assert_eq!(harness.splash.highlighted(), Some(Row::Module(0)));
    let chosen = harness.press(Key::Enter);
    assert_eq!(chosen, Some(SplashChoice::Module(0)));
    assert!(chosen.is_some_and(SplashChoice::closes));
    assert_eq!(SplashChoice::Module(0).recent(), None);
    let mut harness = Harness::large();
    let second = harness.splash.laid(Row::Module(1));
    assert_eq!(
        harness.click(second.center()),
        Some(SplashChoice::Module(1))
    );
    // Below New File's page size, in its column.
    let general = harness.splash.laid(Row::Preset(Preset::General));
    let first = harness.splash.laid(Row::Module(0));
    assert_eq!((first.min.x, first.max.x), (general.min.x, general.max.x));
    assert!(first.min.y > general.max.y && second.min.y >= first.max.y);
}

#[test]
fn the_page_is_the_size_chosen_or_the_custom_one() {
    let mut splash = Splash::default();
    assert_eq!(splash.page(), NEW_PAGE);
    splash.size = CUSTOM;
    splash.custom = Vector::new(120.0, 80.0);
    assert_eq!(splash.page(), Vector::new(120.0, 80.0));
    splash.size = 2;
    assert_eq!(splash.page(), PAGE_SIZES[2].1);
}

#[test]
fn the_arrows_scroll_their_row_into_view_in_a_small_window() {
    let mut harness = Harness::new(Vec2::new(320.0, 240.0));
    let panel = harness.panel();
    assert!(panel.height() <= 240.0);
    harness.press(Key::Up);
    // A frame scrolls, the next lays the rows out there.
    harness.frame();
    let documentation = harness.splash.laid(Row::Link(Link::Documentation));
    assert!(
        documentation.max.y <= panel.max.y + 0.5 && documentation.min.y >= panel.min.y,
        "{documentation:?} in {panel:?}"
    );
    // Up to the first row.
    for _ in 1..harness.splash.rows() {
        harness.press(Key::Up);
    }
    harness.frame();
    let general = harness.splash.laid(Row::Preset(Preset::General));
    assert!(general.min.y >= panel.min.y, "{general:?} in {panel:?}");
}

#[test]
fn a_pointer_jumping_from_row_to_row_lights_one_at_a_time() {
    let mut harness = Harness::large();
    let general = harness.splash.laid(Row::Preset(Preset::General));
    let data = harness.splash.laid(Row::Preset(Preset::Data));
    let hover = SplashStyle::resolve(&harness.design)
        .row_hover
        .premultiplied();
    let lit = |harness: &Harness| {
        harness
            .scene
            .rect_fills()
            .filter(|fill| fill.iter().zip(hover).all(|(a, b)| (a - b).abs() < 1e-6))
            .count()
    };
    harness.move_to(general.center());
    harness.frame();
    let one = lit(&harness);
    assert!(one > 0);
    // In a single move, below the row lit: the frame of the move lights only Data.
    harness.move_to(data.center());
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Preset(Preset::Data))
    );
    assert_eq!(lit(&harness), one);
}

#[test]
fn rows_scrolled_under_a_still_pointer_leave_the_highlight_to_the_arrows() {
    let mut harness = Harness::new(Vec2::new(320.0, 240.0));
    let general = harness.splash.laid(Row::Preset(Preset::General));
    harness.move_to(general.center());
    // Down to the last row.
    for _ in 1..harness.splash.rows() {
        harness.press(Key::Down);
    }
    // The content scrolled to Documentation: other rows passed under the pointer.
    harness.frame();
    harness.frame();
    assert_ne!(harness.splash.laid(Row::Preset(Preset::General)), general);
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Link(Link::Documentation))
    );
}

#[test]
fn no_label_is_cut_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let mut harness = Harness::large();
            harness.frame();
            let cut: Vec<String> = harness
                .state
                .truncated_labels()
                .map(str::to_owned)
                .collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn a_steady_frame_allocates_nothing() {
    let mut harness = Harness::large();
    let general = harness.splash.laid(Row::Preset(Preset::General));
    for step in 0..3 {
        match step {
            1 => {
                harness.move_to(general.center());
            }
            2 => {
                harness.press(Key::Down);
            }
            _ => {}
        }
        for _ in 0..10 {
            harness.frame();
        }
        let (count, _) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "allocations in a steady frame, step {step}");
    }
}

/// The window's background, behind the panel.
fn background(harness: &Harness) -> Color {
    harness.design.get(semantic::BACKGROUND_BASE_DEFAULT)
}

#[test]
fn golden_splash() {
    let mut harness = Harness::new(Vec2::new(320.0, 240.0));
    harness.press(Key::Down);
    harness.frame();
    crate::editors::golden::assert_scene_golden(&harness.scene, background(&harness), "splash");
}

#[test]
fn golden_splash_modules() {
    let mut harness = Harness::new(Vec2::new(320.0, 240.0));
    // Down to the second module: the content scrolls to it.
    for _ in 0..Preset::ALL.len() + 2 {
        harness.press(Key::Down);
    }
    harness.frame();
    assert_eq!(harness.splash.highlighted(), Some(Row::Module(1)));
    crate::editors::golden::assert_scene_golden(
        &harness.scene,
        background(&harness),
        "splash_modules",
    );
}

#[test]
fn golden_splash_end() {
    let mut harness = Harness::new(Vec2::new(320.0, 240.0));
    harness.press(Key::Up);
    harness.frame();
    crate::editors::golden::assert_scene_golden(&harness.scene, background(&harness), "splash_end");
}
