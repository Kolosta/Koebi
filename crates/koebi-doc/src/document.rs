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

use crate::collection::{CollectionId, Collections};
use crate::edit::{self, Edit, EditError, PlacedLink};
use crate::graph::{Graph, GroupId, KindRef, Link, LinkId, NodeId, SocketRef};
use crate::kind::NodeKind;
use crate::session::{Focus, Mode, Selection};
use crate::setup::Setup;
use crate::swatch::{SwatchId, Swatches};

mod groups;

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
    /// Its number among the steps the document made ([`Document::last_step`]).
    number: u64,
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
    /// The number of the last step made, undone since or not.
    steps: u64,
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
            steps: 0,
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
    /// (the Outliner) builds its rows again only when it changes. It follows the top graph only:
    /// node groups and edits inside them leave it, as the Outliner lists the top graph alone.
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

    /// Links output `from` to input `to`, as edits of one step: appended to a multi-input; a
    /// single input's link unlinked first. Returns the new link.
    ///
    /// # Errors
    ///
    /// When a node or socket does not exist; the document is unchanged.
    pub fn link(&mut self, from: SocketRef, to: SocketRef) -> Result<LinkId, EditError> {
        self.link_within(&[], from, to)
    }

    /// Links output `from` to input `to` of the graph at `path`, as [`Self::link`] says.
    fn link_within(
        &mut self,
        path: &[GroupId],
        from: SocketRef,
        to: SocketRef,
    ) -> Result<LinkId, EditError> {
        let graph = self.graph_mut_at(path)?;
        let is_single = graph
            .node(to.node)
            .ok_or(EditError::NoNode(to.node))?
            .kind()
            .input(to.index)
            .is_some_and(|(_, is_multi)| !is_multi);
        if graph.node(from.node).is_none() {
            return Err(EditError::NoNode(from.node));
        }
        let replaced = if is_single {
            graph.links_into(to).to_vec()
        } else {
            Vec::new()
        };
        let id = graph.new_link_id();
        let within = |edit: Edit| Edit::within(path, edit);
        self.transaction("Link", |doc| {
            for old in replaced {
                doc.apply(within(Edit::Unlink(old)))?;
            }
            doc.apply(within(Edit::Link(PlacedLink {
                link: Link { id, from, to },
                position: usize::MAX,
                entry: None,
            })))?;
            Ok(id)
        })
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
            // Given once it becomes a step.
            number: 0,
        });
    }

    /// Opens a transaction that does not mark the document as changed: a selection or a mode
    /// step, which the history keeps.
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
        let has_target = edit.has_target();
        let result = self.put(edit);
        if let (Ok(inverse), Some(open)) = (&result, &mut self.open) {
            // A savepoint keeps every inverse, to revert its own edits exactly.
            if let Some(savepoint) = self.savepoints.last_mut() {
                savepoint.revert.insert(0, inverse.clone());
            }
            // A gesture setting the same thing again: the first inverse already reverts it. Only
            // since the last edit without a target: one such (an interface set, a node removed)
            // may change what the target means, and what the inverses after it need.
            let again = has_target
                && open
                    .revert
                    .iter()
                    .take_while(|e| e.has_target())
                    .any(|e| e.sets_same(inverse));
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

    /// Runs `f` as one step named `label`: in a transaction of its own, or within the open one
    /// at a savepoint. When `f` fails, exactly its edits are reverted.
    pub(crate) fn transaction<R, E>(
        &mut self,
        label: &str,
        f: impl FnOnce(&mut Self) -> Result<R, E>,
    ) -> Result<R, E> {
        if self.savepoint() {
            let result = f(self);
            if result.is_ok() {
                self.release();
            } else {
                self.rollback();
            }
            return result;
        }
        self.begin(label);
        let result = f(self);
        if result.is_ok() {
            self.commit();
        } else {
            self.cancel();
        }
        result
    }

    /// Ends the open transaction as one undo step, if it changed anything.
    pub fn commit(&mut self) {
        self.savepoints.clear();
        let Some(mut transaction) = self.open.take() else {
            return;
        };
        if transaction.revert.is_empty() {
            return;
        }
        self.changed |= transaction.marks_changed;
        self.redo.clear();
        self.steps += 1;
        transaction.number = self.steps;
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
            number: transaction.number,
        }
    }

    /// The number of the step that undoing would revert, `None` without one: each step has its
    /// own, which it keeps undone and redone. While it stays the same, that step is still the
    /// last one, whatever a transaction edited since and rolled back.
    pub fn last_step(&self) -> Option<u64> {
        self.undo.back().map(|step| step.number)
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
mod tests;
