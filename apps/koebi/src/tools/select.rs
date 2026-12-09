//! The Select tool (W): clicks pick objects, drags move them or draw a selection box, as Blender
//! and Carto do.
//!
//! - **A click** on an object selects it alone, active; on an object already selected, it makes
//!   it active and keeps the others (Carto), so that the active object of a selection can be
//!   chosen. On nothing, it deselects everything.
//! - **Shift+click** toggles: selects an object, makes a selected one active, deselects the
//!   active one ([`Selection::toggle`]); on nothing, it changes nothing.
//! - **A drag from an object** moves the selection, the object selected first when it is not:
//!   a gesture of the viewport ([`Gesture`]), its cursor wrapped in the canvas. Releasing
//!   keeps the move as one step; Escape or the right button puts everything back.
//! - **A drag from nothing** draws a box: releasing selects the objects it crosses, the others
//!   deselected; **Shift+drag** adds them to the selection.
//! - **Reach:** an object's edge within `viewport.selection.reach` pixels is under the pointer.
//! - **In Edit mode** the same clicks, drags and boxes select and move the points and handles
//!   of the paths edited ([`crate::elements`]), picked within `edit-handle.reach` pixels: a click
//!   selects one alone and active, Shift+click toggles it ([`Selection::toggle_element`]), a drag
//!   from one moves the selected ones, a box selects the points and the handles shown inside
//!   it. The objects stay selected.
//! - **In Segment and Face modes** they pick segments and faces, and select their points: a
//!   click selects those alone, the first active; Shift+click adds them, or, when all were,
//!   deselects those no other selected segment or face holds; a box selects the segments inside
//!   it, or the faces whose dot is.
//!
//! The canvas finds what lies under a press from what it drew ([`CanvasViews::pick`]): the press
//! asks, the answer comes the next frame, before a click or a drag uses it; a click quicker than
//! that asks again. Edit mode picks among the points and handles at once.
//!
//! [`CanvasViews::pick`]: crate::canvas::CanvasViews::pick

use std::sync::Arc;

use core::time::Duration;

use koebi_core::input::{Key, ModifierKey, MouseButton};
use koebi_core::{Rect, Vec2};
use koebi_doc::eval::{Program, Step};
use koebi_doc::session::Element;
use koebi_doc::{Mode, NodeId, Selection};
use koebi_geom::Point;
use koebi_i18n::n_;
use koebi_input::{
    ActionDef, ActionGroup, ActionKind, ButtonTrigger, Context, Drag as DragTrigger, Hint, Shortcut,
};
use koebi_render::RectPrimitive;
use koebi_ui::{CursorGlyph, IconId, OperationEnd, PointerButton, Ui, VirtualCursor};

use super::{CanvasInput, Drag, PickFor, Press, Tool, owner};
use crate::editors::viewport::VIEWPORT;
use crate::elements::Target;
use crate::snap::Bases;
use crate::transform::{Change, Gesture};

/// The Select tool's canvas: its keys apply while it is the tool.
pub(crate) const SELECT_CONTEXT: Context = Context::new("tool.select");

/// Makes Select the tool in use.
pub(crate) static CHOOSE: ActionDef = ActionDef {
    id: "tool.select",
    label: n_!("Select Tool"),
    description: n_!("Clicks select objects, or points and handles: the Select tool."),
    context: VIEWPORT,
    defaults: &[Shortcut::key(Key::W)],
    repeats: false,
    when: None,
    hint: None,
};

/// Selects the object under the pointer.
pub(crate) static CLICK: ActionDef = ActionDef {
    id: "tool.select.click",
    label: n_!("Select"),
    description: n_!(
        "Selects the object, or in Edit mode the point, handle, segment or face, under the pointer \
        alone, or makes a selected object active; over nothing, deselects everything."
    ),
    context: SELECT_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 1)),
};

/// Adds the object under the pointer to the selection, or takes it away.
pub(crate) static EXTEND: ActionDef = ActionDef {
    id: "tool.select.extend",
    label: n_!("Extend Selection"),
    description: n_!(
        "Selects the object, or the point, handle, segment or face, under the pointer too, makes \
        it active when it is selected, or deselects it when it is the active one."
    ),
    context: SELECT_CONTEXT,
    defaults: &[Shortcut::button(MouseButton::Left, ButtonTrigger::Click).with(ModifierKey::Shift)],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 2)),
};

