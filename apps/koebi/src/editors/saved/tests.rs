//! Tests of the workspace's text form: layouts, kinds, what Outliners keep, their folds, what
//! Properties editors keep.

use super::super::default_workspace;
use super::*;

#[test]
fn every_kind_s_key_reads_back_as_that_kind() {
    for kind in EditorKind::ALL {
        assert_eq!(EditorKind::from_key(kind.key()), Some(kind), "{kind:?}");
    }
}

#[test]
fn workspaces_read_back_as_they_were_written() {
    let (workspace, editors) = default_workspace();
    let text = encode(&workspace, &editors);
    assert!(text.starts_with(HEADER));
    let (restored, kinds, skipped) = decode(&text).unwrap();
    assert_eq!(restored, workspace);
    assert!(same_editors(&workspace, &kinds, &editors));
    assert_eq!(skipped, Vec::<String>::new());
}

#[test]
fn unknown_lines_and_kinds_are_skipped_and_broken_layouts_refused() {
    let text = format!("{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 sculpt\npanel x\n");
    let (workspace, editors, skipped) = decode(&text).unwrap();
    assert_eq!(workspace.layout().len(), 1);
    assert_eq!(editors.kind(EditorId::from_saved(3)), EditorKind::Viewport);
    assert_eq!(skipped.len(), 2);
    assert!(decode("area 0 0 0 1 1").is_err());
    assert!(decode(&format!("{HEADER}\narea 0 0 0 100 100\nstack 0 0 1\n")).is_err());
    assert!(decode(&format!("{HEADER}\narea 0 0 0 65536 65536\nstack 0 4 1\n")).is_err());
}

#[test]
fn what_an_outliner_keeps_reads_back_and_its_changes_count() {
    let (workspace, mut editors) = default_workspace();
    let of = |kind| {
        workspace
            .editors()
            .find(|editor| editors.kind(*editor) == kind)
            .expect("such an editor")
    };
    let (outliner, viewport) = (of(EditorKind::Outliner), of(EditorKind::Gallery));
    editors.set(viewport, EditorKind::Viewport);
    // Nothing but the defaults: no line.
    assert!(!encode(&workspace, &editors).contains("\noutliner "));
    let filter = Filter {
        kinds: Kinds::ALL.with(Kinds::PAGES, false),
        state: State::Selected,
        invert: true,
    };
    let kept = Saved {
        mode: Mode::Layers,
        filter,
        search: "cloud  a",
        sync: Some(viewport),
    };
    editors.entry(outliner).outliner.restore(kept);
    let text = encode(&workspace, &editors);
    let line = format!(
        "outliner {} layers ogc selected 1 {} cloud  a\n",
        outliner.get(),
        viewport.get()
    );
    assert!(text.contains(&line), "{text}");
    let (_, restored, skipped) = decode(&text).unwrap();
    assert_eq!(skipped, Vec::<String>::new());
    assert!(same_editors(&workspace, &restored, &editors));
    let saved = restored.get(outliner).map(|entry| entry.outliner.saved());
    assert_eq!(saved, Some(kept));
    // A search typed differs from the one saved, and so does a mode.
    editors.entry(outliner).outliner.search.push('x');
    assert!(!same_editors(&workspace, &restored, &editors));
    editors.entry(outliner).outliner.restore(kept);
    editors.entry(outliner).outliner.mode = Mode::Collections;
    assert!(!same_editors(&workspace, &restored, &editors));
}

#[test]
fn outliner_lines_saved_before_modes_read_in_collections_mode() {
    let text = format!(
        "{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 outliner\n\
         outliner 3 ogp selected 1 - cloud\n"
    );
    let (_, editors, skipped) = decode(&text).unwrap();
    assert_eq!(skipped, Vec::<String>::new());
    let saved = editors
        .get(EditorId::from_saved(3))
        .map(|entry| entry.outliner.saved());
    let filter = Filter {
        kinds: Kinds::ALL.with(Kinds::COLLECTIONS, false),
        state: State::Selected,
        invert: true,
    };
    let expected = Saved {
        filter,
        search: "cloud",
        ..Saved::default()
    };
    assert_eq!(saved, Some(expected));
}

