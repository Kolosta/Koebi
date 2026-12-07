//! The snap pie (Shift+S), as Blender's: the selection to the 2D cursor, the active object or the
//! grid; the 2D cursor to the active object, the selection, the world's or the page's origin, or
//! the grid.
//!
//! - **Each choice is an operation** ([`Snap`]) with its action, which the keymap can bind
//!   (none by default: the pie leads to them). Moves of the selection are one undo step each
//!   ([`transform::place_each`]); the cursor is the session's, not the document's, and its
//!   moves are not undo steps.
//! - **The items lie as in Blender** ([`PIE`]): left *Cursor to Grid*, right *Selection to
//!   Grid*, bottom *Cursor to Selected*, top *Selection to Cursor*, top left *Cursor to Page
//!   Origin*, top right *Selection to Active*, bottom left *Cursor to World Origin*, bottom
//!   right *Cursor to Active*. Those that cannot run are dimmed.
//! - **The grid** is the one the viewport shows at its zoom, else the move increment.
//! - **Cursor to Selected** goes to the selection's bounds' center when the pivot point is the
//!   bounding box center, else to the median of the origins; *Cursor to World Origin* also
//!   takes the cursor's rotation back to none.

use koebi_core::input::{Key, ModifierKey};
use koebi_doc::session::Pivot;
use koebi_doc::{Session, transforms};
use koebi_geom::Point;
use koebi_i18n::n_;
use koebi_input::{ActionDef, ActionGroup, ActionKind, Hint, Shortcut};

use super::OBJECT_MODE;
use crate::cursor_2d;
use crate::snap;
use crate::transform;

/// Opens the snap pie where the pointer is.
pub(crate) static SNAP_PIE: ActionDef = ActionDef {
    id: "viewport.snap-pie",
    label: n_!("Snap"),
    description: n_!(
        "Opens the snap pie: the selection to the 2D cursor, the active object or the grid, the \
        2D cursor to the selection, the active object, an origin or the grid."
    ),
    context: OBJECT_MODE,
    defaults: &[Shortcut::key(Key::S).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Edit, 5)),
};

/// An action of the pie, without a shortcut: its operation runs over the canvas in Object mode.
const fn choice(id: &'static str, label: &'static str, description: &'static str) -> ActionDef {
    ActionDef {
        id,
        label,
        description,
        context: OBJECT_MODE,
        defaults: &[],
        repeats: false,
        when: None,
        hint: None,
    }
}

/// Moves the selection to the 2D cursor.
pub(crate) static SELECTION_TO_CURSOR: ActionDef = choice(
    "object.selection-to-cursor",
    n_!("Selection to Cursor"),
    n_!("Moves each selected object's origin onto the 2D cursor."),
);

/// Moves the selection to the active object.
pub(crate) static SELECTION_TO_ACTIVE: ActionDef = choice(
    "object.selection-to-active",
    n_!("Selection to Active"),
    n_!("Moves each selected object's origin onto the active object's."),
);

/// Moves the selection to the grid.
pub(crate) static SELECTION_TO_GRID: ActionDef = choice(
    "object.selection-to-grid",
    n_!("Selection to Grid"),
    n_!("Moves each selected object's origin onto the nearest point of the grid."),
);

/// Moves the 2D cursor to the active object.
pub(crate) static CURSOR_TO_ACTIVE: ActionDef = choice(
    "view.cursor-to-active",
    n_!("Cursor to Active"),
    n_!("Moves the 2D cursor onto the active object's origin."),
);

/// Moves the 2D cursor to the selection.
pub(crate) static CURSOR_TO_SELECTED: ActionDef = choice(
    "view.cursor-to-selected",
    n_!("Cursor to Selected"),
    n_!(
        "Moves the 2D cursor to the middle of the selection: the center of its bounds when the \
        pivot point is the bounding box center, else the median of the origins."
    ),
);

/// Moves the 2D cursor to the world's origin.
pub(crate) static CURSOR_TO_WORLD_ORIGIN: ActionDef = choice(
    "view.cursor-to-world-origin",
    n_!("Cursor to World Origin"),
    n_!("Moves the 2D cursor to the world's origin, unturned."),
);

/// Moves the 2D cursor to the page's origin.
pub(crate) static CURSOR_TO_PAGE_ORIGIN: ActionDef = choice(
    "view.cursor-to-page-origin",
    n_!("Cursor to Page Origin"),
    n_!("Moves the 2D cursor to the page's top left corner."),
);

/// Moves the 2D cursor to the grid.
pub(crate) static CURSOR_TO_GRID: ActionDef = choice(
    "view.cursor-to-grid",
    n_!("Cursor to Grid"),
    n_!("Moves the 2D cursor onto the nearest point of the grid."),
);

/// The pie's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Snap"),
    actions: &[
        &SNAP_PIE,
        &SELECTION_TO_CURSOR,
        &SELECTION_TO_ACTIVE,
        &SELECTION_TO_GRID,
        &CURSOR_TO_ACTIVE,
        &CURSOR_TO_SELECTED,
        &CURSOR_TO_WORLD_ORIGIN,
        &CURSOR_TO_PAGE_ORIGIN,
        &CURSOR_TO_GRID,
    ],
};

