//! Koebi's documents in the system: on Windows, their type registered for the user at each
//! launch, with Koebi's document icon, the command that opens them and, when
//! `koebi_thumbnails.dll` is beside the executable, Explorer's thumbnail provider; all forgotten
//! when Settings › General turns it off (ADR 0031). Other systems learn the type from Koebi's
//! package (`docs/development/platforms.md`).
//!
//! [`crate::files::FileOptions`] decides when: the user's own profile registers, while a
//! scratch data directory (`--data-dir`) or an automated run (`--frames`) leaves the system
//! alone.

/// Tells the system whether Koebi opens `.koebi` documents. A failure is logged: Koebi works
/// the same without it.
pub(crate) fn apply(associate: bool) {
    #[cfg(windows)]
    windows::apply(associate);
    #[cfg(not(windows))]
    let _ = associate;
}

#[cfg(windows)]
mod windows {
    use std::path::Path;

    use koebi_i18n::tr;
    use koebi_platform::{
        DocumentType, ThumbnailProvider, register_document_type, unregister_document_type,
    };

    /// The group of the document icon among the executable's icons (`build.rs`).
    const DOCUMENT_ICON: u16 = 2;

    /// Koebi's document type, named in the interface's language, its thumbnails drawn by
    /// `library` when there is one.
    fn document_type(library: Option<&Path>) -> DocumentType<'_> {
        DocumentType {
            extension: koebi_doc::file::EXTENSION,
            prog_id: "Kolosta.Koebi.Document",
            name: tr("Koebi Document"),
            mime_type: "application/x-koebi",
            icon: DOCUMENT_ICON,
            thumbnails: Some(ThumbnailProvider {
                clsid: koebi_thumbnails::CLSID,
                name: "Koebi thumbnail provider",
                library,
            }),
        }
    }

    pub(super) fn apply(associate: bool) {
        if !associate {
            let document_type = document_type(None);
            match unregister_document_type(&document_type) {
                Ok(true) => {
                    koebi_core::info!("Windows no longer opens .koebi documents with Koebi");
                }
                Ok(false) => {}
                Err(error) => koebi_core::warn!("the .koebi type is not forgotten: {error}"),
            }
            return;
        }
        let executable = match std::env::current_exe() {
            Ok(executable) => executable,
            Err(error) => {
                koebi_core::warn!("the .koebi type is not registered: no executable ({error})");
                return;
            }
        };
        // The thumbnail provider, beside the executable when it was built or installed.
        let library = executable.with_file_name(koebi_thumbnails::LIBRARY);
        if !library.is_file() {
            koebi_core::debug!("no {}: Explorer shows no thumbnails", library.display());
        }
        let document_type = document_type(library.is_file().then_some(library.as_path()));
        match register_document_type(&document_type, &executable) {
            Ok(true) => koebi_core::info!(
                "Windows opens .koebi documents with {}",
                executable.display()
            ),
            Ok(false) => {}
            Err(error) => koebi_core::warn!("the .koebi type is not registered: {error}"),
        }
    }
}
