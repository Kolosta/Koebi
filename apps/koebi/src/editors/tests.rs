//! The editors' tests: the default workspaces, kinds and states kept, gestures and syncs
//! ended with their editors.

use koebi_core::Rect;
use koebi_design::DesignSystem;
use koebi_ui::EditorHost;

use super::*;
use crate::canvas::CanvasViews;

#[test]
fn the_default_workspace_holds_every_kind_of_editor() {
    let (workspace, editors) = default_workspace();
    workspace.check().unwrap();
    assert_eq!(workspace.layout().len(), 5);
    let mut kinds: Vec<_> = workspace
        .editors()
        .map(|editor| editors.kind(editor))
        .collect();
    kinds.sort_by_key(|kind| kind.title());
    assert_eq!(
        kinds,
        [
            EditorKind::Gallery,
            EditorKind::Info,
            EditorKind::Outliner,
            EditorKind::Properties,
            EditorKind::Timeline
        ]
    );
}

#[test]
fn the_dropdown_lists_every_kind_by_its_title() {
    assert!(
        EditorKind::ALL
            .iter()
            .zip(EditorKind::titles())
            .all(|(kind, title)| kind.title() == title)
    );
    assert!(
        EditorKind::ALL
            .iter()
            .zip(EditorKind::ICONS)
            .all(|(kind, icon)| kind.icon() == icon)
    );
}

#[test]
fn copies_keep_their_kind_and_removed_editors_go() {
    let mut editors = Editors::default();
    let (a, b) = (EditorId::from_saved(1), EditorId::from_saved(2));
    editors.set(a, EditorKind::Outliner);
    let mut content = Content::new();
    let mut views = CanvasViews::default();
    let mut design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
    let mut host = Host {
        editors: &mut editors,
        content: &mut content,
        views: &mut views,
        design: &mut design,
        window: Rect::ZERO,
        titles: EditorKind::titles(),
        operation: None,
    };
    host.copied(a, b);
    assert_eq!(host.title(b), "Outliner");
    assert_eq!(host.kind(b), 2);
    let timeline = EditorKind::ALL
        .iter()
        .position(|kind| *kind == EditorKind::Timeline);
    host.set_kind(b, timeline.expect("a kind"));
    assert_eq!(host.title(b), "Timeline");
    host.removed(&[a]);
    assert_eq!(editors.kind(b), EditorKind::Timeline);
    assert_eq!(editors.entries.len(), 1);
}

#[test]
fn copying_an_editor_takes_little_of_the_stack() {
    // An area split copies its editor on the main thread, deep in a frame: whatever its kinds'
    // views hold, the copy and the new editor stay off the stack, even in a debug build.
    const STACK: usize = 256 * 1024;
    let mut editors = Editors::default();
    let (a, b) = (EditorId::from_saved(1), EditorId::from_saved(2));
    editors.set(a, EditorKind::Properties);
    let copied = std::thread::Builder::new()
        .stack_size(STACK)
        .spawn(move || {
            editors.copy(a, b);
            editors.kind(b)
        })
        .expect("a thread")
        .join();
    assert_eq!(copied.ok(), Some(EditorKind::Properties));
}

#[test]
fn an_editor_removed_or_showing_another_kind_ends_its_gesture() {
    let mut editors = Editors::default();
    let (a, b) = (EditorId::from_saved(1), EditorId::from_saved(2));
    let mut content = Content::new();
    let mut views = CanvasViews::default();
    let mut design = DesignSystem::new(&koebi_tokens::KOEBI).expect("Koebi's schema is valid");
    let mut host = Host {
        editors: &mut editors,
        content: &mut content,
        views: &mut views,
        design: &mut design,
        window: Rect::ZERO,
        titles: EditorKind::titles(),
        operation: None,
    };
    // A curve being drawn in viewport a, which then shows the Outliner: its gesture ends,
    // and the other editors may edit again.
    let session = host.content.document.session_mut();
    session.begin(crate::tools::owner(a), "Draw").unwrap();
    host.set_kind(a, 2);
    let session = host.content.document.session_mut();
    assert!(session.may_edit(crate::tools::owner(b)));
    // Viewport b, removed while it draws.
    session.begin(crate::tools::owner(b), "Draw").unwrap();
    host.removed(&[b]);
    let session = host.content.document.session_mut();
    assert!(session.may_edit(crate::tools::owner(a)));
    // Another editor's gesture goes on when one is removed.
    session.begin(crate::tools::owner(a), "Draw").unwrap();
    host.removed(&[b]);
    let session = host.content.document.session_mut();
    assert!(!session.may_edit(crate::tools::owner(b)));
    // A Properties editor's drag ends with what it showed, and with it (#380).
    session.cancel(crate::tools::owner(a));
    session.begin(properties::owner(a), "Move").unwrap();
    host.set_kind(a, 0);
    let session = host.content.document.session_mut();
    assert!(session.may_edit(crate::tools::owner(b)));
    session.begin(properties::owner(b), "Move").unwrap();
    host.removed(&[b]);
    let session = host.content.document.session_mut();
    assert!(session.may_edit(crate::tools::owner(a)));
    // A Node Graph's move and its fields' drag, each a gesture of its own: they end with what
    // it showed, and with it.
    let graph = EditorKind::ALL
        .iter()
        .position(|kind| *kind == EditorKind::NodeGraph)
        .expect("a kind");
    for owner in [node_graph::owner, node_graph::fields_owner] {
        host.set_kind(a, graph);
        let session = host.content.document.session_mut();
        session.begin(owner(a), "Move").unwrap();
        host.set_kind(a, 0);
        let session = host.content.document.session_mut();
        assert!(session.may_edit(crate::tools::owner(b)));
        session.begin(owner(b), "Move").unwrap();
        host.removed(&[b]);
        let session = host.content.document.session_mut();
        assert!(session.may_edit(crate::tools::owner(a)));
    }
}

