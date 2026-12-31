//! What the status bar of a window shows: the shortcuts that apply where the pointer is, the
//! document's module ([`ModuleBadge`]) and the version.
//!
//! - **Which**: the actions of the contexts under the pointer (an action in progress's alone,
//!   [`koebi_ui::UiState::chain_at`]) that have a hint ([`koebi_input::ActionDef::hint`]),
//!   each by its first shortcut that is on; a shortcut an inner zone takes is left out of the
//!   outer one's.
//! - **In what order**: by kind (confirm, navigate, fold, select, edit, view, window), so that
//!   similar shortcuts keep their places; by priority within a kind, which also tells the bar
//!   which to keep when room is short.

use koebi_core::Vec2;
use koebi_i18n::{fill_into, tr};
use koebi_input::{ActionDef, ActionKind, Context, Keymap, ModifierRule, Shortcut};
use koebi_ui::{StatusBadge, StatusEntry, UiState, WidgetId};

use crate::modules::Module;

/// The text at the end of the bar.
pub(crate) const VERSION: &str = concat!("Koebi ", env!("CARGO_PKG_VERSION"));

/// The badge of the document's module.
pub(crate) const BADGE: WidgetId = WidgetId::new("status-bar-module");

/// The document's module as the status bar shows it before the version: its icon and its name,
/// its version and what it is for in its tooltip, written again only when the module or the
/// language changes.
#[derive(Debug, Default)]
pub(crate) struct ModuleBadge {
    /// The module and the language ([`koebi_i18n::revision`]) the tooltip was written for.
    written: Option<(&'static str, u64)>,
    /// What the badge's tooltip tells, written for them.
    tooltip: String,
}

impl ModuleBadge {
    /// What the bar shows of `module`: nothing in the Classic mode (`None`).
    pub(crate) fn of(&mut self, module: Option<&'static dyn Module>) -> Option<StatusBadge<'_>> {
        let info = module?.info();
        let written = (info.id, koebi_i18n::revision());
        if self.written != Some(written) {
            self.tooltip.clear();
            fill_into(
                &mut self.tooltip,
                tr("{module}, version {version}: {description}"),
                &[
                    ("module", &info.name()),
                    ("version", &info.version),
                    ("description", &info.description()),
                ],
            );
            self.written = Some(written);
        }
        Some(StatusBadge {
            id: BADGE,
            icon: info.icon,
            label: info.name(),
            tooltip: &self.tooltip,
        })
    }
}

/// The shortcuts a window's status bar shows, worked out each frame in buffers kept between
/// frames.
#[derive(Debug, Default)]
pub(crate) struct StatusShortcuts {
    chain: Vec<Context>,
    /// Each shortcut with its kind, priority and how deep its context lies (innermost 0).
    found: Vec<(ActionKind, u8, usize, StatusEntry<'static>)>,
    entries: Vec<StatusEntry<'static>>,
}

impl StatusShortcuts {
    /// The shortcuts that apply at `pointer` in a window of `state`, by kind: those of the
    /// actions the document's module offers (`offered`).
    pub(crate) fn refresh(
        &mut self,
        state: &UiState,
        pointer: Option<Vec2>,
        keymap: &Keymap,
        offered: &dyn Fn(&ActionDef) -> bool,
    ) -> &[StatusEntry<'static>] {
        state.chain_at(pointer, &mut self.chain);
        self.found.clear();
        for (depth, context) in self.chain.iter().enumerate() {
            for (action, bindings) in keymap.actions() {
                let Some(hint) = action
                    .hint
                    .filter(|_| action.context == *context && offered(action))
                else {
                    continue;
                };
                let Some(shortcut) = bindings
                    .iter()
                    .find(|binding| binding.enabled)
                    .map(|binding| binding.shortcut)
                else {
                    continue;
                };
                // An inner zone takes that input: the outer action does not apply here.
                let shadowed = self.found.iter().any(|(_, _, inner, entry)| {
                    *inner < depth && entry.shortcut.overlaps(shortcut)
                });
                if shadowed {
                    continue;
                }
                let entry = StatusEntry {
                    shortcut,
                    label: tr(action.label),
                    priority: hint.priority,
                };
                self.found.push((hint.kind, hint.priority, depth, entry));
            }
        }
        self.found.sort_by_key(|(kind, priority, depth, _)| {
            (*kind, core::cmp::Reverse(*priority), *depth)
        });
        self.entries.clear();
        self.entries
            .extend(self.found.iter().map(|(_, _, _, entry)| StatusEntry {
                shortcut: plainest(entry.shortcut),
                ..*entry
            }));
        &self.entries
    }
}

/// `shortcut` as the bar shows it: one that ignores the modifiers held needs none, so its key
/// or button says it all.
fn plainest(shortcut: Shortcut) -> Shortcut {
    if shortcut.modifiers == ModifierRule::ANY {
        shortcut.modifiers(ModifierRule::NONE)
    } else {
        shortcut
    }
}

#[cfg(test)]
mod tests {
    use koebi_core::input::Key;
    use koebi_ui::{Input, Styles, Ui};

