# 0036. Node groups are functions of their inputs, evaluated in a scope of their own for each use

- Status: Accepted
- Date: 2026-12-26
- Deciders: @Kolosta

## Context

ADR 0028 makes node groups part of the document: a subgraph behind its own sockets, used again
and saved with the document. The model already holds them:

- `NodeGroup` has a name, an `Interface` and a graph, with ids of its own;
- a `KindRef::Group` node uses a group, and its graph's `GroupInput` and `GroupOutput` nodes
  show the interface from inside;
- files write and read them, groups nested in groups included (ADR 0031).

Nothing makes or evaluates them yet: the evaluator gives nothing for a group node. Grouping
nodes in the Node Graph (#421) must never change what the document draws. So three things are
missing:

- how a use of a group evaluates, and keeps evaluating incrementally;
- what a group may hold;
- the edits that change groups, each with its inverse.

The rest of Koebi constrains the answer:

- **Objects have one identity.** An object is an object node: it is selected, picked, listed in
  the Outliner and kept in collections by that node's id. A group used twice would draw every
  object inside it twice under one id. Instances already show one object in several places.
- **Stacks are read by operations.** The Outliner, masks, clips and parenting read the stacks
  objects lie in, the Merges their layers enter (ADR 0028, *Objects as clusters*). A stack moved
  into a group would hide its objects from all of them.
- **Swatches are the document's.** A swatch reference follows one of the document's swatches.
  Groups are meant to go to other documents later, where that swatch does not exist.

## Decision

**A node group is a function of its inputs. Its graph computes values, geometry, paints and
layers from what enters it, and reads nothing else of the document. Each use evaluates the
group's graph in a scope of its own, with caches of its own, so that an edit evaluates again
only what depends on it, inside groups as outside.**

### What a group holds

- **Any node but:**
  - objects, pages and the document;
  - the nodes an object feeds by a link: the stacks, coverages and layers made of objects;
  - swatch references.

  A color that follows a swatch enters the group by one of its inputs.
- **One Group Input and one Group Output node**, made with the group and never removed. They
  show its interface from inside.
- **Interface sockets** are single: a group takes one link into each input. Each has a name, a
  type and a quantity, as the sockets of the application's kinds do.
- **Group ids.** The document's groups are defined in the top graph. A group's graph uses other
  groups by their top-level ids and defines none of its own. A file that defines groups inside a
  group still reads and evaluates: a use finds its group lexically, in the innermost graph
  defining its id among its own graph and the graphs defining it, wherever it is used from.
- **No cycles.** A group never uses itself, directly or through another group. Edits refuse
  such a use. A use met again inside itself, as a damaged file could hold it, gives nothing.
- **Files may hold more than edits make:** objects or swatch references inside a group, a use
  inside its own group, groups without their ends or defining groups of their own. They read,
  evaluate as said above, and edits on them apply and undo: only what is new to the document is
  checked against these rules, never what an inverse puts back.
- **Bounds:** uses nest at most 32 deep; deeper, a use gives nothing. A file whose groups use
  one another so many times over that evaluating it would reach more than about a million
  nodes is refused as damaged.

### Evaluation

- **Each use has its own scope.** The evaluator keeps a child evaluator for each use of a group,
  with the same caches as the top graph's, over the group's graph.
  - A use evaluates its group's Group Output for the output asked.
  - Inside, the Group Input gives the use's inputs, evaluated in the scope around it: their
    links, or the use's own values.
  - A use inside a group has a scope inside that group's scope, and so on down.
- **Incremental, inside as outside:**
  - An edit inside a group that changes what evaluation reads advances the top graph's clock.
    Evaluators see the change, and each use of the group evaluates again only what depends on
    the edited nodes.
  - A change of what enters a use evaluates again only what reads that input inside.
  - The use's outputs stay cached as any node's while neither changes.
- **The evaluation context** names the graph being evaluated, the arguments of its scope and the
  scope around it. The top graph has no arguments and no scope around it. Every read of a node
  or a link goes through it.
- **Memory:** after each evaluation, a scope forgets what no output holds any more, as the
  document's evaluator does: its caches stay as large as its group's graph. A scope goes with
  its use. A use whose group is missing, or that lies inside its own group, keeps an empty
  scope, so that it is evaluated again at each change, in case its group comes.
- **Equality:** a use gives what its nodes would give in its place.
  - The links across the interface carry values unchanged. Conversions happen inside, where
    they happened before grouping.
  - An Along Path inside a group gives its copies to the object outside whose geometry enters
    the group, as it would without the group: picking a copy finds that object.
- **Values the graph alone decides** (`transforms::input_value`, which places objects in the
  editors) are read through uses as evaluation reads them: a use gives what its group's first
  Group Output takes, read inside in a scope whose Group Input gives what enters the use. A use
  inside its own group gives nothing there too. So grouping what drives an object's location,
  rotation, scale or parent moves nothing in the editors.

### Edits

Each edit returns its inverse, as every edit does (ADR 0028):

- **`AddGroup { id, group }`** adds a new group, with its graph, under its own id. The graph
  must be one edits make: one Group Input and one Group Output of the group's interface, nodes
  a group may hold, uses of the document's groups with their interfaces and none that would be a
  cycle, and no groups of its own.
- **`RemoveGroup(id)`** removes a group no node uses, in any graph. Its inverse,
  **`RestoreGroup { id, group }`**, puts it back as it was, graph and ids included, as
  `RestoreNode` puts back a removed node: it checks only that the id is free.
- **`RenameGroup { id, name }`** renames a group. Its uses are nodes with names of their own,
  given the group's when they are added: renaming a group in the Node Graph also renames the
  uses still named after it, as an operation of separate edits (#421, part 3).
- **`SetInterface(InterfaceChange { group, interface, inputs, outputs })`** sets a group's
  interface:
  - The mappings give each old socket's new index, or none for a socket removed. A socket kept
    keeps its type: changing a type is removing a socket and adding another.
  - A socket removed holds no link, and an input removed holds no value but its type's zero,
    on every use and inside: the edit's inverse could not give them back. Operations unlink
    and reset them first, as steps of their own.
  - The edit renumbers the links on the interface: on the Group Input and Group Output nodes
    inside, and on every use in every graph. It also moves the uses' own input values.
  - Its inverse sets the old interface with the inverse mappings.
- **`InGroup { id, edit }`** applies a node or link edit inside group `id`'s graph: it adds,
  removes or restores nodes, links and unlinks, sets inputs and settings, renames, moves, mutes
  and shows unused sockets. It nests for groups inside groups. Its inverse is `InGroup` with
  the inner inverse.
  - **Refused inside a group,** for a new node: one a group may not hold, a Group Input or
    Group Output, and a use that would make a cycle. Removing either end is refused too.
  - **Refused in the top graph:** a Group Input or a Group Output node.
  - **Refused anywhere:** a new use of a group its graph does not find, or with another
    interface than the group's.
- **The top graph's clock advances** with every group edit that applies, so that evaluators
  and programs see it, but an edit inside a group that changes nothing evaluation reads there:
  a place, a name or the unused sockets shown, which leave the top graph's clock too. A drag
  inside a group evaluates nothing again. An edit inside a group leaves its uses' revisions:
  the evaluator finds which uses a change reaches. Setting an interface gives every
  use a new revision, since their sockets change.
- **Gestures** merge the inverses of the same target only since the last edit without one: an
  interface set between two values of a use's input changes what that input is.
- **The document** adds a group (`Document::add_group`), a use of one at the top
  (`Document::use_group`), and nodes and links in the graph at an address (`Document::add_node_in`,
  `Document::link_in`, see *Editing inside groups*), each as edits, as it adds nodes and links at
  the top. A link replacing another is one step, and one that fails changes nothing.

### Operations

- **Both operations are exact:** the document draws the same after each, or nothing changes
  and the operation says why (`OpError::Inexact`).
  - Every link keeps its status, and every link made has the status of the one it stands for:
    the same conversion, or the same reason to be invalid. The operation checks them all before
    it commits.
  - Links are made in the order of the ids of those they stand for, so that a cycle keeps the
    same invalid link, the newest.
  - A use reads all of its inputs for each of its outputs. A cycle that would run through it,
    as when a node outside lies between two grouped ones, would change which links are valid:
    the operation is refused.
- **`ops::group_nodes(doc, at, nodes, name)`** groups the nodes among `nodes` that can go into a
  group (`ops::can_group`), as one step, *Group Nodes*. The others stay where they are.
  - **What can go:** a node of a kind a group may hold that no object feeds. A stack, a
    coverage or a layer made of objects stays with them. So does a modifier its object feeds,
    such as an Along Path following the object's own path. So does a stack a page, an object or
    a group object holds, even empty: grouped, it would leave them nothing to add objects to.
  - **Interface:**
    - Each output outside that feeds a grouped node becomes an input of the group, of that
      output's type: its value enters the use as it is, and conversions stay inside, where they
      were. Two grouped nodes fed by the same output share one input.
    - Each grouped output that feeds a node outside becomes an output of the group, of that
      output's type. A pass-through output has its input's quantity.
    - Sockets follow the grouped nodes, in the order of their ids, then their sockets' indices.
      An input is named after the first grouped input it feeds, an output after the output it
      is.
  - **The use takes the nodes' place:** it is added where they were, linked from their sources
    and into their targets. Each link into a multi-input keeps its place in the input's list,
    with its Merge entry.
  - **Inside,** the nodes keep their links among themselves, their values, settings, mutes and
    places. The Group Input and Group Output nodes stand to their left and right.
  - **The use** lies at the center of the nodes' places, and is selected alone, and active.
- **`ops::ungroup_nodes(doc, at, uses)`** puts the nodes of each use among `uses` back in its place,
  as one step, *Ungroup Nodes*. Nodes that use no group are passed over; when none does,
  nothing happens (`OpError::NothingToUngroup`). Uses linked to one another ungroup together.
  - **Direct links:** a value crossing the interface may be converted by the link into the use
    and again by the link inside, or a link on either side may be invalid. Where one of the two
    converts nothing, a direct link has the other's status, and an input it leaves on its own
    value takes the one it had through the use.
  - **Value nodes:** otherwise the interface's socket stays, as a Float, Vector or Color node of
    its type between the two links, named after the socket and holding its value. A socket of
    another type that would need one is not ungrouped. A value node holds no quantity: the
    number of a length or an angle shows plain there, the drawing unchanged.
  - **Values:** a group input the use leaves unlinked sets its value on the inputs it fed, and
    an unlinked Group Output input sets its value on the inputs the use fed, each converted as
    its link converted it. Each input then reads as its own value what it read through the use,
    nothing included; one that cannot hold it (a multi-input given a value, a Preview, which
    holds none) is not ungrouped.
  - **Refused:** a muted use, which gives what its inputs take; a use a cycle runs through; a
    group holding what only a file puts in one, which gives nothing there and would draw once
    out (an object, a use of the group inside itself); a group that defines groups of its own
    (`OpError::NestedGroups`), which ungrouping cannot move out.
  - **Several uses at once:** ungrouping one may change the links between the others, as when
    it breaks a cycle through them. Each use's links are checked against the statuses they had
    before the operation, just before it goes.
  - A group no other node uses is removed with its last use.
  - The nodes put back lie around the use's place, value nodes below the Group Input or Group
    Output they stand for, and are selected.
- **Tests compare the evaluated programs and the links' statuses** before and after grouping,
  after ungrouping, and after undoing each.

### Editing inside groups

- **A graph's address** is the path of group ids from the top graph to it, each defined in the
  graph before it: empty for the top graph, `[g]` for the graph of the top graph's group `g`.
  Edits made by Koebi define every group in the top graph, so a group's address has one id,
  however deep its uses nest. `Document::graph_at(path)` reads a graph by its address, and
  `Edit::within(path, edit)` wraps an edit in the `InGroup` edits that reach it.
- **Entering a use** leads to the address of its group, found as the evaluator finds it: in the
  innermost graph of the current address that defines its id (`ops::entered`).
- **The Node Graph's operations take an address:** placing, linking, moving and removing links,
  removing, muting and showing nodes' unused sockets, renaming them and setting their inputs,
  grouping and ungrouping. A node is added and linked in the graph at an address by
  `Document::add_node_in` and `Document::link_in`. At the top, the address is empty and nothing
  changes. Inside a group:
  - removing nodes removes those asked for, but the group's input and output, which stay;
  - there are no objects, so what removing an object removes with it does not apply.
- **Grouping inside a group** defines the new group in the top graph, as every edit defines
  them, and adds its use where the nodes were. Ungrouping there puts the nodes back in that
  graph, and removes the group once no graph uses it. Both are refused at a deeper address, or
  in a group's graph that defines groups of its own (`OpError::NestedGroups`): only files make
  those, and the groups the nodes use could then be found elsewhere once they move.
- **The node selection names its graph.** The session's selected nodes and active node lie in
  one graph, by its address (`Selection::node_graph`). Selecting nodes in another graph replaces
  them. A Node Graph showing another graph shows none of them selected. Objects stay the top
  graph's, and selecting nodes inside a group leaves them. Grouping and ungrouping select what
  they made in the graph they acted in.
- **The Node Graph editor shows the graph at an address** of its own, empty at first.
  - **Entering and leaving:** Tab enters the group the active node uses, nothing selected
    inside; on any other node it leaves. Ctrl+Tab leaves. Leaving one level selects the use it
    left, alone and active.
  - **Breadcrumb:** inside a group, the editor's top bar names each level, *Document* then each
    use entered. Choosing one goes back to it.
  - **Cameras:** each level keeps the view it had. Entering a group again frames it as it was
    left, or frames all its nodes the first time.
  - **Levels follow the document:** after each change, the editor checks each use it entered
    still leads to the same group. When one does not (removed, undone, ungrouped), the editor
    goes back to the level above it.
  - **Which graph the operations act in:** the editor under the pointer writes its address into
    the session's context (`EditContext::node_graph`), outside the history, and so does an
    editor whose context menu is open; the operations act in that graph. The selected nodes
    count only when the selection names that graph, so an operation run over an editor showing
    another graph finds none selected. Another document empties the address
    (`Session::replace`): its ids may name other groups there.
  - **Adding nodes:** the Add menu of a group's graph dims the kinds a group cannot hold.

### Files

Nothing changes in the format: groups, their interfaces and their graphs are already written
(ADR 0031). A test saves a document after group edits and reads it back equal.

## Consequences

- Grouping is safe for the canvas: what a group computes cannot reach outside but through its
  outputs. A group is ready to go to another document, since it names nothing of this one but
  other groups.
- The rest of the application keeps reading objects, stacks and swatches in the top graph only:
  the Outliner, picking, masks, parenting, collections and swatch recoloring need no change.
- A use can still take an object's output as input, by a link drawn in the Node Graph, as any
  node can. Grouping nodes never builds such a structure.
- Each use holds caches of its own. A group used a hundred times evaluates a hundred times,
  even when its uses take the same inputs. Sharing results between uses with equal inputs can
  come later, behind the same interface.
  - Scopes nest as uses do. Groups that each use the next one twice make two to the power of
    their depth scopes, as many as the evaluations they ask for: reading a file bounds this,
    editing does not.
- A use evaluates every input it takes when it evaluates, even those the output asked for does
  not read: what enters a group is what its inputs give.
- Every evaluator function reads its graph from the context, not from the document. This is a
  rename in a large module, without change for the top graph.
- `Edit::InGroup` has no merge target for continuous gestures yet: dragging a value inside a
  group keeps each intermediate inverse until the Node Graph enters groups (#421, part 3).

## Alternatives considered

- **Inlining uses at evaluation**, as if their nodes stood in the top graph. Each inlined node
  needs an id of its own for caching, mapped back for picking and statistics, and every edit
  inside a group would inline its uses again. Scopes reuse the evaluator as it is.
- **One cache per group shared by its uses, keyed by their inputs.** Hashing layers and
  geometry costs more than evaluating most groups, and uses with equal inputs are rare.
- **Groups holding anything, objects included**, as Blender's do. An object used twice through
  a group would have two places and one id: the selection, the Outliner, picking and
  collections would all need to tell its copies apart. Instances already do that.
- **Swatch references inside groups**, recolored with the document's. The group would then
  depend on one document, and recoloring would have to walk every group's graph.
