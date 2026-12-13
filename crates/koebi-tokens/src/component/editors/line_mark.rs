//! Line Mark mode's handles: the marks along stroked lines, the line aimed at and the ghost
//! of what a click places.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group LINE_MARK: Component, start = EDIT_HANDLE::END;

    /// Line mark: a mark centering a dash, a diamond.
    LINE_MARK_DASH = "line-mark.dash": Color -> semantic::BORDER_COLOR_PURPLE_DEFAULT;
    /// Line mark: a mark centering a gap, a square.
    LINE_MARK_GAP = "line-mark.gap": Color -> semantic::BORDER_COLOR_GREEN_DEFAULT;
    /// Line mark: a mark leaving the dashes as they are, a dot.
    LINE_MARK_NEUTRAL = "line-mark.neutral": Color -> semantic::BORDER_COLOR_BLUE_DEFAULT;
    /// Line mark: the ring around a selected mark, as a selected point.
    LINE_MARK_SELECTED = "line-mark.selected": Color -> EDIT_HANDLE_SELECTED;
    /// Line mark: the edge of a handle, as a point's in Edit mode.
    LINE_MARK_EDGE = "line-mark.edge": Color -> EDIT_HANDLE_VERTEX;
    /// Line mark: the side of a mark's handle, in logical pixels.
    LINE_MARK_HANDLE = "line-mark.handle": Dimension = px(10.0), range(4.0, 24.0);
    /// Line mark: the diameter of the ring around a mark selected or under the pointer, in
    /// logical pixels.
    LINE_MARK_RING = "line-mark.ring": Dimension = px(18.0), range(8.0, 48.0);
    /// Line mark: the width of that ring, as the active object's outline.
    LINE_MARK_RING_WIDTH = "line-mark.ring-width": Dimension -> VIEWPORT_SELECTION_ACTIVE_WIDTH;
    /// Line mark: how near the pointer a mark's handle is picked, as a point in Edit mode.
    LINE_MARK_PICK = "line-mark.pick": Dimension -> EDIT_HANDLE_REACH;
    /// Line mark: how near the pointer a stroked line is aimed at, in logical pixels.
    LINE_MARK_REACH = "line-mark.reach": Dimension = px(14.0), range(2.0, 48.0);
    /// Line mark: the line aimed at, as the line the pen traces.
    LINE_MARK_LINE = "line-mark.line": Color -> VIEWPORT_PEN_TRACE;
    /// Line mark: the width of the line aimed at, as the pen's trace.
    LINE_MARK_LINE_WIDTH = "line-mark.line-width": Dimension -> VIEWPORT_PEN_TRACE_WIDTH;
    /// Line mark: the opacity of the ghost of the mark a click places, a handle of its phase.
    LINE_MARK_GHOST = "line-mark.ghost": Number = 0.55, range(0.1, 1.0);
}
