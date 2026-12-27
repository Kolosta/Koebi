//! The windows' tests: what closes with a window, presets, steady frames of a main window.

use super::*;
use crate::editors::presets::Preset;

const MAIN: Role = Role::Main;

fn of(owner: u32) -> Role {
    Role::Floating {
        owner: Some(WindowId(owner)),
    }
}

/// Windows 1 and 4 are main windows; 2 and 5 belong to 1, 6 to 4, 3 is the settings.
fn roles() -> Vec<(WindowId, Role)> {
    [
        (1, MAIN),
        (2, of(1)),
        (3, Role::Floating { owner: None }),
        (4, MAIN),
        (5, of(1)),
        (6, of(4)),
    ]
    .into_iter()
    .map(|(id, role)| (WindowId(id), role))
    .collect()
}

/// Asserts that a main window's frame as [`AppWindow::draw`] builds it, without its native
/// window, allocates nothing once laid out (CLAUDE.md, *Hot paths*), still or with the
/// pointer over each part: the bar with the application's menus, every area of `workspace`
/// with `editors`, the status bar, its module's badge and the badge's tooltip.
fn assert_steady(mut workspace: Workspace, mut editors: Editors) {
    use koebi_design::DesignSystem;
    use koebi_input::Keymap;
    use koebi_platform::{ChromeInsets, MaximizeButtonState, WindowState};
    use koebi_text::Fonts;
    use koebi_ui::StyleCache;

    use crate::chrome::ShortcutLabels;
    use crate::editors::Content;

    let mut design = DesignSystem::new(&koebi_tokens::KOEBI).unwrap();
    let mut styles = StyleCache::new(&design);
    let keymap = Keymap::new(&actions::GROUPS).unwrap();
    let labels = ShortcutLabels::read(&keymap);
    let mut view = WorkspaceView::new();
    let mut content = Content::new();
    // A document of a module: the status bar shows its badge.
    let module = crate::modules::ALL[0];
    content
        .document
        .renew(module.new_document(), module.info().id);
    let mut badge = ModuleBadge::default();
    let mut views = CanvasViews::default();
    let mut chrome = AppChrome::default();
    let mut status = StatusShortcuts::default();
    let mut state = UiState::new();
    state.set_fonts(Fonts::with_embedded());
    let mut scene = Scene::new();
    let mut input = Input::new();
    let area = Rect::from_origin_size(Vec2::ZERO, Vec2::new(1280.0, 800.0));
    // The middle of every area, between the bar and the status bar.
    let middles: Vec<Vec2> = {
        let styles = styles.update(&design, state.scale_factor());
        let (top, bottom) = (styles.app_bar.height(), styles.status_bar.height);
        let work = Rect::from_min_max(
            Vec2::new(area.min.x, area.min.y + top),
            Vec2::new(area.max.x, area.max.y - bottom),
        );
        workspace
            .layout()
            .areas()
            .map(|(_, rect)| work.min + rect.to_pixels(work.size()).center())
            .collect()
    };
    let mut time = 0;
    let mut frame = |input: &mut Input| {
        time += 16;
        input.set_time(Duration::from_millis(time));
        scene.clear();
        views.begin_frame();
        let styles = styles.update(&design, state.scale_factor());
        let entries = status.refresh(&state, input.pointer(), &keymap);
        state.set_window(area);
        let mut ui = Ui::new(&mut scene, styles, input, &mut state);
        content.messages.collect();
        ui.zone(area, actions::APP, |ui| {
            let window = WindowView {
                title: "Koebi",
                state: WindowState::Normal,
                has_menus: true,
                insets: ChromeInsets::default(),
                maximize: MaximizeButtonState::default(),
                recent: &[],
                history: (false, false),
            };
            let (rest, _) = chrome.show(ui, area, window, &labels);
            let mut host = Host {
                editors: &mut editors,
                content: &mut content,
                views: &mut views,
                design: &mut design,
                window: area,
                titles: EditorKind::titles(),
                operation: None,
            };
            view.set_window(area);
            let bar = ui.styles().status_bar.height.min(rest.height());
            let split = rest.max.y - bar;
            let work = Rect::from_min_max(rest.min, Vec2::new(rest.max.x, split));
            ui.workspace(&mut view, &mut workspace, work, &mut host);
            let bar = Rect::from_min_max(Vec2::new(rest.min.x, split), rest.max);
            let module = host.content.document.module();
            ui.status_bar(bar, entries, badge.of(module), VERSION);
            picking::elsewhere(ui, area, &mut host.content.picking);
        });
        ui.screen_pick_layer(area);
        drop(ui);
        input.end_frame();
        // Where the badge lies, and whether its tooltip shows.
        let badge = crate::status::BADGE;
        (
            state.widget_rect(badge),
            state.tooltip_shown() == Some(badge),
        )
    };
    let (badge_at, _) = frame(&mut input);
    let badge_at = badge_at
        .expect("a document of a module shows its badge")
        .center();
    // Still; then over the bar, the middle of every area, the status bar.
    let pointers = [None, Some(Vec2::new(200.0, 12.0))]
        .into_iter()
        .chain(middles.into_iter().map(Some))
        .chain([Some(Vec2::new(640.0, 790.0)), Some(badge_at)]);
    let mut failures = Vec::new();
    for pointer in pointers {
        if let Some(at) = pointer {
            input.pointer_moved(at);
        }
        // Over the badge, long enough for its tooltip to show.
        let frames = if pointer == Some(badge_at) { 80 } else { 10 };
        let mut has_tooltip = false;
        for _ in 0..frames {
            has_tooltip = frame(&mut input).1;
        }
        let (count, _) = koebi_testkit::allocations(|| frame(&mut input));
        if count > 0 {
            failures.push(format!("pointer at {pointer:?}: {count}"));
        }
        if pointer == Some(badge_at) {
            assert!(has_tooltip, "the badge tells more about the module");
        }
    }
    assert!(
        failures.is_empty(),
        "allocations in steady frames: {failures:#?}"
    );
    // A whole window was drawn: the bar, the editors' headers and content, the status bar.
    assert!(
        scene.rect_count() > 100 && scene.glyph_count() > 200,
        "{} rectangles, {} glyphs",
        scene.rect_count(),
        scene.glyph_count()
    );
}

