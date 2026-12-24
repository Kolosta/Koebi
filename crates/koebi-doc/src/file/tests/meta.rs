//! The document's setup in the `META` section: names a newer version wrote take their
//! defaults, reported.

use super::super::*;
use super::{copy, file_of, keep, rich, with_section};

#[test]
fn a_setup_named_by_a_newer_version_takes_its_default_and_is_reported() {
    let bytes = write(&file_of(rich()));
    let newer = with_section(&bytes, META, |record| {
        copy(record, &|writer, field| match field.name {
            "units" => writer.text("units", "cubits"),
            "print-technique" => writer.text("print-technique", "letterpress"),
            _ => keep(writer, field),
        })
    });
    let (file, issues) = read(&newer).expect("a document");
    let setup = file.document.setup();
    assert_eq!(setup.units, UnitSystem::Metric);
    assert_eq!(setup.color_mode, ColorMode::Cmyk);
    assert_eq!(setup.print_technique, PrintTechnique::Process);
    assert_eq!(
        issues,
        [
            Issue::UnknownVariant {
                at: "META.units".into(),
                id: "cubits".into(),
            },
            Issue::UnknownVariant {
                at: "META.print-technique".into(),
                id: "letterpress".into(),
            },
        ]
    );
}