/// An operation of the snap pie.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Snap {
    /// The selection onto the 2D cursor.
    SelectionToCursor,
    /// The selection onto the active object.
    SelectionToActive,
    /// The selection onto the grid.
    SelectionToGrid,
    /// The 2D cursor onto the active object.
    CursorToActive,
    /// The 2D cursor to the middle of the selection.
    CursorToSelected,
    /// The 2D cursor to the world's origin, unturned.
    CursorToWorldOrigin,
    /// The 2D cursor to the page's top left corner.
    CursorToPageOrigin,
    /// The 2D cursor onto the grid.
    CursorToGrid,
}

/// The pie's items, in its slots' order: left, right, bottom, top, top left, top right, bottom
/// left, bottom right.
pub(crate) const PIE: [Snap; 8] = [
    Snap::CursorToGrid,
    Snap::SelectionToGrid,
    Snap::CursorToSelected,
    Snap::SelectionToCursor,
    Snap::CursorToPageOrigin,
    Snap::SelectionToActive,
    Snap::CursorToWorldOrigin,
    Snap::CursorToActive,
];

/// What the operations read of the viewport besides the session.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Around {
    /// The grid's step, in document units.
    pub(crate) grid: f64,
    /// The center of the selection's bounds, when known.
    pub(crate) bounds: Option<Point>,
    /// The page's top left corner.
    pub(crate) page: Point,
}

/// `point` on the nearest point of a grid of `step`.
fn on_grid(point: Point, step: f64) -> Point {
    Point::new(
        snap::increment(point.x, step),
        snap::increment(point.y, step),
    )
}

/// Whether the session has an active object: polls read this each frame the pie is open, which
/// working out its origin would allocate for.
fn has_active(session: &Session) -> bool {
    session
        .selection()
        .active()
        .is_some_and(|active| session.document().graph().node(active).is_some())
}

/// The active object's origin, when there is one.
fn active_origin(session: &Session) -> Option<Point> {
    let active = session.selection().active()?;
    let graph = session.document().graph();
    graph.node(active)?;
    Some(transforms::world(graph, active) * Point::ORIGIN)
}

