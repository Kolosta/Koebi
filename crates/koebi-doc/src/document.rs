//! The document: its graph, its collections, its swatches and its setup, changed only through
//! edits, grouped in transactions kept in a bounded history (ADR 0028, ADR 0032).
//!
//! An open transaction is live: its edits show in the document as they apply. Committing it
//! makes it one undo step; cancelling it reverts its edits. A continuous gesture (a drag, a
//! slider) keeps one transaction open: setting the same thing again keeps only the first
//! inverse, so that undoing goes back to before the gesture in one step.
//!
//! An operation that runs inside an open transaction (an operation within a gesture) takes a
//! *savepoint*: released, its edits stay in the transaction; rolled back, exactly its own edits
//! are reverted, and the transaction goes on.

use std::collections::VecDeque;
use std::sync::Arc;

use crate::collection::{CollectionId, Collections};
use crate::edit::{self, Edit, EditError, PlacedLink};
use crate::graph::{Graph, GroupId, Interface, KindRef, Link, LinkId, NodeId, SocketRef};
use crate::kind::NodeKind;
use crate::session::{Focus, Mode, Selection};
use crate::setup::Setup;
use crate::swatch::{SwatchId, Swatches};

/// How many steps the history keeps by default (Settings › General).
pub const HISTORY: usize = 256;

/// A transaction: a label, and the edits that revert it, in the order to apply them.
#[derive(Clone, Debug, PartialEq)]
pub struct Transaction {
    /// What it does, for the Edit menu ("Add rectangle").
    pub label: String,
    /// The edits that revert it, in order.
    revert: Vec<Edit>,
    /// Whether it changes the document (selection and mode steps do not).
    marks_changed: bool,
}

/// The edits applied since a savepoint, with how many inverses the transaction held then.
#[derive(Clone, Debug, PartialEq)]
struct Savepoint {
    /// Every inverse since the savepoint, in the order to apply them.
    revert: Vec<Edit>,
    /// The length of the transaction's inverses when it was taken.
    recorded: usize,
}

/// A document: a graph, collections, swatches, its setup and their history.
#[derive(Clone, Debug, PartialEq)]
pub struct Document {
    graph: Graph,
    collections: Collections,
    swatches: Swatches,
    setup: Setup,
    /// The mode and the selection.
    focus: Focus,
    open: Option<Transaction>,
    /// Savepoints within the open transaction, innermost last.
    savepoints: Vec<Savepoint>,
    undo: VecDeque<Transaction>,
    redo: Vec<Transaction>,
    limit: usize,
    changed: bool,
    /// Advanced by every edit applied, undone, redone or rolled back.
    revision: u64,
    /// Advanced by the edits that change the outline ([`Document::outline_revision`]).
    outline: u64,
}

impl Default for Document {
    fn default() -> Self {
        Self::new()
    }
}

impl Document {
    /// An empty document.
    pub fn new() -> Self {
        Self {
            graph: Graph::new(),
            collections: Collections::default(),
            swatches: Swatches::default(),
            setup: Setup::default(),
            focus: Focus::default(),
            open: None,
            savepoints: Vec::new(),
            undo: VecDeque::new(),
            redo: Vec::new(),
            limit: HISTORY,
            changed: false,
            revision: 0,
            outline: 0,
        }
    }

    /// A document holding `graph`, `collections`, `swatches` and `setup`, as a file gave them:
    /// nothing to undo, nothing changed.
    pub(crate) fn restored(
        graph: Graph,
        collections: Collections,
        swatches: Swatches,
        setup: Setup,
    ) -> Self {
        Self {
            graph,
            collections,
            swatches,
            setup,
            ..Self::new()
        }
    }

    /// Its graph.
    pub const fn graph(&self) -> &Graph {
        &self.graph
    }

    /// Its collections.
    pub const fn collections(&self) -> &Collections {
        &self.collections
    }

    /// Its swatches, in their order.
    pub const fn swatches(&self) -> &Swatches {
        &self.swatches
    }

    /// How it is set up: its units, color mode and print technique.
    pub const fn setup(&self) -> Setup {
        self.setup
    }

    /// The mode.
    pub const fn mode(&self) -> Mode {
        self.focus.mode
    }

    /// The selection.
    pub const fn selection(&self) -> &Selection {
        &self.focus.selection
    }

