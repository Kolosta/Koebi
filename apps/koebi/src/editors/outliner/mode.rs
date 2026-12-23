//! An Outliner's display mode: the document by its collections or by its stacks of layers,
//! chosen in the top bar ([`super::bar`]), per editor, and saved with the workspace.

use koebi_i18n::n_;
use koebi_icons::IconId;

use super::rows::Layout;

/// How an Outliner shows the document.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Mode {
    /// By collections: the project, its collections and their members, the objects in none,
    /// the pages; objects nest under their parents and groups.
    #[default]
    Collections,
    /// By stacks: each page and the layers of its stack, top first; groups nest their own.
    Layers,
}

impl Mode {
    /// Every mode, in the order the top bar lists them.
    pub(crate) const ALL: [Self; 2] = [Self::Collections, Self::Layers];

    /// Its name, to translate.
    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Collections => n_!("Collections"),
            Self::Layers => n_!("Layers"),
        }
    }

    /// What it shows, to translate.
    pub(crate) const fn tooltip(self) -> &'static str {
        match self {
            Self::Collections => {
                n_!("Shows the objects by their collections, under their parents and groups.")
            }
            Self::Layers => {
                n_!("Shows each page's stack of layers, top first, groups nesting theirs.")
            }
        }
    }

    /// Its icon.
    pub(crate) const fn icon(self) -> IconId {
        match self {
            Self::Collections => koebi_icons::objects::FOLDER,
            Self::Layers => koebi_icons::objects::LAYER,
        }
    }

    /// Its stable name in saved files.
    pub(crate) const fn key(self) -> &'static str {
        match self {
            Self::Collections => "collections",
            Self::Layers => "layers",
        }
    }

    /// The mode saved as `key`.
    pub(crate) fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.key() == key)
    }

    /// How its rows are built, with collections or without them (the filter's).
    pub(crate) const fn layout(self, collections: bool) -> Layout {
        match (self, collections) {
            (Self::Collections, true) => Layout::Collections,
            (Self::Collections, false) => Layout::Objects,
            (Self::Layers, _) => Layout::Layers,
        }
    }
}