/// Moves the selection, or draws a selection box, from where the drag starts.
pub(crate) static DRAG: ActionDef = ActionDef {
    id: "tool.select.drag",
    label: n_!("Move or Box Select"),
    description: n_!(
        "From an object, or a point, handle, segment or face, moves the selection with it; from \
        nothing, draws a box that selects the objects it crosses, or the elements inside it."
    ),
    context: SELECT_CONTEXT,
    defaults: &[Shortcut::button(
        MouseButton::Left,
        ButtonTrigger::Drag(DragTrigger::ANY),
    )],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 3)),
};

/// Draws a selection box that adds to the selection.
pub(crate) static DRAG_EXTEND: ActionDef = ActionDef {
    id: "tool.select.drag-extend",
    label: n_!("Extend with a Box"),
    description: n_!(
        "Draws a box that adds the objects it crosses, or the elements inside it, to the \
        selection."
    ),
    context: SELECT_CONTEXT,
    defaults: &[
        Shortcut::button(MouseButton::Left, ButtonTrigger::Drag(DragTrigger::ANY))
            .with(ModifierKey::Shift),
    ],
    repeats: false,
    when: None,
    hint: Some(Hint::new(ActionKind::Select, 4)),
};

/// The Select tool's actions, for the keymap.
pub(crate) static ACTIONS: ActionGroup = ActionGroup {
    name: n_!("Select Tool"),
    actions: &[&CHOOSE, &CLICK, &EXTEND, &DRAG, &DRAG_EXTEND],
};

/// The Select tool.
#[derive(Debug)]
pub(crate) struct SelectTool;

/// The Select tool, as the registry lists it.
pub(crate) static SELECT_TOOL: SelectTool = SelectTool;

impl Tool for SelectTool {
    fn id(&self) -> &'static str {
        "select"
    }

    fn name(&self) -> &'static str {
        n_!("Select")
    }

    fn icon(&self) -> IconId {
        koebi_icons::tools::SELECT
    }

    fn action(&self) -> &'static ActionDef {
        &CHOOSE
    }

    fn modes(&self) -> &'static [Mode] {
        &[Mode::Object, Mode::Edit]
    }

    fn context(&self) -> Context {
        SELECT_CONTEXT
    }

    fn canvas(&self, ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>) {
        let edit = canvas.session.mode() == Mode::Edit;
        // The canvas's answer to the last pick.
        if let Some(purpose) = canvas.memory.pick
            && let Some(found) = canvas.views.picked(canvas.editor)
        {
            canvas.memory.pick = None;
            match purpose {
                PickFor::Click { extend } => click(canvas, found.object(), extend),
                PickFor::Press => {
                    if let Some(press) = &mut canvas.memory.press {
                        press.found = Some(found);
                    }
                }
            }
        }
        // A drag in progress takes the pointer until it ends.
        if let Some(drag) = canvas.memory.drag.take() {
            canvas.memory.drag = dragged(ui, canvas, drag);
            return;
        }
        let (area, blocked) = (canvas.area, canvas.blocked);
        let over = move |point: Vec2| area.contains(point) && !blocked.contains(point);
        // A press: ask what lies under it, for a click or a drag to come.
        if let Some(at) = ui
            .press_position()
            .filter(|at| over(*at) && ui.pointer_is_free())
        {
            let target = if edit { target_at(canvas, at) } else { None };
            canvas.memory.press = Some(Press {
                at,
                found: None,
                target,
            });
            if !edit {
                ask(ui, canvas, at, PickFor::Press);
            }
        }
        // The press dragged: the selection moves with what it found, or a box starts.
        let extend_box = ui.triggered(&DRAG_EXTEND);
        if (extend_box || ui.triggered(&DRAG))
            && let Some(press) = canvas.memory.press.take()
        {
            let pointer = ui.pointer().unwrap_or(press.at);
            canvas.memory.drag = start(canvas, press, pointer, extend_box);
            ui.hold_pointer();
            return;
        }
        // A click: what the press found, or a pick of its own when the answer is not there yet.
        let extend = ui.triggered(&EXTEND);
        if !(extend || ui.triggered(&CLICK)) {
            return;
        }
        if edit {
            let target = match canvas.memory.press.take() {
                Some(press) => press.target,
                None => ui
                    .pointer()
                    .filter(|point| over(*point))
                    .and_then(|point| target_at(canvas, point)),
            };
            click_target(canvas, target, extend);
            return;
        }
        match canvas.memory.press.take().and_then(|press| press.found) {
            Some(found) => click(canvas, found.object(), extend),
            None => {
                if let Some(point) = ui.pointer().filter(|point| over(*point)) {
                    ask(ui, canvas, point, PickFor::Click { extend });
                }
            }
        }
    }

    fn draw(&self, ui: &mut Ui<'_>, canvas: &CanvasInput<'_>) {
        match &canvas.memory.drag {
            Some(Drag::Box { from, to, .. }) => {
                let rect = Rect::from_min_max(from.min(*to), from.max(*to));
                ui.scene().push_rect(
                    &RectPrimitive::new(rect, canvas.style.box_fill)
                        .with_border(1.0, canvas.style.box_border),
                );
            }
            Some(Drag::Move {
                cursor, snapper, ..
            }) => {
                let to_screen = |point| (canvas.to_screen)(point);
                snapper.draw(ui.scene(), canvas.style.snap, &to_screen);
                ui.cursor_glyph(CursorGlyph::Move, *cursor, canvas.area);
            }
            // Another tool's drags.
            Some(
                Drag::Place { .. }
                | Drag::Turn(_)
                | Drag::Shape(_)
                | Drag::Pen(_)
                | Drag::Freehand(_),
            )
            | None => {}
        }
    }
}

