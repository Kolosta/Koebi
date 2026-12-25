//! A window of the application: its native window and what shows frames in it, its interface
//! state, its application bar and what it holds.
//!
//! Each window has its own frames: its input, its scene and its [`UiState`]. What they show comes
//! from the [`Interface`] all windows share.

#![expect(
    clippy::disallowed_methods,
    reason = "a window's event glue reads its input in window units, outside every component"
)]

use koebi_i18n::tr;
use std::time::{Duration, Instant};

use koebi_core::{Rect, Vec2};
use koebi_platform::{AppContext, Event, GesturePhase, Window, WindowEvent, WindowId};
use koebi_render::Scene;
use koebi_ui::{Dialog, Input, Ui, UiState, WidgetId, WorkspaceView};
use koebi_workspace::Workspace;

use crate::actions;
use crate::canvas::CanvasViews;
use crate::chrome::{AppChrome, AppCommand, WindowView};
use crate::editors::{EditorKind, Editors, Host, picking};
use crate::files;
use crate::frame_times::FrameTimes;
use crate::gpu::WindowGpu;
use crate::interface::Interface;
use crate::operations::{self, Operation};
use crate::settings::SettingsView;
use crate::status::{StatusShortcuts, VERSION};

/// What a window holds.
#[allow(
    clippy::large_enum_variant,
    reason = "one per window, and most hold editors: no gain in boxing them"
)]
pub(crate) enum WindowContent {
    /// Areas of editors.
    Workspace {
        workspace: Workspace,
        view: WorkspaceView,
        editors: Editors,
    },
    /// The settings.
    Settings(Box<SettingsView>),
}

impl WindowContent {
    /// A window of editors.
    pub(crate) fn workspace(workspace: Workspace, editors: Editors) -> Self {
        Self::Workspace {
            workspace,
            view: WorkspaceView::new(),
            editors,
        }
    }
}

/// The question about the document's changes.
const DIALOG_ID: WidgetId = WidgetId::new("document-changes");

/// What a window is to the application.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Role {
    /// A main window: the application quits when its last one closes, and its floating windows
    /// close with it.
    Main,
    /// A floating window of the main window `owner`, which it closes with. The application's
    /// own windows (the settings) belong to none: they stay while a main window does.
    Floating {
        /// The main window it belongs to.
        owner: Option<WindowId>,
    },
}

/// The windows that closing the window at `index` of `roles` closes, the last one first: it,
/// and the floating windows it owns when it is a main window. `None` when it is the last main
/// window: the application quits.
pub(crate) fn closed_with(roles: &[(WindowId, Role)], index: usize) -> Option<Vec<usize>> {
    let (id, role) = *roles.get(index)?;
    if role != Role::Main {
        return Some(vec![index]);
    }
    let mains = roles.iter().filter(|(_, role)| *role == Role::Main).count();
    if mains <= 1 {
        return None;
    }
    let owned = Role::Floating { owner: Some(id) };
    let mut closed: Vec<usize> = (0..roles.len())
        .filter(|&other| other == index || roles[other].1 == owned)
        .collect();
    closed.reverse();
    Some(closed)
}

/// A window of the application.
pub(crate) struct AppWindow {
    /// A main window, or a floating one and the main window it belongs to.
    pub(crate) role: Role,
    pub(crate) state: UiState,
    pub(crate) input: Input,
    pub(crate) scene: Scene,
    pub(crate) chrome: AppChrome,
    pub(crate) content: WindowContent,
    /// What the bar asked for in the last frame.
    pub(crate) command: Option<AppCommand>,
    /// The settings shown over the content, on platforms with one window.
    pub(crate) settings_in_place: Option<Box<SettingsView>>,
    pub(crate) needs_redraw: bool,
    /// The revision of what every window shows ([`Interface::revision`]) the last frame showed.
    pub(crate) drawn_revision: u64,
    /// The revision of the fonts the window and its renderer have.
    pub(crate) fonts_revision: u64,
    /// While the pointer is locked, motion only moves what holds it: positions stay.
    pointer_locked: bool,
    /// Where the pointer comes back while it is locked.
    locked_at: Option<Vec2>,
    /// Where text is edited while text input is on.
    typing: Option<Rect>,
    /// What the status bar shows.
    status: StatusShortcuts,
    /// The views of the document its viewports ask for, which its GPU draws.
    pub(crate) views: CanvasViews,
    // Field order is drop order: GPU objects (surface included) before the native window.
    pub(crate) gpu: WindowGpu,
    pub(crate) window: Window,
}