#[test]
fn an_editor_keeps_its_kind_and_state_in_another_window() {
    let mut main = Editors::default();
    let (a, b) = (EditorId::from_saved(1), EditorId::from_saved(1));
    main.set(a, EditorKind::Outliner);
    main.entry(a).outliner.list.set_folded(7, true);
    let taken = main.entry_of(a);
    main.remove_editor(a);
    assert!(main.entries.is_empty());
    // The other window numbers its editors on its own: the same number is another editor.
    let (workspace, mut floating) = default_floating();
    assert_eq!(workspace.editors().count(), 1);
    floating.adopt(b, taken);
    assert_eq!(floating.kind(b), EditorKind::Outliner);
    assert!(floating.entry(b).outliner.list.is_folded(7));
}

#[test]
fn editors_keep_the_state_of_each_kind_they_showed() {
    let mut editors = Editors::default();
    let (a, b) = (EditorId::from_saved(1), EditorId::from_saved(2));
    editors.set(a, EditorKind::Outliner);
    editors.entry(a).outliner.list.set_folded(7, true);
    editors.set(a, EditorKind::Info);
    editors.set(a, EditorKind::Outliner);
    assert!(editors.entry(a).outliner.list.is_folded(7));
    // A split copies the state too.
    editors.copy(a, b);
    assert_eq!(editors.kind(b), EditorKind::Outliner);
    assert!(editors.entry(b).outliner.list.is_folded(7));
}

#[test]
fn a_sync_ends_with_its_viewport_and_in_another_window() {
    let mut editors = Editors::default();
    let [viewport, outliner, other] = [1, 2, 3].map(EditorId::from_saved);
    editors.set(viewport, EditorKind::Viewport);
    editors.set(other, EditorKind::Viewport);
    editors.set(outliner, EditorKind::Outliner);
    let synced = |editors: &mut Editors| editors.entry(outliner).outliner.synced();
    // The viewport showing something else.
    editors.entry(outliner).outliner.sync_with(Some(viewport));
    editors.set(viewport, EditorKind::Info);
    assert_eq!(synced(&mut editors), None);
    // The viewport closed; another viewport's sync stays.
    editors.set(viewport, EditorKind::Viewport);
    editors.entry(outliner).outliner.sync_with(Some(viewport));
    editors.remove(&[other]);
    assert_eq!(synced(&mut editors), Some(viewport));
    editors.remove(&[viewport]);
    assert_eq!(synced(&mut editors), None);
    // The Outliner in another window, whose editors are others.
    editors.set(viewport, EditorKind::Viewport);
    editors.entry(outliner).outliner.sync_with(Some(viewport));
    let taken = editors.entry_of(outliner);
    let mut floating = Editors::default();
    floating.adopt(viewport, taken);
    assert_eq!(floating.entry(viewport).outliner.synced(), None);
    // The button ends the sync, then waits again; a copy of the Outliner does not wait, and
    // the Outliner showing something else stops waiting.
    editors.entry(outliner).outliner.toggle_sync();
    assert_eq!(synced(&mut editors), None);
    assert_eq!(editors.waiting(), None);
    editors.entry(outliner).outliner.toggle_sync();
    assert_eq!(editors.waiting(), Some(outliner));
    let copy = EditorId::from_saved(9);
    editors.copy(outliner, copy);
    assert!(!editors.entry(copy).outliner.waits());
    editors.set(outliner, EditorKind::Info);
    assert_eq!(editors.waiting(), None);
    assert!(!editors.entry(outliner).outliner.waits());
}