/// The default workspace holds an editor of every kind.
#[test]
fn a_steady_frame_of_the_main_window_allocates_nothing() {
    let (workspace, editors) = crate::editors::default_workspace();
    assert_steady(workspace, editors);
}

#[test]
fn a_steady_frame_of_every_preset_allocates_nothing() {
    for preset in Preset::ALL {
        let (workspace, editors) = preset.layout().build();
        assert_steady(workspace, editors);
    }
}

#[test]
fn a_steady_frame_of_every_module_s_workspace_allocates_nothing() {
    for module in crate::modules::ALL {
        let (workspace, editors) = module.workspace().build();
        assert_steady(workspace, editors);
    }
}

#[test]
fn a_preset_replaces_the_workspace_and_leaves_the_settings() {
    let (workspace, editors) = crate::editors::default_workspace();
    let mut content = WindowContent::workspace(workspace, editors);
    content.start_from(Preset::Data.layout());
    let (expected, kinds) = Preset::Data.layout().build();
    let WindowContent::Workspace {
        workspace, editors, ..
    } = &content
    else {
        panic!("the window holds editors");
    };
    assert_eq!(*workspace, expected);
    for editor in workspace.editors() {
        assert_eq!(editors.kind(editor), kinds.kind(editor));
    }
    let mut settings = WindowContent::Settings(Box::new(SettingsView::new()));
    settings.start_from(Preset::General.layout());
    assert!(matches!(settings, WindowContent::Settings(_)));
}

#[test]
fn a_floating_window_closes_alone() {
    assert_eq!(closed_with(&roles(), 1), Some(vec![1]));
    // The settings belong to no main window.
    assert_eq!(closed_with(&roles(), 2), Some(vec![2]));
}

#[test]
fn a_main_window_closes_with_its_floating_windows_while_another_stays() {
    // The last one first: removing them in this order keeps the others' places.
    assert_eq!(closed_with(&roles(), 0), Some(vec![4, 1, 0]));
    assert_eq!(closed_with(&roles(), 3), Some(vec![5, 3]));
}

#[test]
fn the_last_main_window_closes_the_application() {
    let roles = [
        (WindowId(1), MAIN),
        (WindowId(2), of(1)),
        (WindowId(3), Role::Floating { owner: None }),
    ];
    assert_eq!(closed_with(&roles, 0), None);
    assert_eq!(closed_with(&roles, 1), Some(vec![1]));
    assert_eq!(closed_with(&roles, 9), None);
}