    /// The revision of the whole document: it changes with every edit applied, undone, redone
    /// or rolled back, selection and mode included. What shows any part of the document draws
    /// again when it changes.
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// The revision of the mode and the selection: it changes whenever either does, undone and
    /// redone included.
    pub const fn focus_revision(&self) -> u64 {
        self.focus.revision
    }

    /// The revision of the document's outline: it changes when nodes or links come or go, when
    /// a node is renamed, when a stroke's marks come or go and when collections change, undone
    /// and redone included. Values, other settings, places in the Node Graph and the unused
    /// sockets it shows, mutes, the selection and the mode leave it: what lists the document
    /// (the Outliner) builds its rows again only when it changes.
    pub const fn outline_revision(&self) -> u64 {
        self.outline
    }

    /// Replaces the selection: in the open transaction, or as a step named `label` that does
    /// not mark the document as changed. Nothing happens when it is the same.
    pub fn select(&mut self, selection: Selection, label: &str) {
        if self.focus.selection != selection {
            self.view_step(Edit::Select(Box::new(selection)), label);
        }
    }

    /// Changes the mode, as [`Document::select`] changes the selection.
    pub(crate) fn set_mode(&mut self, mode: Mode) {
        if self.focus.mode != mode {
            self.view_step(Edit::SetMode(mode), "Mode");
        }
    }

    /// Applies a selection or mode edit: in the open transaction, or as a step of its own that
    /// does not mark the document as changed.
    fn view_step(&mut self, edit: Edit, label: &str) {
        let own = self.open.is_none();
        if own {
            self.begin_view(label);
        }
        // Selection and mode edits always apply: there is no error to report.
        self.apply(edit).ok();
        if own {
            self.commit();
        }
    }

    /// The graph, for what edits do not cover: fresh ids, and node values made before they are
    /// added.
    pub(crate) const fn graph_mut(&mut self) -> &mut Graph {
        &mut self.graph
    }

    /// Adds a node of the application's `kind`, as an edit; returns its id.
    ///
    /// # Errors
    ///
    /// When the edit does not apply (it always does on a well-formed document).
    pub fn add_node(&mut self, kind: &'static NodeKind) -> Result<NodeId, EditError> {
        let node = self.graph.new_node(KindRef::Static(kind), kind.name);
        let id = node.id();
        self.apply(Edit::AddNode(Box::new(node)))?;
        Ok(id)
    }

    /// Adds a node group named `name` with `interface`, as an edit: a graph holding its Group
    /// Input and Group Output nodes (ADR 0036). Returns its id.
    ///
    /// # Errors
    ///
    /// When the edit does not apply (it always does on a well-formed document).
    pub fn add_group(&mut self, name: &str, interface: Interface) -> Result<GroupId, EditError> {
        let (id, group) = self.graph.new_group(name, interface);
        self.apply(Edit::AddGroup {
            id,
            group: Box::new(group),
        })?;
        Ok(id)
    }

    /// Adds a use of node group `group` to the document's graph, as an edit; returns its id.
    ///
    /// # Errors
    ///
    /// When there is no such group.
    pub fn use_group(&mut self, group: GroupId) -> Result<NodeId, EditError> {
        let used = self.graph.group(group).ok_or(EditError::Group(group))?;
        let (name, interface) = (used.name.clone(), Arc::clone(&used.interface));
        let node = self
            .graph
            .new_node(KindRef::Group { group, interface }, name);
        let id = node.id();
        self.apply(Edit::AddNode(Box::new(node)))?;
        Ok(id)
    }

    /// Adds a node of `kind` inside node group `group`, as an edit; returns its id, one of the
    /// group's graph.
    ///
    /// # Errors
    ///
    /// When there is no such group, or the node cannot lie in it ([`EditError::Misplaced`]).
    pub fn add_node_in(&mut self, group: GroupId, kind: KindRef) -> Result<NodeId, EditError> {
        let name = match &kind {
            KindRef::Static(kind) => kind.name.to_owned(),
            KindRef::Group { group: used, .. } => {
                (self.graph.group(*used)).map_or_else(String::new, |used| used.name.clone())
            }
            _ => String::new(),
        };
        let inner = self.graph.group_mut(group).ok_or(EditError::Group(group))?;
        let node = inner.graph.new_node(kind, name);
        let id = node.id();
        self.apply(Edit::InGroup {
            id: group,
            edit: Box::new(Edit::AddNode(Box::new(node))),
        })?;
        Ok(id)
    }

