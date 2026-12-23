//! The lists of the selected marks' objects in the Marks tab: the panels of the first selected
//! mark's ([`object`](super::object)), one per object titled by its shape, and the menus adding
//! one.
//!
//! - **A mark's own objects**, then the menu adding one below them.
//! - **The objects at a gap's two ends**, in the gap's panel, one level deeper: a row per end
//!   holds the menu adding one there, its panels below. An end takes any shape but a gap, which
//!   opens nothing there.
//! - **An edit** goes to the object at the same [place](ObjectPlace) in every selected mark that
//!   has one: an end is the end of the gap at the same place, so that a mark holding another
//!   object there is left alone.
//! - **The cross** of a panel's header removes the object from each, once every panel of its
//!   list is drawn: the tab measures the frame it showed, and stays scrolled where it was. The
//!   menu adds an object of the shape chosen to each, counted as its mark or its gap counts
//!   ([`ops::add_mark_objects`]). One step each.
//! - **Folding** is the tab's, kept by place: undo brings an object back, not how its panel was.

use koebi_core::{Rect, Vec2};
use koebi_doc::marks::MarkShape;
use koebi_doc::marks::edit::{GapEnd, ObjectList, ObjectPlace};
use koebi_doc::ops;
use koebi_i18n::{n_, tr};
use koebi_ui::{
    Button, CollapsiblePanel, CollapsiblePanelState, Dropdown, MenuItem, MenuState, Ui, WidgetId,
};

use super::object::{ObjectMenus, SeenObject, offered};
use super::{Editing, UNBOUNDED, first, held, rows};
use crate::editors::mark_shapes::{SHAPES, shape_choice};
use crate::editors::viewport::sidebar::fields::Edits;

/// The undo step of an object added to the marks.
const ADD: &str = n_!("Add Mark Object");

/// The undo step of an object removed from the marks.
const REMOVE: &str = n_!("Remove Mark Object");

/// The rows of a gap's ends, as they read.
const ENDS: [(GapEnd, &str); 2] = [
    (GapEnd::Start, n_!("Start Objects")),
    (GapEnd::End, n_!("End Objects")),
];

/// The panels of a list of objects, by place, and the menu adding one to it.
#[derive(Clone, Debug, Default, PartialEq)]
pub(super) struct ListView {
    objects: Vec<ObjectView>,
    add: MenuState,
}

/// An object's panel, its menus, and the lists at its ends when it is a gap.
#[derive(Clone, Debug, PartialEq)]
struct ObjectView {
    panel: CollapsiblePanelState,
    menus: ObjectMenus,
    ends: [ListView; 2],
}

impl Default for ObjectView {
    fn default() -> Self {
        Self {
            panel: CollapsiblePanelState::new(true),
            menus: ObjectMenus::default(),
            ends: Default::default(),
        }
    }
}

