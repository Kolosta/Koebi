//! The field of an object a node reads (ADR 0032, ADR 0042): what a Properties row
//! ([`super::properties`]) and a Node Graph node ([`super::node_graph`]) both show of it
//! ([`show`]).
//!
//! - **The object** shows by its kind's icon and its name in a dropdown; with none, it reads
//!   *None*. Its menu lists the objects that may stand there ([`Listed`]), by name whatever their
//!   case, and searches them as the person types ([`koebi_ui::Ui::search_menu`]). They are
//!   listed again when the document's outline or its structure changes: a link or a reference
//!   set elsewhere may let an object stand there, or no longer.
//! - **Beside it**, the eyedropper picks the object in any viewport or Outliner of any window
//!   ([`super::picking`], [`Eyedropper`]): it shows pressed while its session lasts, which a press
//!   on it again, as anywhere else, ends. The select button selects the object alone, active
//!   ([`select`]). Where the node may read nothing, a cross clears it.
//! - **While a gesture runs,** the field waits, and its eyedropper gives up.

use std::cmp::Ordering;

use koebi_core::{Rect, Vec2};
use koebi_doc::session::Owner;
use koebi_doc::{Document, NodeId, Session};
use koebi_i18n::{n_, tr, trc};
use koebi_icons::IconId;
use koebi_ui::{
    Align, Button, ButtonGroup, GroupCell, MenuItem, MenuItems, MenuState, Placement, Track, Ui,
    WidgetId,
};

use super::objects::ObjectKind;
use super::picking::{Asker, Picking};

/// The eyedropper's tip, a message to translate.
const EYEDROPPER: &str = n_!("Picks the object in a viewport or an outliner");

/// The select button's tip, a message to translate.
const SELECT: &str = n_!("Selects the object");

/// The parts of a field, under its id.
pub(crate) mod ids {
    /// The dropdown.
    pub(crate) const DROPDOWN: u64 = 0;
    /// The eyedropper.
    pub(crate) const EYEDROPPER: u64 = 1;
    /// The cross clearing the object.
    pub(crate) const CLEAR: u64 = 2;
    /// The dropdown's menu, its search.
    pub(crate) const SEARCH: u64 = 3;
    /// The select button.
    pub(crate) const SELECT: u64 = 4;
}

/// How many buttons a field shows after its dropdown: the eyedropper, the select button, and
/// the cross when it `clears`.
pub(crate) const fn buttons(clears: bool) -> usize {
    if clears { 3 } else { 2 }
}

/// The object `object` of `document` as a field shows it: its name and its kind's icon.
pub(crate) fn shown(document: &Document, object: NodeId) -> (&str, IconId) {
    (name_of(document, object), icon_of(document, object))
}

/// The name of object `node` of `document`'s top graph.
pub(crate) fn name_of(document: &Document, node: NodeId) -> &str {
    (document.graph().node(node)).map_or("", |node| node.name.as_str())
}