/// Asks the canvas what lies at `point`, for `purpose`; the answer comes before the next frame,
/// which is drawn.
fn ask(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, point: Vec2, purpose: PickFor) {
    canvas
        .views
        .pick(canvas.editor, (canvas.pixel_at)(point), canvas.style.reach);
    canvas.memory.pick = Some(purpose);
    ui.request_redraw_after(Duration::ZERO);
}

/// Applies a click on `found` (or on nothing), Shift held when `extend`.
fn click(canvas: &mut CanvasInput<'_>, found: Option<NodeId>, extend: bool) {
    let mut selection = canvas.session.selection().clone();
    clicked(&mut selection, found, extend);
    change(canvas, selection);
}

/// Makes `selection` the session's, as the viewport's step.
fn change(canvas: &mut CanvasInput<'_>, selection: Selection) {
    // Another editor's gesture keeps the selection as it is.
    if canvas
        .session
        .select(owner(canvas.editor), selection)
        .is_err()
    {
        koebi_core::debug!("a selection waits for another editor's change");
    }
}

/// The point, handle, segment or face of the paths edited under `at`, in Edit mode.
fn target_at(canvas: &CanvasInput<'_>, at: Vec2) -> Option<Target> {
    let selection = canvas.session.selection();
    let reach = canvas.style.anchors.reach;
    canvas
        .elements
        .find(selection, (canvas.to_screen, canvas.to_document), at, reach)
}

/// Applies a click on `target` (or on nothing) in Edit mode, Shift held when `extend`.
fn click_target(canvas: &mut CanvasInput<'_>, target: Option<Target>, extend: bool) {
    let mut selection = canvas.session.selection().clone();
    match target {
        None => clicked_element(&mut selection, None, extend),
        Some(Target::Part(element)) => clicked_element(&mut selection, Some(element), extend),
        Some(target) => {
            let parts = canvas.elements.parts(target);
            let released = canvas.elements.released(&selection, target);
            clicked_parts(&mut selection, &parts, &released, extend);
        }
    }
    change(canvas, selection);
}