impl Editing<'_> {
    /// The first selected mark's objects between `left` and `right` from `y`, kept in `view`:
    /// their panels, then the menu adding one. Where they end.
    pub(super) fn objects(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        (left, right, y): (f32, f32, f32),
        view: &mut ListView,
    ) -> f32 {
        let gap = ui.styles().collapsible_panel.gap;
        let list = ObjectList::Mark;
        let y = self.panels(ui, id, (left, right, y), (list, gap), &mut view.objects);
        let row = ui.styles().property_group.row_height;
        let at = Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + row));
        self.add_object(ui, id, at, list, &mut view.add);
        y + row
    }

    /// The panels of the objects of `list` between `left` and `right` from `y`, kept in
    /// `views`, each with its cross, and `gap` after each. Where they end.
    fn panels(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        (left, right, mut y): (f32, f32, f32),
        (list, gap): (ObjectList, f32),
        views: &mut Vec<ObjectView>,
    ) -> f32 {
        // The cross of an object's header: a square slot.
        let slot = ui.styles().property_group.decorator_width;
        let mut removed = None;
        let mut index = 0;
        while let Some(object) = self.object_seen(ObjectPlace::new(list, index)) {
            if views.len() == index {
                views.push(ObjectView::default());
            }
            let Some(ObjectView { panel, menus, ends }) = views.get_mut(index) else {
                break;
            };
            let place = ObjectPlace::new(list, index);
            let (_, label, icon) = shape_choice(object.shape);
            let at = Rect::from_min_max(Vec2::new(left, y), Vec2::new(right, y + UNBOUNDED));
            let key = id.with(100 + index as u64);
            let shown = CollapsiblePanel::new(key, panel, tr(label))
                .icon(icon)
                .trailing(slot)
                .show(ui, at, |ui, rect| {
                    let rows = key.with(0);
                    let used = self.object(ui, rows, rect, (place, object), menus);
                    if list == ObjectList::Mark && object.shape == MarkShape::Gap {
                        self.ends(ui, rows, (rect, used), index, ends)
                    } else {
                        used
                    }
                });
            y += shown.height + gap;
            let crossed = shown
                .trailing
                .is_some_and(|cross| self.cross(ui, key.with(1), cross));
            if crossed {
                removed = Some(place);
            }
            index += 1;
        }
        // An object added where there was one no longer opens as a new one does.
        views.truncate(index);
        // Every panel drawn: the next frame shows the objects after it moved up.
        if let Some(place) = removed {
            self.remove_object(place, views);
        }
        y
    }

    /// The objects at the ends of gap `index` in `rect`, below the `used` height of its rows,
    /// kept in `views`: for each end, a row holding the menu that adds one there, then their
    /// panels. The height used with them.
    fn ends(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        (rect, used): (Rect, f32),
        index: usize,
        views: &mut [ListView; 2],
    ) -> f32 {
        let style = &ui.styles().property_group;
        let (row_gap, group_gap) = (style.row_gap, style.group_gap);
        let mut y = rect.min.y + used;
        for ((end, label), view) in ENDS.into_iter().zip(views) {
            let list = ObjectList::GapEnd(index, end);
            let id = id.with(20 + end.index() as u64);
            y += group_gap;
            let mut rows = rows(ui, Rect::from_min_max(Vec2::new(rect.min.x, y), rect.max));
            let at = rows.row(ui, tr(label));
            self.add_object(ui, id, at, list, &mut view.add);
            y += rows.height() + row_gap;
            let span = (rect.min.x, rect.max.x, y);
            y = self.panels(ui, id, span, (list, 0.0), &mut view.objects);
        }
        y - rect.min.y
    }

    /// What the panel of the first selected mark's object at `place` shows, if it has one.
    fn object_seen(&self, place: ObjectPlace) -> Option<SeenObject> {
        let document = self.session.document();
        let mark = first(document, self.selected)?;
        let width = ops::stroke_width(document, mark.stroke)?;
        SeenObject::of(held(document, mark)?.1, place, width)
    }

    /// The cross removing an object, in `rect` of a panel's header: whether it was clicked.
    fn cross(&self, ui: &mut Ui<'_>, id: WidgetId, rect: Rect) -> bool {
        let clicked = Button::new(id)
            .icon(koebi_icons::interface::CLOSE)
            .enabled(self.idle)
            .show(ui, rect)
            .clicked;
        ui.tooltip(id, tr("Remove Object"), rect);
        clicked
    }

    /// Removes the object at `place` from each selected mark that has one, as one step; its
    /// panel's state in `views`, its list's, goes with it, so that the objects after it keep
    /// theirs.
    fn remove_object(&mut self, place: ObjectPlace, views: &mut Vec<ObjectView>) {
        let selected = self.selected;
        let removed = Edits::once(self.session, REMOVE, |document| {
            ops::remove_mark_objects(document, selected, place)
        });
        if removed.is_some_and(|count| count > 0) && place.index < views.len() {
            views.remove(place.index);
        }
    }

    /// The menu of the list `id` adding an object of the shape chosen after those of `list` in
    /// each selected mark that has it, in `rect`, kept in `menu`: one step.
    fn add_object(
        &mut self,
        ui: &mut Ui<'_>,
        id: WidgetId,
        rect: Rect,
        list: ObjectList,
        menu: &mut MenuState,
    ) {
        let items = SHAPES.map(|(_, label, icon)| MenuItem::action(tr(label)).icon(icon));
        if let Some(choice) = Dropdown::new(id.with(3), menu, &items[..offered(list)])
            .leading_icon(koebi_icons::interface::PLUS)
            .label(tr("Add Object"))
            .enabled(self.idle)
            .show(ui, rect, self.window)
            && let Some(&(shape, ..)) = SHAPES.get(choice.index())
        {
            let selected = self.selected;
            Edits::once(self.session, ADD, |document| {
                ops::add_mark_objects(document, selected, list, shape)
            });
        }
    }
}
