# 0028. The document is a typed node graph; layers and collections are views of it

- Status: Accepted
- Date: 2026-11-17
- Deciders: @Kolosta

## Context

Koebi edits vector documents: pages, shapes, paints, modifiers, and how they combine. A
document kept as a **layer tree**, with a compositing graph generated from it, cannot hold
anything the tree cannot express:

- **Layers as the truth.** Each layer has a parent, a z-order, an opacity and a blend mode. A
  blend applies to the siblings below it, and nothing else can be routed.
- **Patched edits.** Hand-wired inputs become a patch over the generated graph, which every
  regeneration must preserve and every file must save.
- **No sharing.** One object's color cannot drive another's, and one object's shape cannot
  mask an unrelated object.

The maintainer's requirements for Koebi:

- **The graph is the document.** Rendering never sees a stack of layers.
- **Anything can feed anything.**
  - Any object or property is an input elsewhere in the graph.
  - One color can feed several objects.
  - One object's shape, transformed on the way, can restrict a blend mode on an unrelated
    object.
- **Strict links.** Rust types decide what may connect. An incompatible link is never deleted
  but shown as invalid.
- **Usable without the graph.** The Viewport, the Outliner (Collections and Layers modes) and
  the property editors edit the document with familiar actions, and the graph follows them.
- **Layers mode is an abstraction** for users who come from layer-based tools, backed by the
  graph.
- **The Node Graph editor shows everything:** the document, pages, objects, modifiers, colors
  and operations.
- **Nodes are reusable components:** groups of nodes can be packaged and used again.

## Decision

A new crate, `koebi-doc` (std only; depends on `koebi-core` and `koebi-geom`, ADR 0029), holds
the document as a **typed dataflow graph**. Every other representation is computed from it or
edits it through named operations.

### Nodes, sockets, links

- **A node** is an instance of a *node kind*: a static definition with a stable string id
  (`koebi.object.path`), inputs, outputs, settings and an evaluation function. A node has:
  - a `NodeId`: 64 bits, never reused within a document;
  - its kind and a name;
  - one value per input, used while nothing is linked to it;
  - its settings: structured data that is not linkable, such as the marks of a stroke or the
    shapes of an instanced fill;
  - its placement in the Node Graph editor, or none while the editor lays it out
    (*Placement in the Node Graph* below).
- **Socket types** form a closed enum, `SocketType`:
  - values: `Bool`, `Int`, `Float`, `Vector`, `Color` (linear, straight alpha);
  - `Transform` (a 2D affine in f64);
  - `Geometry` (paths in document units);
  - `Paint` (a fill or stroke piece);
  - `Layer` (renderable content with its compositing);
  - `Coverage` (a mask);
  - `Text`;
  - `Enum(EnumKind)`: blend modes, caps, joins and the like.

  A socket also carries a *quantity* (length, angle, percent, scalar) for units in the
  interface. It never changes the type.
- **Typed access.** A node kind declares its sockets as typed constants, for instance
  `const FILL_COLOR: In<Color>`, and reads them with `inputs.get(FILL_COLOR)`. A kind that reads
  a socket with the wrong type does not compile.
- **A link** goes from an output to an input. An input takes one link, except a *multi-input*
  (a Merge's layers, a Document's pages), which takes an ordered list. A link is **valid** when:
  - the types match or an explicit conversion exists (`Float → Color` as a gray,
    `Color → Float` as luminance, `Int ↔ Float`, `Bool → Float`);
  - and it creates no cycle. A cycle runs through what outputs read: an output reads its
    node's inputs, except a pass-through output, which reads its input alone, and an object's
    world transform, which reads its placement alone (location, rotation, scale, parent). So an
    object's world may drive a node of its own geometry, as a Boolean's space, and a cutter
    parented to the object it cuts closes no cycle.

  An invalid link stays in the document, is drawn in the editor's error color with a tooltip
  saying why, and evaluation uses the input's own value instead. Nothing removes a link but
  the user.
- **Pass-through outputs.** Every value input of a data node has an output of the same name
  that carries its resolved value. A fill's Color feeds another fill's Color directly. The Node
  Graph hides unused sockets until asked.

### Kinds of nodes

