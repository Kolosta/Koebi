# 0042. An object input refers to an object by its id, an edge that evaluation and cycles see

- Status: Accepted
- Date: 2026-12-29
- Deciders: @Kolosta

## Context

A node takes another object's data through a link from one of that object's outputs: *World
geometry*, *Local geometry*, *World transform* or *Layer* of a path object (`kinds.rs`). The link
runs across the graph from the object to every node that reads it. Wired by hand in the Node
Graph (#449), such links crowd it, and the object is named only by where the link comes from.

#513 asks for a socket that names an object: an input whose field picks an object or a group of
the document, with a search and an eyedropper. It starts with two nodes:

- **Object Info** gives an object's geometry, transform and layer.
- **Path Data** gives another object's path instead of its own points.

Such a reference is a dependency like a link: what the object gives changes what the node gives,
and an object fed by the node holding it would be a cycle. The rest of Koebi constrains the
design:

- **Statuses and invalidation** run along links. `Graph::statuses` finds cycles through the
  outputs that read each input. The evaluator records what reads each output once per structure
  of the graph, and marks those readers when the output changes.
- **Operations refuse cycles before they happen**:
  - a link (`Graph::reached_from`);
  - a stack, a clip or a mask fed by what goes into it (`ops::feeding`).
- **Node groups are functions of their inputs** (ADR 0036): a group's graph reads nothing else
  of the document. One group is used in many places, and a group may go to another document
  later.
- **Edits have inverses**: removing a node records its links, and undoing puts them back.

## Decision

**An object input holds a reference, the id of an object of the document's top graph, as its
value. Everywhere links are followed for dependencies, a reference is an edge from every output
of the object to the input that holds it. Inside a node group, an object enters through the
group's interface.**

### The model

- **`SocketType::Object`** names an object: a path object, a group or an instance.
- **`Value::Object(Option<NodeId>)`** is its value. `None` reads "None" in a field. Links of
  this type carry the reference from one Object socket to another: from a Group Input, or
  through a reroute.
- **The graph keeps an index** from each object to the inputs that refer to it, as it keeps the
  links into each input. Setting a reference advances the graph's structure, as linking does:
  statuses and what evaluation records are worked out again.
- **Only an object of the same graph** is a valid reference, and only in the top graph. A
  reference to a node that does not exist, or is not an object, refers to nothing.

### Cycles

- A reference is an edge from every output of its object to the input that holds it. For
  `Graph::statuses`, `Graph::reached_from` and the walks upstream of the operations, it runs as
  a link that came before every link.
- Every output, not only those a node reads: Object Info reads the object's geometry, transform
  and layer at once, and what the object feeds is fed by all three. A group's layer reads its
  members' layers, and their geometry with them, so a node that feeds a member of a group it
  refers to closes a cycle too.
- **Setting a reference that would close a cycle is refused** (`OpError::Cycle`), as is
  referring to the node itself or to anything not an object.
- **Holders too:** while no link drives its Parent, an object lies in the space of the object
  holding it: its group, the object it is clipped into, the one it masks. No link shows that.
  A reference is also an edge from the world transform of each of those holders. So a node
  that feeds a holder's place cannot refer to an object inside it. A link from that node's
  transform into the holder's location is invalid.
- A link that would close a cycle through a reference is invalid, as any link that closes one.
- Only Object Info turns a transform into a location, a rotation or a scale. Links alone
  therefore cannot place a holder by what it holds. The editors' static reader
  (`transforms::input_value`) still stops 32 reads deep, so that a loop escaping the statuses
  would end there instead of running out of stack.

### Evaluation

- **Resolved where it is held:** reading an object input gives the object's data, worked out in
  the scope that holds the reference. It gives:
  - its world transform;
  - its layer;
  - its geometry, in its own space and in the world.
  Object Info and Path Data take what they need from that data.
- **Geometry:**
  - A path object gives its path.
  - An instance gives what the object it shows gives, a path or the paths of a group's members,
    placed by the instance.
  - A group gives the paths of its members, nested groups included, side by side, not merged
    into one outline.
  - A group's own space is the inverse of its world transform. When the transform has no
    inverse, the group's geometry in its own space is its geometry in the world.
- **Invalidation:** each reference is recorded with the node's other reads, once per structure.
  The node reads the object's world transform and its layer, and each part of its geometry: a
  path object's, each member's of a group, nested groups included, and an instance's source's
  with the instance's world transform. A hidden group or instance does not read its members or
  its source for its layer, so these parts are recorded for themselves.
- **Resolved once for each change:** while none of those outputs changed, the evaluator gives
  the same resolved object as last time. A use of a node group passing it into its group sees
  it unchanged, and evaluates nothing again inside.

### Node groups

- A node inside a group holds no reference: operations refuse to set one there, and grouping
  empties those of the nodes it copies inside. One that a file put there is emptied when read,
  with an `Issue`.
- An interface socket may be of type Object. A use's object input holds the reference in the
  graph around it. The use resolves the object there and passes the object's data into the
  group, where a link carries it from the Group Input to the nodes that read it.

### Removal, undo and copies

- **Removing an object empties every reference to it**, in the same edit: `Edit::RemoveNode`
  records them, and `Edit::RestoreNode` puts them back with the node's links: each input that
  still refers to nothing. Every way of removing a node, operations, sessions and undo, does
  the same.
- **Deleting** an object takes along what only it uses, references included: an object set
  aside in no page goes with the last node referring to it, and stays while anything else
  does, as it stays while anything else links from it.
- **Copies:**
  - A reference among copied nodes follows the copy of its object, in a duplicate, a paste and
    *Make Single* alike.
  - A reference to an object left out keeps that object while it is still in the document, as
    links from what was left out do.
  - Pasted into another document, a reference to an object not copied with it is emptied.

### Files

- Graph format 11 writes a reference as the referenced object's id, in the input's field.
- A reader checks it once every node is read. One that refers to no object of the graph is
  emptied, with an `Issue`.
- A version before this one does not know the field. It skips it with an issue
  (`Issue::SkippedField`), and keeps Object Info as an opaque node.

### The nodes

- **Object Info** (`koebi.value.object_info`, family Value):
  - Inputs: *Object*, and *Space*, an enumeration (`ObjectSpace`): *Local*, the object's own
    space, by default, or *World*.
  - Outputs:
    - *Geometry*.
    - *Transform*: the world transform, or, in Local space, the object's placement in its
      parent's space.
    - *Location*, *Rotation* and *Scale*: that transform decomposed.
    - *Layer*: what the object draws, placed in the world.

  Without an object, every output gives its type's zero: the identity, no geometry, nothing
  drawn.
- **The transform and its parts are the graph's to decide.** The editors' static reader
  (`transforms::input_value`) reads them as evaluation gives them. An object whose location an
  Object Info drives shows its handles where it is drawn.
- **Bounds are left out.** They come from evaluated geometry, which that reader cannot know. An
  object placed by them would show its handles away from where it is drawn. Bounds come with a
  node that measures geometry, once the editors read evaluated placements.
- **Path Data** gains an *Object* input:
  - Empty, it gives its own points, as before.
  - Set, it gives the referenced object's geometry in that object's own space. Its own points
    are kept and unused.
  - Edit mode does not edit a path object whose Path Data refers to another object, or takes one
    through a link. The points shown are the other object's, edited there. Baking a transform
    into such a Path Data changes nothing.

### The field

- **One field, in the Node Graph and in Properties** (`editors::object_field`): the object's
  kind icon and name in a dropdown, *None* without one; its menu lists the objects
  `ops::referable` gives, by name, and searches them. Beside it come an eyedropper (ADR 0032), a
  button that selects the object, and a cross that clears the reference.
- **Each change is one undo step**: a choice, a pick, a clear. Selecting is a step of the
  history, as any selection is.
- **Inside a node group, an object input shows no field**: it refers to nothing there. Its
  socket takes the object from the group's interface.
- **Properties shows Path Data's Object input** in the Curve panel of the path object it makes.
  With an object set, the rows of the path object's own points give way. A link driving the
  input shows the object it gives, dimmed, and the link's source, as other driven inputs do.
- **The list follows the document's outline and structure**: a link or a reference set
  anywhere may let an object stand in a field, or no longer.

## Consequences

- An object is named by a field in the node that reads it, not by a link across the graph.
  Renaming or moving the object keeps the reference.
- Cycles, invalidation and removal see references wherever they see links. A reference never
  needs special care from code that follows dependencies through the graph's API.
- A reference costs an index entry and one structure change when it is set. Resolving it reads
  outputs the programs evaluate anyway: an object drawn on a page has its layer cached already.
- A reference counts every output of its object. A node that refers to an object cannot feed
  any of it, even an output it does not read: the price of resolving the object whole.
- A node group still reads nothing of the document but what enters it: a group stays a function
  of its inputs, whatever the use it serves.

## Alternatives considered

- **A link from the object's outputs, drawn as a field.** It keeps one mechanism, but a link
  names one output, while Object Info reads several. The Node Graph would have to hide some
  links and not others.
- **References resolved lazily, through the object's id carried to the node.** Each node would
  read only the outputs it needs, and could feed the others. A group's scope cannot read the
  outer scope's caches, though, so objects entering groups would need another path.
- **References anywhere, groups included.** A group would read the document from inside. Its
  dependencies would differ from one use to the next, and it could not go to another document
  as a function.
- **The referenced object brought along when pasted elsewhere,** as an instance's source is. A
  pasted Object Info would keep drawing. It needs the copies to follow references as links.
  That can come later; emptied, the reference shows "None" and nothing breaks.
