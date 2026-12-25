//! The row of an object a node reads ([`row`]): a Boolean's operand, an Along Path's content,
//! an instance's source.
//!
//! - **The object** shows by its kind's icon and its name in a dropdown. Its menu lists the
//!   objects that may take its place, by name whatever their case, and searches them as the
//!   person types ([`koebi_ui::Ui::search_menu`]): the path objects whose link there would
//!   close no loop ([`ops::operands`], [`ops::contents`], [`ops::sources`]). They are listed
//!   again when the document's outline changes, its links among it, not while a gesture runs.
//! - **Beside it**, the eyedropper picks the object in any viewport or Outliner of any window
//!   ([`crate::editors::picking`]): it shows pressed while its session lasts, which a press on
//!   it again, as anywhere else, ends. A cross clears the object where nothing may stand for
//!   it.
//! - **Each choice is one undo step**, run by the panel showing the row. While a gesture runs,
//!   the row waits, and its eyedropper gives up.

use std::cmp::Ordering;

use koebi_core::{Rect, Vec2};
use koebi_doc::{Document, NodeId, ops};
use koebi_i18n::{n_, tr, trc};
use koebi_icons::IconId;
use koebi_ui::{
    Align, Button, ButtonGroup, GroupCell, MenuItem, MenuItems, MenuState, Placement,
    PropertyGroup, Track, Ui, WidgetId,
};

use super::kind_of;
use crate::editors::objects::ObjectKind;
use crate::editors::picking::Picking;
use crate::editors::placement::Editing;

/// The eyedropper's tip, a message to translate.
const EYEDROPPER: &str = n_!("Picks the object in a viewport or an outliner");

/// The object a node reads, as its row shows it and sets it.
#[derive(Debug)]
pub(super) struct Picked {
    /// Its row's label, a message to translate.
    pub(super) label: &'static str,
    /// The object the node reads.
    pub(super) of: fn(&Document, NodeId) -> Option<NodeId>,
    /// The objects that may stand there, sorted by id.
    pub(super) candidates: fn(&Document, NodeId) -> Vec<NodeId>,
    /// Sets the object the node reads; `None` clears it.
    pub(super) set: fn(&mut Document, NodeId, Option<NodeId>) -> Result<(), ops::OpError>,
    /// The name of the step that does it, a message to translate.
    pub(super) step: &'static str,
    /// The dropdown's tip, a message to translate.
    pub(super) tip: &'static str,
    /// The tip, to translate, of the cross clearing it, when the node may read nothing.
    pub(super) clear: Option<&'static str>,
}

/// A Boolean's operand.
pub(super) const OPERAND: Picked = Picked {
    label: n_!("Operand"),
    of: ops::operand_of,
    candidates: ops::operands,
    set: ops::set_operand,
    step: n_!("Set Operand"),
    tip: n_!("The object the geometry is combined with"),
    clear: Some(n_!(
        "Combines the geometry with nothing: it passes unchanged"
    )),
};

/// An Along Path's content.
pub(super) const CONTENT: Picked = Picked {
    label: n_!("Content"),
    of: ops::copied_by,
    candidates: ops::contents,
    set: ops::set_copied,
    step: n_!("Set Content"),
    tip: n_!("The object copied along the path"),
    clear: Some(n_!(
        "Copies nothing: what the object draws passes unchanged"
    )),
};

/// An instance's source.
pub(super) const SOURCE: Picked = Picked {
    label: n_!("Source"),
    of: ops::source_of,
    candidates: ops::sources,
    set: |document, instance, source| match source {
        Some(source) => ops::set_source(document, instance, source),
        // An instance always shows an object.
        None => Ok(()),
    },
    step: n_!("Set Source"),
    tip: n_!("The object the instance shows"),
    clear: None,
};

/// What the person did with a row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Pick {
    /// Chose this object.
    Object(NodeId),
    /// Cleared it: the node reads nothing.
    Cleared,
}

