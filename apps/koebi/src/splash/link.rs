//! The splash screen's links: the project's repository and its documentation, opened in the
//! system's browser.

use koebi_i18n::tr;

/// A link of the splash screen.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Link {
    /// The project's repository.
    Repository,
    /// The project's documentation.
    Documentation,
}

impl Link {
    /// Every link, in the order they show.
    pub(crate) const ALL: [Self; 2] = [Self::Repository, Self::Documentation];

    /// Its text, in the current language.
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Repository => tr("Repository"),
            Self::Documentation => tr("Documentation"),
        }
    }

    /// Where it leads.
    pub(crate) const fn url(self) -> &'static str {
        match self {
            Self::Repository => env!("CARGO_PKG_REPOSITORY"),
            Self::Documentation => concat!(env!("CARGO_PKG_REPOSITORY"), "/tree/main/docs"),
        }
    }
}