impl AppWindow {
    /// A window showing `content`, drawn from the next iteration.
    pub(crate) fn new(
        role: Role,
        window: Window,
        gpu: WindowGpu,
        content: WindowContent,
        interface: &Interface,
    ) -> Self {
        let mut state = UiState::new();
        state.set_fonts(interface.fonts.clone());
        Self {
            role,
            state,
            input: Input::new(),
            scene: Scene::new(),
            chrome: AppChrome::default(),
            content,
            command: None,
            settings_in_place: None,
            needs_redraw: true,
            drawn_revision: interface.revision(),
            fonts_revision: interface.fonts_revision(),
            pointer_locked: false,
            locked_at: None,
            typing: None,
            status: StatusShortcuts::default(),
            views: CanvasViews::default(),
            gpu,
            window,
        }
    }

    /// The window's identifier in events.
    pub(crate) fn id(&self) -> WindowId {
        self.window.id()
    }

    /// `true` for a main window.
    pub(crate) fn is_main(&self) -> bool {
        self.role == Role::Main
    }

    /// The main window this window belongs to: itself for a main window.
    pub(crate) fn owner(&self) -> Option<WindowId> {
        match self.role {
            Role::Main => Some(self.id()),
            Role::Floating { owner } => owner,
        }
    }

    /// Builds the scene of a frame covering `area`. When the frame changes the design system
    /// (a field edits a token, a card switches the theme), the scene is built again with the
    /// new styles: every component shows the change in this very frame.
    pub(crate) fn build(&mut self, interface: &mut Interface, area: Rect, times: &FrameTimes) {
        self.input.set_time(interface.now());
        if self.input.triggered(&actions::FRAME_TIMES) {
            interface.toggle_frame_times();
        }
        // Thresholds and delays are tokens: a theme or the user may change them.
        interface.update_input_settings();
        interface.refresh_labels();
        if self.input.triggered(&actions::QUIT) {
            self.command = Some(AppCommand::Quit);
        }
        if self.input.triggered(&actions::FULLSCREEN) {
            self.command = Some(AppCommand::ToggleFullscreen);
        }
        if self.input.triggered(&actions::SETTINGS) {
            self.command = Some(AppCommand::OpenSettings);
        }
        for operation in operations::all() {
            if self.input.triggered(operation.action()) {
                self.command = Some(AppCommand::Operation(operation.action().id));
            }
        }
        let file_commands = [
            (&actions::NEW, AppCommand::New),
            (&actions::OPEN, AppCommand::Open),
            (&actions::SAVE, AppCommand::Save),
            (&actions::SAVE_AS, AppCommand::SaveAs),
        ];
        for (action, command) in file_commands {
            if self.input.triggered(action) {
                self.command = Some(command);
            }
        }
        let revision = interface.design.revision();
        let input = self.input;
        koebi_core::profile_scope!("frame.build");
        self.draw(interface, area, &input, times);
        if interface.design.revision() != revision {
            self.draw(interface, area, &input.settled(), times);
        }
        self.input.end_frame();
        self.drawn_revision = interface.revision();
    }