    /// Links output `from` to input `to` inside node group `group`, as edits, as
    /// [`Self::link`] does at the top. Returns the new link, one of the group's graph.
    ///
    /// # Errors
    ///
    /// When there is no such group, or a node or socket does not exist.
    pub fn link_in(
        &mut self,
        group: GroupId,
        from: SocketRef,
        to: SocketRef,
    ) -> Result<LinkId, EditError> {
        let inner = &mut self
            .graph
            .group_mut(group)
            .ok_or(EditError::Group(group))?
            .graph;
        let multi = inner
            .node(to.node)
            .ok_or(EditError::NoNode(to.node))?
            .kind()
            .input(to.index)
            .map(|(_, multi)| multi);
        let replaced = if multi == Some(false) {
            inner.links_into(to).to_vec()
        } else {
            Vec::new()
        };
        let id = inner.new_link_id();
        let inside = |edit: Edit| Edit::InGroup {
            id: group,
            edit: Box::new(edit),
        };
        for old in replaced {
            self.apply(inside(Edit::Unlink(old)))?;
        }
        self.apply(inside(Edit::Link(PlacedLink {
            link: Link { id, from, to },
            position: usize::MAX,
            entry: None,
        })))?;
        Ok(id)
    }

    /// Links output `from` to input `to`, as edits: appended to a multi-input; a single
    /// input's link unlinked first. Returns the new link.
    ///
    /// # Errors
    ///
    /// When a node or socket does not exist.
    pub fn link(&mut self, from: SocketRef, to: SocketRef) -> Result<LinkId, EditError> {
        let multi = self
            .graph
            .node(to.node)
            .ok_or(EditError::NoNode(to.node))?
            .kind()
            .input(to.index)
            .map(|(_, multi)| multi);
        if multi == Some(false) {
            for old in self.graph.links_into(to).to_vec() {
                self.apply(Edit::Unlink(old))?;
            }
        }
        let id = self.graph.new_link_id();
        self.apply(Edit::Link(PlacedLink {
            link: Link { id, from, to },
            position: usize::MAX,
            entry: None,
        }))?;
        Ok(id)
    }

    /// A fresh collection id.
    pub fn new_collection_id(&mut self) -> CollectionId {
        CollectionId(self.graph.new_id())
    }

    /// A fresh swatch id.
    pub fn new_swatch_id(&mut self) -> SwatchId {
        SwatchId(self.graph.new_id())
    }

    /// Opens a transaction named `label`. One already open is committed first.
    pub fn begin(&mut self, label: impl Into<String>) {
        self.commit();
        self.open = Some(Transaction {
            label: label.into(),
            revert: Vec::new(),
            marks_changed: true,
        });
    }

    /// Opens a transaction that does not mark the document as changed: a selection or a mode
    /// step, which the history keeps as Carto and Blender do.
    pub fn begin_view(&mut self, label: impl Into<String>) {
        self.begin(label);
        if let Some(open) = &mut self.open {
            open.marks_changed = false;
        }
    }

    /// Applies `edit`: in the open transaction, or in one of its own.
    ///
    /// # Errors
    ///
    /// When the edit does not apply; the document is unchanged.
    pub fn apply(&mut self, edit: Edit) -> Result<(), EditError> {
        let own = self.open.is_none();
        if own {
            self.begin("Edit");
        }
        let target = edit.target();
        let result = self.put(edit);
        if let (Ok(inverse), Some(open)) = (&result, &mut self.open) {
            // A savepoint keeps every inverse, to revert its own edits exactly.
            if let Some(savepoint) = self.savepoints.last_mut() {
                savepoint.revert.insert(0, inverse.clone());
            }
            // A gesture setting the same thing again: the first inverse already reverts it.
            let again = target.is_some() && open.revert.iter().any(|e| e.target() == target);
            if !again {
                open.revert.insert(0, inverse.clone());
            }
        }
        if own {
            self.commit();
        }
        result.map(|_| ())
    }

