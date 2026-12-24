//! Paths reshaped with their selection following ([`reshape`]): what Edit mode's edits and the
//! Properties editor's Curve panel commit. Also the anchors that count as selected
//! ([`touched`]).
//!
//! - **The selection follows the anchors:** an element goes where the edit's [`Remap`] says its
//!   anchor went, or stays where it was when the anchors did not move. It goes away once its
//!   point or handle is gone.
//! - **A point counts as selected** when any of its parts is: its point or a handle.

use koebi_doc::ops::{self, OpError, Shape};
use koebi_doc::session::{Element, Part};
use koebi_doc::{Document, NodeId};
use koebi_geom::{Path, Remap};
use koebi_i18n::n_;

/// Whether the anchor `anchor` of the subpath `subpath` has a part among `elements` (one
/// path's selected elements, sorted).
pub(crate) fn touched(elements: &[Element], subpath: usize, anchor: usize) -> bool {
    elements
        .binary_search_by(|element| {
            (element.subpath as usize, element.anchor as usize).cmp(&(subpath, anchor))
        })
        .is_ok()
}

/// Where `element` of a path went, now that the path is `path`: by `remap` when its anchors
/// changed, else where it was; `None` once its point or handle is gone.
fn moved(element: Element, path: &Path, remap: Option<&Remap>) -> Option<Element> {
    let (subpath, anchor) = (element.subpath as usize, element.anchor as usize);
    let (subpath, anchor) =
        remap.map_or(Some((subpath, anchor)), |remap| remap.get(subpath, anchor))?;
    let point = path.subpaths.get(subpath)?.anchors.get(anchor)?;
    if element.part != Part::Point && point.handle(element.part).is_none() {
        return None;
    }
    Some(Element {
        subpath: u32::try_from(subpath).ok()?,
        anchor: u32::try_from(anchor).ok()?,
        ..element
    })
}

/// Reshapes the path object `object` into `path` in `document`'s open transaction (a step
/// [`koebi_doc::Session::run`] makes, or a gesture's): the reshape and the selection then
/// undo together. Its selected elements follow where `remap` says its anchors went.
///
/// # Errors
///
/// When `object` is no path object of path data, or the edit fails.
pub(crate) fn reshape(
    document: &mut Document,
    object: NodeId,
    path: Path,
    remap: Option<&Remap>,
) -> Result<(), OpError> {
    debug_assert!(
        document.is_open(),
        "a reshape is part of an open transaction"
    );
    let mut selection = document.selection().clone();
    selection.remap_elements(object, |element| moved(element, &path, remap));
    ops::reshape(document, object, Shape::Path(path))?;
    // In the open transaction: its name is the transaction's.
    document.select(selection, n_!("Select"));
    Ok(())
}
