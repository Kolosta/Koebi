# 0035. Each node keeps whether the Node Graph shows its unused sockets

- Status: Accepted, its default (unused sockets hidden) superseded by
  [0040](0040-every-socket-shown-by-default.md)
- Date: 2026-12-26
- Deciders: @Kolosta

## Context

The Node Graph hides the sockets no link uses and no field shows, so that nodes stay small and
the graph reads at a glance (#409). Its bar has a switch that shows every node's unused sockets
at once. That switch belongs to the editor's view: it is not saved, and it shows them for every
node or for none.

Some work needs one node's unused sockets, not every node's:

- linking from an output nothing reads yet;
- seeing what a node could take before wiring it.

Ctrl+H shows or hides the unused sockets of the selected nodes. Koebi has to choose where this
setting lives:

- in each editor's view, lost when the document closes and different in two Node Graph editors;
- in the document, with the node, like its place (ADR 0028, *Placement in the Node Graph*).

## Decision

**Each node keeps whether the Node Graph shows its unused sockets, in the document and in its
file. An editor shows a node's unused sockets when the node says so, or when the editor's switch
shows every node's.**

- **The model:**
  - `Node::is_showing_unused` is a public field, like `Node::position`. Every kind has it: opaque
    nodes and the nodes of node groups too.
  - `Edit::ShowUnused { node, is_shown }` sets it; its inverse sets it back.
  - It changes neither the node's revision nor the outline: evaluation never reads it, as it
    never reads a node's place.
  - `ops::show_unused` makes one step for several nodes, named *Show Unused Sockets* or *Hide
    Unused Sockets*. It makes no step when nothing changes.
  - A copy of a node shows what its original shows, as it keeps its mute (ADR 0034).
- **The editor:**
  - Ctrl+H shows the unused sockets of the selected nodes unless every one already shows them;
    then it hides them. M chooses between muting and unmuting the same way.
  - The bar's switch stays the editor's own. It shows every node's unused sockets for a look,
    without editing the document. A node whose own setting shows them keeps them while the
    switch is off. While the switch is on, Ctrl+H still sets the selected nodes' setting, a
    step like any other, which shows once the switch is off.
  - Every Node Graph editor showing the document shows the same nodes' sockets, since the
    setting is in the document.
- **Files:**
  - Graph format 8 gives a node record an `unused-shown` field, written only when set.
  - A node of an older format hides its unused sockets, which is what the file meant: no
    migration.
  - A node of a kind the reader does not know keeps the field. It is one of the fields every
    node has, not the kind's own data, so hiding the sockets again is written back.

## Consequences

- What someone wants to see stays with the document: it survives saving, reopening and undo,
  and it is the same in every Node Graph editor.
- Showing or hiding sockets is an undo step, as moving a node is. It also makes the document
  unsaved. This is the price of keeping the setting.
- Graph format 8 needs a new kept sample (`tests/files/version-12.koebi`). An older version opens
  a file of this version with an `Issue::NewerGraph`, and a skipped `unused-shown` field for
  each node showing them: its nodes hide their unused sockets.

## Alternatives considered

- **A set of nodes in each editor's view.** It is lost when the document closes, and differs
  from one Node Graph editor to the next. It would also need cleaning when nodes go.
- **Only the bar's switch.** It is all or nothing: showing one node's unused sockets would crowd
  every node.
- **Always showing every socket** by default. Koebi's nodes are built by
  operations, not by hand, and most of their inputs stay unused. Hidden by default keeps the
  graph readable.