/// The icon of `object`'s kind, as the Outliner's rows show it.
pub(crate) fn icon_of(document: &Document, object: NodeId) -> IconId {
    ObjectKind::of(document, object)
        .unwrap_or(ObjectKind::Path)
        .icon()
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

/// The objects that may stand in a field, kept from frame to frame: found again when the
/// field or the document's outline changes.
#[derive(Clone, Debug, Default)]
pub(crate) struct Listed {
    /// The objects, sorted by id, and the input, outline revision and structure they were
    /// found for.
    allowed: Vec<NodeId>,
    allowed_for: Option<((NodeId, usize), u64, u64)>,
    /// The same with their icons, sorted by name, as the menu lists them.
    named: Vec<(NodeId, IconId)>,
    /// Those the search finds this frame, by their index in `named`: a choice's index finds
    /// its object.
    found: Vec<usize>,
    items: MenuItems,
}

impl Listed {
    /// Finds again, when the outline or the structure of `document` changed or another field
    /// `key` shows (a node and an input's index, or a node and 0 for a row of Properties), the
    /// objects that may stand in it: `candidates`, sorted by id.
    pub(crate) fn find(
        &mut self,
        document: &Document,
        key: (NodeId, usize),
        candidates: impl FnOnce() -> Vec<NodeId>,
    ) {
        let outline = document.outline_revision();
        let allowed_for = Some((key, outline, document.graph().structure()));
        if self.allowed_for == allowed_for {
            return;
        }
        self.allowed_for = allowed_for;
        self.allowed = candidates();
        self.named.clear();
        (self.named).extend(
            self.allowed
                .iter()
                .map(|&object| (object, icon_of(document, object))),
        );
        (self.named).sort_by(|&(a, _), &(b, _)| {
            by_name(name_of(document, a), name_of(document, b)).then(a.cmp(&b))
        });
    }

    /// The objects that may stand in the field, sorted by id: what the eyedropper may pick.
    pub(crate) fn allowed(&self) -> &[NodeId] {
        &self.allowed
    }

    /// The objects the menu lists this frame, while open.
    #[cfg(test)]
    pub(crate) fn found(&self) -> Vec<NodeId> {
        self.found
            .iter()
            .map(|&index| self.named[index].0)
            .collect()
    }

    /// The field `id`'s menu `menu` while open, inside `window`: the objects of `document`
    /// that may stand in it, those its search finds, `current` marked. The one chosen.
    pub(crate) fn menu(
        &mut self,
        ui: &mut Ui<'_>,
        (id, menu, window): (WidgetId, &mut MenuState, Rect),
        document: &Document,
        current: Option<NodeId>,
    ) -> Option<NodeId> {
        if !menu.is_open() {
            return None;
        }
        let Self {
            named,
            found,
            items,
            ..
        } = self;
        found.clear();
        found.extend(
            (named.iter().enumerate())
                .filter(|&(_, &(object, _))| menu.finds(name_of(document, object)))
                .map(|(index, _)| index),
        );
        let shown = found.iter().map(|&index| {
            let (object, icon) = named[index];
            MenuItem::action(name_of(document, object))
                .icon(icon)
                .selected(Some(object) == current)
        });
        let choice = items.with(shown, |shown| {
            ui.search_menu(id.with(ids::SEARCH), menu, shown, window, tr("Search"))
        });
        let index = *found.get(choice?.index())?;
        Some(named[index].0)
    }
}

/// A button of a field the person pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Pressed {
    /// The eyedropper: its session starts.
    Eyedropper,
    /// The select button: the object is to be selected.
    Select,
    /// The cross: the object is to be cleared.
    Clear,
}

/// How a field shows.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Look<'a> {
    /// The object it reads, as its name and its kind's icon; `None` for none.
    pub(crate) current: Option<(&'a str, IconId)>,
    /// Whether it may change: no gesture runs, and no link drives the input.
    pub(crate) is_enabled: bool,
    /// Whether its eyedropper's session lasts.
    pub(crate) is_picking: bool,
    /// The dropdown's tip, a message to translate.
    pub(crate) tip: &'static str,
    /// The tip, to translate, of the cross clearing it, when the node may read nothing.
    pub(crate) clear: Option<&'static str>,
}