| Family | Kinds (first set) |
|---|---|
| Document | Document output (multi-input of pages) |
| Page | Page (size, background, content layer) |
| Objects | Path object, Group object, Instance object |
| Geometry | Path data (Bézier, NURBS, poly subpaths); Rectangle, Ellipse, Polygon, NURBS circle; Transform geometry; Boolean (union, subtract, intersect, xor); Offset; what a paint or an object's paints cover (ADR 0043) |
| Paint | Fill (solid, pattern, instanced), Stroke (width, align, caps, joins, dashes, marks, repeats) |
| Composition | Merge (ordered layers, each with blend mode, opacity and visibility); Blend (backdrop, source, mode, opacity, isolate); Mask (content, coverage, invert); Coverage of a geometry or of a layer |
| Instancing | Array (transform, line, circle), Along path, Instance of a layer |
| Values | Color, Float, Vector, Transform, Math, Mix color, Swatch reference |
| Inspection | Preview: shows any socket's value (a layer, a geometry, a color, a number) in the Node Graph |

- **The blend modes** are those of W3C Compositing Level 1 and Erase, applied on premultiplied
  linear color (ADR 0029):
  - separable: Normal, Multiply, Screen, Overlay, Darken, Lighten, Color Dodge, Color Burn,
    Hard Light, Soft Light, Difference, Exclusion;
  - non-separable: Hue, Saturation, Color, Luminosity;
  - Erase, which removes the backdrop where the source lies (destination-out).
- **Node groups** package a subgraph behind its own sockets. They are reusable components,
  saved with the document. Later they can be shared between documents.

### Objects as clusters, the canonical form

The user sees *objects*. In the graph, an object is an **object node** with the nodes that
feed it.

- **Inputs of an object node:**
  - its geometry: base path data, then the geometry modifiers in order;
  - its paint stack: a multi-input of fills and strokes, in paint order;
  - its local transform and a `Parent` transform;
  - opacity and visibility;
  - what it clips and its masks (see *Masks and clips* below).
- **Outputs:**
  - `Layer` (placed in the world) and `Local layer`;
  - world and local geometry;
  - world transform;
  - bounds.
- **Placement in a page:** a page's content is a Merge, its *stack*. An object enters a stack
  through one of the Merge's inputs, which carries its blend mode and opacity. A group object
  holds a Merge of its children (see *Transforms, parents and groups* below).
- **Parenting** is a link from the parent's world transform to the child's `Parent` input. It
  is independent of the stacks. Any other transform can drive that input, such as
  a Transform node's: the object then lies in that transform's space, under no object,
  whatever holds it. Operations place it as evaluation draws it (`transforms::space`).
- **Instances** (linked duplicates) take another object's `Local layer`, a path object's or a
  group's, with their own transform. Copying the original's location, rotation or scale is a
  link. A linked duplicate of a group is one instance, not a group of linked copies: it shows
  what enters and leaves the group too.
- **Modifiers:**
  - Boolean, Offset, and what moves geometry (Transform, Translate, Rotate and Scale), are
    geometry nodes in the object's geometry chain. A Boolean
    combines the chain's geometry with an operand, another object's world geometry, read in
    the object's space: its Space input is linked from the object's world transform. A muted
    modifier passes its geometry on: the Modifiers tab's *enabled*;
  - Array and Along path are instancing nodes in the object's *instancing chain*: from its
    `Drawing` output (its geometry painted, in its own space) to its `Arranged` input, which its
    `Layer` and `Local layer` place instead of the drawing when linked. The copies lie in the
    object's space, so a turn or a scale of the object carries them, and its masks and clips
    apply to them all. An array after another copies its copies: a grid. Each output reads only
    the inputs it needs (`Drawing` its geometry and paints), so the way back into the object is
    no cycle. An Array lays out 10 000 copies at most, and fewer of a drawing that weighs much
    (its outlines' segments), so that Arrays of Arrays stay within what evaluation can hold.
    An Along path adds, over what its chain gives, copies of its content spread along its path:
    the object's own `Local geometry` (its geometry in its space, which reads no layer: no
    cycle), and another object's `Local layer`, a path object's or a group's, as an instance
    shows it. Its content is an object rather than shapes of its own, so that anything an
    object draws, modified and painted, can be copied, and a shape made for it stays editable
    as any other. Its groups
    spread as a stroke's repeats do (a count, a spacing, a gap or a density; or one on each
    point), round a closed subpath it is not trimmed of from the phase, their pitch fitted to
    the lap; each copy turns with the path or keeps the object's axes, lies on it or beside it,
    and the copies composite over the chain's layer by a blend mode and an opacity of their
    own. They are the object's, as what an instance shows is the instance's: picking one finds
    the object they lie along. Their weight is bounded as an Array's, and so is the work their
    numbers ask: no more places are worked out than copies may be laid out.
    Putting them between the object's layer and its stack, as first planned, would
    have made every holder, stack, instance and operation that finds an object by its layer walk
    through them.