    fn draw(&mut self, interface: &mut Interface, area: Rect, input: &Input, times: &FrameTimes) {
        let is_main = self.is_main();
        let id = self.id();
        let (state_of_window, insets, maximize) = (
            self.window.state(),
            self.window.chrome_insets(),
            self.window.maximize_button(),
        );
        let settings_window = matches!(self.content, WindowContent::Settings(_));
        let Self {
            state,
            scene,
            chrome,
            content,
            command,
            settings_in_place,
            status,
            views,
            ..
        } = self;
        let Interface {
            design,
            styles,
            content: shown,
            overlay,
            fonts,
            labels,
            keymap,
            language,
            files,
            question,
            title: document_title,
            ..
        } = interface;
        scene.clear();
        views.begin_frame();
        let styles = {
            koebi_core::profile_scope!("ui.styles");
            styles.update(design, state.scale_factor())
        };
        scene.set_clear_color(styles.background);
        // The shortcuts where the pointer is, from the zones of the last frame.
        let entries = {
            koebi_core::profile_scope!("ui.status.refresh");
            status.refresh(state, input.pointer(), keymap)
        };
        state.set_window(area);
        let mut ui = Ui::new(scene, styles, input, state);
        shown.messages.collect();
        // What the eyedropper's session asks and picks in this frame lies in this window.
        shown.picking.enter(id, shown.document.generation());
        // The frame times lie above the status bar, where there is one.
        let mut above_bar = area;
        let mut frame_times = overlay.is_shown();
        let history = {
            let session = shown.document.session();
            (
                operations::Undo.poll(session),
                operations::Redo.poll(session),
            )
        };
        ui.zone(area, actions::APP, |ui| {
            let view = WindowView {
                title: if settings_window {
                    tr("Settings")
                } else {
                    document_title
                },
                state: state_of_window,
                has_menus: !settings_window,
                insets,
                maximize,
                recent: files.names(),
                history,
            };
            let (rest, asked) = {
                koebi_core::profile_scope!("ui.chrome");
                chrome.show(ui, area, view, labels)
            };
            if asked.is_some() {
                *command = asked;
            }
            match (settings_in_place.as_mut(), content) {
                (Some(settings), _) | (None, WindowContent::Settings(settings)) => {
                    koebi_core::profile_scope!("ui.settings");
                    let mut shared = crate::settings::Shared {
                        keymap,
                        frame_times: &mut frame_times,
                        language,
                        files,
                    };
                    settings.show(ui, rest, design, &mut shared);
                    // Settings take no part in the eyedropper's session: a press ends it.
                    picking::elsewhere(ui, area, &mut shown.picking);
                }
                (
                    None,
                    WindowContent::Workspace {
                        workspace,
                        view,
                        editors,
                    },
                ) => {
                    let mut host = Host {
                        editors,
                        content: shown,
                        views,
                        design,
                        window: area,
                        titles: EditorKind::titles(),
                        operation: None,
                    };
                    view.set_window(area);
                    // The status bar along the bottom, the workspace above it.
                    let bar = ui.styles().status_bar.height.min(rest.height());
                    let split = rest.max.y - bar;
                    let work = Rect::from_min_max(rest.min, Vec2::new(rest.max.x, split));
                    {
                        koebi_core::profile_scope!("ui.workspace");
                        ui.workspace(view, workspace, work, &mut host);
                    }
                    if let Some(id) = host.operation {
                        *command = Some(AppCommand::Operation(id));
                    }
                    let bar = Rect::from_min_max(Vec2::new(rest.min.x, split), rest.max);
                    {
                        koebi_core::profile_scope!("ui.status_bar");
                        ui.status_bar(bar, entries, VERSION);
                    }
                    // The eyedropper's session: presses outside its targets end it.
                    picking::elsewhere(ui, area, &mut host.content.picking);
                    above_bar = Rect::from_min_max(area.min, Vec2::new(area.max.x, split));
                }
            }
            // The question about the document's changes, in the window whose command asked:
            // it ends the eyedropper's session, whose targets would lie over it.
            if let Some(question) = question.as_ref().filter(|question| question.window == id) {
                shown.picking.give_way(ui);
                let buttons = [tr("Don't Save"), tr("Cancel"), tr("Save")];
                let answer = Dialog::new(DIALOG_ID, &question.title, &question.message)
                    .buttons(&buttons)
                    .default_button(files::SAVE)
                    .cancel_button(files::CANCEL)
                    .show(ui, area);
                if let Some(answer) = answer {
                    *command = Some(AppCommand::Answer(answer));
                }
            }
        });
        // An eyedropper's session, started here or in another window: over everything, last.
        ui.screen_pick_layer(area);
        drop(ui);
        // Shown or hidden from the Dev page of the settings: the other windows follow, as
        // `Interface::revision` changes.
        overlay.set(frame_times);
        if is_main && let Some(overlay) = overlay.overlay_mut() {
            overlay.draw(scene, design, fonts, times, above_bar);
        }
    }

