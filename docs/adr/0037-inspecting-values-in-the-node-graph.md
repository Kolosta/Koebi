# 0037. The Node Graph shows values: the Preview node shows what enters it, and nodes keep a live preview

- Status: Accepted
- Date: 2026-12-26
- Deciders: @Kolosta

## Context

The Node Graph builds the document's graph (ADR 0028, #405, #421), but it shows only the nodes'
settings: what a node gives can be seen only in the Viewport, once it reaches a page. Part 4 of
#421 asks for two ways to see values inside the graph:

- **The Preview node** (`kinds::preview`, already a kind of the *Inspection* family) shows what
  enters its input. It has no output, so it never changes what the document draws.
- **Live previews:** a node that gives a layer or a geometry shows a small picture of it above its
  rows, kept with the node as its unused sockets are (ADR 0035).

The application already draws small pictures of the document for rows: an object's preview in
the Outliner's Layers mode, a paint's vignette in the Properties editor. The evaluator gives each
one a program fitted to what it draws (`Previewer::preview`, `Previewer::vignette`). Each window
draws them into one atlas, and only those that changed (`canvas::Previews`).

Two things are new:

- **Values that are not pictures:** a number, a vector or a color reaching a Preview node is
  shown as it is.
- **Inside a node group,** a node's value depends on the use the group is evaluated for (ADR
  0036): the same inner node gives one value for each use.

## Decision

**The evaluator tells what any socket of the graph gives, as an `Inspection`, in the scope of the
uses an editor entered; the Node Graph shows it between a node's outputs and its inputs: a
Preview node's, or a node's that keeps a live preview.**

### What an inspection is

`eval::Inspection` is what one socket gives, from `Previewer::inspect(uses, node, socket,
color)`, the socket an `eval::Inspected` (an input or an output, by index):

- **A picture:** a program fitted to its bounds, as an object's preview is.
  - **Layer:** what the layer draws.
  - **Geometry:** its outline, filled with a color the caller gives. A geometry has no paint of
    its own, so the interface chooses one from a token.
  - **Paint:** its vignette (`Previewer::vignette`). The inspection shows what the socket
    gives: a muted paint gives what passes through it, or nothing, where its vignette in the
    Properties editor shows what it would paint unmuted.
  - **Coverage:** what it covers. An outline is filled with the caller's color; a layer's
    opacity is the layer itself.
- **A picture of nothing** (`Empty`): a layer, a geometry, a paint or a coverage that draws
  nothing, such as a hidden object's layer.
- **A value:** a boolean, a whole number, a number, a vector, a color, a transform, a text or a
  choice, as it is. The editor formats it.
- **Nothing:** an unlinked input with no value of its own, an invalid link, an output that
  gives nothing (a muted node's without an input of its type, an object's inside a group), a
  multi-input, a socket that does not exist, a scope that cannot be reached.

**Which socket:**

- **A Preview node:** its input, which reads what its link gives, the link's conversion
  included.
- **A live preview:** the node's first output of type layer, geometry, paint or coverage. A node
  without one has no live preview.

### Where it is evaluated

- **At the top:** the document's evaluator, with the same caches as the Viewport. What a preview
  reads is evaluated once and kept until it changes, as everything else is.
- **Inside a group:** the scope of the use the editor entered, and of each use it entered before
  it (`uses`, the uses of the editor's trail, outermost first). A use that nothing evaluated
  yet, because nothing reads it, is evaluated for the inspection. A use whose scope cannot be
  reached gives nothing: gone, nested too deep, or muted, since a muted use evaluates no scope.
- **Kept:** asking again when nothing it reads changed gives the same program, revision
  included, and allocates nothing. The canvas draws only the pictures that changed.
- **Where pictures live:** the evaluator of the graph the node lies in keeps them, by node and
  socket: the document's evaluator, or the scope's. A scope's pictures go with it. When an
  evaluator forgets what no output holds, it forgets the pictures of nodes gone and those whose
  value its cache no longer gives: computed again since, or to compute again.

### The node's setting

- **The model:** `Node::is_showing_preview` is a public field, like `Node::is_showing_unused`.
  `Edit::ShowPreview { node, is_shown }` sets it, and evaluation never reads it.
- **The operation:** `ops::show_previews` makes one step for several nodes, *Show Previews* or
  *Hide Previews*, and makes none when nothing changes. Nodes that cannot show a live preview
  are passed over.
- **Copies:** a copy of a node keeps its setting, as it keeps its mute.
- **Files:** graph format 9 gives a node record a `preview-shown` field, written only when it is
  set. A node of an older format shows none, so no migration is needed. A node of a kind the
  reader does not know keeps the field.

### The editor

- **The Preview node** shows its inspection below its header (it has no outputs), as wide as a
  square of `component.node-box.preview.size`. The type of the output linked into it decides
  how, so the node is measured again only when its link changes:
  - a picture, fitted in that square;
  - a color, as a swatch on one line;
  - any other value as text, on the lines its type takes (a vector's parts on two, a
    transform's location, rotation and scale on three, others on one): a number read with the
    quantity of the output linked into it, as its fields read numbers;
  - a dash when nothing enters it.
- **Live previews:** Shift+H, and *Toggle Node Previews* in the Node menu, shows the selected
  nodes' live previews unless every one of them that can show one already does, and then
  hides them. A node showing one draws its picture in the same square, between its outputs and
  its inputs.
- **In sight only:** each frame, the nodes in sight ask the window's `Previews` for their
  pictures. Its cells are keyed by what they show: a row's object or paint, or a node's socket
  in a scope. A node inside a group never takes a top-level node's cell when their ids are the
  same.
- **Far out,** where a node is a block (`Ui::readable`), no picture is asked for; where labels
  cannot be read, no value is.
- **Sizes:** a picture is drawn at the next power of two of the size it shows, and scaled down
  where it shows. Zooming then draws a picture again only when it crosses a power of two, and
  the picture at the last size shows until the new one is drawn.
- **Steady frames** draw nothing and allocate nothing.

## Consequences

- What a graph computes can be read where it is built: a number, a vector or a color as it is,
  and a geometry or a layer drawn exactly as the canvas draws the page.
- **One evaluator:** inspections share the Viewport's caches. A preview of what the pages already
  draw costs no evaluation. A preview of what nothing else reads is evaluated once, then kept.
- **Inside a group,** the values follow the use the editor entered. Entering through another use
  shows that use's values: the trail decides, and it is visible in the breadcrumb.
- Showing a live preview is an undo step, and it makes the document unsaved, as showing unused
  sockets does (ADR 0035).
- Graph format 9 needs a new kept sample (`tests/files/version-13.koebi`). An older version opens
  a file of this version with an `Issue::NewerGraph`, and skips one `preview-shown` field for each
  node showing a live preview.
- The atlas is shared with the rows' previews, so a window showing many pictures at once can
  grow it. It is still bounded by `MAX_SIDE`. A picture that finds no room shows nothing, and is
  logged.

## Alternatives considered

- **A Viewer node that takes over the Viewport,** as Blender's geometry viewer does. It shows one
  value at a time, and only pictures. A Preview node can stand anywhere, as many times as needed,
  and shows numbers too.
- **Live previews in each editor's view.** They would be lost when the document closes, and
  differ between Node Graph editors: ADR 0035 chose the document for the same reasons.
- **Evaluating previews apart from the document's evaluator.** It would compute again what the
  pages already computed, and caches of their own would double the memory. Inside a group it
  would also need its own scopes.
- **Previews inside a group for every use at once.** This needs several pictures per node, and a
  way to tell them apart. The trail already names one use, the one the editor entered through.
