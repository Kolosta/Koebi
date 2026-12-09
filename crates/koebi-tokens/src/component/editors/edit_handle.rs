//! Edit handles of vector paths.

use super::*;
use crate::semantic;
use koebi_design::define::*;

koebi_design::tokens! {
    group EDIT_HANDLE: Component, start = VIEWPORT::END;

    /// Edit handle: edge color.
    EDIT_HANDLE_EDGE = "edit-handle.edge": Color -> semantic::BORDER_COLOR_STRONG_DEFAULT;
    /// Edit handle: vertex color.
    EDIT_HANDLE_VERTEX = "edit-handle.vertex": Color = hex("#131313");
    /// Edit handle: vertex ring color.
    EDIT_HANDLE_VERTEX_RING = "edit-handle.vertex-ring": Color = hex("#FFFFFFA8");
    /// Edit handle: nurbs hull color.
    EDIT_HANDLE_NURBS_HULL = "edit-handle.nurbs-hull": Color -> semantic::BORDER_COLOR_BLUE_DEFAULT;
    /// Edit handle: free color.
    EDIT_HANDLE_FREE = "edit-handle.free": Color -> semantic::BORDER_COLOR_BLUE_DEFAULT;
    /// Edit handle: aligned color.
    EDIT_HANDLE_ALIGNED = "edit-handle.aligned": Color -> semantic::BORDER_COLOR_ORANGE_DEFAULT;
    /// Edit handle: mirrored color.
    EDIT_HANDLE_MIRRORED = "edit-handle.mirrored": Color -> semantic::BORDER_COLOR_GREEN_DEFAULT;
    /// Edit handle: vector color.
    EDIT_HANDLE_VECTOR = "edit-handle.vector": Color -> semantic::BORDER_COLOR_PURPLE_DEFAULT;
    /// Edit handle: the color of automatic handles, set from the neighbouring points.
    EDIT_HANDLE_AUTO = "edit-handle.auto": Color -> semantic::BORDER_COLOR_YELLOW_DEFAULT;
    /// Edit handle: color.
    EDIT_HANDLE_DEFAULT = "edit-handle.default": Color -> semantic::BORDER_COLOR_BLUE_DEFAULT;
    /// Edit handle: the side of a point, and of a handle's end, in logical pixels.
    EDIT_HANDLE_POINT = "edit-handle.point": Dimension = px(6.0), range(2.0, 16.0);
    /// Edit handle: how near the pointer Edit mode picks a point or a handle's end, in logical
    /// pixels.
    EDIT_HANDLE_REACH = "edit-handle.reach": Dimension = px(9.0), range(2.0, 32.0);
    /// Edit handle: the inside of a selected point, and the end of a selected handle, as the
    /// contours of selected objects.
    EDIT_HANDLE_SELECTED = "edit-handle.selected": Color -> VIEWPORT_SELECTION_SELECTED;
    /// Edit handle: the inside of the active point, or the end of the active handle, as the
    /// active object's contour.
    EDIT_HANDLE_ACTIVE = "edit-handle.active": Color -> VIEWPORT_SELECTION_ACTIVE;
    /// Edit handle: how wide a selected segment is drawn in Segment and Face modes, as the
    /// active object's contour.
    EDIT_HANDLE_SEGMENT_WIDTH = "edit-handle.segment-width": Dimension -> VIEWPORT_SELECTION_ACTIVE_WIDTH;
    /// Edit handle: the side of a face's dot in Face mode, in logical pixels.
    EDIT_HANDLE_FACE_DOT = "edit-handle.face-dot": Dimension = px(5.0), range(2.0, 16.0);
}