#[test]
fn broken_outliner_lines_are_skipped_and_a_sync_with_no_viewport_ends() {
    let text = format!(
        "{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 outliner\n\
         outliner 3 - all 0 3 \noutliner 9 o all 0 - x\noutliner 3 oz all 0 - x\n\
         outliner 3 o none 0 -\noutliner 3 layers\n"
    );
    let (_, editors, skipped) = decode(&text).unwrap();
    assert_eq!(skipped.len(), 4, "{skipped:?}");
    let saved = editors
        .get(EditorId::from_saved(3))
        .map(|entry| entry.outliner.saved());
    let kinds = Filter {
        kinds: Kinds::NONE,
        ..Filter::default()
    };
    let expected = Saved {
        filter: kinds,
        ..Saved::default()
    };
    assert_eq!(saved, Some(expected));
}

/// When [`folded_sample`]'s document was made.
const MADE: u64 = 1_766_534_400;

/// A document of a collection holding an object and a group with its member, and an
/// object in none, every object holding its paint's row.
fn folded_sample() -> (koebi_doc::Document, koebi_doc::NodeId) {
    use koebi_doc::ops::{self, Shape};
    let (mut doc, page) = ops::new_document().unwrap();
    let square = || Shape::Rectangle(koebi_geom::Vector::new(4.0, 4.0));
    let [kept, member, alone] =
        [(); 3].map(|()| ops::add_shape(&mut doc, page.stack, square()).unwrap());
    let group = ops::group(&mut doc, &[member]).unwrap();
    let back = ops::add_collection(&mut doc, "Back", None).unwrap();
    for object in [kept, group] {
        ops::link_to_collection(&mut doc, back, object).unwrap();
    }
    (doc, alone)
}

/// The Outliner of the default workspace.
fn outliner_of(workspace: &Workspace, editors: &Editors) -> EditorId {
    workspace
        .editors()
        .find(|editor| editors.kind(*editor) == EditorKind::Outliner)
        .expect("an outliner")
}

/// The folded rows of `view`'s list of `layout`, built for `document` of generation
/// `generation`, made at `created`.
fn folded(
    view: &mut super::super::outliner::View,
    document: &koebi_doc::Document,
    (generation, created): (u64, u64),
    layout: Rows,
) -> Vec<u64> {
    view.build_for_tests(document, generation, created, layout);
    let (list, _) = view.list_for_tests();
    let mut folded: Vec<u64> = list.folded().collect();
    folded.sort_unstable();
    folded
}

#[test]
fn folds_read_back_on_the_same_document_in_every_list() {
    use super::super::outliner::rows::Target;
    let (document, _) = folded_sample();
    let (workspace, mut editors) = default_workspace();
    let outliner = outliner_of(&workspace, &editors);
    let view = &mut editors.entry(outliner).outliner;
    let mut expected = Vec::new();
    for layout in Rows::ALL {
        view.build_for_tests(&document, 1, MADE, layout);
        let (list, rows) = view.list_for_tests();
        let all = rows.rows();
        let holding = |index: usize| {
            all.get(index + 1)
                .is_some_and(|next| next.depth > all[index].depth)
        };
        // An object opened, and a row that starts open (a collection, a page) folded.
        let object = (0..all.len())
            .find(|&index| matches!(all[index].target, Target::Object(_)) && holding(index))
            .expect("an object holding rows");
        assert!(list.is_folded(all[object].key), "objects start folded");
        list.set_folded(all[object].key, false);
        let other = (0..all.len()).find(|&index| {
            !matches!(all[index].target, Target::Object(_) | Target::Project) && holding(index)
        });
        if let Some(other) = other {
            list.set_folded(all[other].key, true);
        }
        let mut folds: Vec<u64> = list.folded().collect();
        folds.sort_unstable();
        expected.push(folds);
    }
    let text = encode(&workspace, &editors);
    assert_eq!(text.matches("\nfolds ").count(), 3, "{text}");
    let (_, mut restored, skipped) = decode(&text).unwrap();
    assert_eq!(skipped, Vec::<String>::new());
    assert!(same_editors(&workspace, &restored, &restored.clone()));
    let view = &mut restored.entry(outliner).outliner;
    // The new document the application starts with shows first: the folds wait for theirs,
    // and are saved again as they were read.
    let (new, _) = folded_sample();
    assert_ne!(folded(view, &new, (1, 0), Rows::Collections), expected[0]);
    assert_eq!(encode(&workspace, &restored).matches("\nfolds ").count(), 3);
    let view = &mut restored.entry(outliner).outliner;
    for (layout, expected) in Rows::ALL.into_iter().zip(&expected) {
        assert_eq!(
            &folded(view, &document, (2, MADE), layout),
            expected,
            "{layout:?}"
        );
    }
    // Read back, they are the list's own: what is saved again is what was.
    assert_eq!(encode(&workspace, &restored), text);
}

