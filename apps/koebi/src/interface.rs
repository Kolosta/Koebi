//! What every window of the application shares: the design system and its saved state, what
//! the editors show, the keymap, and what is saved.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use koebi_design::DesignSystem;
use koebi_design::persist::Store;
use koebi_input::{Context, InputSettings, Keymap};
use koebi_platform::{AppContext, AppError, PlatformError, exit_code};
use koebi_text::Fonts;
use koebi_tokens::semantic;
use koebi_ui::StyleCache;
use koebi_workspace::Workspace;

use crate::actions;
use crate::chrome::ShortcutLabels;
use crate::design_options;
use crate::editors::{self, Content, Editors};
use crate::files::{FileOptions, Flow};
use crate::language::LanguageSetting;
use crate::options::Options;
use crate::overlay::OverlaySwitch;
use crate::preferences::Preferences;
use crate::splash::Splash;

/// The interface shared by the windows.
pub(crate) struct Interface {
    pub(crate) design: DesignSystem,
    /// `None` without a place to save to: changes then last until the application quits.
    store: Option<Store>,
    /// The saved workspace and shortcuts, `None` without a place to save to.
    preferences: Option<Preferences>,
    pub(crate) styles: StyleCache,
    /// What the editors show: the gallery, the document, the messages.
    pub(crate) content: Content,
    /// Whether the frame-time overlay is shown.
    pub(crate) overlay: OverlaySwitch,
    /// The fonts text is laid out with; the renderers draw glyphs from the same ones.
    pub(crate) fonts: Fonts,
    /// How many times fonts were added since start-up: windows and renderers take the new
    /// collection when it changes.
    fonts_revision: u64,
    /// The text of the shortcuts the menus show.
    pub(crate) labels: ShortcutLabels,
    /// The keymap's revision the labels were read from.
    labels_revision: u64,
    /// Turns input events into actions, through the contexts under the pointer.
    pub(crate) keymap: Keymap,
    pub(crate) input_settings: InputSettings,
    /// Reused for the chain of contexts of each event.
    pub(crate) chain: Vec<Context>,
    /// The origin of the interface's time (`Input::set_time`).
    pub(crate) started: Instant,
    /// The language of the interface, and where it comes from.
    pub(crate) language: LanguageSetting,
    /// The backup option and the recent documents.
    pub(crate) files: FileOptions,
    /// What a file command waits for.
    pub(crate) flow: Flow,
    /// The question about the document's changes, while it shows.
    pub(crate) question: Option<Question>,
    /// The splash screen, while it shows.
    pub(crate) splash: Option<SplashShown>,
    /// The document's title, as the bars and the system show it ([`Interface::refresh_title`]).
    pub(crate) title: String,
    /// What the title was made from: the document's generation, file and changes.
    title_of: Option<(u64, Option<PathBuf>, bool)>,
}

/// The question asked before a document with changes goes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Question {
    /// The main window showing it: the one whose command asked.
    pub(crate) window: koebi_platform::WindowId,
    /// Its title.
    pub(crate) title: String,
    /// Its message.
    pub(crate) message: String,
}

/// The splash screen showing, and where.
#[derive(Clone, Debug)]
pub(crate) struct SplashShown {
    /// The main window showing it.
    pub(crate) window: koebi_platform::WindowId,
    /// Its state.
    pub(crate) splash: Splash,
    /// The revision of the recent documents it shows ([`crate::files::FileOptions`]).
    pub(crate) revision: u64,
}