impl Pick {
    /// The object chosen, `None` when cleared.
    pub(super) const fn object(self) -> Option<NodeId> {
        match self {
            Self::Object(object) => Some(object),
            Self::Cleared => None,
        }
    }
}

/// What a row keeps between frames: its menu, and the objects that may stand in it.
#[derive(Clone, Debug, Default)]
pub(super) struct PickerState {
    menu: MenuState,
    /// The node the row was last shown for: another one's starts closed.
    node: Option<NodeId>,
    /// The objects that may stand in the row, sorted by id, and the node and outline revision
    /// they were found for.
    allowed: Vec<NodeId>,
    allowed_for: Option<(NodeId, u64)>,
    /// The same with their icons, sorted by name, as the menu lists them.
    listed: Vec<(NodeId, IconId)>,
    /// Those the search finds this frame, by their index in `listed`: a choice's index finds
    /// its object.
    found: Vec<usize>,
    items: MenuItems,
}

impl PickerState {
    /// The objects its menu lists this frame, while open.
    #[cfg(test)]
    pub(super) fn found(&self) -> Vec<NodeId> {
        self.found
            .iter()
            .map(|&index| self.listed[index].0)
            .collect()
    }
}

/// The name of object `node` of `document`.
fn name_of(document: &Document, node: NodeId) -> &str {
    (document.graph().node(node)).map_or("", |node| node.name.as_str())
}

/// The order of names `a` and `b` as a list shows them: whatever their case first.
fn by_name(a: &str, b: &str) -> Ordering {
    let folded = |name: &str| {
        name.chars()
            .flat_map(char::to_lowercase)
            .collect::<Vec<_>>()
    };
    // Allocation-free while both fold to single characters, as most names do.
    let (mut left, mut right) = (a.chars(), b.chars());
    loop {
        match (left.next(), right.next()) {
            (None, None) => return a.cmp(b),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) => {
                let (mut x, mut y) = (x.to_lowercase(), y.to_lowercase());
                if x.len() != 1 || y.len() != 1 {
                    return folded(a).cmp(&folded(b)).then_with(|| a.cmp(b));
                }
                match x.next().cmp(&y.next()) {
                    Ordering::Equal => {}
                    order => return order,
                }
            }
        }
    }
}

/// Finds again, when the outline changed, what may stand in the row of `node` as `picked`
/// says.
fn find(state: &mut PickerState, document: &Document, node: NodeId, picked: &Picked) {
    let allowed_for = Some((node, document.outline_revision()));
    if state.allowed_for == allowed_for {
        return;
    }
    state.allowed_for = allowed_for;
    state.allowed = (picked.candidates)(document, node);
    state.listed.clear();
    state.listed.extend(state.allowed.iter().map(|&object| {
        let kind = ObjectKind::of(document, object).unwrap_or(ObjectKind::Path);
        (object, kind.icon())
    }));
    (state.listed).sort_by(|&(a, _), &(b, _)| {
        by_name(name_of(document, a), name_of(document, b)).then(a.cmp(&b))
    });
}