#[test]
fn folds_of_rows_gone_or_of_another_document_are_dropped() {
    let (mut document, alone) = folded_sample();
    let (workspace, mut editors) = default_workspace();
    let outliner = outliner_of(&workspace, &editors);
    let view = &mut editors.entry(outliner).outliner;
    // Every object opened in Layers mode, the one in no collection among them.
    let before = folded(view, &document, (1, MADE), Rows::Layers);
    let (list, _) = view.list_for_tests();
    for key in &before {
        list.set_folded(*key, false);
    }
    let text = encode(&workspace, &editors);
    let line = text
        .lines()
        .find(|line| line.starts_with("folds "))
        .expect("a folds line");
    // Damaged lines and lines of no editor are skipped.
    let damaged = format!(
        "{text}folds {id} layers x -00\nfolds {id} nowhere 1\nfolds {id} layers 1 *00\n\
         folds 99 layers 1 -00\n",
        id = outliner.get()
    );
    let (_, mut restored, skipped) = decode(&damaged).unwrap();
    assert_eq!(skipped.len(), 4, "{skipped:?}");
    // A row gone: the others open again, without an error.
    koebi_doc::ops::delete(&mut document, alone).unwrap();
    let view = &mut restored.entry(outliner).outliner;
    assert_eq!(
        folded(view, &document, (1, MADE), Rows::Layers),
        Vec::<u64>::new()
    );
    // Another document saved shows in that list: the folds of the first are dropped.
    let (_, mut restored, _) = decode(&text).unwrap();
    let view = &mut restored.entry(outliner).outliner;
    let (other, _) = folded_sample();
    assert_eq!(
        folded(view, &other, (1, MADE + 1), Rows::Layers).len(),
        before.len()
    );
    assert!(!encode(&workspace, &restored).contains(line));
    // Back on the first, its folds are those a list starts with.
    let mut fresh = super::super::outliner::View::default();
    let start = folded(&mut fresh, &document, (1, MADE), Rows::Layers);
    assert_ne!(start, Vec::<u64>::new());
    let view = &mut restored.entry(outliner).outliner;
    assert_eq!(folded(view, &document, (2, MADE), Rows::Layers), start);
}

/// Review of #377: the same document opened again (another generation) keeps the folds its
/// lists had, those built again and those not; another document drops them.
#[test]
fn folds_stay_when_the_same_document_is_opened_again() {
    let (document, _) = folded_sample();
    let mut view = super::super::outliner::View::default();
    let mut opened = Vec::new();
    for layout in [Rows::Collections, Rows::Layers] {
        let before = folded(&mut view, &document, (1, MADE), layout);
        let (list, _) = view.list_for_tests();
        list.set_folded(before[0], false);
        opened.push(before[1..].to_vec());
    }
    // Opened again: the list shown first, then the other, built for that generation.
    assert_eq!(
        folded(&mut view, &document, (2, MADE), Rows::Layers),
        opened[1]
    );
    let collections = folded(&mut view, &document, (2, MADE), Rows::Collections);
    assert_eq!(collections, opened[0]);
    // Another document: the folds a list starts with.
    let mut fresh = super::super::outliner::View::default();
    let start = folded(&mut fresh, &document, (1, MADE + 1), Rows::Collections);
    let (other, _) = folded_sample();
    assert_eq!(
        folded(&mut view, &other, (3, MADE + 1), Rows::Collections),
        start
    );
}

