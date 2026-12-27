//! Tests of the open document: new ones (of a module too), previews, saves and opens.

use koebi_doc::ops::Shape;
use koebi_doc::{ColorMode, Edit};
use koebi_geom::{Point, Vector};

use super::*;

fn directory(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("koebi-document-{name}-{}", std::process::id()));
    std::fs::remove_dir_all(&dir).ok();
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn a_new_document_s_page_takes_the_size_asked_with_nothing_to_undo() {
    let mut state = DocumentState::new();
    let size = |state: &mut DocumentState| {
        let pages = state.pages();
        assert_eq!(pages.len(), 1);
        pages[0].size()
    };
    assert_eq!(size(&mut state), NEW_PAGE);
    let start = |page| Start {
        page,
        ..Start::CORE
    };
    for (_, asked) in PAGE_SIZES {
        state.renew(start(asked), "");
        assert!((size(&mut state) - asked).length() < 1e-9);
        assert!(!state.is_changed());
        assert_eq!(state.session().document().undo_labels().count(), 0);
    }
    // A size no page can have leaves it A4 landscape.
    state.renew(start(Vector::new(0.0, 210.0)), "");
    assert_eq!(size(&mut state), NEW_PAGE);
    assert_eq!(state.session().document().undo_labels().count(), 0);
}

#[test]
fn rows_get_an_object_s_preview_and_a_paint_s_vignette() {
    let mut state = DocumentState::new();
    let document = state.session().document();
    let page = ops::pages(document).next().expect("a page");
    let stack = ops::page_stack(document, page).expect("a stack");
    let square = state
        .session_mut()
        .run("Add", |document| {
            ops::add_shape(document, stack, Shape::Rectangle(Vector::new(10.0, 10.0)))
        })
        .unwrap();
    let fill = ops::paints(state.session().document(), square)
        .next()
        .expect("a shape comes with a fill");
    let mut previews = Previews::default();
    previews.begin_frame();
    let extent = koebi_core::Extent::new(32, 32);
    previews.show(square, extent);
    previews.show(fill, extent);
    state.previews(&mut previews);
    let preview = previews.program_of(square).expect("the square's preview");
    assert_eq!(preview.page(), square);
    let vignette = previews.program_of(fill).expect("the fill's vignette");
    assert_eq!(vignette.page(), fill);
    assert_eq!(vignette.size(), Vector::new(24.0, 24.0));
}

#[test]
fn a_new_document_shows_its_a4_page_and_keeps_its_program() {
    let mut state = DocumentState::new();
    assert_eq!(
        state.page(),
        Some(Rect::new(Point::ORIGIN, Point::new(297.0, 210.0)))
    );
    let first = Arc::clone(&state.pages()[0]);
    let again = Arc::clone(&state.pages()[0]);
    // Unchanged, the document's program is not made again.
    assert!(Arc::ptr_eq(&first, &again));
    assert_eq!(state.name(), None);
    assert!(!state.is_changed());
}

