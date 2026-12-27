//! The Document tab (#380, part 5): shown whatever is active, how the document is set up
//! chosen in one undo step each, the print technique for print only, the lengths of every
//! field counted in the unit the document is set up in; its steady frames, its labels and its
//! image.

use koebi_doc::{ColorMode, PrintTechnique, Setup, UnitSystem};

use super::super::Tab;
use super::super::document::ids as document_ids;
use super::*;

/// The unit system's dropdown.
fn units() -> WidgetId {
    ID.with(ids::UNITS).with(document_ids::UNITS)
}

/// The color mode's button `index`: RGB, then CMYK.
fn color_mode(index: u64) -> WidgetId {
    ID.with(ids::COLOR)
        .with(document_ids::COLOR_MODE)
        .with(index)
}

/// The print technique's dropdown.
fn print() -> WidgetId {
    ID.with(ids::COLOR).with(document_ids::PRINT)
}

/// A Properties editor `height` high in the Document tab of [`document`]'s, set up as `setup`,
/// nothing active.
fn in_document_tab(setup: Setup, height: f32) -> Harness {
    let (mut document, _) = document(0);
    document.select(Selection::default(), "Deselect");
    ops::set_setup(&mut document, setup).unwrap();
    let mut harness = Harness::sized(document, height);
    harness.view.tab = Tab::Document;
    // The first frame of a tab measures its height, the next lays it out.
    harness.frame();
    harness.frame();
    harness
}

#[test]
fn the_document_tab_shows_with_nothing_active_and_sets_the_document_up_in_steps() {
    let mut harness = in_document_tab(Setup::default(), 480.0);
    assert_eq!(harness.document().selection().active(), None);
    // For screens: no print technique.
    assert!(harness.state.widget_rect(print()).is_none());
    let steps = harness.steps();
    harness.choose(units(), 1);
    assert_eq!(harness.document().setup().units, UnitSystem::Imperial);
    assert_eq!(harness.last_step(), Some("Unit System"));
    harness.click(color_mode(1));
    assert_eq!(harness.document().setup().color_mode, ColorMode::Cmyk);
    assert_eq!(harness.last_step(), Some("Color Mode"));
    // For print, the inks it is printed in.
    harness.choose(print(), 2);
    assert_eq!(
        harness.document().setup().print_technique,
        PrintTechnique::Spot
    );
    assert_eq!(harness.last_step(), Some("Print Technique"));
    // The same choice again is no step.
    harness.click(color_mode(1));
    assert_eq!(harness.steps(), steps + 3);
    // Undone, as it was; the print technique goes with print.
    for _ in 0..3 {
        assert!(harness.session.undo().unwrap());
    }
    harness.frame();
    assert_eq!(harness.document().setup(), Setup::default());
    assert!(harness.state.widget_rect(print()).is_none());
}

#[test]
fn what_the_document_s_module_pins_shows_and_does_not_change() {
    let mut harness = in_document_tab(Setup::default(), 480.0);
    harness.capabilities = Capabilities {
        is_unit_pinned: true,
        is_color_mode_pinned: true,
    };
    harness.frame();
    let steps = harness.steps();
    harness.choose(units(), 1);
    harness.click(color_mode(1));
    assert_eq!(harness.document().setup(), Setup::default());
    assert_eq!(harness.steps(), steps);
    // The menu of the unit system does not open: nothing to choose.
    assert!(!harness.view.setup[0].is_open());
    // Each says why, the pointer resting on it.
    for control in [units(), color_mode(1)] {
        let at = harness.rect_of(control).center();
        harness.input.pointer_moved(at);
        for _ in 0..60 {
            harness
                .input
                .set_time(harness.input.time() + Duration::from_millis(16));
            harness.frame();
        }
        assert_eq!(harness.state.tooltip_shown(), Some(control));
    }
    // Pinned in CMYK, the print technique still changes.
    let mut harness = in_document_tab(
        Setup {
            color_mode: ColorMode::Cmyk,
            ..Setup::default()
        },
        480.0,
    );
    harness.capabilities = Capabilities {
        is_color_mode_pinned: true,
        ..Capabilities::CORE
    };
    harness.frame();
    harness.click(color_mode(0));
    assert_eq!(harness.document().setup().color_mode, ColorMode::Cmyk);
    harness.choose(print(), 2);
    assert_eq!(
        harness.document().setup().print_technique,
        PrintTechnique::Spot
    );
    // The unit system is not pinned: it changes.
    harness.choose(units(), 1);
    assert_eq!(harness.document().setup().units, UnitSystem::Imperial);
}