/// What a drag from `press` starts: a move of the selection from the object, or the point or
/// handle, it found; or a box.
fn start(
    canvas: &mut CanvasInput<'_>,
    press: Press,
    pointer: Vec2,
    extend_box: bool,
) -> Option<Drag> {
    let boxed = Drag::Box {
        from: press.at,
        to: pointer,
        extend: extend_box,
    };
    if extend_box {
        return Some(boxed);
    }
    // What is dragged is selected first, alone when it was not.
    let selection = canvas.session.selection();
    if canvas.session.mode() == Mode::Edit {
        let Some(target) = press.target else {
            return Some(boxed);
        };
        let parts = canvas.elements.parts(target);
        if !parts.iter().all(|&part| selection.contains_element(part)) {
            click_target(canvas, Some(target), false);
        }
    } else {
        let Some(object) = press.found.and_then(crate::canvas::Picked::object) else {
            return Some(boxed);
        };
        if !selection.contains(object) {
            click(canvas, Some(object), false);
        }
    }
    let translate = Gesture::begin(canvas.session, owner(canvas.editor), n_!("Move"), None)?;
    let graph = canvas.session.document().graph();
    let snapper = Box::new(translate.snapper(canvas.pages, graph));
    Some(Drag::Move {
        translate,
        from: press.at,
        cursor: VirtualCursor::new(pointer),
        snapper,
    })
}

/// Keeps `drag` going this frame; `None` once it ended.
fn dragged(ui: &mut Ui<'_>, canvas: &mut CanvasInput<'_>, drag: Drag) -> Option<Drag> {
    let held = ui.input().is_button_down(PointerButton::Primary);
    // The release ends a drag without asking for the operation's keys: they would hold the
    // keyboard in the next frame.
    let end = if held { ui.operation() } else { None };
    match drag {
        Drag::Box { from, to, extend } => {
            let to = ui.pointer().unwrap_or(to);
            if end == Some(OperationEnd::Cancelled) {
                return None;
            }
            if held && end.is_none() {
                ui.hold_pointer();
                return Some(Drag::Box { from, to, extend });
            }
            let mut selection = canvas.session.selection().clone();
            if canvas.session.mode() == Mode::Edit {
                let rect = Rect::from_min_max(from.min(to), from.max(to));
                let mut inside = Vec::new();
                canvas
                    .elements
                    .boxed(&selection, canvas.to_screen, rect, &mut inside);
                boxed_elements(&mut selection, &inside, extend);
            } else {
                let corners = [(canvas.to_document)(from), (canvas.to_document)(to)];
                boxed(&mut selection, &crossed(canvas.pages, corners), extend);
            }
            change(canvas, selection);
            None
        }
        Drag::Move {
            mut translate,
            from,
            mut cursor,
            mut snapper,
        } => {
            match end {
                Some(OperationEnd::Cancelled) => {
                    translate.cancel(canvas.session);
                    return None;
                }
                Some(OperationEnd::Confirmed) => {
                    translate.commit(canvas.session);
                    return None;
                }
                None if !held => {
                    translate.commit(canvas.session);
                    return None;
                }
                None => {}
            }
            ui.wrap_pointer(&mut cursor, canvas.area);
            ui.hold_pointer();
            let mut motion = (canvas.to_document)(cursor.position()) - (canvas.to_document)(from);
            // The session's magnet, which Ctrl inverts.
            let settings = canvas.session.context().snapping;
            let modifiers = ui.input().modifiers();
            if settings.enabled == modifiers.ctrl() {
                snapper.unmark();
            } else {
                let bases = Bases {
                    pivot: translate.reference(),
                    median: translate.median(),
                    active: translate.active(),
                };
                let axes = [translate.axis(0), translate.axis(1)];
                motion = snapper.snap_move(
                    &settings,
                    bases,
                    motion,
                    canvas.snap,
                    modifiers.shift(),
                    axes,
                    None,
                );
            }
            translate.update(canvas.session, Change::Move(motion));
            Some(Drag::Move {
                translate,
                from,
                cursor,
                snapper,
            })
        }
        // Another tool's drags end when it is no longer the tool.
        Drag::Place { .. } | Drag::Turn(_) | Drag::Shape(_) | Drag::Pen(_) | Drag::Freehand(_) => {
            None
        }
    }
}

