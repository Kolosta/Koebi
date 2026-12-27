//! Tests of the bars: the menus' items, their shortcuts, and what each item asks for.

use std::path::Path;

use koebi_input::Keymap;

use super::*;
use crate::files::recent::RecentDocuments;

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
    let mut documents = RecentDocuments::default();
    documents.used(Path::new("Map.koebi"));
    documents.used(Path::new("Plan.koebi"));
    let names = documents.entries();
    let recent = recent_items(names);
    let presets = preset_items();
    let modules = module_items();
    let items = file_items(&presets, &modules, &recent[..names.len() + 2], &labels);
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
    assert_eq!(label(2), "New in Module");
    for (index, module) in modules::ALL.into_iter().enumerate() {
        let info = module.info();
        assert!(matches!(
            modules[index],
            MenuItem::Action(action) if action.label == info.name() && action.icon == Some(info.icon)
        ));
        assert_eq!(
            command_of(1, &[2, index], 2),
            Some(AppCommand::NewInModule(index))
        );
    }
    assert_eq!(command_of(1, &[2, modules::ALL.len()], 2), None);
    assert_eq!(command_of(1, &[3], 2), Some(AppCommand::Open));
    assert_eq!(label(4), "Open Recent");
    assert_eq!(command_of(1, &[4, 1], 2), Some(AppCommand::OpenRecent(1)));
    // The line between the documents and Clear Recent asks for nothing.
    assert_eq!(command_of(1, &[4, 2], 2), None);
    assert_eq!(command_of(1, &[4, 3], 2), Some(AppCommand::ClearRecent));
    assert_eq!(label(6), "Save");
    assert_eq!(command_of(1, &[6], 2), Some(AppCommand::Save));
    assert_eq!(command_of(1, &[7], 2), Some(AppCommand::SaveAs));
    assert_eq!(label(9), "Quit");
    assert_eq!(command_of(1, &[9], 2), Some(AppCommand::Quit));
    assert!(matches!(recent[0], MenuItem::Action(action) if action.label == "Plan"));
    // Pinned, marked; missing, still enabled: opening it looks again.
    documents.pin(Path::new("Map.koebi"), true);
    documents.mark_missing(Path::new("Plan.koebi"));
    let marked = recent_items(documents.entries());
    assert!(matches!(
        marked[0],
        MenuItem::Action(action) if action.label == "Map" && action.icon.is_some() && action.enabled
    ));
    assert!(matches!(marked[1], MenuItem::Action(action) if action.enabled));
    assert!(matches!(marked[3], MenuItem::Action(action) if action.enabled));
    // Without recent documents, or with pinned ones only, Clear Recent is disabled.
    let none = recent_items(&[]);
    assert!(matches!(none[1], MenuItem::Action(action) if !action.enabled));
    documents.remove(Path::new("Plan.koebi"));
    let pinned = recent_items(documents.entries());
    assert!(matches!(pinned[2], MenuItem::Action(action) if !action.enabled));
}

#[test]
fn the_application_menu_shows_the_splash_screen_and_opens_the_links() {
    let items = application_items();
    assert!(matches!(items[0], MenuItem::Action(action) if action.label == "Splash Screen"));
    assert_eq!(command_of(0, &[0], 0), Some(AppCommand::ShowSplash));
    assert_eq!(command_of(0, &[1], 0), None);
    for (index, link) in [(2, Link::Repository), (3, Link::Documentation)] {
        assert!(matches!(items[index], MenuItem::Action(action) if action.label == link.label()));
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
