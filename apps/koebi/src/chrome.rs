//! The application bar of a window: its menus, and what they ask of the application.
//!
//! The bar is drawn with the frame; what it asks for is applied after the frame
//! ([`AppCommand`]), since changing a window sends events and may draw again. After each frame,
//! the system learns where the bar is and what lies on it ([`AppChrome::update_regions`]).

use koebi_core::{Rect, Vec2};
use koebi_i18n::tr;
use koebi_input::Keymap;
use koebi_platform::{ChromeInsets, MaximizeButtonState, Window, WindowRegions, WindowState};
use koebi_ui::{
    AppBar, BarLayout, MenuBarEntry, MenuBarState, MenuItem, Ui, UiState, WidgetId, WindowCommand,
};

use crate::actions;
use crate::editors::presets::Preset;
use crate::files::RECENT;
use crate::operations;
use crate::splash::{Link, SplashChoice};

/// Mobile platforms show one window.
const MULTIPLE_WINDOWS: bool = !cfg!(any(target_os = "android", target_os = "ios"));

const BAR: WidgetId = WidgetId::new("app-bar");
const MENUS: WidgetId = WidgetId::new("app-bar-menus");

/// What a window shows of itself on its bar this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct WindowView<'a> {
    /// Its title.
    pub(crate) title: &'a str,
    /// What it shows as.
    pub(crate) state: WindowState,
    /// Whether its bar holds the application's menus.
    pub(crate) has_menus: bool,
    /// What the system's own title bar takes.
    pub(crate) insets: ChromeInsets,
    /// What the system reports of the pointer on the maximize button.
    pub(crate) maximize: MaximizeButtonState,
    /// The names of the recent documents, the latest first, for the File menu.
    pub(crate) recent: &'a [String],
    /// Whether Undo and Redo can run, for the Edit menu.
    pub(crate) history: (bool, bool),
}

/// What the bar asks of the application, applied after the frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum AppCommand {
    /// A window button.
    Window(WindowCommand),
    /// Enters or leaves fullscreen.
    ToggleFullscreen,
    /// Quits.
    Quit,
    /// Opens the system's window menu there.
    SystemMenu(Vec2),
    /// Opens a floating window of the same document, which closes with its main window.
    NewWindow,
    /// Opens another main window of the same document.
    NewMainWindow,
    /// Starts another instance of the application, on a document of its own.
    NewInstance,
    /// Opens the settings window, or brings it to the front.
    OpenSettings,
    /// Replaces the document with a new one.
    New,
    /// Replaces the document with a new one, and the workspace of the main window it was chosen
    /// in (or of the main window a floating one belongs to) with the preset's.
    NewFromPreset(Preset),
    /// Shows the splash screen over the main window.
    ShowSplash,
    /// Opens a link of the application in the system's browser.
    OpenLink(Link),
    /// The splash screen closed, asking for this.
    Splash(SplashChoice),
    /// Opens a document chosen in the system's dialog.
    Open,
    /// Opens the recent document at this place in the list.
    OpenRecent(usize),
    /// Saves the document.
    Save,
    /// Saves the document to a file chosen in the system's dialog.
    SaveAs,
    /// Forgets the recent documents.
    ClearRecent,
    /// The question about the document's changes was answered with this button.
    Answer(usize),
    /// Runs the operation of this action ([`crate::operations`]).
    Operation(&'static str),
}

/// The text of the shortcuts the menus show, read when the keymap changes rather than at every
/// frame.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShortcutLabels {
    quit: String,
    fullscreen: String,
    settings: String,
    new: String,
    open: String,
    save: String,
    save_as: String,
    undo: String,
    redo: String,
}

impl ShortcutLabels {
    /// The first shortcut of each action, as `keymap` holds them.
    pub(crate) fn read(keymap: &Keymap) -> Self {
        let first = |id: &str| {
            keymap
                .shortcuts(id)
                .and_then(<[_]>::first)
                .map_or_else(String::new, |shortcut| readable(&shortcut.to_string()))
        };
        Self {
            quit: first(actions::QUIT.id),
            fullscreen: first(actions::FULLSCREEN.id),
            settings: first(actions::SETTINGS.id),
            new: first(actions::NEW.id),
            open: first(actions::OPEN.id),
            save: first(actions::SAVE.id),
            save_as: first(actions::SAVE_AS.id),
            undo: first(operations::UNDO.id),
            redo: first(operations::REDO.id),
        }
    }
}