/// The objects `pages` draw across the rect of `corners` (document units), in drawing order,
/// each once.
fn crossed(pages: &[Arc<Program>], corners: [Point; 2]) -> Vec<NodeId> {
    let rect = koebi_geom::Rect::new(
        Point::new(
            corners[0].x.min(corners[1].x),
            corners[0].y.min(corners[1].y),
        ),
        Point::new(
            corners[0].x.max(corners[1].x),
            corners[0].y.max(corners[1].y),
        ),
    );
    let mut found: Vec<NodeId> = Vec::new();
    for step in pages.iter().flat_map(|page| page.steps()) {
        let (object, bounds) = match step {
            Step::Draw(draw) => (draw.object, draw.outline.bounds()),
            Step::ViewStroke(stroke) => (stroke.object, stroke.geometry.bounds()),
            _ => continue,
        };
        let crosses = bounds.min.x <= rect.max.x
            && bounds.max.x >= rect.min.x
            && bounds.min.y <= rect.max.y
            && bounds.max.y >= rect.min.y;
        if let Some(object) = object
            && crosses
            && !found.contains(&object)
        {
            found.push(object);
        }
    }
    found
}

/// What a box over `crossed` does to `selection`: the objects it crosses alone, or added to it
/// when `extend`. The active object stays when it is still selected.
pub(crate) fn boxed(selection: &mut Selection, crossed: &[NodeId], extend: bool) {
    let active = selection.active();
    if !extend {
        selection.clear();
    }
    selection.extend(crossed.iter().copied());
    selection.set_active(active);
}

/// What a box over the points and handles `inside` does to `selection`: those alone, or added
/// to it when `extend`. The objects stay; so does the active element when it is still selected.
pub(crate) fn boxed_elements(selection: &mut Selection, inside: &[Element], extend: bool) {
    let active = selection.active_element();
    if !extend {
        selection.clear_elements();
    }
    for &element in inside {
        selection.select_element(element);
    }
    selection.set_active_element(active);
}

/// What a click on the point or handle `found` (or on none) does to `selection`, Shift held
/// when `extend`: it alone selected and active, or toggled; none deselects every element. The
/// objects stay.
pub(crate) fn clicked_element(selection: &mut Selection, found: Option<Element>, extend: bool) {
    match (found, extend) {
        (Some(element), true) => selection.toggle_element(element),
        (Some(element), false) => {
            selection.clear_elements();
            selection.select_element(element);
            selection.set_active_element(Some(element));
        }
        (None, false) => selection.clear_elements(),
        (None, true) => {}
    }
}

/// What a click on the points of a segment or a face, `parts`, does to `selection`, Shift held
/// when `extend`: they alone selected, the first active; or added, unless all of them were
/// selected already, which deselects those it `released` (those no other selected segment or
/// face holds). The objects stay.
pub(crate) fn clicked_parts(
    selection: &mut Selection,
    parts: &[Element],
    released: &[Element],
    extend: bool,
) {
    if extend && parts.iter().all(|&part| selection.contains_element(part)) {
        for &part in released {
            selection.deselect_element(part);
        }
        return;
    }
    if !extend {
        selection.clear_elements();
    }
    for &part in parts {
        selection.select_element(part);
    }
    selection.set_active_element(parts.first().copied());
}