/// Review of #377: every change of the folds makes the workspace differ from what it last
/// saved, and a list built again without a change of its rows does not.
#[test]
fn fold_changes_make_the_workspace_differ_from_what_it_saved() {
    let (mut document, _) = folded_sample();
    let (workspace, mut editors) = default_workspace();
    let outliner = outliner_of(&workspace, &editors);
    let build = |editors: &mut Editors, document: &koebi_doc::Document, shown: (u64, u64)| {
        folded(
            &mut editors.entry(outliner).outliner,
            document,
            shown,
            Rows::Collections,
        )
    };
    let start = build(&mut editors, &document, (1, MADE));
    let saved = editors.clone();
    // A node in no page: the rows are built again, the same.
    document.add_node(koebi_doc::kinds::vector::KIND).unwrap();
    assert_eq!(build(&mut editors, &document, (1, MADE)), start);
    assert!(same_editors(&workspace, &editors, &saved));
    // A row unfolded.
    let (list, _) = editors.entry(outliner).outliner.list_for_tests();
    list.set_folded(start[0], false);
    assert!(!same_editors(&workspace, &editors, &saved));
    // Folds read back, applied where their document builds the list.
    let text = encode(&workspace, &editors);
    let (_, mut restored, _) = decode(&text).unwrap();
    let saved = restored.clone();
    build(&mut restored, &document, (1, MADE));
    assert!(!same_editors(&workspace, &restored, &saved));
    // The same document opened again: its lists made anew, whatever their revisions reach.
    let saved = restored.clone();
    build(&mut restored, &document, (2, MADE));
    assert!(!same_editors(&workspace, &restored, &saved));
    // Another document.
    let saved = restored.clone();
    build(&mut restored, &document, (3, MADE + 1));
    assert!(!same_editors(&workspace, &restored, &saved));
}

#[test]
fn what_a_properties_editor_keeps_reads_back_and_its_changes_count() {
    let (workspace, mut editors) = default_workspace();
    let editor = workspace.editors().next().expect("an editor");
    editors.set(editor, EditorKind::Properties);
    // Nothing but the defaults: no line.
    assert!(!encode(&workspace, &editors).contains("\nproperties "));
    let mut open = properties::Saved::default().open;
    open[Panel::Transform.index()] = false;
    open[Panel::Order.index()] = true;
    let kept = properties::Saved {
        tab: Tab::Paint,
        open,
    };
    editors.entry(editor).properties.restore(kept);
    let text = encode(&workspace, &editors);
    let line = format!("properties {} paint -transform +order\n", editor.get());
    assert!(text.contains(&line), "{text}");
    let (_, restored, skipped) = decode(&text).unwrap();
    assert_eq!(skipped, Vec::<String>::new());
    assert!(same_editors(&workspace, &restored, &editors));
    let saved = restored.get(editor).map(|entry| entry.properties.saved());
    assert_eq!(saved, Some(kept));
    // Another tab differs from the one saved, and so does a fold alone.
    editors.entry(editor).properties.restore(properties::Saved {
        tab: Tab::Object,
        ..kept
    });
    assert!(!same_editors(&workspace, &restored, &editors));
    let mut folded = kept;
    folded.open[Panel::Strokes.index()] = false;
    editors.entry(editor).properties.restore(folded);
    assert!(!same_editors(&workspace, &restored, &editors));
}

#[test]
fn broken_properties_lines_are_skipped_and_unknown_tabs_and_panels_passed_over() {
    let text = format!(
        "{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 properties\n\
         properties 9 paint\nproperties 3 object *fills\nproperties x\n\
         properties 3 paint +modifiers -fills\n"
    );
    let (_, editors, skipped) = decode(&text).unwrap();
    assert_eq!(skipped.len(), 3, "{skipped:?}");
    let saved = editors
        .get(EditorId::from_saved(3))
        .map(|entry| entry.properties.saved());
    let mut open = properties::Saved::default().open;
    open[Panel::Fills.index()] = false;
    let expected = properties::Saved {
        tab: Tab::Paint,
        open,
    };
    assert_eq!(saved, Some(expected));
}

#[test]
fn a_tab_of_no_known_name_shows_the_object_tab_keeping_the_folds() {
    let text = format!(
        "{HEADER}\narea 0 0 0 65536 65536\nstack 0 0 3\neditor 3 properties\n\
         properties 3 sculpt -curve\n"
    );
    let (_, editors, skipped) = decode(&text).unwrap();
    assert_eq!(skipped, Vec::<String>::new());
    let saved = editors
        .get(EditorId::from_saved(3))
        .map(|entry| entry.properties.saved());
    let mut open = properties::Saved::default().open;
    open[Panel::Curve.index()] = false;
    let expected = properties::Saved {
        tab: Tab::Object,
        open,
    };
    assert_eq!(saved, Some(expected));
}
