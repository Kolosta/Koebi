//! The splash screen's recent documents: choosing one, its buttons, the arrows through them,
//! their column or their place in one, their labels in every language, steady frames and a
//! golden image.

use std::path::PathBuf;

use super::*;
use crate::files::recent::PINNED;

/// A recent document named `name`, in the folder `maps`.
fn file(name: &str, is_pinned: bool, is_missing: bool) -> RecentFile {
    let path = PathBuf::from("maps").join(format!("{name}.koebi"));
    RecentFile {
        tip: path.display().to_string(),
        path,
        name: name.to_owned(),
        folder: "maps".to_owned(),
        saved: if is_missing {
            String::new()
        } else {
            "2026-12-07 10:30".to_owned()
        },
        is_pinned,
        is_missing,
    }
}

/// Forest pinned, Plan, and Lake whose file was not found.
fn three() -> Vec<RecentFile> {
    vec![
        file("Forest", true, false),
        file("Plan", false, false),
        file("Lake", false, true),
    ]
}

/// As many as the list holds: the pinned ones, then the others.
fn full() -> Vec<RecentFile> {
    (0..crate::files::KEPT)
        .map(|index| file(&format!("Map {index}"), index < PINNED, false))
        .collect()
}

/// Moves the pointer onto the recent document at `at`; returns its buttons, shown.
fn buttons_of(harness: &mut Harness, at: usize) -> (Rect, Rect) {
    let row = harness.splash.laid(Row::Recent(at));
    harness.move_to(row.center());
    harness.splash.buttons
}

#[test]
fn a_click_opens_a_recent_document_and_looks_for_one_not_found() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), three());
    let plan = harness.splash.laid(Row::Recent(1));
    assert_eq!(
        harness.click(plan.center()),
        Some(SplashChoice::OpenRecent(1))
    );
    let lake = harness.splash.laid(Row::Recent(2));
    let choice = harness.click(lake.center());
    assert_eq!(choice, Some(SplashChoice::Locate(2)));
    // The splash screen stays while the person looks for the file.
    assert!(choice.is_some_and(|choice| !choice.closes()));
    assert!(SplashChoice::OpenRecent(1).closes());
}

#[test]
fn the_arrows_go_through_the_recent_documents_after_the_presets() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), three());
    for _ in 0..=Preset::ALL.len() {
        harness.press(Key::Down);
    }
    assert_eq!(harness.splash.highlighted(), Some(Row::Recent(0)));
    assert_eq!(harness.press(Key::Enter), Some(SplashChoice::OpenRecent(0)));
    for _ in 0..3 {
        harness.press(Key::Down);
    }
    assert_eq!(
        harness.splash.highlighted(),
        Some(Row::Link(Link::Repository))
    );
    harness.press(Key::Up);
    assert_eq!(harness.press(Key::Enter), Some(SplashChoice::Locate(2)));
}

#[test]
fn the_buttons_of_the_row_highlighted_pin_and_remove_it_and_keep_the_splash() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), three());
    let (pin, remove) = buttons_of(&mut harness, 1);
    assert!(pin.width() > 0.0 && pin.max.x <= remove.min.x);
    // The pointer on a button keeps its row highlighted.
    harness.move_to(pin.center());
    assert_eq!(harness.splash.highlighted(), Some(Row::Recent(1)));
    let pinned = harness.click(pin.center());
    assert_eq!(pinned, Some(SplashChoice::Pin(1, true)));
    assert!(pinned.is_some_and(|choice| !choice.closes()));
    assert_eq!(
        harness.click(remove.center()),
        Some(SplashChoice::Remove(1))
    );
    // A pinned one's pin unpins it.
    let (pin, _) = buttons_of(&mut harness, 0);
    assert_eq!(
        harness.click(pin.center()),
        Some(SplashChoice::Pin(0, false))
    );
}

#[test]
fn clear_forgets_those_not_pinned_and_is_off_when_all_are() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), three());
    let clear = harness.splash.clear_at;
    assert!(clear.width() > 0.0);
    let cleared = harness.click(clear.center());
    assert_eq!(cleared, Some(SplashChoice::ClearRecent));
    assert!(cleared.is_some_and(|choice| !choice.closes()));
    harness.splash.set_recent(vec![file("Forest", true, false)]);
    harness.frame();
    assert_eq!(harness.click(clear.center()), None);
}

#[test]
fn pinning_is_off_when_as_many_are_pinned_as_can_be() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), full());
    // The arrows bring a row into view, its buttons shown: the first one not pinned...
    let buttons_by_arrows = |harness: &mut Harness, at: usize| {
        while harness.splash.highlighted() != Some(Row::Recent(at)) {
            let key = match harness.splash.highlighted() {
                Some(Row::Recent(lit)) if lit > at => Key::Up,
                _ => Key::Down,
            };
            harness.press(key);
        }
        harness.frame();
        harness.splash.buttons
    };
    let (pin, _) = buttons_by_arrows(&mut harness, PINNED);
    assert_eq!(harness.click(pin.center()), None);
    // ...and the first one, which unpinning still works for.
    let (pin, _) = buttons_by_arrows(&mut harness, 0);
    assert_eq!(
        harness.click(pin.center()),
        Some(SplashChoice::Pin(0, false))
    );
}