- **The canonical form** of an object is that cluster wired the standard way. Automated
  operations (below) produce and maintain it. A cluster that differs is *customized*. It
  renders the same way, since rendering only reads the graph, and the views mark it.

### Customized clusters

An object's cluster is canonical when each of its inputs is wired as operations wire it
(`ops::customization` lists how one differs):
- **Geometry** (a path object): a chain of its own, a source (path data, a rectangle, an
  ellipse, a polygon) then geometry modifiers, each node feeding the next alone; or another
  object's geometry, which then drives it.
- **Paints** (a path object): fills, strokes, pattern and instanced fills, each painting it
  alone.
- **Arranged** (a path object): nothing, or an instancing chain of its own from its `Drawing`,
  each node feeding the next alone; an Along path's path its own `Local geometry`, its content
  nothing or another object's `Local layer`.
- **Content** (a group) and **what it clips**, when it clips something: a Merge of its own.
- **Masks:** Layer coverages of its own, each of another object's layer.
- **Source** (an instance): an object's local layer, which any number of instances may show.
- **Its layer** enters one holder at most, a stack, a coverage among another object's masks
  or a group's content or what an object clips (that object's own deviation), and nothing else.
- Value inputs may be linked anywhere: a value driven from another node (*Drive from…*), an
  object's parent, a pattern's motif. What a node passes through to drive others is no sharing,
  nor is a paint or a path that a region or a measure reads (ADR 0043).
- Every link these inputs take is valid: one kept invalid, closing a loop, is no operation's.
  On a geometry chain it is all the chain reports, since what the loop shares is the loop's.
  A value input's link kept invalid is a drive like another.

The Outliner's Layers rows badge a customized object. *Reset to Automatic* makes its cluster
canonical in one undo step, keeping what it shows where a canonical cluster can show it, every
object no parent carries where it is in the world (one whose space cannot be inverted aside),
placed back once the repairs are done, after what it lies under:
- a node it shares with others: it gets its own copy, which takes what that node takes;
- an empty geometry or content: an empty path or stack takes its place;
- an instancing node's empty layer: its object's drawing takes its place; an Along path's empty
  or foreign path, its object's own; a foreign content, nothing;