/// The row of what `node` (a path object's modifier, or an instance) reads as `picked` says,
/// in `rows`, under `id`, its menu inside `window`: the object in a dropdown listing those that
/// may take its place; the eyedropper, its session in `picking`; clearing it. What the person
/// chose, in the menu or with the eyedropper.
pub(super) fn row(
    ui: &mut Ui<'_>,
    (id, rows, window): (WidgetId, &mut PropertyGroup<'_>, Rect),
    editing: &Editing<'_>,
    (node, picked): (NodeId, &Picked),
    (state, picking): (&mut PickerState, &mut Picking),
) -> Option<Pick> {
    let session = &*editing.session;
    let document = session.document();
    if state.node != Some(node) {
        state.node = Some(node);
        state.menu.close();
    }
    let current = (picked.of)(document, node);
    let is_idle = session.owner().is_none();
    if is_idle {
        find(state, document, node, picked);
    } else {
        state.menu.close();
    }
    let asker = picking.asker(id, node);
    if !is_idle && picking.asks(asker) {
        // Another gesture took over.
        picking.cancel();
    }
    picking.keep(asker);
    // Taken only to apply it: another gesture under way would refuse it.
    let eyedropped = is_idle.then(|| picking.take(asker)).flatten();
    let is_picking = picking.asks(asker);
    let at = rows.row(ui, tr(picked.label));
    let dropdown = Button::new(id.with(0))
        .dropdown_look()
        .align(Align::Start)
        .trailing_icon(koebi_icons::interface::CHEVRON_DOWN)
        .trailing_at_end(true)
        .enabled(is_idle)
        .menu(&mut state.menu, Placement::BELOW);
    let dropdown = match current {
        Some(current) => dropdown
            .label(name_of(document, current))
            .leading_icon(kind_of(session, current).0),
        // No object: as an object's name reads.
        None => dropdown.label(trc("object", "None")),
    };
    let side = at.height();
    let mut cells = [
        GroupCell::new(dropdown),
        GroupCell::new(
            Button::new(id.with(1))
                .icon(koebi_icons::interface::EYEDROPPER)
                .selected(is_picking)
                .enabled(is_idle),
        ),
        GroupCell::new(
            Button::new(id.with(2))
                .icon(koebi_icons::interface::CLOSE)
                .enabled(is_idle && current.is_some()),
        ),
    ];
    let count = if picked.clear.is_some() { 3 } else { 2 };
    let tracks = [Track::Share(1.0), Track::Fixed(side), Track::Fixed(side)];
    let response =
        ButtonGroup::horizontal()
            .columns(&tracks[..count])
            .show(ui, at, &mut cells[..count]);
    // Under each cell: the dropdown up to the buttons, each button a square at the end.
    let span =
        |from: f32, to: f32| Rect::from_min_max(Vec2::new(from, at.min.y), Vec2::new(to, at.max.y));
    let buttons = at.max.x - (count - 1) as f32 * side;
    let spans = [
        span(at.min.x, buttons),
        span(buttons, buttons + side),
        span(buttons + side, at.max.x),
    ];
    let tips = [picked.tip, EYEDROPPER].into_iter().chain(picked.clear);
    for (index, (cell, tip)) in spans.into_iter().zip(tips).enumerate() {
        ui.tooltip(id.with(index as u64), tr(tip), cell);
    }
    let chosen = menu(ui, id, window, document, current, state);
    match response.clicked {
        // While its session lasts, a press on it ends it before it sees it.
        Some(1) => {
            picking.start(asker, &state.allowed);
            None
        }
        Some(2) => Some(Pick::Cleared),
        _ => chosen.or(eyedropped).map(Pick::Object),
    }
}

/// The dropdown's menu while open, inside `window`: the objects that may stand in the row,
/// those its search finds, `current` marked. The one chosen.
fn menu(
    ui: &mut Ui<'_>,
    id: WidgetId,
    window: Rect,
    document: &Document,
    current: Option<NodeId>,
    state: &mut PickerState,
) -> Option<NodeId> {
    if !state.menu.is_open() {
        return None;
    }
    let PickerState {
        menu,
        listed,
        found,
        items,
        ..
    } = state;
    found.clear();
    found.extend(
        (listed.iter().enumerate())
            .filter(|&(_, &(object, _))| menu.finds(name_of(document, object)))
            .map(|(index, _)| index),
    );
    let shown = found.iter().map(|&index| {
        let (object, icon) = listed[index];
        MenuItem::action(name_of(document, object))
            .icon(icon)
            .selected(Some(object) == current)
    });
    let choice = items.with(shown, |shown| {
        ui.search_menu(id.with(3), menu, shown, window, tr("Search"))
    });
    let index = *found.get(choice?.index())?;
    Some(listed[index].0)
}