/// The text of a shortcut as a menu shows it: punctuation as itself rather than by its name.
fn readable(shortcut: &str) -> String {
    const SIGNS: [(&str, &str); 8] = [
        ("Comma", ","),
        ("Period", "."),
        ("Slash", "/"),
        ("Semicolon", ";"),
        ("Apostrophe", "'"),
        ("Minus", "-"),
        ("Equals", "="),
        ("Grave", "`"),
    ];
    SIGNS
        .iter()
        .find_map(|(name, sign)| {
            shortcut
                .strip_suffix(name)
                .map(|rest| format!("{rest}{sign}"))
        })
        .unwrap_or_else(|| shortcut.to_owned())
}

/// `item` showing `shortcut`, when it has one.
const fn with_shortcut<'a>(item: MenuItem<'a>, shortcut: &'a str) -> MenuItem<'a> {
    if shortcut.is_empty() {
        item
    } else {
        item.shortcut(shortcut)
    }
}

/// The application bar of one window, kept between frames.
#[derive(Clone, Debug, Default)]
pub(crate) struct AppChrome {
    menus: MenuBarState,
    /// Where the bar lies and what its background is, from the last frame.
    bar: Option<(Rect, WidgetId)>,
    /// The maximize button, from the last frame.
    maximize: Option<(WidgetId, Rect)>,
    /// What lies on the bar: reused from frame to frame.
    covered: Vec<Rect>,
    resize_border: f32,
}

impl AppChrome {
    /// Draws the bar at the top of `area`; returns what the frame has left below it, and what the
    /// bar asks for.
    pub(crate) fn show(
        &mut self,
        ui: &mut Ui<'_>,
        area: Rect,
        view: WindowView<'_>,
        labels: &ShortcutLabels,
    ) -> (Rect, Option<AppCommand>) {
        let style = ui.styles().app_bar;
        let height = style.height().max(view.insets.min_height);
        let bar = Rect::from_min_max(area.min, Vec2::new(area.max.x, area.min.y + height));
        let filled = matches!(view.state, WindowState::Maximized | WindowState::Fullscreen);
        let shown = AppBar::new(BAR, view.title)
            .filled(filled)
            .window_buttons(view.insets.draws_buttons)
            .leading_inset(view.insets.leading)
            .maximize_state(view.maximize.hovered, view.maximize.pressed)
            .show(ui, bar, |ui, layout| {
                if view.has_menus {
                    self.menus_of(ui, layout, area, view, labels)
                } else {
                    None
                }
            });
        self.bar = Some((bar, shown.drag));
        self.maximize = shown.maximize;
        self.resize_border = style.resize_border;
        let command = shown
            .command
            .map(AppCommand::Window)
            .or(shown.items)
            .or(shown.system_menu.map(AppCommand::SystemMenu));
        let rest = Rect::from_min_max(Vec2::new(area.min.x, bar.max.y), area.max);
        (rest, command)
    }

    /// The menus of the bar; returns what the item chosen asks for.
    fn menus_of(
        &mut self,
        ui: &mut Ui<'_>,
        layout: &mut BarLayout,
        area: Rect,
        view: WindowView<'_>,
        labels: &ShortcutLabels,
    ) -> Option<AppCommand> {
        let recent = recent_items(view.recent);
        let recent_count = view.recent.len().min(RECENT);
        let presets = preset_items();
        let file = file_items(&presets, &recent[..recent_count + 2], labels);
        let state = view.state;
        let (undo, redo) = view.history;
        let edit = edit_items(undo, redo, labels);
        let window = window_items(state, labels);
        let application = application_items();
        let entries = [
            // The application's menu, under its logo.
            MenuBarEntry {
                title: "Koebi",
                icon: Some(koebi_icons::app::ICON),
                items: &application,
            },
            MenuBarEntry {
                title: tr("File"),
                icon: None,
                items: &file,
            },
            MenuBarEntry {
                title: tr("Edit"),
                icon: None,
                items: &edit,
            },
            MenuBarEntry {
                title: tr("Window"),
                icon: None,
                items: &window,
            },
        ];
        let (menu, choice) = ui.menu_bar(MENUS, &mut self.menus, &entries, layout, area)?;
        command_of(menu, choice.path(), recent_count)
    }