    /// Whether a transaction is open.
    pub const fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Takes a savepoint in the open transaction. False when none is open.
    pub(crate) fn savepoint(&mut self) -> bool {
        let Some(open) = &self.open else {
            return false;
        };
        self.savepoints.push(Savepoint {
            revert: Vec::new(),
            recorded: open.revert.len(),
        });
        true
    }

    /// Keeps the edits since the last savepoint in the transaction.
    pub(crate) fn release(&mut self) {
        if let Some(savepoint) = self.savepoints.pop()
            && let Some(outer) = self.savepoints.last_mut()
        {
            // Newer inverses first: the inner ones go before the outer one's.
            let older = core::mem::take(&mut outer.revert);
            outer.revert = savepoint.revert;
            outer.revert.extend(older);
        }
    }

    /// Reverts exactly the edits since the last savepoint; the transaction goes on.
    pub(crate) fn rollback(&mut self) {
        let Some(savepoint) = self.savepoints.pop() else {
            return;
        };
        for edit in savepoint.revert {
            // Inverses of edits that applied always apply: the document is as they left it.
            self.put(edit)
                .expect("an inverse applies to the document its edit left");
        }
        if let Some(open) = &mut self.open {
            let added = open.revert.len().saturating_sub(savepoint.recorded);
            open.revert.drain(..added);
        }
    }

    /// Ends the open transaction as one undo step, if it changed anything.
    pub fn commit(&mut self) {
        self.savepoints.clear();
        let Some(transaction) = self.open.take() else {
            return;
        };
        if transaction.revert.is_empty() {
            return;
        }
        self.changed |= transaction.marks_changed;
        self.redo.clear();
        self.undo.push_back(transaction);
        while self.undo.len() > self.limit {
            self.undo.pop_front();
        }
    }

    /// Ends the open transaction by reverting its edits.
    pub fn cancel(&mut self) {
        self.savepoints.clear();
        if let Some(transaction) = self.open.take() {
            self.toggle(transaction);
        }
    }

    /// Undoes the last step. False when there is none.
    pub fn undo(&mut self) -> bool {
        self.commit();
        let Some(transaction) = self.undo.pop_back() else {
            return false;
        };
        let marks = transaction.marks_changed;
        let redone = self.toggle(transaction);
        self.changed |= marks;
        self.redo.push(redone);
        true
    }

    /// Redoes the last undone step. False when there is none.
    pub fn redo(&mut self) -> bool {
        self.commit();
        let Some(transaction) = self.redo.pop() else {
            return false;
        };
        let marks = transaction.marks_changed;
        let undone = self.toggle(transaction);
        self.changed |= marks;
        self.undo.push_back(undone);
        true
    }

    /// Applies `edit` to the graph, the collections, the setup, the swatches and the focus, and
    /// advances the revisions it changes; returns its inverse.
    fn put(&mut self, edit: Edit) -> Result<Edit, EditError> {
        let outlines = edit.outlines();
        let mark_count = edit.stroke_mark_count();
        let parts = edit::Parts {
            graph: &mut self.graph,
            collections: &mut self.collections,
            setup: &mut self.setup,
            swatches: &mut self.swatches,
            focus: &mut self.focus,
        };
        let inverse = edit::apply(parts, edit)?;
        self.revision += 1;
        // The inverse of settings set holds those they replaced.
        if outlines || mark_count != inverse.stroke_mark_count() {
            self.outline += 1;
        }
        Ok(inverse)
    }

    /// Applies a transaction's edits, and returns the transaction that reverts them.
    fn toggle(&mut self, transaction: Transaction) -> Transaction {
        let mut back = Vec::with_capacity(transaction.revert.len());
        for edit in transaction.revert {
            // Inverses of edits that applied always apply: the document is as they left it.
            let inverse = self
                .put(edit)
                .expect("an inverse applies to the document its edit left");
            back.insert(0, inverse);
        }
        Transaction {
            label: transaction.label,
            revert: back,
            marks_changed: transaction.marks_changed,
        }
    }

    /// The labels of the steps that can be undone, oldest first.
    pub fn undo_labels(&self) -> impl Iterator<Item = &str> {
        self.undo.iter().map(|t| t.label.as_str())
    }

    /// The labels of the steps that can be redone, next first.
    pub fn redo_labels(&self) -> impl Iterator<Item = &str> {
        self.redo.iter().rev().map(|t| t.label.as_str())
    }