impl Interface {
    /// Restores the saved design state, then applies the command line's design changes. Returns
    /// the interface and the workspace of the main window with its editors.
    pub(crate) fn new(
        context: &AppContext,
        options: &Options,
        fonts: Fonts,
    ) -> Result<(Self, Workspace, Editors), AppError> {
        let directory = data_directory(|| context.preferences_dir(), options);
        let mut files = FileOptions::load(directory.as_deref());
        // The user's own profile tells the system that Koebi opens its documents; a scratch
        // data directory or an automated run leaves the system alone.
        files.offer_association(
            cfg!(windows) && options.data_dir.is_none() && options.frames.is_none(),
        );
        let (design, mut store) = restored_design(directory.as_deref(), options)?;
        // Changes asked on the command line, an imported theme above all, are kept at once.
        if let Some(store) = &mut store {
            let result = store.save(&design);
            report_save(store, result);
        }
        let mut keymap = Keymap::new(&actions::GROUPS)
            .map_err(|error| AppError::new(exit_code::FAILURE, format!("shortcuts: {error}")))?;
        let mut preferences = directory
            .as_deref()
            .map(|directory| Preferences::new(directory, !options.untitled));
        let (workspace, editors) = preferences
            .as_mut()
            .and_then(Preferences::load_workspace)
            .unwrap_or_else(editors::default_workspace);
        if let Some(preferences) = &mut preferences {
            preferences.load_shortcuts(&mut keymap);
        }
        let language = LanguageSetting::new(
            directory.as_deref(),
            context.preferred_locales(),
            options.language.as_deref().and_then(koebi_i18n::find),
        );
        language.apply();
        let labels = ShortcutLabels::read(&keymap);
        let interface = Self {
            styles: StyleCache::new(&design),
            design,
            store,
            preferences,
            content: Content::new(),
            overlay: OverlaySwitch::new(options.shows_frame_times()),
            fonts,
            fonts_revision: 0,
            labels,
            labels_revision: keymap.revision(),
            keymap,
            input_settings: InputSettings::default(),
            chain: Vec::new(),
            started: Instant::now(),
            language,
            files,
            flow: Flow::default(),
            question: None,
            splash: None,
            title: String::new(),
            title_of: None,
        };
        Ok((interface, workspace, editors))
    }

    /// Makes the document's title again when what it shows changed: its name, or "Untitled"
    /// before its first save, marked while it has changes not saved. Returns whether it
    /// changed.
    pub(crate) fn refresh_title(&mut self) -> bool {
        let document = &self.content.document;
        let (generation, changed) = (document.generation(), document.is_changed());
        let same = self.title_of.as_ref().is_some_and(|(made, path, was)| {
            *made == generation && path.as_deref() == document.path() && *was == changed
        });
        if !same {
            let name = document
                .name()
                .unwrap_or_else(|| koebi_i18n::tr("Untitled").to_owned());
            self.title = if changed {
                koebi_i18n::fill(
                    koebi_i18n::tr("{document} (changed)"),
                    &[("document", &name)],
                )
            } else {
                name
            };
            self.title_of = Some((generation, document.path().map(Path::to_owned), changed));
        }
        !same
    }

    /// Reads the input settings from their tokens: a theme or the user may change them.
    pub(crate) fn update_input_settings(&mut self) {
        self.input_settings = InputSettings {
            drag_threshold: self.design.get(semantic::INPUT_DRAG_THRESHOLD),
            double_click_time: self.design.get(semantic::INPUT_DOUBLE_CLICK_TIME),
        };
    }

    /// Reads the menus' shortcut labels again once the keymap changed: the shortcut editor
    /// changes it.
    pub(crate) fn refresh_labels(&mut self) {
        if self.labels_revision != self.keymap.revision() {
            self.labels = ShortcutLabels::read(&self.keymap);
            self.labels_revision = self.keymap.revision();
        }
    }

    /// Shows or hides the frame-time overlay.
    pub(crate) fn toggle_frame_times(&mut self) {
        self.overlay.toggle();
    }

    /// The revision of what every window shows: the design system and the shared state drawn
    /// over it (the frame-time overlay). A window drawn at another revision draws again, even
    /// when the change came from another window. Both counts only grow, so their sum changes
    /// whenever either does.
    pub(crate) fn revision(&self) -> u64 {
        self.design.revision()
            + self.overlay.changes()
            + self.fonts_revision
            + koebi_i18n::revision()
            + self.content.document.revision()
            + self.content.picking.revision()
    }

    /// Adds `font` to `family`, as a fallback for the characters other fonts lack when
    /// `fallback`; every window and renderer takes the new collection on its next frame.
    pub(crate) fn add_font(&mut self, family: &str, font: koebi_text::Font, fallback: bool) {
        let id = self.fonts.add(family, font);
        if fallback {
            self.fonts.add_fallback(id);
        }
        self.fonts_revision += 1;
    }

    /// The revision of the fonts ([`Self::add_font`]).
    pub(crate) fn fonts_revision(&self) -> u64 {
        self.fonts_revision
    }

    /// The time since the interface started: the time scale of `Input::set_time`.
    pub(crate) fn now(&self) -> Duration {
        self.started.elapsed()
    }