    /// Feeds an input event of this window to its interface, and to the keymap through the
    /// contexts under the pointer. Returns `true` when the event concerns them.
    pub(crate) fn handle(&mut self, interface: &mut Interface, event: &Event) -> bool {
        match *event {
            Event::MouseMotion {
                position,
                delta,
                modifiers,
                ..
            } => {
                if !self.pointer_locked {
                    self.input.pointer_moved(position);
                }
                self.input.pointer_moved_by(delta);
                self.input.set_modifiers(modifiers);
            }
            Event::Finger {
                finger,
                phase,
                position,
                ..
            } => {
                match phase {
                    GesturePhase::Begin => self.input.touched(finger, position),
                    GesturePhase::Update => self.input.finger_moved(finger, position),
                    GesturePhase::End => self.input.lifted(finger),
                }
                return true;
            }
            // A pinch the system reports itself zooms through the keymap: two fingers' spread
            // does not zoom again.
            Event::Pinch { .. } => self.input.system_pinched(),
            Event::TextInput { text, .. } => {
                self.input.typed(text.as_str());
                return true;
            }
            Event::MouseButton {
                button,
                down,
                position,
                modifiers,
                ..
            } => {
                // Every button, for what records shortcuts; the three components react to.
                self.input.mouse_button(button, down);
                if let Some(button) = actions::pointer_button(button) {
                    self.input.button(button, down, position);
                }
                self.input.set_modifiers(modifiers);
            }
            Event::MouseWheel {
                delta, modifiers, ..
            } => {
                self.input.scrolled(delta);
                self.input.set_modifiers(modifiers);
            }
            Event::Key {
                modifiers,
                key,
                down,
                repeat,
                ..
            } => {
                self.input.set_modifiers(modifiers);
                // What records shortcuts reads the keys themselves; repeats are no presses.
                if !repeat {
                    self.input.key(key, down);
                }
            }
            Event::Window {
                event: WindowEvent::PointerLeft,
                ..
            } => {
                self.input.pointer_left();
                return true;
            }
            _ => {}
        }
        let Some((input_event, position)) = actions::input_event(event, self.input.pointer())
        else {
            return false;
        };
        self.state.chain_at(position, &mut interface.chain);
        let triggers = interface.keymap.handle(
            input_event,
            &interface.chain,
            &interface.input_settings,
            Instant::now(),
        );
        for triggered in triggers.iter() {
            self.input
                .trigger_by(triggered.action, actions::amount(triggered.gesture.kind));
        }
        true
    }

    /// How long until the window wants to be drawn again without input, if it does: zero when it
    /// is due.
    pub(crate) fn redraw_in(&self, now: Duration) -> Option<Duration> {
        let at = self.state.redraw_at()?;
        Some(at.saturating_sub(now))
    }

    /// `true` when the window must draw now: asked to, behind `revision` (what every window
    /// shows changed, maybe from another window), or at the end of a delay of its own.
    pub(crate) fn is_due(&self, revision: u64, now: Duration) -> bool {
        is_due(
            self.needs_redraw,
            self.drawn_revision,
            revision,
            self.redraw_in(now),
        )
    }