/// Shows field `id` in `at` as `look` says: the dropdown, opening `menu` below it, then the
/// eyedropper, the select button and the cross, squares as high as the field, each with its tip.
/// The button pressed, if any.
pub(crate) fn show(
    ui: &mut Ui<'_>,
    id: WidgetId,
    at: Rect,
    menu: &mut MenuState,
    look: Look<'_>,
) -> Option<Pressed> {
    let Look {
        current,
        is_enabled,
        is_picking,
        tip,
        clear,
    } = look;
    let dropdown = Button::new(id.with(ids::DROPDOWN))
        .dropdown_look()
        .align(Align::Start)
        .trailing_icon(koebi_icons::interface::CHEVRON_DOWN)
        .trailing_at_end(true)
        .enabled(is_enabled)
        .menu(menu, Placement::BELOW);
    let dropdown = match current {
        Some((name, icon)) => dropdown.label(name).leading_icon(icon),
        // No object: as an object's name reads.
        None => dropdown.label(trc("object", "None")),
    };
    let square = |part: u64, icon: IconId| Button::new(id.with(part)).icon(icon);
    let mut cells = [
        GroupCell::new(dropdown),
        GroupCell::new(
            square(ids::EYEDROPPER, koebi_icons::interface::EYEDROPPER)
                .selected(is_picking)
                .enabled(is_enabled),
        ),
        GroupCell::new(
            square(ids::SELECT, koebi_icons::tools::SELECT)
                .enabled(is_enabled && current.is_some()),
        ),
        GroupCell::new(
            square(ids::CLEAR, koebi_icons::interface::CLOSE)
                .enabled(is_enabled && current.is_some()),
        ),
    ];
    let count = 1 + buttons(clear.is_some());
    let side = at.height();
    let tracks = [
        Track::Share(1.0),
        Track::Fixed(side),
        Track::Fixed(side),
        Track::Fixed(side),
    ];
    let response =
        ButtonGroup::horizontal()
            .columns(&tracks[..count])
            .show(ui, at, &mut cells[..count]);
    // Under each cell: the dropdown up to the buttons, each button a square at the end.
    #[allow(clippy::cast_precision_loss, reason = "four cells at most")]
    let buttons = at.max.x - (count - 1) as f32 * side;
    let span =
        |from: f32, to: f32| Rect::from_min_max(Vec2::new(from, at.min.y), Vec2::new(to, at.max.y));
    let parts = [
        (ids::DROPDOWN, tip, span(at.min.x, buttons)),
        (ids::EYEDROPPER, EYEDROPPER, span(buttons, buttons + side)),
        (
            ids::SELECT,
            SELECT,
            span(buttons + side, buttons + 2.0 * side),
        ),
    ];
    let cross = clear.map(|clear| (ids::CLEAR, clear, span(buttons + 2.0 * side, at.max.x)));
    for (part, tip, cell) in parts.into_iter().chain(cross) {
        ui.tooltip(id.with(part), tr(tip), cell);
    }
    match response.clicked {
        Some(1) => Some(Pressed::Eyedropper),
        Some(2) => Some(Pressed::Select),
        Some(3) => Some(Pressed::Clear),
        _ => None,
    }
}

/// What a field's eyedropper says this frame.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Eyedropper {
    /// The field, as the session knows it.
    pub(crate) asker: Asker,
    /// The object it picked, to set now.
    pub(crate) picked: Option<NodeId>,
    /// Whether its session lasts.
    pub(crate) is_picking: bool,
}

/// The eyedropper of field `id`, reading an object for `node`, in `picking`'s session, kept
/// going while the field is drawn: given up while a gesture runs (`is_idle` false), what it
/// picked taken only when none does, for another gesture would refuse it.
pub(crate) fn eyedropper(
    picking: &mut Picking,
    (id, node): (WidgetId, NodeId),
    is_idle: bool,
) -> Eyedropper {
    let asker = picking.asker(id, node);
    if !is_idle && picking.asks(asker) {
        // Another gesture took over.
        picking.cancel();
    }
    picking.keep(asker);
    let picked = is_idle.then(|| picking.take(asker)).flatten();
    Eyedropper {
        asker,
        picked,
        is_picking: picking.asks(asker),
    }
}

/// Selects `object` of `session`'s document alone, active, as `owner`: one step of the history.
/// A gesture under way keeps the selection as it is.
pub(crate) fn select(session: &mut Session, owner: Owner, object: NodeId) {
    let mut selection = session.selection().clone();
    selection.clear();
    selection.select(object);
    if let Err(error) = session.select(owner, selection) {
        koebi_core::warn!("an object field could not select its object: {error:?}");
    }
}

#[cfg(test)]
mod tests {
    use super::by_name;

    #[test]
    fn names_sort_whatever_their_case_then_by_case() {
        let mut names = ["beta", "Alpha", "alpha", "Été", "gamma", "ÉTÉ"];
        names.sort_by(|a, b| by_name(a, b));
        assert_eq!(names, ["Alpha", "alpha", "beta", "gamma", "ÉTÉ", "Été"]);
    }
}