    use super::*;
    use crate::actions;

    #[test]
    fn the_shortcuts_of_the_zones_under_the_pointer_show_by_kind() {
        let keymap = Keymap::new(&actions::GROUPS).unwrap();
        let styles =
            Styles::resolve(&koebi_design::DesignSystem::new(&koebi_tokens::KOEBI).unwrap());
        let (mut state, input, mut scene) =
            (UiState::new(), Input::new(), koebi_render::Scene::new());
        // A frame with the outliner inside the application, under the pointer.
        let window = koebi_core::Rect::from_origin_size(Vec2::ZERO, Vec2::new(400.0, 300.0));
        {
            let mut ui = Ui::new(&mut scene, &styles, &input, &mut state);
            ui.zone(window, actions::APP, |ui| {
                ui.zone(window, crate::editors::outliner::OUTLINER, |_| {});
            });
        }
        let mut status = StatusShortcuts::default();
        let pointer = Some(Vec2::new(100.0, 100.0));
        let entries = status.refresh(&state, pointer, &keymap, &|_| true);
        let labels: Vec<&str> = entries.iter().map(|entry| entry.label).collect();
        // The outliner's edits and folds, then the application's window actions, after them.
        assert!(
            labels.contains(&"Delete") && labels.contains(&"Fold all"),
            "{labels:?}"
        );
        let fold = labels
            .iter()
            .position(|label| *label == "Fold all")
            .unwrap();
        let delete = labels.iter().position(|label| *label == "Delete").unwrap();
        let settings = labels
            .iter()
            .position(|label| *label == "Settings")
            .unwrap();
        assert!(fold < delete && delete < settings, "{labels:?}");
        // What the document's module does not offer is left out.
        let refused = |action: &ActionDef| action.label != "Delete";
        let entries = status.refresh(&state, pointer, &keymap, &refused);
        let labels: Vec<&str> = entries.iter().map(|entry| entry.label).collect();
        assert!(
            !labels.contains(&"Delete") && labels.contains(&"Fold all"),
            "{labels:?}"
        );
        // Nowhere: nothing.
        assert_eq!(status.refresh(&state, None, &keymap, &|_| true), []);
    }

    /// #417: "Any Esc" would say nothing more than "Esc".
    #[test]
    fn a_shortcut_that_ignores_modifiers_shows_its_key_alone() {
        let keymap = Keymap::new(&actions::GROUPS).unwrap();
        let styles =
            Styles::resolve(&koebi_design::DesignSystem::new(&koebi_tokens::KOEBI).unwrap());
        let (mut state, input, mut scene) =
            (UiState::new(), Input::new(), koebi_render::Scene::new());
        Ui::new(&mut scene, &styles, &input, &mut state).operation();
        let mut status = StatusShortcuts::default();
        let entries = status.refresh(&state, Some(Vec2::ZERO), &keymap, &|_| true);
        let shortcuts: Vec<Shortcut> = entries.iter().map(|entry| entry.shortcut).collect();
        assert_eq!(
            shortcuts,
            [Shortcut::key(Key::Enter), Shortcut::key(Key::Escape)]
        );
    }
}