- a content or clip stack that is no Merge: it goes into a Merge of its own;
- its layer in several holders: it stays in the first;
- its layer entering another node, or a page's content straight, on its way to a stack: it
  enters that stack itself, just above where that way enters (a group's content, what an object
  clips or a page's content, entered straight, put in a Merge first); a way meeting an object
  or ending leaves it in no stack, as a motif kept aside;
- a paint, a mask, a source or an arrangement from a node no operation puts there (an object's
  drawing straight into its `Arranged` among them), or a link kept invalid:
  dropped, since no canonical node shows the same. Undo brings it back.

Others may become customized by a reset: the objects a copied stack or mask holds then enter
two holders, and their own reset leaves them in the first. Those reset together are repaired in
turn, in the same step. *Make Single* keeps clusters canonical: it copies what the instance's
source clips and masks it with, those objects included, into the collections theirs are in. Each
copy lies where the instance showed the original, even when it follows an object that is not
copied. What the source clips goes below what the instance clips itself, in one stack.

### Masks and clips

A layer nests in another in two ways, clipped inside it or masking it, and a group can clip
its layers to its first child. In Koebi all three are inputs of the object nodes.
Stacks keep holding objects alone, so an object's place, blend mode and opacity stay one link
into its stack whatever masks or clips it. Mask nodes inserted between objects and their stacks
were the alternative: every operation that moves, groups or blends an object would have to
walk through them, and the views would have to recognize patterns of several nodes.

- **Clipped content.** Every object has a `Clipped` input. It takes a layer: canonically a
  stack (a Merge) of objects, the object's *clip stack*.
  - That content is drawn over the object, only where the object's own drawing covers: the
    coverage of its paints, before its opacity. A group's is the coverage of its stack.
  - Dropping objects on the middle of a row clips them there, on top. On a group's, they go
    into its own stack; with Alt held, they clip inside it.
- **Masks.** Every object has a `Masks` multi-input of coverages, applied in order to what it
  draws and clips.
  - Canonically, each is a *Layer coverage* of another object's layer: that object no longer
    draws, and its opacity says where the masked object shows.
  - A mask that draws nothing, hidden by its eye or a collection or empty, masks nothing: hiding
    a mask turns it off. One its own masks cut away still masks: nothing shows through it.
  - Dropping objects on a row's preview makes them its masks.
- **Clip to first child.** A group's `Clip` input: the bottom layer of its stack clips the
  layers above it, by its coverage. Since it is a setting of the group, objects added to it
  later are clipped too. Hidden in the stack, the bottom layer hides them with it.
- **An object's layer** is evaluated in its own space, then placed by its world transform:
  1. its own drawing: a path's paints, what an instance shows, a group's stack (clipped to its
     first child when it clips so);
  2. what it clips, over it, inside the coverage of that drawing;
  3. its masks, in order;
  4. its opacity;
  5. nothing when hidden.

  Its `Local layer` holds all of that, so an instance shows what it clips and its masks too.
- **What an object holds:** the objects it clips and its masks.
  - They lie under it (*Transforms, parents and groups* below), so they move, rotate and scale
    with it, as a group's members do.
  - Deleting it deletes them, and duplicating it copies them. A mask duplicated alone gives a
    mask of the same object, applied just after it.
  - *Release* puts one back in the stack of the object that held it, just above that object,
    keeping its place in the world. What a mask holds goes above the nearest object holding
    it that lies in a stack. Those released together keep the order they drew in, as the
    Outliner lists them: masks above what was clipped. A holder released with what it holds
    leaves first, and what it held goes above it. A clip stack left empty is removed.
  - Ungrouping releases what the group clips and its masks first: they go above its members. It
    is refused while something shows the group elsewhere (an instance, an Along path, a pattern)
    or a node reads it, by a link or a reference: they would be left with nothing. *Make Single* frees an instance.
  - Moving a mask in a stack, or grouping it without the object it masks, releases it first.
- **Picking** in the Viewport finds what a mask masks, never the mask: masks are selected in
  the Outliner. An object is found only where it shows: what an object clips, inside it, and
  what masks hide, nowhere.

### Transforms, parents and groups

- **Local transform.** Every object has its geometry in its own space, and a local transform:
  location, rotation and scale. Its world transform is an affine in f64:
  `world = space × parent_inverse × local`.
  - Its *space* is its parent's world transform if it has a parent. Otherwise it is the world
    transform of the object that holds it, if one does: its group, the object it is clipped
    in, or the object it masks. Otherwise it is the identity.
  - A non-uniform scale under a rotation shears in world space. Local values stay exact.
- **Parenting (Ctrl+P):**
  - The child keeps its place: parenting stores the inverse of the parent's world transform at
    that moment (`parent_inverse`). The child's own location, rotation and scale do not change.
  - Scaling, rotating or moving a parent carries its children along, while their own scale
    stays theirs, unapplied.
  - **Clear Parent** (Alt+P) offers:
    - *Clear Parent*: the child takes its local transform in the identity space;
    - *Clear and Keep Transformation*: its world transform is baked into its local one, and a
      skew its location, rotation and scale cannot tell stays in its parent inverse;
    - *Clear Parent Inverse*.
- **Apply (Ctrl+A):** Location, Rotation, Scale, or All bakes those parts into
  the geometry and resets them. The object keeps its look: its *original* scale becomes the
  applied one, and its children compensate so that they keep their world placement. A geometry
  chain whose modifiers read the object's space (a Boolean's) takes it at its source, what
  moves geometry in it conjugated, its pivots following, so that what the chain reads in that
  space stays where it is. A Rotate under a stretch, or a Scale of two factors under a turn,
  would be neither: the object is left as it was, and the Info editor says so.
  - An Offset's distance scales with it: exactly under a uniform scale, by the mean scale
    under a stretch or a skew, which no distance grows alike (the Info editor says so).
  - Arrays follow it, their copies kept where they lie: a step is conjugated by what is baked,
    always exactly; a line's offset or endpoint is mapped by it, exactly when it commutes with
    the line's turns and scales (a line at shares of the object's size, under an axis scale
    alone); a circle's radius scales with a uniform scale, exactly when its copies do not face
    out or nothing moves its center. Elsewhere they take the nearest layout and the Info editor
    says which objects' copies moved. Setting an origin bakes a move: only a circle facing
    out cannot follow it.
  - Along paths follow their path, which moves with the geometry: their lengths along it and
    across it, and their copies' scale, grow as lengths do, a density shrinking, and copies
    that keep the object's axes turn as it does; exactly under a uniform scale and a turn, by
    the mean scale under a mirror, a stretch or a skew (the Info editor says which objects'
    copies moved). An object whose layer an Along path copies is left as it was, as one an
    instance shows.
  - The object is left as it was when another object reads its chain or shows its arrays'
    copies, which baking would move, or when links drive the chain's transforms or distances,
    or its arrays' layouts, which baking could not change.