#[test]
fn a_document_saved_opens_again_unchanged() {
    let dir = directory("save");
    let path = dir.join("Plan.koebi");
    let mut state = DocumentState::new();
    // A change: the page goes.
    let page = state
        .session()
        .document()
        .graph()
        .nodes()
        .next()
        .map(koebi_doc::Node::id);
    state
        .session_mut()
        .run("Change", |document| {
            document.apply(Edit::Rename {
                node: page.unwrap(),
                name: "Sheet".into(),
            })
        })
        .unwrap();
    assert!(state.is_changed());
    state.save(&path, true, None).unwrap();
    assert!(!state.is_changed());
    assert_eq!(state.name().as_deref(), Some("Plan"));
    assert_eq!(state.meta.name, "Plan");
    assert!(state.meta.created > 0);
    // Saved again, with a preview: the first version is the backup.
    state.save(&path, true, Some(vec![1, 2, 3])).unwrap();
    assert!(with_suffix(&path, ".bak").exists());
    let mut opened = DocumentState::new();
    let generation = opened.generation();
    let issues = opened.open(&path).unwrap();
    assert!(issues.is_empty(), "{issues:?}");
    assert_eq!(opened.generation(), generation + 1);
    assert_eq!(
        opened.session().document().content(),
        state.session().document().content()
    );
    assert!(!opened.is_changed());
    assert_eq!(opened.path(), Some(path.as_path()));
    assert_eq!(opened.preview(), Some(&[1_u8, 2, 3][..]));
    let (zone, _) = opened.preview_zone().expect("the first page");
    assert_eq!(zone, Rect::new(Point::ORIGIN, Point::new(297.0, 210.0)));
    // A file that is not a document leaves the open one as it was.
    let other = dir.join("notes.koebi");
    std::fs::write(&other, b"not a document").unwrap();
    assert!(matches!(
        opened.open(&other),
        Err(OpenError::File(FileError::NotKoebi))
    ));
    assert_eq!(opened.path(), Some(path.as_path()));
    assert!(matches!(
        opened.open(&dir.join("missing.koebi")),
        Err(OpenError::Io(_))
    ));
    // A new preview zone is a change, which a save keeps.
    let zone = PreviewZone::Rect(Rect::new(Point::new(10.0, 10.0), Point::new(50.0, 40.0)));
    opened.set_zone(zone);
    assert!(opened.is_changed());
    assert_eq!(
        opened.preview_zone().map(|(rect, _)| rect),
        Some(Rect::new(Point::new(10.0, 10.0), Point::new(50.0, 40.0)))
    );
    opened.save(&path, false, None).unwrap();
    assert!(!opened.is_changed());
    let mut again = DocumentState::new();
    again.open(&path).unwrap();
    assert_eq!(again.zone(), zone);
    opened.renew(Start::CORE, "");
    assert_eq!(opened.path(), None);
    assert_eq!(opened.generation(), generation + 2);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_new_document_of_a_module_starts_as_it_says_with_nothing_to_undo() {
    let mut state = DocumentState::new();
    for module in modules::ALL {
        let start = module.new_document();
        state.renew(start, module.info().id);
        let pages = state.pages();
        assert_eq!(pages.len(), 1);
        assert!((pages[0].size() - start.page).length() < 1e-9);
        let setup = state.session().document().setup();
        assert_eq!(
            (setup.units, setup.color_mode),
            (start.units, start.color_mode)
        );
        assert!(!state.is_changed());
        assert_eq!(state.session().document().undo_labels().count(), 0);
        assert_eq!(
            state.module().map(|module| module.info().id),
            Some(module.info().id)
        );
        assert_eq!(state.capabilities(), module.capabilities());
        assert_eq!(state.missing_module(), None);
    }
    // The Classic mode: no module, nothing pinned.
    state.renew(Start::CORE, "");
    assert!(state.module().is_none());
    assert_eq!(state.capabilities(), Capabilities::CORE);
    assert_eq!(state.session().document().setup(), Setup::default());
}

#[test]
fn a_document_keeps_its_module_in_its_file_even_one_this_version_has_not() {
    let dir = directory("module");
    let path = dir.join("Map.koebi");
    let mut state = DocumentState::new();
    let iof = modules::ALL[0];
    state.renew(iof.new_document(), iof.info().id);
    state.save(&path, false, None).unwrap();
    let mut opened = DocumentState::new();
    opened.open(&path).unwrap();
    assert_eq!(
        opened.module().map(|module| module.info().id),
        Some(iof.info().id)
    );
    assert!(opened.capabilities().is_color_mode_pinned);
    // A module of another version: the Classic mode, its id kept from save to save.
    state.renew(Start::CORE, "cartes");
    assert_eq!(state.missing_module(), Some("cartes"));
    state.save(&path, false, None).unwrap();
    opened.open(&path).unwrap();
    assert!(opened.module().is_none());
    assert_eq!(opened.capabilities(), Capabilities::CORE);
    assert_eq!(opened.missing_module(), Some("cartes"));
    opened.save(&path, false, None).unwrap();
    let mut again = DocumentState::new();
    again.open(&path).unwrap();
    assert_eq!(again.missing_module(), Some("cartes"));
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn a_pin_holds_while_the_document_has_the_module_s_value() {
    let mut state = DocumentState::new();
    let iof = modules::ALL[0];
    state.renew(iof.new_document(), iof.info().id);
    assert!(state.capabilities().is_color_mode_pinned);
    // As a file of another version may hold it: in RGB, the color mode can go back to CMYK.
    let rgb = Setup {
        color_mode: ColorMode::Rgb,
        ..state.session().document().setup()
    };
    state
        .session_mut()
        .run("Document Setup", |document| ops::set_setup(document, rgb))
        .unwrap();
    assert!(!state.capabilities().is_color_mode_pinned);
}
