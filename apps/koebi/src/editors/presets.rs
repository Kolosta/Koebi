//! Workspace presets (ADR 0033): the named layouts of editors a new document can start in.
//!
//! Each preset is a few splits of the whole window, in grid fractions, and the kind of editor
//! every area shows ([`WorkspaceLayout`], which modules give too): building one gives a
//! workspace and its editors, as the saved workspace does at launch.

use koebi_i18n::{nc_, tr, trc};
use koebi_icons::IconId;
use koebi_workspace::{GRID, Orientation, Workspace};

use super::{EditorKind, Editors};

/// The context of the presets' names: *Layout* and *Data* name other things elsewhere.
const PRESET: &str = "workspace preset";

/// A named layout of editors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Preset {
    /// The Viewport over the Timeline, beside the Outliner over the Properties.
    General,
    /// A large Viewport beside the Outliner over the Properties.
    Layout,
    /// A large Outliner beside a small Viewport over the Properties and the Info.
    Data,
}

/// A layout of editors a workspace starts in: a preset's, or a module's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct WorkspaceLayout {
    /// What it is, for the logs.
    label: &'static str,
    /// What the window's first area shows, before the splits.
    first: EditorKind,
    /// The splits that make it, in order.
    splits: &'static [Split],
}

/// A split of a layout.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Split {
    /// The area it splits, by its place among the areas made so far: the window's first.
    area: usize,
    /// The line's orientation.
    orientation: Orientation,
    /// Where the line lies, as a fraction of the window across it: a numerator and a
    /// denominator.
    at: (u32, u32),
    /// What the new area shows: the part after the line, on the right or below.
    kind: EditorKind,
}

/// A split of `area` along a line of `orientation` at `at` of the window, its new area showing
/// `kind`. The fraction lies strictly inside the window: a layout's splits being constants, one
/// that does not fails to compile.
pub(crate) const fn split(
    area: usize,
    orientation: Orientation,
    at: (u32, u32),
    kind: EditorKind,
) -> Split {
    assert!(
        at.0 > 0 && at.0 < at.1,
        "a split lies strictly inside the window"
    );
    Split {
        area,
        orientation,
        at,
        kind,
    }
}

/// [`Preset::General`]'s splits: the Outliner on the right, the Timeline below the Viewport,
/// the Properties below the Outliner.
const GENERAL: [Split; 3] = [
    split(0, Orientation::Vertical, (18, 25), EditorKind::Outliner),
    split(0, Orientation::Horizontal, (4, 5), EditorKind::Timeline),
    split(1, Orientation::Horizontal, (2, 5), EditorKind::Properties),
];

/// [`Preset::Layout`]'s splits: a narrow column on the right, the Outliner over the
/// Properties.
const LAYOUT: [Split; 2] = [
    split(0, Orientation::Vertical, (4, 5), EditorKind::Outliner),
    split(1, Orientation::Horizontal, (2, 5), EditorKind::Properties),
];

/// [`Preset::Data`]'s splits: a column on the right, from the top the Viewport, the
/// Properties and the Info.
const DATA: [Split; 3] = [
    split(0, Orientation::Vertical, (3, 5), EditorKind::Viewport),
    split(1, Orientation::Horizontal, (2, 5), EditorKind::Properties),
    split(2, Orientation::Horizontal, (4, 5), EditorKind::Info),
];

impl Preset {
    /// Every preset, in the order they are offered.
    pub(crate) const ALL: [Self; 3] = [Self::General, Self::Layout, Self::Data];

    /// Its name in English (a message to translate).
    const fn english_name(self) -> &'static str {
        match self {
            Self::General => nc_!("workspace preset", "General"),
            Self::Layout => nc_!("workspace preset", "Layout"),
            Self::Data => nc_!("workspace preset", "Data"),
        }
    }

    /// Its name, in the current language.
    pub(crate) fn name(self) -> &'static str {
        trc(PRESET, self.english_name())
    }

    /// What it is for, in a few words in the current language.
    pub(crate) fn description(self) -> &'static str {
        match self {
            Self::General => tr("Draw and animate"),
            Self::Layout => tr("Lay out pages"),
            Self::Data => tr("Organize the document"),
        }
    }

    /// The icon shown before its name.
    pub(crate) const fn icon(self) -> IconId {
        match self {
            Self::General => koebi_icons::editors::VIEWPORT,
            Self::Layout => koebi_icons::actions::ADD_PHOTO_ALTERNATE,
            Self::Data => koebi_icons::actions::CHECKLIST,
        }
    }

    /// Its layout.
    pub(crate) const fn layout(self) -> WorkspaceLayout {
        match self {
            Self::General => WorkspaceLayout::new("General", EditorKind::Viewport, &GENERAL),
            Self::Layout => WorkspaceLayout::new("Layout", EditorKind::Viewport, &LAYOUT),
            Self::Data => WorkspaceLayout::new("Data", EditorKind::Outliner, &DATA),
        }
    }
}

impl WorkspaceLayout {
    /// The layout `label` (for the logs): the window's first area showing `first`, then
    /// `splits`.
    pub(crate) const fn new(
        label: &'static str,
        first: EditorKind,
        splits: &'static [Split],
    ) -> Self {
        Self {
            label,
            first,
            splits,
        }
    }