- **A group is not a physical object.** It has no geometry and no paints: it holds objects.
  - Its children composite together through its Merge, and blend into its parent's stack as a
    unit.
  - It has an origin (the center of its bounds when created, movable like any origin) and a
    transform: the space of its children that have no parent of their own. Moving, rotating
    or scaling a group carries them, their own transforms unchanged, like an empty parent.
  - A child with an explicit parent follows its parent, not its group: parenting wins.
  - Applying a group's transform bakes it into its children's local transforms and resets it.
    It is refused while an instance, a pattern or an Along path shows the group, as a path
    object's is: what they show would move. Moving its origin moves its instances and the
    lattices of the patterns showing it the other way; it is refused when one of them cannot
    follow, placed by links, or when an Along path copies the group.
  - It is an object everywhere one is expected: it blends, masks and is masked, clips and is
    clipped, is an instance's source, a pattern's motif and what an Along path copies.
- **Correctness:**
  - World transforms are computed from the chain each evaluation, never stored and patched.
  - Tests cover chains of parents and groups:
    - parenting then clearing with *Keep Transformation* restores world placements within
      10^-9;
    - applying keeps every world placement;
    - non-uniform scales under rotations;
    - cycles refused.

### Views computed from the graph

- **Layers mode** (Outliner):
  - For each page, the page stack's inputs from top to bottom, groups nesting their own
    stacks. Under each object come its masks, then its clip stack from top to bottom, then
    its paints or, for a group, its own stack.
  - Badges mark clipped objects (the layers above a group's first child too, when it clips to
    it) and masks.
  - An object whose layer also feeds something else, such as a stack and another object's
    masks, appears under each: one object shown in two places, selected as one.
  - A customized cluster carries a badge, with *Reset to Automatic* (*Customized clusters* above).
- **Collections mode** (Outliner): collections organize objects and stay outside the graph.
  - They form a tree, and membership is many to many.
  - Each has a name, a color tag, and visible and selectable flags.
  - Evaluation skips an object hidden by any collection, including through a parent
    collection.
  - Parented objects nest under their parent.
- **The Properties, Fill, Stroke and Strokes & Fills editors** read the active object's
  cluster.
  - A linked input shows its source ("from *Shape 2* › Fill › Color") with a button to follow
    or unlink it.
- **The Node Graph editor** shows the graph itself, ADR 0030 and 0032.

### Placement in the Node Graph

Operations add nodes without placing them: a shape drawn in the Viewport adds a path object,
its geometry and its paints, and nobody chose where they go in the graph.