    /// Keeps at most `limit` steps (at least one).
    pub fn set_history_limit(&mut self, limit: usize) {
        self.limit = limit.max(1);
        while self.undo.len() > self.limit {
            self.undo.pop_front();
        }
    }

    /// Makes what the document holds its start, as a new or opened document's: nothing to undo
    /// or redo, nothing changed. A transaction still open stays so.
    pub fn reset_history(&mut self) {
        self.undo.clear();
        self.redo.clear();
        self.changed = false;
    }

    /// Whether the document changed since it was made, opened or saved.
    pub const fn is_changed(&self) -> bool {
        self.changed
    }

    /// Marks the document as saved.
    pub const fn mark_saved(&mut self) {
        self.changed = false;
    }

    /// The graph, collections, swatches and setup alone, without history: for comparing
    /// documents.
    pub fn content(&self) -> (&Graph, &Collections, &Swatches, Setup) {
        (&self.graph, &self.collections, &self.swatches, self.setup)
    }
}

#[cfg(test)]
mod tests {
    use crate::marks::StrokeMark;
    use crate::ops::{self, Shape};
    use crate::{Document, Edit, Selection, Setup};
    use koebi_geom::Vector;

    #[test]
    fn the_outline_revision_follows_nodes_names_and_collections_not_values_or_the_selection() {
        let (mut doc, page) = ops::new_document().unwrap();
        let shape = Shape::Rectangle(Vector::new(10.0, 10.0));
        let mut outline = doc.outline_revision();
        let mut changed = |doc: &Document| {
            let now = doc.outline_revision();
            let moved = now != outline;
            outline = now;
            moved
        };
        let object = ops::add_shape(&mut doc, page.stack, shape).unwrap();
        assert!(changed(&doc));
        // A value, the selection: the document changes, its outline does not.
        let revision = doc.revision();
        ops::set_visible(&mut doc, object, false).unwrap();
        let mut selection = Selection::default();
        selection.select(object);
        doc.select(selection, "Select");
        assert_ne!(doc.revision(), revision);
        assert!(!changed(&doc));
        ops::rename(&mut doc, object, "Sun").unwrap();
        assert!(changed(&doc));
        let collection = ops::add_collection(&mut doc, "Sky", None).unwrap();
        assert!(changed(&doc));
        ops::link_to_collection(&mut doc, collection, object).unwrap();
        assert!(changed(&doc));
        // A stroke's marks coming, then moving: only their count is the outline's.
        let stroke = ops::add_stroke(&mut doc, object).unwrap();
        assert!(changed(&doc));
        let mark = ops::add_mark(&mut doc, stroke, StrokeMark::default()).unwrap();
        assert!(changed(&doc));
        ops::update_marks(&mut doc, &[mark], |_, mark| mark.at = 0.5).unwrap();
        assert!(!changed(&doc));
        for _ in 0..3 {
            assert!(doc.undo());
        }
        assert!(changed(&doc));
        // Undone and redone: the same.
        assert!(doc.undo());
        assert!(changed(&doc));
        assert!(doc.redo());
        assert!(changed(&doc));
        // The link, the collection and the name undone; then the selection and the eye.
        for _ in 0..3 {
            assert!(doc.undo());
        }
        assert!(changed(&doc));
        assert!(doc.undo() && doc.undo());
        assert!(!changed(&doc));
    }

    #[test]
    fn the_setup_is_an_edit_undone_and_redone_that_leaves_the_outline() {
        let (mut doc, _) = ops::new_document().unwrap();
        assert_eq!(doc.setup(), Setup::default());
        let (revision, outline) = (doc.revision(), doc.outline_revision());
        let print = Setup {
            units: crate::UnitSystem::Imperial,
            color_mode: crate::ColorMode::Cmyk,
            ..Setup::default()
        };
        doc.begin("Unit System");
        doc.apply(Edit::SetSetup(print)).unwrap();
        doc.commit();
        assert_eq!(doc.setup(), print);
        assert!(doc.is_changed());
        assert_ne!(doc.revision(), revision);
        assert_eq!(doc.outline_revision(), outline);
        assert_eq!(doc.undo_labels().last(), Some("Unit System"));
        assert!(doc.undo());
        assert_eq!(doc.setup(), Setup::default());
        assert!(doc.redo());
        assert_eq!(doc.setup(), print);
    }
}