/// What a click on `found` (or on nothing) does to `selection`, Shift held when `extend`.
pub(crate) fn clicked(selection: &mut Selection, found: Option<NodeId>, extend: bool) {
    match (found, extend) {
        (Some(object), true) => selection.toggle(object),
        (Some(object), false) if selection.contains(object) => {
            selection.set_active(Some(object));
        }
        (Some(object), false) => {
            selection.clear();
            selection.select(object);
        }
        (None, false) => selection.clear(),
        (None, true) => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_select_what_they_cross_alone_or_added_keeping_the_active_object() {
        let (a, b, c) = (NodeId(1), NodeId(2), NodeId(3));
        let mut selection = Selection::default();
        selection.select(a);
        boxed(&mut selection, &[b, c], false);
        assert_eq!(selection.objects(), [b, c]);
        assert_eq!(selection.active(), None);
        selection.set_active(Some(c));
        boxed(&mut selection, &[a], true);
        assert_eq!(selection.objects(), [b, c, a]);
        assert_eq!(selection.active(), Some(c));
        boxed(&mut selection, &[], false);
        assert!(selection.is_empty());
    }

    #[test]
    fn points_and_handles_are_clicked_and_boxed_as_objects_are_the_objects_staying() {
        let element = |anchor, part| Element {
            object: NodeId(1),
            subpath: 0,
            anchor,
            part,
        };
        let (a, b, c) = (
            element(0, koebi_doc::session::Part::Point),
            element(1, koebi_doc::session::Part::Point),
            element(1, koebi_doc::session::Part::Out),
        );
        let mut selection = Selection::default();
        selection.select(NodeId(1));
        clicked_element(&mut selection, Some(a), false);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[a][..], Some(a))
        );
        // Shift adds b, active; a plain click selects c alone.
        clicked_element(&mut selection, Some(b), true);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[a, b][..], Some(b))
        );
        clicked_element(&mut selection, Some(c), false);
        assert_eq!(selection.elements(), [c]);
        // Shift over nothing changes nothing; a plain click there deselects every element.
        clicked_element(&mut selection, None, true);
        assert_eq!(selection.elements(), [c]);
        clicked_element(&mut selection, None, false);
        assert_eq!(selection.elements(), []);
        assert_eq!(selection.objects(), [NodeId(1)]);
        // A box selects what is inside alone, or adds it; the active element stays.
        clicked_element(&mut selection, Some(c), false);
        boxed_elements(&mut selection, &[a, c], true);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[a, c][..], Some(c))
        );
        boxed_elements(&mut selection, &[b], false);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[b][..], None)
        );
        assert_eq!(selection.objects(), [NodeId(1)]);
    }

    #[test]
    fn segments_and_faces_select_their_points_together() {
        let point = |anchor| Element {
            object: NodeId(1),
            subpath: 0,
            anchor,
            part: koebi_doc::session::Part::Point,
        };
        let (a, b, c) = (point(0), point(1), point(2));
        let mut selection = Selection::default();
        selection.select(NodeId(1));
        selection.select_element(c);
        // A click selects the points alone, the first active.
        clicked_parts(&mut selection, &[a, b], &[a, b], false);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[a, b][..], Some(a))
        );
        // Shift adds those of another, active; on one all selected, it deselects the points it
        // releases, b staying for the other.
        clicked_parts(&mut selection, &[b, c], &[b, c], true);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[a, b, c][..], Some(b))
        );
        clicked_parts(&mut selection, &[a, b], &[a], true);
        assert_eq!(
            (selection.elements(), selection.active_element()),
            (&[b, c][..], Some(b))
        );
        assert_eq!(selection.objects(), [NodeId(1)]);
    }

    #[test]
    fn clicks_select_alone_activate_or_deselect_as_blender_and_carto_do() {
        let (a, b) = (NodeId(10), NodeId(20));
        let mut selection = Selection::default();
        clicked(&mut selection, Some(a), false);
        assert_eq!(
            (selection.objects(), selection.active()),
            (&[a][..], Some(a))
        );
        // Shift adds b, active.
        clicked(&mut selection, Some(b), true);
        assert_eq!(
            (selection.objects(), selection.active()),
            (&[a, b][..], Some(b))
        );
        // A plain click on a selected object makes it active and keeps the others.
        clicked(&mut selection, Some(a), false);
        assert_eq!(
            (selection.objects(), selection.active()),
            (&[a, b][..], Some(a))
        );
        // Shift on the active one deselects it.
        clicked(&mut selection, Some(a), true);
        assert_eq!(selection.objects(), [b]);
        // Shift over nothing changes nothing; a plain click there deselects everything.
        clicked(&mut selection, None, true);
        assert_eq!(selection.objects(), [b]);
        clicked(&mut selection, None, false);
        assert!(selection.is_empty());
        // A plain click on an object not selected selects it alone.
        clicked(&mut selection, Some(a), false);
        clicked(&mut selection, Some(b), true);
        clicked(&mut selection, Some(NodeId(30)), false);
        assert_eq!(selection.objects(), [NodeId(30)]);
    }
}