#[test]
fn a_new_list_gives_the_highlight_to_the_document_in_its_place() {
    let mut splash = Splash::new(three());
    splash.highlighted = splash.index_of(Row::Recent(1));
    // Plan removed: Lake takes its place.
    splash.set_recent(vec![file("Forest", true, false), file("Lake", false, true)]);
    assert_eq!(splash.highlighted(), Some(Row::Recent(1)));
    assert_eq!(splash.laid.len(), splash.rows());
    // The last one removed: the one before it.
    splash.set_recent(vec![file("Forest", true, false)]);
    assert_eq!(splash.highlighted(), Some(Row::Recent(0)));
    splash.set_recent(Vec::new());
    assert_eq!(splash.highlighted(), None);
    // A link keeps the highlight, wherever the list puts it.
    splash.highlighted = splash.index_of(Row::Link(Link::Documentation));
    splash.set_recent(three());
    assert_eq!(splash.highlighted(), Some(Row::Link(Link::Documentation)));
}

#[test]
fn a_document_pinned_or_unpinned_keeps_the_highlight() {
    let mut splash = Splash::new(vec![
        file("Forest", true, false),
        file("Map", true, false),
        file("Plan", false, false),
    ]);
    splash.highlighted = splash.index_of(Row::Recent(0));
    // Forest unpinned: first of the others, after Map.
    splash.set_recent(vec![
        file("Map", true, false),
        file("Forest", false, false),
        file("Plan", false, false),
    ]);
    assert_eq!(splash.highlighted(), Some(Row::Recent(1)));
}

#[test]
fn a_choice_names_the_recent_document_it_is_about() {
    for (choice, at) in [
        (SplashChoice::OpenRecent(2), Some(2)),
        (SplashChoice::Locate(1), Some(1)),
        (SplashChoice::Pin(0, true), Some(0)),
        (SplashChoice::Remove(3), Some(3)),
        (SplashChoice::ClearRecent, None),
        (SplashChoice::Open(Link::Repository), None),
        (SplashChoice::Close, None),
    ] {
        assert_eq!(choice.recent(), at, "{choice:?}");
    }
    let splash = Splash::new(three());
    let at = SplashChoice::Locate(2).recent().unwrap();
    assert_eq!(
        splash.recent_file(at).map(|file| file.name.as_str()),
        Some("Lake")
    );
}

#[test]
fn in_one_column_the_first_recent_document_brings_its_title_along() {
    let mut harness = Harness::with(Vec2::new(320.0, 240.0), three());
    // From the links up: each row scrolls in from above.
    while harness.splash.highlighted() != Some(Row::Recent(0)) {
        harness.press(Key::Up);
        harness.frame();
    }
    let style = SplashStyle::resolve(&harness.design);
    let top = harness.panel().min.y + style.band_height;
    let clear = harness.splash.clear_at;
    assert!(clear.min.y >= top - 0.5, "{clear:?} below {top}");
}

#[test]
fn recent_files_is_a_column_beside_new_file_or_follows_it() {
    let harness = Harness::with(Vec2::new(960.0, 680.0), three());
    let first = harness.splash.laid(Row::Recent(0));
    assert!(first.min.x > harness.splash.sizes_at.max.x, "{first:?}");
    assert!(harness.splash.list.is_some());
    let harness = Harness::with(Vec2::new(320.0, 480.0), three());
    let first = harness.splash.laid(Row::Recent(0));
    assert!(first.min.y > harness.splash.sizes_at.max.y, "{first:?}");
    assert_eq!(
        first.min.x,
        harness.splash.laid(Row::Preset(Preset::General)).min.x
    );
    assert!(harness.splash.list.is_none());
}

#[test]
fn the_arrows_scroll_the_list_in_its_column() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), full());
    let list = harness.splash.list.expect("two columns");
    // From the end: the links, then the last recent document, below the list's end.
    for _ in 0..3 {
        harness.press(Key::Up);
    }
    harness.frame();
    let last = harness.splash.laid(Row::Recent(crate::files::KEPT - 1));
    assert!(
        last.max.y <= list.max.y + 0.5 && last.min.y >= list.min.y - 0.5,
        "{last:?} in {list:?}"
    );
    // The panel did not move: only the list scrolled.
    assert_eq!(harness.splash.list, Some(list));
}

#[test]
fn no_label_is_cut_with_recent_documents_in_any_language() {
    for language in koebi_i18n::languages() {
        koebi_i18n::with_language(language, || {
            let mut harness = Harness::with(Vec2::new(960.0, 680.0), three());
            buttons_of(&mut harness, 2);
            harness.frame();
            let cut: Vec<String> = harness
                .state
                .truncated_labels()
                .map(str::to_owned)
                .collect();
            assert!(cut.is_empty(), "{}: {cut:?}", language.code());
        });
    }
}

#[test]
fn a_steady_frame_with_recent_documents_allocates_nothing() {
    let mut harness = Harness::with(Vec2::new(960.0, 680.0), full());
    let row = harness.splash.laid(Row::Recent(1));
    for step in 0..3 {
        match step {
            1 => {
                harness.move_to(row.center());
            }
            2 => {
                harness.press(Key::Up);
            }
            _ => {}
        }
        for _ in 0..10 {
            harness.frame();
        }
        let (count, _) = koebi_testkit::allocations(|| harness.frame());
        assert_eq!(count, 0, "allocations in a steady frame, step {step}");
    }
}

#[test]
fn golden_splash_recent() {
    let mut harness = Harness::with(Vec2::new(320.0, 240.0), three());
    // Lake, not found, highlighted with its buttons; Forest pinned above it.
    for _ in 0..3 {
        harness.press(Key::Up);
    }
    harness.frame();
    crate::editors::golden::assert_scene_golden(
        &harness.scene,
        background(&harness),
        "splash_recent",
    );
}
