# 0040. A node shows every socket unless it hides its unused ones

- Status: Accepted
- Date: 2026-12-28
- Deciders: @Kolosta
- Supersedes: the default of [ADR 0035](0035-unused-sockets-per-node.md), unused sockets hidden;
  its setting kept for each node, in the document and its file, stands.

## Context

ADR 0035 keeps, for each node, whether the Node Graph shows its unused sockets: those no link
uses and no field shows. A node hid them unless it said otherwise, because Koebi's operations
build most nodes and leave most of their inputs unused.

Since then, the Node Graph is a place where nodes are wired by hand (#449): the Add menu puts
any kind in the graph, math and value nodes take numbers from anywhere, groups take any input.
A node that hides what it can take asks for a gesture before every link: Ctrl+H, or the bar's
switch for every node at once. Someone reading a node should see what it can take without one.

## Decision

**A node shows every socket, unless it hides its unused ones. The setting stays each node's, in
the document and its file; only its default changes.**

- **The model:**
  - `Node::is_hiding_unused` replaces `Node::is_showing_unused`, false for a new node. Every
    kind has it: opaque nodes, group uses and the nodes inside groups too.
  - `Edit::HideUnused { node, is_hidden }` sets it; its inverse sets it back. It changes
    neither the node's revision nor the outline, as before.
  - `ops::hide_unused` makes one step for several nodes, named *Hide Unused Sockets* or *Show
    Unused Sockets*, and none when nothing changes. A copy hides what its original hides.
- **The editor:**
  - Ctrl+H hides the unused sockets of the selected nodes unless every one already hides them;
    then it shows them.
  - The bar's switch becomes *Hide Unused Sockets*: the editor's own, not saved. It hides every
    node's unused sockets for a look, without editing the document. While it is on, Ctrl+H
    still sets the selected nodes' setting, a step like any other, which shows once it is off.
- **Files:**
  - Graph format 10 writes the field as `unused-hidden`, only when set.
  - A node of an older format hides its unused sockets unless it has `unused-shown`, which is
    what the file meant: a document made before opens as it looked.
  - `unused-shown` stays one of the fields every node has, so that an unknown kind's node of an
    older format does not keep it as its own data.

## Consequences

- A new node, and every node an operation builds, shows all its sockets: wiring by hand takes
  no gesture, and a node reads as what it can take.
- Nodes are taller. A graph built by operations, whose nodes use few of their inputs, takes
  more room; Ctrl+H or the bar's switch makes it compact again.
- Graph format 10 needs a new kept sample (`tests/files/version-14.koebi`). An older version
  opens a file of this version with an `Issue::NewerGraph` and a skipped `unused-hidden` field
  for each node of a kind it knows that hides them; its own default then hides every node's.
  A node of a kind it does not know keeps the field in its own data.

## Alternatives considered

- **Keep hiding by default, and make Ctrl+H easier to find.** Every link still asks for a
  gesture first.
- **Flip only the bar's switch, on by default.** The switch is the editor's own: each new
  editor would start hiding again, and a node could not show its sockets while others hide.
- **Keep the field and its format, only flipping how a new node starts.** A file would no
  longer say what a node without the field means: the same record would read hidden before
  this change and shown after it.