#[test]
fn the_print_technique_s_menu_closes_with_its_row() {
    let mut harness = in_document_tab(Setup::default(), 480.0);
    harness.click(color_mode(1));
    harness.click(print());
    assert!(harness.view.setup[1].is_open());
    // Undone back to RGB, the menu open: it goes with its row, and stays closed for print.
    assert!(harness.session.undo().unwrap());
    harness.frame();
    assert!(!harness.view.setup[1].is_open());
    assert!(harness.session.redo().unwrap());
    harness.frame();
    assert!(!harness.view.setup[1].is_open());
}

#[test]
fn an_object_shows_its_header_in_its_tabs_and_none_in_the_document_tab() {
    let (document, [square, _]) = document(0);
    let mut harness = Harness::new(document);
    let name = ID.with(ids::NAME);
    assert!(harness.state.widget_rect(name).is_some());
    harness.view.tab = Tab::Document;
    harness.frame();
    harness.frame();
    assert!(harness.state.widget_rect(name).is_none());
    assert!(harness.state.widget_rect(units()).is_some());
    // Back in the Object tab, the header names the object again.
    harness.view.tab = Tab::Object;
    harness.frame();
    assert_eq!(harness.view.name.text, harness.name(square));
}

#[test]
fn lengths_show_and_read_in_the_unit_the_document_is_set_up_in() {
    let (mut document, [square, _]) = document(0);
    let inches = Setup {
        units: UnitSystem::Imperial,
        ..Setup::default()
    };
    ops::set_setup(&mut document, inches).unwrap();
    let mut harness = Harness::new(document);
    // A bare number counts in inches, a number with its unit in that unit.
    harness.type_in(field(0), "1");
    assert!((harness.local(square).location.x - 25.4).abs() < 1e-9);
    harness.type_in(field(1), "10mm");
    assert!((harness.local(square).location.y - 10.0).abs() < 1e-9);
    // In points, 72 an inch.
    let points = Setup {
        units: UnitSystem::Typographic,
        ..Setup::default()
    };
    ops::set_setup(harness.session.document_mut().unwrap(), points).unwrap();
    harness.type_in(field(0), "36");
    assert!((harness.local(square).location.x - 12.7).abs() < 1e-9);
}

#[test]
fn a_steady_frame_of_the_document_tab_allocates_nothing() {
    let print = Setup {
        color_mode: ColorMode::Cmyk,
        ..Setup::default()
    };
    let mut harness = in_document_tab(print, 480.0);
    for _ in 0..3 {
        harness.frame();
    }
    let (count, ()) = koebi_testkit::allocations(|| harness.frame());
    assert_eq!(
        count, 0,
        "a steady frame of the Document tab allocates nothing"
    );
}

#[test]
fn the_document_tab_cuts_no_label_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let print = Setup {
                color_mode: ColorMode::Cmyk,
                print_technique: PrintTechnique::ProcessAndSpot,
                ..Setup::default()
            };
            let mut harness = in_document_tab(print, 480.0);
            harness.frame();
            let cut: Vec<_> = harness.state.truncated_labels().collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn the_document_tab_golden() {
    // For print in process and spot inks, in inches.
    let print = Setup {
        units: UnitSystem::Imperial,
        color_mode: ColorMode::Cmyk,
        print_technique: PrintTechnique::ProcessAndSpot,
    };
    let mut harness = in_document_tab(print, 240.0);
    harness.frame();
    assert_golden(&mut harness, "properties_document");
}