    /// Applies what the last frame asked of the platform: a locked pointer (released where the
    /// interface says) and text input.
    pub(crate) fn apply_requests(&mut self, context: &mut AppContext) {
        match (self.locked_at, self.state.pointer_lock()) {
            (None, Some(_)) => {
                if let Err(error) = context.lock_pointer(&self.window, true) {
                    koebi_core::warn!("cannot lock the pointer: {error}");
                }
            }
            (Some(at), None) => {
                if let Err(error) = context.lock_pointer(&self.window, false) {
                    koebi_core::warn!("cannot release the pointer: {error}");
                }
                context.warp_pointer(&self.window, at);
                self.input.pointer_moved(at);
            }
            _ => {}
        }
        self.locked_at = self.state.pointer_lock();
        self.pointer_locked = self.locked_at.is_some();
        let area = self.state.text_input_area();
        match (self.typing, area) {
            (None, Some(_)) => {
                if let Err(error) = context.start_text_input(&self.window, area) {
                    koebi_core::warn!("cannot start text input: {error}");
                }
            }
            (Some(old), Some(new)) if old != new => {
                context.set_text_input_area(&self.window, area);
            }
            (Some(_), None) => context.stop_text_input(&self.window),
            _ => {}
        }
        self.typing = area;
        // The clipboard: what fields copied, and the text a field asked to paste, which it
        // inserts on the next frame (the key that asked already asks for that frame).
        if let Some(text) = self.state.copied_text()
            && let Err(error) = context.set_clipboard_text(text)
        {
            koebi_core::warn!("cannot copy to the clipboard: {error}");
        }
        if self.state.paste_requested()
            && let Some(text) = context.clipboard_text()
        {
            self.state.set_pasted_text(text);
        }
    }

    /// The workspace of the window and its editors, if it holds one.
    pub(crate) fn workspace(&self) -> Option<(&Workspace, &Editors)> {
        match &self.content {
            WindowContent::Workspace {
                workspace, editors, ..
            } => Some((workspace, editors)),
            WindowContent::Settings(_) => None,
        }
    }
}

/// Whether a window must draw now: asked to, drawn at another revision of what every window
/// shows than `revision`, or at the end of a delay of its own (`redraw_in` zero).
pub(crate) fn is_due(
    needs_redraw: bool,
    drawn_revision: u64,
    revision: u64,
    redraw_in: Option<Duration>,
) -> bool {
    needs_redraw || drawn_revision != revision || redraw_in.is_some_and(|wait| wait.is_zero())
}

#[cfg(test)]
mod tests {
    use super::*;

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

    /// A main window's frame as [`AppWindow::draw`] builds it, without its native window: the
    /// bar with the application's menus, the default workspace with an editor of every kind,
    /// the status bar. Once laid out, it allocates nothing (CLAUDE.md, *Hot paths*), still or
    /// with the pointer over each part.
    #[test]
    fn a_steady_frame_of_the_main_window_allocates_nothing() {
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
        let (mut workspace, mut editors) = crate::editors::default_workspace();
        let mut view = WorkspaceView::new();
        let mut content = Content::new();
        let mut views = CanvasViews::default();
        let mut chrome = AppChrome::default();
        let mut status = StatusShortcuts::default();
        let mut state = UiState::new();
        state.set_fonts(Fonts::with_embedded());
        let mut scene = Scene::new();
        let mut input = Input::new();
        let area = Rect::from_origin_size(Vec2::ZERO, Vec2::new(1280.0, 800.0));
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
                ui.status_bar(bar, entries, VERSION);
                picking::elsewhere(ui, area, &mut host.content.picking);
            });
            ui.screen_pick_layer(area);
            drop(ui);
            input.end_frame();
        };
        // Still; then over the bar, an editor of each column, the status bar.
        let pointers = [
            None,
            Some(Vec2::new(200.0, 12.0)),
            Some(Vec2::new(150.0, 300.0)),
            Some(Vec2::new(640.0, 400.0)),
            Some(Vec2::new(1150.0, 300.0)),
            Some(Vec2::new(640.0, 790.0)),
        ];
        let mut failures = Vec::new();
        for pointer in pointers {
            if let Some(at) = pointer {
                input.pointer_moved(at);
            }
            for _ in 0..10 {
                frame(&mut input);
            }
            let (count, ()) = koebi_testkit::allocations(|| frame(&mut input));
            if count > 0 {
                failures.push(format!("pointer at {pointer:?}: {count}"));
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
}