- **A node's place is optional.** `None` means no one placed it: every Node Graph editor lays
  it out automatically, in columns by its depth from the document output, beside what it
  feeds, without covering a placed node. The layout belongs to the editor's view, computed
  from the graph's structure and the nodes' measured sizes. Showing the graph never edits the
  document.
- **Moving a node places it**, as one undo step (`ops::place_nodes`). An *Arrange* command
  gives nodes back to the automatic layout. A copy of a node, as Duplicate makes, is unplaced:
  it goes beside what it feeds, not over its original.
- **Files** write a place only when it is set, and read a place that is no finite number as
  none. Before graph format 7 every node lay at the origin, unplaced: a node there reads as
  unplaced.
- **Selected nodes** are part of the selection, apart from the objects, so that every Node
  Graph editor shows them (ADR 0032). Deselecting the objects keeps them: only
  the Node Graph's own deselection clears them.
- These are nodes of the top level of the graph, the only one the Node Graph shows for now; a
  node group's nodes have ids of their own graph, and will be placed and selected with it.

### Operations: the application without the graph

`koebi_doc::ops` is a set of named operations. Each one turns an action into graph edits and
keeps clusters canonical. Examples:
- add a shape or a page;
- add, remove or reorder a fill or a stroke;
- set a property;
- set an object's blend mode, opacity or mask;
- group and ungroup, reorder in a stack;
- parent and unparent;
- duplicate, duplicate linked;
- add a modifier;
- move to a collection;
- *Use as mask of…*, *Clip inside…*, *Release*, *Clip to first child*;
- *Drive from…*.

The Viewport, the Outliner and the property editors only call operations. On a customized
cluster, an operation edits only what it owns; when it cannot, it reports why.

### Edits, undo, evaluation

- **Every change is an `Edit`:**
  - add or remove a node (with its links);
  - link or unlink;
  - set an input's value or a node's settings;
  - rename;
  - move in the Node Graph;
  - collection changes.

  Applying an edit returns its inverse. A *transaction* is an ordered list of edits with a
  label: one undo step.
- **Continuous gestures** (a drag, a slider) keep one transaction open while the document
  shows its edits. They commit or revert at the end (ADR 0032).
- **The history** is a bounded list of transactions. Selection and mode changes are steps too,
  without marking the document as changed.
- **Every collection edit is undoable.**
- **Evaluation** pulls from the outputs a view needs, in topological order.
  - Every node keeps a revision. An output is cached with the revisions of its inputs, so a
    color change re-evaluates its paint and nothing upstream.
  - Geometry results (outlines, curve bands) are cached by content.
- **The result per page is a `Program`:** a DAG of draw, merge, blend, mask and isolate steps
  over prepared geometry, in f64 document coordinates. The canvas renderer turns it into GPU
  work for each view (ADR 0029).

## Consequences

- The four kinds of use the maintainer described are ordinary links:
  - reusing a property;
  - one color driving several objects;
  - a transformed shape masking an unrelated blend;
  - layer-style stacking.
- No second truth to keep in step: Layers and Collections are computed. An invalid or
  customized structure is visible, never silently dropped.
- The node catalogue is the long-term surface of the application.
  - A new feature is a node kind and, where users expect it, an operation.
  - Kinds are identified by stable ids in files, so an unknown kind from a newer version is
    kept as an opaque node and saved back unchanged (ADR 0031).
- Automations must be tested as much as the nodes. Each operation gets tests:
  - its edits;
  - its inverse;
  - the canonical form it leaves;
  - its behavior on a customized cluster.
- The graph editor and the operations share one edit vocabulary, so undo works the same from
  every editor.

## Alternatives considered

- **Layer tree with a generated graph:** what the requirements rule out. Routing
  across objects needs patches that the tree cannot hold.
- **Dynamically typed sockets checked at run time only:** simpler node code. But a node
  reading the wrong type would fail in users' hands instead of at compile time.
- **One giant node per object with every property inside:** fewer nodes, but no property
  could feed another without special cases. Pass-through outputs give the same simplicity in
  the views, with full routing.
- **Collections as graph nodes:** they organize, they do not compute. In the graph they would
  only add links to maintain.