    /// Tells `window` where the bar was drawn and what lies on it, according to the frame `state`
    /// just ended.
    pub(crate) fn update_regions(&mut self, state: &UiState, window: &mut Window) {
        let Some((bar, drag)) = self.bar else {
            return;
        };
        // The system gets the maximize button only when nothing lies over it: an open menu takes
        // every press.
        let maximize = self.maximize.and_then(|(button, rect)| {
            state.covering(button, &mut self.covered);
            self.covered.is_empty().then_some(rect)
        });
        state.covering(drag, &mut self.covered);
        window.set_regions(&WindowRegions {
            drag: Some(bar),
            blocked: &self.covered,
            resize_border: self.resize_border,
            maximize,
        });
    }
}

/// The Edit menu: Undo and Redo, enabled when they can run, then the settings.
fn edit_items(undo: bool, redo: bool, labels: &ShortcutLabels) -> [MenuItem<'_>; 4] {
    [
        with_shortcut(
            MenuItem::action(tr("Undo"))
                .icon(koebi_icons::actions::UNDO)
                .enabled(undo),
            &labels.undo,
        ),
        with_shortcut(
            MenuItem::action(tr("Redo"))
                .icon(koebi_icons::actions::REDO)
                .enabled(redo),
            &labels.redo,
        ),
        MenuItem::Separator,
        with_shortcut(
            MenuItem::action(tr("Settings")).icon(koebi_icons::actions::SETTINGS),
            &labels.settings,
        ),
    ]
}

/// The application's menu: the splash screen, the project's links.
fn application_items() -> [MenuItem<'static>; 4] {
    [
        MenuItem::action(tr("Splash Screen")).icon(koebi_icons::app::ICON),
        MenuItem::Separator,
        MenuItem::action(Link::Repository.label()),
        MenuItem::action(Link::Documentation.label()),
    ]
}

/// The Window menu: windows of the same document, another instance, fullscreen.
fn window_items(state: WindowState, labels: &ShortcutLabels) -> [MenuItem<'_>; 5] {
    let fullscreen = MenuItem::action(tr("Fullscreen"))
        .icon(koebi_icons::view::FULLSCREEN)
        .checked(state == WindowState::Fullscreen);
    [
        MenuItem::action(tr("New Window"))
            .icon(koebi_icons::actions::NEW_WINDOW)
            .enabled(MULTIPLE_WINDOWS),
        MenuItem::action(tr("New Main Window"))
            .icon(koebi_icons::actions::NEW_MAIN_WINDOW)
            .enabled(MULTIPLE_WINDOWS),
        MenuItem::action(tr("New Instance"))
            .icon(koebi_icons::actions::NEW_INSTANCE)
            .enabled(MULTIPLE_WINDOWS),
        MenuItem::Separator,
        with_shortcut(fullscreen, &labels.fullscreen),
    ]
}

/// The Open Recent submenu: the recent documents by name, a line, Clear Recent. Only the
/// first `recent.len() + 2` items are shown.
fn recent_items(recent: &[String]) -> [MenuItem<'_>; RECENT + 2] {
    let mut items = [MenuItem::Separator; RECENT + 2];
    let count = recent.len().min(RECENT);
    for (item, name) in items.iter_mut().zip(recent) {
        *item = MenuItem::action(name);
    }
    items[count + 1] = MenuItem::action(tr("Clear Recent")).enabled(count > 0);
    items
}

/// The New from Preset submenu: the workspace presets by name, what each is for in its
/// tooltip.
fn preset_items() -> [MenuItem<'static>; Preset::ALL.len()] {
    Preset::ALL.map(|preset| {
        MenuItem::action(preset.name())
            .icon(preset.icon())
            .tooltip(preset.description())
    })
}

/// The File menu: the document's commands, the presets and the recent documents in submenus,
/// Quit.
fn file_items<'a>(
    presets: &'a [MenuItem<'a>],
    recent: &'a [MenuItem<'a>],
    labels: &'a ShortcutLabels,
) -> [MenuItem<'a>; 9] {
    [
        with_shortcut(
            MenuItem::action(tr("New")).icon(koebi_icons::actions::NEW),
            &labels.new,
        ),
        MenuItem::submenu(tr("New from Preset"), presets),
        with_shortcut(
            MenuItem::action(tr("Open\u{2026}")).icon(koebi_icons::actions::OPEN),
            &labels.open,
        ),
        MenuItem::submenu(tr("Open Recent"), recent),
        MenuItem::Separator,
        with_shortcut(
            MenuItem::action(tr("Save")).icon(koebi_icons::actions::SAVE),
            &labels.save,
        ),
        with_shortcut(
            MenuItem::action(tr("Save As\u{2026}")).icon(koebi_icons::actions::SAVE_AS),
            &labels.save_as,
        ),
        MenuItem::Separator,
        with_shortcut(
            MenuItem::action(tr("Quit")).icon(koebi_icons::actions::QUIT),
            &labels.quit,
        ),
    ]
}

