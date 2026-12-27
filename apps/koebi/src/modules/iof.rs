//! IOF: orienteering maps after the International Orienteering Federation's ISOM, an empty shell
//! for now. Its maps are printed: an A4 landscape page in millimetres, in CMYK, which stays.
//! Its symbol catalogue and its tools come in their own issues (`docs/development/feature-parity.md`
//! records Carto's).

use koebi_doc::{ColorMode, UnitSystem};
use koebi_i18n::n_;
use koebi_workspace::Orientation;

use super::{Capabilities, Module, ModuleInfo, Start};
use crate::document::NEW_PAGE;
use crate::editors::EditorKind;
use crate::editors::presets::{Split, WorkspaceLayout, split};

/// The IOF module.
pub(super) struct Iof;

/// Who it is.
static INFO: ModuleInfo = ModuleInfo::new(
    "iof",
    n_!("IOF"),
    n_!("Orienteering maps"),
    koebi_icons::modules::IOF,
    "0.1.0",
);

/// Its workspace's splits: a column on the right, from the top the Outliner, the Strokes &
/// Fills (where its symbols will be) and the Properties.
const SPLITS: [Split; 3] = [
    split(0, Orientation::Vertical, (3, 4), EditorKind::Outliner),
    split(
        1,
        Orientation::Horizontal,
        (2, 5),
        EditorKind::StrokesAndFills,
    ),
    split(2, Orientation::Horizontal, (7, 10), EditorKind::Properties),
];

impl Module for Iof {
    fn info(&self) -> &'static ModuleInfo {
        &INFO
    }

    fn capabilities(&self) -> Capabilities {
        Capabilities {
            is_color_mode_pinned: true,
            ..Capabilities::CORE
        }
    }

    fn workspace(&self) -> WorkspaceLayout {
        WorkspaceLayout::new("IOF", EditorKind::Viewport, &SPLITS)
    }

    fn new_document(&self) -> Start {
        Start {
            page: NEW_PAGE,
            units: UnitSystem::Metric,
            color_mode: ColorMode::Cmyk,
        }
    }
}
