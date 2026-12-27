//! Tests of the modules: the registry, who each module is, and what its documents start with.

use koebi_doc::{ColorMode, UnitSystem};
use koebi_workspace::{GRID, GridRect};

use super::*;
use crate::editors::EditorKind;

/// Where the editor of each kind lies in `module`'s workspace, its workspace checked.
fn rects(module: &dyn Module) -> impl Fn(EditorKind) -> GridRect {
    let (workspace, editors) = module.workspace().build();
    workspace.check().unwrap();
    let areas: Vec<(EditorKind, GridRect)> = workspace
        .layout()
        .areas()
        .map(|(area, rect)| (editors.kind(workspace.stack(area).unwrap().active()), rect))
        .collect();
    move |kind| {
        let mut found = areas.iter().filter(|(shown, _)| *shown == kind);
        let (_, rect) = found.next().unwrap_or_else(|| panic!("no {kind:?}"));
        assert!(found.next().is_none(), "two {kind:?}");
        *rect
    }
}

/// The kinds of the editors of `module`'s workspace, sorted, its workspace checked.
fn kinds(module: &dyn Module) -> Vec<EditorKind> {
    let (workspace, editors) = module.workspace().build();
    workspace.check().unwrap();
    let mut kinds: Vec<_> = workspace
        .editors()
        .map(|editor| editors.kind(editor))
        .collect();
    kinds.sort_by_key(|kind| kind.title());
    kinds
}

#[test]
fn every_module_has_its_own_id_found_again_and_says_who_it_is() {
    for (index, module) in ALL.into_iter().enumerate() {
        let info = module.info();
        // An id files keep: lowercase ASCII, never the Classic mode's empty one.
        assert_ne!(info.id, "");
        assert!(
            info.id.bytes().all(|byte| byte.is_ascii_lowercase()),
            "{}",
            info.id
        );
        assert!(ALL[..index].iter().all(|other| other.info().id != info.id));
        assert_eq!(find(info.id).map(|found| found.info().id), Some(info.id));
        assert!(!info.name().is_empty() && !info.description().is_empty());
        assert_ne!(info.version, "");
    }
    // The Classic mode, or a module this version has not: none.
    for id in ["", "cartes"] {
        assert!(find(id).is_none());
    }
}

#[test]
fn iof_starts_printed_maps_in_millimetres_and_keeps_them_cmyk() {
    use EditorKind::{Outliner, Properties, StrokesAndFills, Viewport};
    let iof = find("iof").unwrap();
    let start = iof.new_document();
    assert_eq!(start.page, NEW_PAGE);
    assert_eq!(
        (start.units, start.color_mode),
        (UnitSystem::Metric, ColorMode::Cmyk)
    );
    assert_eq!(
        iof.capabilities(),
        Capabilities {
            is_color_mode_pinned: true,
            ..Capabilities::CORE
        }
    );
    assert_eq!(
        kinds(iof),
        [Outliner, Properties, StrokesAndFills, Viewport]
    );
    // The Viewport on the left, a column on the right: the Outliner, the Strokes & Fills, the
    // Properties from the top.
    let rect = rects(iof);
    let (viewport, outliner) = (rect(Viewport), rect(Outliner));
    let (fills, properties) = (rect(StrokesAndFills), rect(Properties));
    assert_eq!(viewport, GridRect::new(0, 0, outliner.x0, GRID));
    assert_eq!((outliner.y0, fills.y0), (0, outliner.y1));
    assert_eq!((properties.y0, properties.y1), (fills.y1, GRID));
    assert!(
        [fills, properties]
            .iter()
            .all(|rect| rect.x0 == outliner.x0)
    );
}

#[test]
fn typographie_starts_an_em_square_in_points() {
    use EditorKind::{NodeGraph, Outliner, Properties, Viewport};
    let typographie = find("typographie").unwrap();
    let start = typographie.new_document();
    // 1000 points a side, in millimetres.
    let side = 1000.0 * 25.4 / 72.0;
    assert!((start.page - Vector::new(side, side)).length() < 1e-9);
    assert_eq!(
        (start.units, start.color_mode),
        (UnitSystem::Typographic, ColorMode::Rgb)
    );
    assert_eq!(typographie.capabilities(), Capabilities::CORE);
    assert_eq!(
        kinds(typographie),
        [NodeGraph, Outliner, Properties, Viewport]
    );
    // The Viewport over the Node Graph, beside the Outliner over the Properties.
    let rect = rects(typographie);
    let (viewport, graph) = (rect(Viewport), rect(NodeGraph));
    let (outliner, properties) = (rect(Outliner), rect(Properties));
    assert_eq!((viewport.x0, viewport.y0), (0, 0));
    assert_eq!(
        (graph.x0, graph.x1, graph.y0),
        (0, viewport.x1, viewport.y1)
    );
    assert_eq!((outliner.x0, outliner.y0), (viewport.x1, 0));
    assert_eq!((properties.y0, properties.y1), (outliner.y1, GRID));
}

#[test]
fn a_module_without_hooks_is_the_core_s() {
    struct Empty;
    static EMPTY: ModuleInfo = ModuleInfo::new(
        "empty",
        "Empty",
        "Nothing",
        koebi_icons::modules::IOF,
        "0.0.0",
    );
    impl Module for Empty {
        fn info(&self) -> &'static ModuleInfo {
            &EMPTY
        }
    }
    assert_eq!(Empty.capabilities(), Capabilities::CORE);
    assert_eq!(Empty.new_document(), Start::CORE);
    assert_eq!(Empty.workspace(), Preset::General.layout());
}