    /// `true` while changes wait for [`Self::save_if_due`].
    pub(crate) fn has_unsaved_changes(&self, workspace: &Workspace, editors: &Editors) -> bool {
        self.store
            .as_ref()
            .is_some_and(|store| store.is_dirty(&self.design))
            || self.preferences.as_ref().is_some_and(|preferences| {
                preferences.is_dirty(workspace, editors)
                    || preferences.shortcuts_changed(&self.keymap)
            })
    }

    /// Saves the design state once changes have settled: one write per pause while a field
    /// drags, not one per frame.
    pub(crate) fn save_if_due(&mut self, workspace: &Workspace, editors: &Editors) {
        if let Some(store) = &mut self.store {
            let result = store.save_if_due(&self.design, Instant::now());
            report_save(store, result);
        }
        if let Some(preferences) = &mut self.preferences {
            preferences.save_if_due(workspace, editors, Instant::now());
            preferences.save_shortcuts_if_changed(&self.keymap);
        }
    }

    /// Saves now if anything changed: before quitting or going to the background.
    pub(crate) fn save(&mut self, workspace: &Workspace, editors: &Editors) {
        if let Some(store) = &mut self.store {
            let result = store.save(&self.design);
            report_save(store, result);
        }
        if let Some(preferences) = &mut self.preferences {
            preferences.save(workspace, editors, &self.keymap);
        }
    }
}

/// Where the design state, the workspace and the shortcuts are saved: the command line's
/// directory, else the platform's preferences directory; `None` when there is none.
/// Writes the exports the command line asks for, from the saved design state with the command
/// line's changes on top, and saves nothing: a command, run before SDL video starts (#85).
///
/// # Errors
///
/// A usage error for a change the design refuses, a failure for a file that cannot be written.
pub(crate) fn export(options: &Options) -> Result<(), AppError> {
    let directory = data_directory(koebi_platform::preferences_dir, options);
    let (design, _) = restored_design(directory.as_deref(), options)?;
    design_options::export(&design, options)
        .map_err(|message| AppError::new(exit_code::FAILURE, message))
}

/// The design system with the state saved in `directory` restored, then the command line's
/// changes applied; with the store it was restored from.
fn restored_design(
    directory: Option<&Path>,
    options: &Options,
) -> Result<(DesignSystem, Option<Store>), AppError> {
    let mut design = DesignSystem::new(&koebi_tokens::KOEBI)
        .map_err(|error| AppError::new(exit_code::FAILURE, format!("design system: {error}")))?;
    let store = directory.map(|directory| open_store(directory, &mut design));
    design_options::apply(&mut design, options)
        .map_err(|message| AppError::new(exit_code::USAGE, message))?;
    koebi_core::info!("{}", design_options::summary(&design));
    Ok((design, store))
}

/// Where the design state is kept: the directory of `--data-dir`, else the platform's
/// preferences directory, asked for only then (finding it creates it).
fn data_directory(
    preferences: impl FnOnce() -> Result<PathBuf, PlatformError>,
    options: &Options,
) -> Option<PathBuf> {
    match &options.data_dir {
        Some(directory) => Some(directory.clone()),
        None => match preferences() {
            Ok(directory) => Some(directory),
            Err(error) => {
                koebi_core::warn!("no preferences directory ({error}): changes will not be saved");
                None
            }
        },
    }
}

/// Opens the store in `directory` and restores the saved state into `design`.
fn open_store(directory: &Path, design: &mut DesignSystem) -> Store {
    let mut store = Store::new(directory);
    match store.load(design) {
        Ok(Some(report)) => {
            for skipped in &report.skipped {
                koebi_core::warn!("design: {skipped}");
            }
            koebi_core::info!("design restored from {}", store.path().display());
        }
        Ok(None) => koebi_core::info!("design: nothing saved yet in {}", store.path().display()),
        Err(error) => koebi_core::warn!(
            "design: cannot restore {} ({error}); starting from the built-in themes",
            store.path().display()
        ),
    }
    store
}

fn report_save(store: &Store, result: koebi_design::Result<bool>) {
    match result {
        Ok(true) => koebi_core::info!("design saved to {}", store.path().display()),
        Ok(false) => {}
        Err(error) => koebi_core::warn!("cannot save the design: {error}"),
    }
}
