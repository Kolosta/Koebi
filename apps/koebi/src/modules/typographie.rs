//! Typographie: type design, an empty shell for now. A glyph is drawn in its em square, 1000
//! units a side, a unit a point. Its glyph tools and font export come in their own issues.

use koebi_doc::{ColorMode, UnitSystem};
use koebi_geom::Vector;
use koebi_i18n::n_;
use koebi_workspace::Orientation;

use super::{Module, ModuleInfo, Start};
use crate::editors::EditorKind;
use crate::editors::presets::{Split, WorkspaceLayout, split};

/// The Typographie module.
pub(super) struct Typographie;

/// Who it is.
static INFO: ModuleInfo = ModuleInfo::new(
    "typographie",
    n_!("Typographie"),
    n_!("Type design"),
    koebi_icons::modules::TYPOGRAPHIE,
    "0.1.0",
);

/// A typographic point, in document units (millimetres): 72 an inch.
const POINT: f64 = 25.4 / 72.0;

/// The em square's side, in points.
const EM: f64 = 1000.0;

/// Its workspace's splits: the Outliner on the right, the Node Graph below the Viewport, the
/// Properties below the Outliner.
const SPLITS: [Split; 3] = [
    split(0, Orientation::Vertical, (3, 4), EditorKind::Outliner),
    split(0, Orientation::Horizontal, (7, 10), EditorKind::NodeGraph),
    split(1, Orientation::Horizontal, (2, 5), EditorKind::Properties),
];

impl Module for Typographie {
    fn info(&self) -> &'static ModuleInfo {
        &INFO
    }

    fn workspace(&self) -> WorkspaceLayout {
        WorkspaceLayout::new("Typographie", EditorKind::Viewport, &SPLITS)
    }

    fn new_document(&self) -> Start {
        Start {
            page: Vector::new(EM * POINT, EM * POINT),
            units: UnitSystem::Typographic,
            color_mode: ColorMode::Rgb,
        }
    }
}
