//! `.koebi` files kept from every format version (`tests/files/`): each still opens, without
//! an issue, to the document it was written from ([`samples`]). `KOEBI_BLESS=1` writes the
//! current version's sample when it is missing; older samples are never written again.

use std::path::{Path, PathBuf};

use koebi_doc::file;

mod samples;

fn sample(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("files")
        .join(name)
}

#[test]
fn every_kept_version_opens_to_its_document() {
    for (name, expected, current) in samples::kept() {
        let path = sample(name);
        if current && !path.exists() && std::env::var_os("KOEBI_BLESS").is_some() {
            std::fs::write(&path, file::write(&expected)).expect("the sample written");
        }
        let bytes = std::fs::read(&path).unwrap_or_else(|_| {
            panic!("tests/files/{name} (KOEBI_BLESS=1 writes the current one)")
        });
        let (opened, issues) = file::read(&bytes).expect("the sample opens");
        assert_eq!(issues, [], "{name}: {issues:?}");
        assert_eq!(
            opened.document.content(),
            expected.document.content(),
            "{name}"
        );
        assert_eq!(opened.meta, expected.meta, "{name}");
        assert_eq!(opened.zone, expected.zone, "{name}");
        if current {
            // The current format's sample, written again, gives the same bytes.
            assert_eq!(file::write(&opened), bytes, "{name}");
        }
    }
}