/// What the item at `path` (its index in each menu, from the bar's) of the menu at `menu`
/// on the bar asks for; the File menu lists `recent` recent documents.
fn command_of(menu: usize, path: &[usize], recent: usize) -> Option<AppCommand> {
    match (menu, path) {
        (0, [0]) => Some(AppCommand::ShowSplash),
        (0, [2]) => Some(AppCommand::OpenLink(Link::Repository)),
        (0, [3]) => Some(AppCommand::OpenLink(Link::Documentation)),
        (1, [0]) => Some(AppCommand::New),
        (1, [1, index]) => Preset::ALL
            .get(*index)
            .copied()
            .map(AppCommand::NewFromPreset),
        (1, [2]) => Some(AppCommand::Open),
        (1, [3, index]) if *index < recent => Some(AppCommand::OpenRecent(*index)),
        (1, [3, index]) if *index == recent + 1 => Some(AppCommand::ClearRecent),
        (1, [5]) => Some(AppCommand::Save),
        (1, [6]) => Some(AppCommand::SaveAs),
        (1, [8]) => Some(AppCommand::Quit),
        (2, [0]) => Some(AppCommand::Operation(operations::UNDO.id)),
        (2, [1]) => Some(AppCommand::Operation(operations::REDO.id)),
        (2, [3]) => Some(AppCommand::OpenSettings),
        (3, [0]) => Some(AppCommand::NewWindow),
        (3, [1]) => Some(AppCommand::NewMainWindow),
        (3, [2]) => Some(AppCommand::NewInstance),
        (3, [4]) => Some(AppCommand::ToggleFullscreen),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use koebi_input::Keymap;

    use super::*;

    #[test]
    fn the_menus_show_the_shortcuts_of_the_keymap() {
        let mut keymap = Keymap::new(&actions::GROUPS).unwrap();
        let labels = ShortcutLabels::read(&keymap);
        assert_eq!(labels.fullscreen, "F11");
        assert!(labels.settings.ends_with(','), "{}", labels.settings);
        assert!(labels.quit.ends_with('Q'), "{}", labels.quit);
        // With no shortcut left, the item shows none.
        keymap.set_shortcuts(actions::FULLSCREEN.id, &[]).unwrap();
        assert_eq!(ShortcutLabels::read(&keymap).fullscreen, "");
    }

    #[test]
    fn the_window_menu_opens_windows_of_the_document_and_another_instance() {
        let labels = ShortcutLabels::default();
        let items = window_items(WindowState::Normal, &labels);
        let names: Vec<Option<&str>> = items
            .iter()
            .map(|item| match item {
                MenuItem::Action(action) => Some(action.label),
                _ => None,
            })
            .collect();
        let expected = [
            ("New Window", AppCommand::NewWindow),
            ("New Main Window", AppCommand::NewMainWindow),
            ("New Instance", AppCommand::NewInstance),
            ("Fullscreen", AppCommand::ToggleFullscreen),
        ];
        for (name, command) in expected {
            let index = names
                .iter()
                .position(|label| *label == Some(name))
                .unwrap_or_else(|| panic!("no {name}"));
            assert_eq!(command_of(3, &[index], 0), Some(command), "{name}");
        }
        // The separator asks for nothing.
        assert_eq!(command_of(3, &[3], 0), None);
    }

    /// Each item's label and whether it is enabled; `None` for separators.
    fn states<'a>(items: &[MenuItem<'a>]) -> Vec<Option<(&'a str, bool)>> {
        items
            .iter()
            .map(|item| match item {
                MenuItem::Action(action) => Some((action.label, action.enabled)),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_edit_menu_runs_undo_and_redo_when_they_can_run() {
        let mut keymap = Keymap::new(&actions::GROUPS).unwrap();
        let labels = ShortcutLabels::read(&keymap);
        assert!(labels.undo.ends_with('Z'), "{}", labels.undo);
        assert!(labels.redo.contains("Shift"), "{}", labels.redo);
        assert_eq!(
            states(&edit_items(true, false, &labels)),
            [
                Some(("Undo", true)),
                Some(("Redo", false)),
                None,
                Some(("Settings", true))
            ]
        );
        assert_eq!(
            command_of(2, &[0], 0),
            Some(AppCommand::Operation(operations::UNDO.id))
        );
        assert_eq!(
            command_of(2, &[1], 0),
            Some(AppCommand::Operation(operations::REDO.id))
        );
        assert_eq!(command_of(2, &[2], 0), None);
        assert_eq!(command_of(2, &[3], 0), Some(AppCommand::OpenSettings));
        keymap.set_shortcuts(operations::UNDO.id, &[]).unwrap();
        assert_eq!(ShortcutLabels::read(&keymap).undo, "");
    }

    #[test]
    fn the_file_menu_asks_for_the_document_commands_and_its_recent_files() {
        let labels = ShortcutLabels::default();
        let names = ["Plan".to_owned(), "Map".to_owned()];
        let recent = recent_items(&names);
        let presets = preset_items();
        let items = file_items(&presets, &recent[..names.len() + 2], &labels);
        let label = |index: usize| match items[index] {
            MenuItem::Action(action) => action.label,
            MenuItem::Submenu(submenu) => submenu.label,
            _ => "",
        };
        assert_eq!(label(0), "New");
        assert_eq!(command_of(1, &[0], 2), Some(AppCommand::New));
        assert_eq!(label(1), "New from Preset");
        for (index, preset) in Preset::ALL.into_iter().enumerate() {
            assert!(
                matches!(presets[index], MenuItem::Action(action) if action.label == preset.name())
            );
            assert_eq!(
                command_of(1, &[1, index], 2),
                Some(AppCommand::NewFromPreset(preset))
            );
        }
        assert_eq!(command_of(1, &[1, Preset::ALL.len()], 2), None);
        assert_eq!(command_of(1, &[2], 2), Some(AppCommand::Open));
        assert_eq!(label(3), "Open Recent");
        assert_eq!(command_of(1, &[3, 1], 2), Some(AppCommand::OpenRecent(1)));
        // The line between the documents and Clear Recent asks for nothing.
        assert_eq!(command_of(1, &[3, 2], 2), None);
        assert_eq!(command_of(1, &[3, 3], 2), Some(AppCommand::ClearRecent));
        assert_eq!(label(5), "Save");
        assert_eq!(command_of(1, &[5], 2), Some(AppCommand::Save));
        assert_eq!(command_of(1, &[6], 2), Some(AppCommand::SaveAs));
        assert_eq!(label(8), "Quit");
        assert_eq!(command_of(1, &[8], 2), Some(AppCommand::Quit));
        // Without recent documents, Clear Recent is disabled.
        let none = recent_items(&[]);
        assert!(matches!(none[1], MenuItem::Action(action) if !action.enabled));
    }

    #[test]
    fn the_application_menu_shows_the_splash_screen_and_opens_the_links() {
        let items = application_items();
        assert!(matches!(items[0], MenuItem::Action(action) if action.label == "Splash Screen"));
        assert_eq!(command_of(0, &[0], 0), Some(AppCommand::ShowSplash));
        assert_eq!(command_of(0, &[1], 0), None);
        for (index, link) in [(2, Link::Repository), (3, Link::Documentation)] {
            assert!(
                matches!(items[index], MenuItem::Action(action) if action.label == link.label())
            );
            assert_eq!(command_of(0, &[index], 0), Some(AppCommand::OpenLink(link)));
        }
    }

    #[test]
    fn punctuation_shows_as_itself() {
        assert_eq!(readable("Ctrl+Comma"), "Ctrl+,");
        assert_eq!(readable("Period"), ".");
        assert_eq!(readable("Ctrl+Q"), "Ctrl+Q");
        assert_eq!(readable("F11"), "F11");
    }

    #[test]
    fn items_without_a_shortcut_show_none() {
        let plain = MenuItem::action("Quit");
        assert_eq!(with_shortcut(plain, ""), plain);
        assert_ne!(with_shortcut(plain, "Ctrl+Q"), plain);
    }
}