impl Snap {
    /// The action that runs it.
    pub(crate) const fn action(self) -> &'static ActionDef {
        match self {
            Self::SelectionToCursor => &SELECTION_TO_CURSOR,
            Self::SelectionToActive => &SELECTION_TO_ACTIVE,
            Self::SelectionToGrid => &SELECTION_TO_GRID,
            Self::CursorToActive => &CURSOR_TO_ACTIVE,
            Self::CursorToSelected => &CURSOR_TO_SELECTED,
            Self::CursorToWorldOrigin => &CURSOR_TO_WORLD_ORIGIN,
            Self::CursorToPageOrigin => &CURSOR_TO_PAGE_ORIGIN,
            Self::CursorToGrid => &CURSOR_TO_GRID,
        }
    }

    /// Whether it can run now: what it moves and where to are there, and no gesture is in
    /// progress for the selection's moves.
    pub(crate) fn poll(self, session: &Session) -> bool {
        let selected = !session.selection().is_empty();
        let free = session.owner().is_none();
        match self {
            Self::SelectionToCursor | Self::SelectionToGrid => selected && free,
            Self::SelectionToActive => {
                free && session.selection().objects().len() > 1 && has_active(session)
            }
            Self::CursorToActive => has_active(session),
            Self::CursorToSelected => selected,
            Self::CursorToWorldOrigin | Self::CursorToPageOrigin | Self::CursorToGrid => true,
        }
    }

    /// Runs it. False when it could not.
    pub(crate) fn run(self, session: &mut Session, around: Around) -> bool {
        let label = self.action().label;
        let cursor = session.context().cursor.position;
        match self {
            Self::SelectionToCursor => transform::place_each(session, label, &|_| cursor),
            Self::SelectionToActive => match active_origin(session) {
                Some(active) => transform::place_each(session, label, &|_| active),
                None => false,
            },
            Self::SelectionToGrid => {
                transform::place_each(session, label, &|origin| on_grid(origin, around.grid))
            }
            Self::CursorToActive => match active_origin(session) {
                Some(active) => {
                    cursor_2d::place(session, active);
                    true
                }
                None => false,
            },
            Self::CursorToSelected => {
                let bounds = around
                    .bounds
                    .filter(|_| session.context().pivot == Pivot::BoundingBoxCenter);
                match bounds.or_else(|| transform::median(session)) {
                    Some(middle) => {
                        cursor_2d::place(session, middle);
                        true
                    }
                    None => false,
                }
            }
            Self::CursorToWorldOrigin => {
                cursor_2d::place(session, Point::ORIGIN);
                session.context_mut().cursor.rotation = 0.0;
                true
            }
            Self::CursorToPageOrigin => {
                cursor_2d::place(session, around.page);
                true
            }
            Self::CursorToGrid => {
                cursor_2d::place(session, on_grid(cursor, around.grid));
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use koebi_doc::ops::{self, Shape};
    use koebi_doc::{NodeId, Selection};
    use koebi_geom::Vector;

    use super::*;

    /// A session with two squares, at (10, 20) and (100, 60), the second active, both selected.
    fn session() -> (Session, NodeId, NodeId) {
        let (mut document, page) = ops::new_document().unwrap();
        let square = Shape::Rectangle(Vector::new(10.0, 10.0));
        let first = ops::add_shape(&mut document, page.stack, square.clone()).unwrap();
        let second = ops::add_shape(&mut document, page.stack, square).unwrap();
        ops::set_location(&mut document, first, Vector::new(10.0, 20.0)).unwrap();
        ops::set_location(&mut document, second, Vector::new(100.0, 60.0)).unwrap();
        let mut selection = Selection::default();
        selection.select(first);
        selection.select(second);
        document.select(selection, "Select");
        document.reset_history();
        (Session::new(document), first, second)
    }

    fn origin(session: &Session, object: NodeId) -> Point {
        transforms::world(session.document().graph(), object) * Point::ORIGIN
    }

    const AROUND: Around = Around {
        grid: 25.0,
        bounds: Some(Point::new(55.0, 40.0)),
        page: Point::new(-5.0, -5.0),
    };

    #[test]
    fn the_selection_goes_to_the_cursor_the_active_object_or_the_grid_in_one_step() {
        let (mut session, first, second) = session();
        cursor_2d::place(&mut session, Point::new(30.0, 30.0));
        assert!(Snap::SelectionToCursor.run(&mut session, AROUND));
        assert_eq!(origin(&session, first), Point::new(30.0, 30.0));
        assert_eq!(origin(&session, second), Point::new(30.0, 30.0));
        assert_eq!(
            session.document().undo_labels().last(),
            Some("Selection to Cursor")
        );
        session.undo().unwrap();
        // Onto the active one, which stays.
        assert!(Snap::SelectionToActive.run(&mut session, AROUND));
        assert_eq!(origin(&session, first), Point::new(100.0, 60.0));
        assert_eq!(origin(&session, second), Point::new(100.0, 60.0));
        session.undo().unwrap();
        // Each onto the nearest point of the grid.
        assert!(Snap::SelectionToGrid.run(&mut session, AROUND));
        assert_eq!(origin(&session, first), Point::new(0.0, 25.0));
        assert_eq!(origin(&session, second), Point::new(100.0, 50.0));
        assert_eq!(session.document().undo_labels().count(), 1);
    }

    #[test]
    fn the_cursor_goes_to_the_active_object_the_selection_the_origins_or_the_grid() {
        let (mut session, _, _) = session();
        assert!(Snap::CursorToActive.run(&mut session, AROUND));
        assert_eq!(session.context().cursor.position, Point::new(100.0, 60.0));
        assert!(session.context().cursor.placed);
        // The median of the origins, or the bounds' center about the bounding box center.
        assert!(Snap::CursorToSelected.run(&mut session, AROUND));
        assert_eq!(session.context().cursor.position, Point::new(55.0, 40.0));
        session.context_mut().pivot = Pivot::BoundingBoxCenter;
        let around = Around {
            bounds: Some(Point::new(57.0, 42.0)),
            ..AROUND
        };
        assert!(Snap::CursorToSelected.run(&mut session, around));
        assert_eq!(session.context().cursor.position, Point::new(57.0, 42.0));
        // The grid, then the origins; the world's takes the turn back.
        assert!(Snap::CursorToGrid.run(&mut session, AROUND));
        assert_eq!(session.context().cursor.position, Point::new(50.0, 50.0));
        assert!(Snap::CursorToPageOrigin.run(&mut session, AROUND));
        assert_eq!(session.context().cursor.position, Point::new(-5.0, -5.0));
        session.context_mut().cursor.rotation = 1.0;
        assert!(Snap::CursorToWorldOrigin.run(&mut session, AROUND));
        let cursor = session.context().cursor;
        assert_eq!((cursor.position, cursor.rotation), (Point::ORIGIN, 0.0));
        // None of them is an undo step.
        assert_eq!(session.document().undo_labels().count(), 0);
    }

    #[test]
    fn what_cannot_run_polls_false() {
        let (mut session, first, _) = session();
        assert!(PIE.iter().all(|snap| snap.poll(&session)));
        // One object selected: Selection to Active has nothing to move.
        let mut alone = Selection::default();
        alone.select(first);
        session
            .select(crate::operations::APPLICATION, alone)
            .unwrap();
        assert!(!Snap::SelectionToActive.poll(&session));
        // Nothing selected: only the cursor's moves to the origins and the grid.
        session
            .select(crate::operations::APPLICATION, Selection::default())
            .unwrap();
        let can: Vec<Snap> = PIE.into_iter().filter(|snap| snap.poll(&session)).collect();
        assert_eq!(
            can,
            [
                Snap::CursorToGrid,
                Snap::CursorToPageOrigin,
                Snap::CursorToWorldOrigin
            ]
        );
        assert!(!Snap::CursorToSelected.run(&mut session, AROUND));
        assert!(!Snap::SelectionToCursor.run(&mut session, AROUND));
    }
}