    /// Its workspace and editors, new.
    pub(crate) fn build(self) -> (Workspace, Editors) {
        let mut workspace = Workspace::new();
        let mut editors = Editors::default();
        if let Some(editor) = workspace.editors().next() {
            editors.set(editor, self.first);
        }
        let mut areas: Vec<_> = workspace.layout().areas().map(|(area, _)| area).collect();
        let label = self.label;
        for step in self.splits {
            let position = GRID / step.at.1 * step.at.0;
            let split = areas
                .get(step.area)
                .copied()
                .map(|area| workspace.split(area, step.orientation, position, 1));
            match split {
                Some(Ok(split)) => {
                    editors.set(split.editor, step.kind);
                    areas.push(split.area);
                }
                // The splits are fixed: this is a defect, shown as one.
                Some(Err(error)) => koebi_core::error!("the {label} layout cannot split: {error}"),
                None => koebi_core::error!("the {label} layout splits an area it has not"),
            }
        }
        (workspace, editors)
    }
}

#[cfg(test)]
mod tests {
    use koebi_workspace::GridRect;

    use super::*;

    /// The rectangle of the area whose editor shows `kind` in `preset`'s workspace.
    fn rects(preset: Preset) -> impl Fn(EditorKind) -> GridRect {
        let (workspace, editors) = preset.layout().build();
        workspace.check().unwrap();
        let areas: Vec<(EditorKind, GridRect)> = workspace
            .layout()
            .areas()
            .map(|(area, rect)| {
                let editor = workspace.stack(area).unwrap().active();
                (editors.kind(editor), rect)
            })
            .collect();
        move |kind| {
            let mut found = areas.iter().filter(|(shown, _)| *shown == kind);
            let (_, rect) = found.next().unwrap_or_else(|| panic!("no {kind:?}"));
            assert!(found.next().is_none(), "two {kind:?}");
            *rect
        }
    }

    fn kinds(preset: Preset) -> Vec<EditorKind> {
        let (workspace, editors) = preset.layout().build();
        let mut kinds: Vec<_> = workspace
            .editors()
            .map(|editor| editors.kind(editor))
            .collect();
        kinds.sort_by_key(|kind| kind.title());
        kinds
    }

    #[test]
    fn general_puts_the_viewport_over_the_timeline_beside_the_outliner_over_the_properties() {
        use EditorKind::{Outliner, Properties, Timeline, Viewport};
        assert_eq!(
            kinds(Preset::General),
            [Outliner, Properties, Timeline, Viewport]
        );
        let rect = rects(Preset::General);
        let (viewport, timeline) = (rect(Viewport), rect(Timeline));
        let (outliner, properties) = (rect(Outliner), rect(Properties));
        assert_eq!((viewport.x0, viewport.y0), (0, 0));
        assert_eq!((timeline.x0, timeline.x1), (viewport.x0, viewport.x1));
        assert_eq!(timeline.y0, viewport.y1);
        assert!(timeline.height() < viewport.height());
        assert_eq!((outliner.x0, outliner.y0), (viewport.x1, 0));
        assert_eq!((properties.x0, properties.y0), (outliner.x0, outliner.y1));
        assert_eq!((properties.x1, properties.y1), (GRID, GRID));
    }

    #[test]
    fn layout_gives_most_of_the_window_to_the_viewport() {
        use EditorKind::{Outliner, Properties, Viewport};
        assert_eq!(kinds(Preset::Layout), [Outliner, Properties, Viewport]);
        let rect = rects(Preset::Layout);
        let (viewport, outliner, properties) = (rect(Viewport), rect(Outliner), rect(Properties));
        assert_eq!(viewport, GridRect::new(0, 0, outliner.x0, GRID));
        assert!(viewport.surface() > GridRect::FULL.surface() * 3 / 4);
        assert_eq!((outliner.y0, properties.y0), (0, outliner.y1));
        assert_eq!((properties.x0, properties.x1), (outliner.x0, GRID));
    }

    #[test]
    fn data_gives_most_of_the_window_to_the_outliner() {
        use EditorKind::{Info, Outliner, Properties, Viewport};
        assert_eq!(kinds(Preset::Data), [Info, Outliner, Properties, Viewport]);
        let rect = rects(Preset::Data);
        let (outliner, viewport) = (rect(Outliner), rect(Viewport));
        let (properties, info) = (rect(Properties), rect(Info));
        assert_eq!(outliner, GridRect::new(0, 0, viewport.x0, GRID));
        assert!(outliner.surface() > viewport.surface() * 2);
        // The right column, from the top: the Viewport, the Properties, the Info.
        assert_eq!(viewport.y0, 0);
        assert_eq!(properties.y0, viewport.y1);
        assert_eq!(info.y0, properties.y1);
        assert_eq!(info.y1, GRID);
        for column in [viewport, properties, info] {
            assert_eq!((column.x0, column.x1), (viewport.x0, GRID));
        }
    }

    #[test]
    fn presets_are_named_and_described_in_every_language() {
        let english = Preset::ALL.map(Preset::description);
        for language in koebi_i18n::languages() {
            let code = language.code();
            let is_english = code == koebi_i18n::english().code();
            koebi_i18n::with_language(language, || {
                let names = Preset::ALL.map(Preset::name);
                let descriptions = Preset::ALL.map(Preset::description);
                for (index, preset) in Preset::ALL.into_iter().enumerate() {
                    assert_ne!(names[index], "", "{preset:?} in {code}");
                    assert_ne!(descriptions[index], "", "{preset:?} in {code}");
                    // Each its own, and translated beyond English.
                    assert!(!names[..index].contains(&names[index]));
                    if !is_english {
                        assert_ne!(names[index], preset.english_name(), "{preset:?} in {code}");
                        assert_ne!(descriptions[index], english[index], "{preset:?} in {code}");
                    }
                }
            });
        }
    }
}
