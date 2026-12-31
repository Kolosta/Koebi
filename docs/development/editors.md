# Editors

What each area of the workspace shows is an editor. The workspace view (`koebi-ui`) draws the
areas, their top bars and tab bars; the application draws the editors' content through its
`EditorHost` ([`apps/koebi/src/editors/`](../../apps/koebi/src/editors/)).

## Kinds and their state

The type dropdown at the start of a top bar switches an editor's kind: Gallery, Viewport,
Outliner, Properties, Fill, Stroke, Strokes & Fills, Node Graph, Info or Timeline. An editor
keeps a state for every kind it has shown (the viewport's pan, zoom and rulers, the Node Graph's
pan and zoom, the outliner's folds, selection and scroll position, the timeline's scrolling and
zoom...), so switching away and back finds it as it was. A split copies the state of every kind into the new editor; a join
forgets the states of the editors it removes.

What editors show is shared: every outliner shows the same document, every Info editor the
same messages, every timeline the same current frame, every Properties editor the same object,
every Fill, Stroke and Strokes & Fills editor the same selection, every Node Graph the same
graph. Only the view (folds, selection, scrolling, zoom) belongs to each editor.

## Templates

Templates exercise the editor framework until Koebi has real documents.

| Kind | Shows | Shortcuts (keymap section) |
|---|---|---|
| Viewport | A canvas with a page, a grid that keeps its spacing on screen, rulers on any side (toggles in the top bar); the middle button pans (slower under Shift, by steps of the grid under Ctrl), the wheel zooms around the pointer | Viewport: frame all (Home), zoom in and out (keypad + and -), actual size (keypad 1), toggle rulers (Ctrl+R) |
| Outliner | The document in Collections mode: the project, its collections and their members, the objects in none, the pages; groups and parents nest what lies under them, objects what they hold (linked data, paints, marks). Selection shared with every editor, eyes and selectable toggles, renaming by double click, dragging, context menus, a search, a filter and the sync with a viewport in the top bar (see [Outliner](#outliner)) | Outliner: delete (X, Delete), show active (keypad .), unfold all (keypad +), fold all (keypad -) |
| Info | The application's log messages from `info` up, marked by level | Info: delete selected (X, Delete), clear (Shift+Delete) |
| Properties | The document's active object: tabs in its top bar (Object; Modifiers and Paint for a path object; Document whatever is active), its kind and its name in the header, then the Object tab's Transform (location, rotation and scale with their padlocks, in the document's unit; Apply Scale), Curve (for a path object made by a path node: the object it takes its path from, then for its own points their spline, NURBS order, weights, cyclic and knots), Instance (its source, picked from a list searched by name, Copy Location, Rotation and Scale, Make Single) and Compositing (eye, own opacity on a bar, blend mode in its stack, Clip to First Child for a group) panels, the Modifiers tab's stack (Add Modifier; a Transform, Translate, Rotate, Scale, Boolean, Offset, Array or Along Path panel each, muted, removed and reordered among those of its sort from its header), or the Paint tab's Fills, Strokes and Paint Order rails (choose, add, remove, mute and reorder paints), each rail followed by the chosen paint's settings (color, which may follow a swatch, opacity, blend mode and its kind's own), or the Document tab's Units (unit system) and Color (color mode; print technique for print) panels, which scroll when they do not fit (see [Properties](#properties)) | None of its own: the components' keys (text, number fields, menus) |
| Fill | The fills of the selected path objects: the lead's rail (choose, add, remove, mute and reorder at a place in every selected path object), then the chosen fill's settings across the selection, mixed where they differ; with nothing selected, what new objects are filled with (see [Fill and Stroke](#fill-and-stroke)) | None of its own: the components' keys |
| Stroke | The same for the strokes; with nothing selected, what new objects are stroked with, their width included | None of its own: the components' keys |
| Strokes & Fills | The lead's paints as the one stack they paint in: choose, add (a menu of fill, instanced fill and stroke), remove, mute, and drag a stroke under a fill; then the chosen paint's settings (see [Strokes & Fills](#strokes--fills)) | None of its own: the components' keys and the menu's |
| Node Graph | The document's graph: its nodes, each a header tinted by its family and a row per socket in its type's color, the values of the inputs no link enters in fields that edit them, the data type of a node of several types in a dropdown, and the links between them, an invalid one in the error color with its reason in a tooltip; the nodes no one placed laid out beside what they feed, and laid out again by *Arrange*; every socket shown unless the node or the bar's switch hides the unused ones; what a Preview node's input and a node's live preview give, a picture or a value; nodes and uses of the document's node groups added from the Add menu, selected, moved, deleted and muted, an object's node selecting its object; node groups made, ungrouped, entered and left; links drawn from socket to socket, moved, removed and cut; a context menu for nodes, links and the canvas (see [Node Graph](#node-graph)) | Node Graph: select (a click), extend the selection (Shift+click), select all (A), deselect all (Alt+A), invert the selection (Ctrl+I), the context menu (the right button), link, move or box select (a drag), extend with a box (Shift+drag), move (G), add (Shift+A), cut links (Ctrl+right drag), delete (X, Delete), delete with inputs (Ctrl+X), mute (M), toggle the selected nodes' hidden sockets (Ctrl+H), toggle their live previews (Shift+H), make a group (Ctrl+G), ungroup (Ctrl+Alt+G), enter or leave a group (Tab), leave it (Ctrl+Tab), frame all (Home), zoom in and out (keypad + and -, the wheel, a pinch), pan (the middle button, two fingers, the wheel sideways, Ctrl or Shift with the wheel, Ctrl with the keypad's arrows), toggle every node's unused sockets (no default), arrange the selected nodes or every node (no default) |
| Timeline | Tracks of keyframes along the scene's frames (dimmed outside its range), scrolling both ways; a press or a drag on the frame ruler sets the current frame | Timeline: next and previous frame (Right, Left, repeating), first and last frame (Shift+Left, Shift+Right), zoom in and out (keypad + and -), frame all (Home) |

Each template's shortcuts apply where the pointer is over one of its editors: its content is a
zone of the template's context (`viewport`, `node-graph`, `outliner`, `info`, `timeline`). Lists add their
own context inside it, which gives the list's keys (arrows, Ctrl+A) to every list; the same
key may mean something else in another template (keypad + zooms a viewport, unfolds an
outliner). The ctrl shortcuts use Command on Apple platforms.

## Outliner

The Outliner shows the document as a tree of rows ([`editors/outliner/`](../../apps/koebi/src/editors/outliner/)),
built again only when the document changes (its revision):

- **Collections mode**: the project at the root; each collection lists the collections inside
  it, then its members by name; then the objects in no collection, then the pages. An object
  nests what lies under it: its children under a dotted line, a group's members under a plain
  one. A member whose Parent input another node drives lies in that node's space, under no
  object, and nests nowhere. An object in two collections shows in both, its rows selected
  together. A row's key mixes its parent row's with what it shows, so folds and the selection
  stay through edits.
- **Layers mode** ([`rows/layers.rs`](../../apps/koebi/src/editors/outliner/rows/layers.rs)): a
  view of the graph's stacks and nothing besides (ADR 0028). Each page, in the document's order,
  holds the layers of its stack (the Merge linked into its content) top first, as they enter the
  Merge's Layers input; a group holds its own stack's the same way. Parenting does not structure
  this view, the stacks do. Under an object comes what it holds, top first as it draws: its
  masks, in the order they apply, badged as masks (a rectangle with a hole); then what it clips
  (its clip stack), top first, badged as clipped (a frame with a quarter disk), as are the
  layers above the first child of a group clipping to it; then what it draws itself: a group's
  own stack, or the linked data and the paints of another object. An object whose
  cluster is customized (ADR 0028, *Customized clusters*) carries a second badge, two nodes and
  their link. Badges lie between the row's preview and its label, in the label's color. A node
  entering a stack that is no object shows as it is: a Merge as a stack of its own with its
  layers under it, another node as a layer, named as the node is; a mask through another node
  than an object's layer, as that node. A layer's row is keyed by the link it enters by (a
  mask's, the link into what it masks), which a move keeps: its fold and selection follow it
  between stacks. A node met again (linked twice into a stack, held by two, or inside itself
  through a link kept invalid) shows its row each time, what it holds only the first: the rows
  stay as many as the links.
- **Previews** (Layers mode): rows are taller (`outliner.layers.row-height`, about 2.4 rows),
  and those of objects and groups show what they draw instead of their icon, live, fitted to
  its bounds; a hidden object shows what it would draw. Only the rows in sight ask for theirs
  ([`canvas/previews.rs`](../../apps/koebi/src/canvas/previews.rs)): the window's document
  gives each its program (`Evaluator::previewer`, once a frame for them all: a page of its own
  over a transparent background, kept while what it draws does not change), and the window's
  GPU draws those that changed into cells of one atlas, one image of its renderer: drawn by the
  canvas into a target of its size, then copied into its cell's top left corner. Rows of
  several heights share the atlas (the Properties editor's rails ask for smaller vignettes):
  its cells are as large as the largest preview asked for, and a node shown at two sizes has a
  cell for each. A steady frame draws nothing and allocates nothing; a row seen for the first
  time shows its icon until the frame after its cell is drawn. An atlas too small, or whose
  cells are no longer the largest asked for, is made anew, for the next power of two of the
  cells asked for, while the frame shows the old one, given back the frame after; no row asking
  for one gives it back. A preview that cannot be drawn is logged, and its row keeps its icon.
- **What objects hold** lists under them, before their children: an instance's linked data
  (named after the object it shows), then a path object's paints top first (*Fill*, *Pattern
  Fill*, *Instanced Fill*, *Stroke*), each stroke's marks under it, named and drawn by their
  first shape (*Empty Mark* without one). An object holding rows starts folded, the first time
  each list meets it. These rows are never found by a search, list with
  their object, have no toggles, are not renamed and do not drag (a drop on one goes where a
  drop on its object goes).
- **Folded rows** show after their label what lies right under them, by kind, in a fixed
  order: collections, groups, shapes, instances, linked data, fills, strokes, marks, pages,
  layers that are no objects (an object's marks count with it). Each kind is an icon, with its number past one, on the
  selected rows' background when one of its rows is selected; what the filter leaves out
  does not count. A row dragged alone carries its rows the same way.
- **Selection** is the session's (ADR 0032): a click selects, Ctrl toggles, Shift selects a
  range, Alt adds a row and leaves the active one, a click below the rows deselects, a right
  click leaves the selection. Collections are selected as objects are; the rows of what an
  object holds select it, a mark's row the mark too. What another editor
  selects shows at once; while another editor's gesture holds the session, a click changes
  nothing and the rows show the selection again.
- **Rows** show the active object's dot, an icon by kind (a collection's in its color tag, the
  line along its members too), and at their end the eye of objects and collections and the
  selectable toggle of collections, each click one undo step. What is hidden, by its eye or a
  collection, is dimmed, with what it holds.
- **Renaming**: a double click on an object, a collection, a page or a layer that is no
  object; Enter keeps the name, in one undo step, Escape the old one.
- **Context menus** ([`menu.rs`](../../apps/koebi/src/editors/outliner/menu.rs)): the right
  button opens the menu of what lies under the pointer, and selects nothing. A collection's:
  *Add Collection* inside it, *Rename*, *Icon Color ▸* (the tags, each folder in its color),
  *Delete* (what it holds moves up to its parent), *Delete Hierarchy* (the
  collections inside it go too, and the objects no collection outside holds). An object's:
  *Select*, *Deselect*; *Cut*, *Copy*, *Paste*, *Duplicate*, *Delete*, run as their keys; *Move
  to Collection ▸* (the collections depth first, indented, out of every other), *Remove from
  Collections*, *New Collection from Selection* (inside the collection the row lies in),
  *Unparent* (each keeping its place); a paint's or a mark's row opens its object's. An
  instance's linked data: *Select Original*, *Select Linked* (the original and every instance
  showing it), *Make Single* (the instance becomes a path object, or a group, drawing its own
  copy of what the original draws, what it clips and its masks included, keeping its name,
  place, parent, collections and blend; every selected instance when it is one; only an instance showing its
  original as a linked duplicate does). A page's: *Define Preview ▸ Whole Page* (*Zone…* is
  drawn in a viewport), *Rename*, *Resize ▸*, *Clip Contents to Page*. The project's and the
  empty space's: *Add Collection* at the top (dimmed while the rows list no collections). A
  choice acts on the row right-clicked, and on the selected ones of its kind when it is one of
  them. Each choice is one undo step, but an operation of the selection on an object that is not
  selected: it selects the object alone first, a step of its own, as a click would. A collection
  added is renamed at once, *Collection 1*, *Collection 2*… until a name is typed. While another
  editor's gesture holds the session, every edit is dimmed. Each kind of menu opens over the
  item it chose last, never over another kind's. In Layers mode, an object's menu (and its
  paints' and marks') holds *Select*, *Deselect*, *Group*, *Ungroup*, *Blend Mode ▸* (how it
  composites in its stack, its Merge entry; every selected object when it is one, those blended
  so already left out of the step), *Opacity ▸* (a quarter apart; an opacity a link drives stays
  the link's), *Release* (the objects clipped or masking out, each back in
  the stack of what held it, just above it; *Release Layers* in the history), *Clip to First
  Child* (checked as the group right-clicked is, every selected group made the other way),
  *Reset to Automatic* (the selected objects' customized clusters made canonical again,
  `ops::reset_to_automatic`; off when none is customized), *Rename*, *Duplicate*, *Delete*; a
  layer that is no object's, *Rename*; pages and linked data open their usual menus; the empty
  space opens none.
- **Keys** over an Outliner: Delete (X, Delete) deletes the selected objects and collections
  in one step, what a collection holds moving up to its parent; keypad . unfolds what holds the active
  object's row and centers it; keypad + and - unfold and fold every row.
- **Dragging** (Collections mode): objects and collections drag, pages and the project do
  not. A drop anywhere on a collection's row goes into it, on any other row into the
  collection that row lies in, among the objects in none into the project; that row is
  highlighted. An object moves out of the collection its dragged row lies in, its other
  collections, its parent and its group keeping it: a selected object, dragged
  through each of its rows, leaves each of their collections. With Ctrl (Command on Apple
  platforms) held at the drop, it is linked and stays where it was too. Into the project, it
  leaves the collection it was dragged from (linked there, it goes nowhere). A collection
  moves inside the one it is dropped in, or to the top, never inside itself. A drop that
  would change nothing is refused. Each drop is one undo step (*Move to Collection*, *Link
  to Collection*, *Move to Project*, *Move Collection*); a selection dragged moves every
  object it carries. A single row slides and the rows open where it will show, among the
  collections by id then the objects by name; several travel as a pill counting
  collections, shapes, groups and instances, an object once.
- **Dragging** (Layers mode, [`stacks.rs`](../../apps/koebi/src/editors/outliner/stacks.rs)):
  objects drag, and move through `ops::move_to_stack`, which only
  relinks the Merges' inputs. At a row's edges (its top and bottom quarters) they go into the
  stack that row lies in, above or below it: their own, another group's, another page's, what
  another object clips; masks among them are released first. On the middle of a page's, a
  group's or a stack's row, they go on top of its stack; on the middle of another object's,
  or of a group's with Alt held, they clip inside it, on top of what it clips
  (`ops::clip_inside`, *Clip Inside*). A group lists what it clips above its own stack. Onto an
  object's preview, in the middle half of its row, they mask it, after its masks
  (`ops::use_as_mask`, *Use as Mask*): only the preview's well takes the drop's fill
  (`DropPlace::OnPreview`); at the edges of a mask's row too, onto what it masks (masks
  multiply: their order changes nothing). Beside what an object holds, they go below the
  object; on its middle, nowhere. They keep their links (ids and entries: blend mode, opacity,
  visibility), their order as their rows show and their places in the world; an object
  carries what it holds (a group its stack, another what it clips, both their masks) and never
  goes inside itself. Where the drop would loop is refused before it, as the operations refuse
  it (`ops::feeding`): into a stack one of them draws from (an instance into what it shows),
  inside or onto an object one of them draws from (what it holds, its parent), or under itself
  (into a group parented to it). A drop that leaves every layer where it lies takes no step: a
  row dragged back to where it lay goes home, and so do masks dropped onto what they mask
  already. Each drop is one undo step (*Move in Stack*, *Clip Inside*, *Use as Mask*). What
  the rows dragged move is worked out once a drag (the list's delegate keeps it); where they
  go, asked every frame, allocates nothing, which a test counts.
- **The top bar**: the mode (a dropdown showing its icon: *Collections* or *Layers*, per
  editor), a search field (filling the bar up to `outliner.search.width.max`), the sync with a
  viewport and the filter. The search keeps the rows whose name holds the text,
  case left out, on the search's colors (`outliner.row.search.*`: rest, hover, selection and
  active row a step apart each, the active one on the positive role's pressed fill), and the
  rows they lie under; the project's row always shows. *Select all* (Ctrl+A) then selects the
  rows found alone, not what they lie under nor what the search hides. The filter keeps or leaves out objects, groups,
  pages and collections, and keeps the objects in a state (visible, selected, active,
  selectable) or, inverted, out of it. What the filter leaves out gives its place to what lies
  under it; without collections, every object lies at the top, once. Collections mean nothing
  in Layers mode: the popup leaves their toggle out, and the button does not show them left
  out. While a search is typed,
  the rows have a list of their own, nothing folded at first; the whole list's folds and
  scroll position come back with the search cleared. The rows without collections, and those
  of Layers mode, have lists of their own too: each mode keeps its folds.
- **The sync**: its button makes the Outliner wait for a viewport. Every viewport of the
  window lights under the pointer (`outliner.sync.*`) and takes the press, before its tools
  see it; a press anywhere else, a secondary press or Escape (`outliner.sync.cancel`) leaves
  the Outliner as it was. Synced, the Outliner lists only the pages the viewport shows, as the window evaluates
  them, and the objects on them, following its camera; the button ends the sync. The sync
  ends when the viewport closes, shows something else or leaves the window. Without a
  viewport in the window, the button is off and a wait ends. A synced Outliner drawn before
  its viewport lists what the viewport showed the frame before: a frame where the camera
  moved draws once more, even the last frame of an animated framing.

Each Outliner keeps its mode, folds, selected rows, scroll position, search, filter and sync.
Its folds are saved with the workspace for the document they are of
([`folds.rs`](../../apps/koebi/src/editors/outliner/folds.rs)): each list saves the rows folded
that start open and the objects' rows open that start folded, by their keys, which mix the ids
the `.koebi` file keeps. A document is told apart by when it was made (its file's `created`;
one never saved saves no folds). Folds read back apply the first time their document builds
that list: rows gone are passed over, and objects met for the first time still start folded.
They wait while the new document the application starts with shows, and so do a list's folds
when the same document is opened again; another document saved, built in that list, drops
them. That time counts seconds and a copy of the file keeps it: a copy and its original share
their folds, which then fold rows of the same keys, at worst others than they were of.

## Properties

The Properties editor ([`editors/properties/`](../../apps/koebi/src/editors/properties/)) shows
the document's active object and edits it through `koebi_doc::ops`, as the Outliner does: it
keeps nothing of the document besides. Every Properties editor shows the same object; each keeps
its tab, its panels' folds (both saved with the workspace), each tab's scroll position and its
menus. With no active object, it says so, but in the Document tab.

- **The tabs** in its top bar choose what it shows: *Object*, or *Modifiers* and *Paint* for a
  path object; *Document*, whatever is active. For another object the Modifiers and Paint
  buttons are disabled and the Object tab shows; the choice stays, so the next path object
  shows it again. Choosing a tab is no undo step.
- **The header** shows the object's kind by its icon (its tooltip names it) and its name, edited
  in place: one *Rename* step once confirmed; an empty name, or the same, changes nothing.
- **Transform** shows the placement's fields a Viewport's Item tab shows too
  ([`placement.rs`](../../apps/koebi/src/editors/placement.rs)): location, rotation and scale
  with their padlocks, in the document's unit; a part a link drives
  shows the link's value, dimmed, and is not edited, its source below it (see *A linked input's
  source*). *Apply Scale* runs
  the operation of the Apply menu (Ctrl+A).
- **Curve**, for a path object made by a path node, shows first the object it takes its path
  from (ADR 0042), in an object's row (see *Objects a node reads* below): with one, the path
  object draws its path, its own points kept, unused, and the rows below give way; Edit mode
  leaves the path object, whose points are the other object's, edited there. A link driving
  the input shows what it gives, dimmed, and its source below (see *A linked input's source*).
  For a path object of its own points, it shows their subpaths' spline (Bézier, polyline,
  NURBS), a NURBS's order and, in Edit mode, the selected points' weight; then the toggles:
  cyclic, and a NURBS's endpoint and Bézier knots. It acts on every subpath in Object mode, on
  the subpaths of the selected points in Edit mode, and shows the active point's subpath (else
  the first): a toggle they disagree on shows mixed, and a click sets it on all.
  The selection follows the points as Edit mode's edits keep it.
- **Instance**, for an instance, shows its source in an object's row (see *Objects a node
  reads* below), what it copied of the former source's placement then copied of the new one's,
  then *Copy Location*, *Copy Rotation* and *Copy Scale*: each links the instance's part from
  the source's, as it resolves
  (the objects' location, rotation and scale pass through), so that Transform shows it driven.
  Unchecked, the part keeps the value it took and the instance stays where it lies. *Make
  Single* makes it an object of its own, as the Outliner's menu does; what it copied keeps the
  value it took.
- **Compositing** shows the object's eye, its own opacity (what it draws, clips and masks takes
  before its stack blends it, apart from its stack entry's opacity), its blend mode in its stack
  (dimmed when it lies in none) and, for a group, *Clip to First Child*.
- **Fills** and **Strokes**, in the Paint tab, list the object's fills (solid, pattern,
  instanced) and strokes top first, as they paint: each by its vignette and its kind's name,
  on rows taller than a list's (`properties.paint.row-height`). A vignette
  (`Previewer::vignette`, drawn as the Outliner's previews are) shows what the paint paints on
  a swatch of its own, a muted one included: a fill on a square; a pattern, or a grid of
  instances, one cell of its lattice around a motif small beside its spacing, else two by two,
  every motif whole; scattered instances on a square their distances or their count size; a
  stroke along an S curve six of its widths long, so that every stroke shows as thick. The
  row shows its kind's icon, as the Outliner's paint rows, until the GPU drew it. A click
  chooses one; beside the rail, a gap away (`properties.paint.rail.gap`), *+* adds one on top,
  chosen, and *−*, a gap below it (`properties.paint.buttons.gap`), removes the one chosen. A drag moves a paint among its kind, the
  other kind keeping its places ([`ops::move_paints_at`](../../crates/koebi-doc/src/ops/places.rs)).
  The rail ([`paint/rail/`](../../apps/koebi/src/editors/paint/rail/)) is the Fill, Stroke and
  Strokes & Fills editors' too; here it edits the active object alone.
  The eye at a row's end mutes the paint or paints it again
  ([ADR 0034](../adr/0034-muted-nodes.md)): a muted paint's row is struck through and dimmed.
- **The chosen paint's panel**, below Fills and below Strokes, is titled by its kind and edits
  its inputs ([`inputs.rs`](../../apps/koebi/src/editors/inputs.rs), laid out per kind in
  [`paint/settings.rs`](../../apps/koebi/src/editors/paint/settings.rs)): a fill's color,
  opacity, fill rule and blend mode; a pattern fill's lattice, motif rotation and scale, clip
  and anchor; an instanced fill's color, a grid's lattice or a scatter's density, jitters, seed
  and rotation; a stroke's color, opacity, width and units, alignment, caps and joins. A detail
  shows only for the choice it applies to (an aligned stroke's offset, a butt cap's tilt, a
  taper's length, a miter's limit, a grid's or a scatter's distances or count), and a stroke's
  lengths read in the view's pixels when it counts them. The labels' column widens to the
  widest label of the kind's layout as the language writes it (`PropertyGroup::fit_label`, up
  to `property-group.label.max-width-ratio`), so that it stays put as details show. A driven
  input's field and label are dimmed, its source below it; menus and pickers are kept per paint.
- **A color's picker** offers the document's swatches, named in their tooltips, then a plus
  adding the color as a new swatch (*Swatch N*)
  ([`inputs/color.rs`](../../apps/koebi/src/editors/inputs/color.rs)). A swatch picked or
  added, the input follows it: its field edits the swatch, every input following it changing
  with it, the palette marks it whatever the color, and a square at the row's end, after the
  gap of the row's columns, unlinks the input, which keeps the color as its own. Each is one
  undo step; another node driving the input dims its field.
- **A linked input's source**: below a field a node drives (another object's color, a value
  node's location, a group's opacity), a row across the labels' and the inputs' columns names
  where the value comes from, as *object › node › output*: the object that holds the node (the
  node left out when it is the object itself), the node by its kind's translated name unless
  renamed, then its output unless named as the node
  ([`inputs/link.rs`](../../apps/koebi/src/editors/inputs/link.rs),
  [`ops::link_source`](../../crates/koebi-doc/src/ops/links.rs)). A click selects that object,
  disabled for a node no object holds; the square at the row's end, where a swatch's is, unlinks
  the input, which keeps the value it showed as its own, in one *Unlink* step
  ([`ops::unlink_input`](../../crates/koebi-doc/src/ops/links.rs)). The Viewport's Item tab
  shows the same rows under a driven location, rotation or scale.
- **An object's space**: when a link gives the object's Parent input (a parent object's world
  transform, or a Transform node), a row above its location says so, *Parent: Frame*, a parent
  by its name alone, in the Properties' Object tab and the Viewport's Item tab. Its location,
  rotation and scale apply in that space, after the parent inverse parenting keeps (where the
  parent was then): two objects in equal spaces with equal parent inverses lie apart by their
  own placements, and equal ones coincide exactly. The square clears the parent, the object
  keeping its place in the world, in one *Clear and Keep Transformation* step
  ([`ops::clear_parent`](../../crates/koebi-doc/src/ops.rs)).
- **Paint Order**, folded at first, lists every paint: a drag moves one among all of them, a
  stroke under a fill as well.
- **The Modifiers tab** ([`modifiers.rs`](../../apps/koebi/src/editors/properties/modifiers.rs))
  shows the modifiers of the object's chains ([ADR
  0028](../adr/0028-document-as-a-typed-node-graph.md)), a panel each, top first in the order they
  apply: those that shape its geometry, then those that copy what it draws. *Add Modifier*, above
  them, adds a *Transform*, *Translate*, *Rotate*, *Scale*, *Boolean* or *Offset* after the other
  shaping ones, or an *Array* or an *Along Path* after the other copying ones. At a panel's
  header's end, a gap apart (`properties.modifier.buttons.gap`): the eye mutes the modifier, what
  it changes passing through it unchanged ([ADR 0034](../adr/0034-muted-nodes.md)); the cross
  removes it, what fed it feeding what it fed; the grip (`properties.modifier.grip.color.*`) drags
  it up or down among those of its sort, the others sliding out of its way at the pace of folds
  ([`ReorderState::grip_among`](../../crates/koebi-ui/src/widgets/reorder.rs)), and moves it where
  it lands. A modifier alone of its sort, and a stack holding a modifier something else reads too,
  keep their order: their grips are disabled. A Transform shows its translation, rotation, scale
  and pivot, then, only while it is set or a link drives it, the transform it applies after them,
  in its location, rotation and scale (a skew it holds kept); a Translate its translation, a
  Rotate its angle and a Scale its scale, both about a pivot; a Boolean its operand (an object's
  row, below), its operation and fill rule; an Offset its distance (below zero it shrinks), its
  joins and, for mitered ones, their limit; an Array its layout and count, then by a step its
  transform, on a line its spacing (shares of the object's size, an offset or an endpoint) and how
  much more each copy turns and scales, round a circle its radius, its spread (the full circle, an
  arc and its sweep, or an angle apart) and whether the copies face out; an Along Path its content
  (an object's row: another shape or a group, which it copies as an instance shows it), how its groups
  spread (a count, a spacing, a gap, a density, or one on each point), whether each copy turns
  with the path, its rotation and scale, its side and, off the path, its offset, its groups'
  copies and their spacing, the phase and the trims, then the copies' blend mode and opacity.
  Folds are kept by modifier while the object stays shown; a new modifier opens.
- **The Document tab** shows how the document is set up, without the header, its labels in one
  column across its panels: *Units*, its unit system (metric in millimetres, imperial in
  inches, typographic in points, pixels at 96 an inch); *Color*, its color mode (RGB for
  screens, CMYK for print) and, for print, its print technique (process inks, process and spot
  inks, spot inks). Each choice is one undo step, saved in the file's `META` section
  ([`koebi-file.md`](koebi-file.md)). The document holds millimetres whatever its unit system:
  the unit system chooses what every field of a length shows and reads a bare number in (the
  Properties editor's, a Viewport's stroke chip, snapping increments and page size, the values
  typed during a transform and the redo panel), and what a Viewport's rulers count in while
  they follow the document, its sidebar with them
  ([`lengths.rs`](../../apps/koebi/src/editors/lengths.rs)). A value typed with another unit
  (`10mm` in a document in inches) is converted, to the nanometre; a field not edited keeps
  its length exactly.
- **Objects a node reads** (a Boolean's operand, an Along Path's content, an instance's
  source, the object a path object takes its path from) show in a row
  ([`picker.rs`](../../apps/koebi/src/editors/properties/picker.rs)) holding the object field
  ([`object_field.rs`](../../apps/koebi/src/editors/object_field.rs)), which the Node Graph's
  nodes show too: the object by its kind's icon and its name in a dropdown (*None* without one)
  whose menu lists, by name whatever their case, the objects that may take its place: those
  whose link or reference there would close no loop, socket by socket, so that a child placed by
  the modified object may still be its operand
  ([`ops::operands`, `ops::contents`, `ops::sources`](../../crates/koebi-doc/src/ops/pickable.rs),
  [`ops::referable`](../../crates/koebi-doc/src/ops/references.rs); an instance's source must
  also let it copy what it copies of its placement). The menu searches as the person types
  ([`Ui::search_menu`](../../crates/koebi-ui/src/widgets/menu/search.rs): Up and Down move,
  Enter chooses, Escape closes); the eyedropper picks it; the select button selects it alone,
  active; a cross clears it where nothing may stand for it. Each choice is one undo step, and so
  is the selection. What a link drives shows dimmed.
- **The eyedropper** ([`picking.rs`](../../apps/koebi/src/editors/picking.rs), ADR 0032)
  starts a session the window's content keeps, so every window picks for it: over each
  viewport's canvas and each Outliner's rows the cursor is a crosshair, a click on a canvas
  asks it what it shows there, and a click on a row picks the object it shows or belongs to
  (the list's picking, its row lighting with the rows' hover fill only when its object may
  stand). An object that may stand ends the session and the row sets it, in the window it lies
  in; another, or nothing, leaves it going. Meanwhile the Outliners scroll, fold and search,
  their bars working; the viewports pan and zoom, their tools resting and their palettes and
  redo panels hidden; menus that float work as ever, and nothing is selected. The operation's
  keys (Escape, Delete, a secondary press; Enter) come first wherever the pointer is
  (`Ui::session`); then, over a canvas or an Outliner, the shortcuts of what lies under the
  pointer, and elsewhere the window's. They, a press anywhere but on a viewport's canvas or an
  Outliner (a viewport's bar, the settings and the row's eyedropper included), a question of a
  window's, the row no longer drawn, its window closing, or another document shown, give up. A pick reaches the row in its window's next frame, or goes. The
  window where a session starts or ends draws again at once, every other as it sees it.

Fields edit as the sidebar's do ([`fields.rs`](../../apps/koebi/src/editors/fields.rs)): a typed
value is one undo step, a drag a gesture of the editor kept as one step, which every viewport
shows as it goes. While another editor's gesture runs, the controls wait for it as they are
(`Ui::wait_while`): dimmed, they would flicker at each gesture. Panels still fold and rails still
choose a row. What a link drives is dimmed, showing the link's value. An editor removed, or showing another kind, ends its
gesture.

## Fill and Stroke

The Fill and Stroke editors ([`editors/fill_stroke/`](../../apps/koebi/src/editors/fill_stroke/))
edit the fills, or the strokes, of every selected path object together, with the Properties
editor's rail and paint panels ([`editors/paint/`](../../apps/koebi/src/editors/paint/)). Each
keeps its panels' folds, its scroll position, its rail's chosen row and its menus; the
workspace saves its kind.

- **The lead** is the active object when it is a path object, else the first path object
  selected. The rail lists its fills, or its strokes, top first; the panel of the one chosen
  shows below it. A line above the rail says how many path objects are edited, when they are
  several. A selection without a path object says so.
- **Across the selection**, each other path object's paint at the chosen one's place (its
  family and its rank in it, top first), of the chosen one's kind, is edited with it
  ([`ops::paints_at`](../../crates/koebi-doc/src/ops/places.rs)); an object holding another
  kind there, or nothing, is left alone. Each field shows the lead's value, mixed where the
  paints differ (a vector's part on its own); a change goes to each paint
  ([`inputs/target.rs`](../../apps/koebi/src/editors/inputs/target.rs)), a vector's part
  keeping each one's other part. A color they all follow a swatch for edits the swatch, and the
  palette marks it; picking a swatch makes every color follow it; a color following another
  swatch is freed from it when the field sets it. An input another link drives keeps its link;
  the row below the field unlinks every paint's at once. The lead's choices decide which
  fields show, and a length is not edited while the paints differ in the choice its unit
  follows (a stroke's *Units*): one number would mean two lengths.
- **The rail's buttons** add a paint on top of every selected path object's and remove the
  paints at the chosen one's place; its eyes mute and paint them again, a drag moves them to
  another rank of their family, every object at once. Each change is one undo step.
- **With nothing selected**, *New Objects* edits what new objects are painted with, the
  session's style the viewport header's chips set too: the fill's color, or the stroke's color
  and width, then *No fill* or *No stroke*. Painting nothing keeps the color and width shown;
  a color picked, or a width set, paints again. It is no undo step: the style belongs to the
  session, not the document.

## Strokes & Fills

The Strokes & Fills editor ([`editors/strokes_fills/`](../../apps/koebi/src/editors/strokes_fills/))
shows a path object's paints as the one stack they paint in, with the rail and the paint panel
the Properties editor and the Fill and Stroke editors show. It keeps its panels' folds, its
scroll position, its stack's chosen row and its menus; the workspace saves its kind.

- **The lead** is the Fill and Stroke editors': the active object when it is a path object,
  else the first path object selected. Its paints alone are edited: an order means nothing
  across objects. Without a path object, selected or not, a line says so.
- **The stack** (*Paint Order*) lists every paint top first. A drag moves one among all of them,
  a stroke under a fill as well
  ([`ops::order_paints`](../../crates/koebi-doc/src/ops.rs)); the eye at a row's end mutes it.
  Beside it, *+* opens a menu of the paints it adds on top (*Fill*, *Instanced Fill*,
  *Stroke*), the one added chosen, and *−* removes the one chosen. The Properties editor's
  Paint Order rail has no buttons: its Fills and Strokes rails add and remove.
- **The chosen paint's panel** shows below the stack, as in the Properties editor. Each change
  is one undo step.

## Node Graph

The Node Graph ([`editors/node_graph/`](../../apps/koebi/src/editors/node_graph/)) shows the
document's graph itself ([ADR 0028](../adr/0028-document-as-a-typed-node-graph.md)) in a
zoomable space ([ADR 0030](../adr/0030-interface-in-zoomable-spaces.md)). It keeps its camera
and its layout, and whether its switch hides every node's unused sockets; the workspace saves
its kind. Showing the graph edits the document only as the user moves its nodes, links them,
cuts their links, deletes, mutes them or hides their unused sockets, or edits their fields.

- **Navigation** is the Viewport's
  ([`editors/navigation.rs`](../../apps/koebi/src/editors/navigation.rs)) through actions of
  its own context: the middle button drags the canvas with the pointer wrapped in it
  ([Panning](actions-and-shortcuts.md#panning)), the wheel
  and a pinch zoom around the pointer, Ctrl and Shift with the wheel pan, two fingers drag and
  spread it. Home frames every node in an eased motion; an editor frames them all when it first
  shows a document.
- **A node** is a header with its name (the kind's, translated, unless the node has one of its
  own), tinted by its family (`component.node-box.family.color.*` through
  `component.node-box.header.tint`), then a row per declared output and per input
  ([`rows.rs`](../../apps/koebi/src/editors/node_graph/rows.rs)), `component.node-box.row.gap`
  apart as a panel's rows, `component.node-box.padding.vertical.default` above the first and
  below the last. Sockets are dots in their type's color (`component.node-port.type.color.*`):
  outputs on the right edge, inputs on the left, and on the right too the output passing an
  input through. A socket that takes several links (a Merge's layers, an object's paints) grows
  to show their ends one below the other, in their order.
- **Fields** ([`fields.rs`](../../apps/koebi/src/editors/node_graph/fields.rs)): an input no link
  enters shows its value as the Properties editor does, and edits it alike: a number in a number
  field, its label inside, read as its quantity (a length in the document's unit, an angle in
  degrees, a share on a bar); a whole number; a switch in a checkbox; a color, a choice and a text
  in a color field, a dropdown and a text field right of their label
  (`component.node-box.label.gap`, at least `component.node-box.field.size.width.min` wide), lined
  up in one column past the node's widest of those labels; a vector in two number fields, X and Y,
  on the lines below its label; an object in the object field right of its label (see *Objects a
  node reads* in [Properties](#properties); its dropdown at least
  `component.node-box.object-field.size.width.min` wide, then its eyedropper, select button and
  cross), one step named as the input. Inside a node group an object input shows no field: it
  refers to nothing, the group taking an object through its interface (ADR 0042). Geometry,
  paints, layers, coverage and transforms have no field: their sockets take links. A node is as
  wide as its widest label or field, and its width does not follow its values: a number field
  takes room for the widest value its quantity expects (`NumberField::width_for`), a dropdown
  for its widest choice, an object field for its narrowest dropdown and its buttons. None is
  cut, in any language. A long
  list of choices is grouped under headings that choose nothing: a Math node's operations under
  *Functions*, *Comparison*, *Rounding*, *Trigonometric* and *Conversion*, a Vector Math node's
  under *Functions*, *Rounding*, *Measures* and *Directions*, names translated in a `choice heading`
  context of their own ([`choices.rs`](../../apps/koebi/src/editors/choices.rs)). They edit as the
  Properties editor's do (`editors::fields::Edits`), as a gesture owner of their own, apart from the
  editor's moves: a drag of a number field is one gesture kept as one undo step, which Escape or a
  right click puts back; a color picker's changes are one too, kept as it closes (Escape included),
  given up by bringing back the color it opened with; a typed value, a step, a notch of the wheel
  with Ctrl (which then leaves the view alone), a switch or a choice is one step of its own, named
  as the input, and so is a text once its edit ends (Escape gives it up; a press on another text
  field keeps it first). Drawing the nodes only reads the document: what the fields answered is
  applied once they are drawn. While another gesture runs, the fields wait for it as they are;
  a move of the nodes holds the pointer, its last click included, so nothing reaches them
  meanwhile. One menu or picker is open at a time, kept by
  the field that opened it; a press outside closes it and reaches nothing else, and it closes when
  its field is no longer drawn or another document shows. The numbers take no bounds yet, where the
  Properties editor's fields keep some (an array's count of at least 1, widths not below 0): the
  inputs' declarations are to carry them, for both editors (#405).
- **Types** ([`data_type.rs`](../../apps/koebi/src/editors/node_graph/data_type.rs), ADR 0039):
  a node whose kind belongs to a family of kinds (a Switch, a Compare) shows its data type in a
  dropdown on a row of its own below its outputs, as wide as its family's widest type. Choosing
  a type gives the node its family's kind of that type in one step, *Type*
  (`ops::set_data_type`): it stays the node it was, selected or not, its values and links kept
  on the sockets of the same names. The choice is applied once the nodes are drawn, as the
  fields' answers are. Type names are translated in a `data type` context.
- **Unused sockets**, an output nothing reads (a pass-through output included) and an input no
  link enters that has no field, show like the others unless the node hides them
  ([ADR 0040](../adr/0040-every-socket-shown-by-default.md), which keeps the setting of
  [ADR 0035](../adr/0035-unused-sockets-per-node.md) for each node). Ctrl+H hides those of the
  selected nodes as one undo step (*Hide Unused Sockets*, `ops::hide_unused`), or shows them
  (*Show Unused Sockets*) once every one hides them; the document and its file keep it, for
  every Node Graph editor. The bar's switch (its icon `view/unused-sockets`) and the action
  *Toggle All Unused Sockets*, without a default shortcut, hide every node's in that editor,
  without editing the document; a node hiding its own keeps them hidden while the switch is
  off, and Ctrl+H changes nothing to see while it is on.
- **Previews** ([ADR 0037](../adr/0037-inspecting-values-in-the-node-graph.md)) lie between a
  node's outputs and its inputs. A Preview node shows what enters it: a picture (a layer, a
  geometry, a paint, a coverage) in a square of `component.node-box.preview.size` over a
  checkerboard, a color as a swatch, any other value as its fields would read it on the sunken
  background (a vector on two lines, a transform's location, rotation and scale on three), a dash
  when nothing does. Shift+H (*Toggle Node Previews*, also in the Node menu) shows the live
  previews of the selected nodes as one undo step (*Show Previews*, `ops::show_previews`), what
  each one's first output of a picture gives, or hides them once every one that can show one
  does; the document and its file keep it. Inside a node group both read the socket in the scope
  of the uses entered. The nodes in sight ask the window's previews for them while they are
  drawn, and they show from the frame after: a picture at the next power of two of its size on
  screen, the last one showing until it is drawn; values and pictures at any zoom.
- **The same nodes at any scale** (ADR 0041): a node is drawn whole however far the view zooms
  out, its labels, fields, values and previews only smaller. Where labels are too small to read
  (`Ui::readable`), its fields are inert (`Ui::inert`): drawn as they are, they take no press,
  which selects or moves the node; a field held or editing keeps working until it ends. The
  scene leaves out text smaller than a quarter of a physical pixel (`LEAST_TEXT_SIZE`).
- **Pictures of the nodes**
  ([`node/pictures.rs`](../../apps/koebi/src/editors/node_graph/node/pictures.rs), ADR 0041):
  where its fields are inert and none of the graph's fields may own the input, a node is
  recorded once at 100 % (`Ui::record`) and given again where it lies, scaled with the view
  (`Scene::push_picture`). It is recorded again when its revision, title, muting, selection or
  layout (`keys::shape`) changes, and every node is when what the nodes are measured on, the
  design or the window's scale factor does; a node that comes or goes
  leaves the others' pictures as they were. What it shows of its sockets has a picture of its
  own, recorded again when what the previews give changes.
- **Links** are curves under the nodes, leaving their output to the right and entering their
  input from the left. An invalid link, kept in the document, is drawn in
  `component.node-cable.color.incompatible`; the pointer resting on it, beside the nodes, shows
  why in a tooltip (types that do not connect, or a cycle) and that the input keeps its own
  value.
- **The layout** places the nodes no one placed: each left of everything it feeds, level with
  the highest of them (by input, then by the link's place on it), in columns by its depth from
  what nothing reads, pushed down below the nodes it would cover, placed nodes first.
  *Arrange* (in the Node menu for the selected nodes, in the Node Graph menu for every node)
  takes their places away again, as one undo step (*Arrange Nodes*, `ops::place_nodes` with
  `None`), so that the layout places them anew; the others keep theirs. Every frame compares the document's revision and the context (language, fonts, metrics, the fields'
  styles) and whether the switch hides the unused sockets; on a change, the nodes are measured
  again only when the document, its structure, the nodes' names or the unused sockets they
  hide, its unit or the context changed, and laid out again, with the links' curves, when their
  places did. A pass measures each row with a field once per kind and input (`rows::Widths`):
  the nodes of a kind share its labels and fields, and measuring a field formats a sample value.
- **Drawing** skips what lies outside the editor: the links always (they hold no component),
  and the nodes whatever else holds the input (a menu, an operation, another editor's) unless
  a field of theirs may own it: its menu or picker open, its gesture held, a widget pressed or
  text being edited (`Ui::is_widget_holding_input`); a drag of the editor's own (a move, a box,
  a link, a cut) skips them in any case, since no field can own the input then. A graph of 200
  nodes ([`tests/large.rs`](../../apps/koebi/src/editors/node_graph/tests/large.rs)), among
  them five uses of node groups, ten objects showing their live previews and five Preview
  nodes, lays out with no node over another, draws only what is in sight whatever holds the
  input, and its steady frames allocate nothing far out, up close with the previews' pictures
  shown, given what the document gives each frame as the window does, and during a move.
  `cargo xtask bench` measures it still, laid out anew, up close (then with the previews given)
  and moving.
- **Selecting** ([`select.rs`](../../apps/koebi/src/editors/node_graph/select.rs)) follows the
  Viewport's Select tool: a click selects the node under the pointer alone, or makes a selected
  node active and keeps the others; Shift toggles; a click on nothing deselects every node. A
  drag from the canvas draws a box (`component.node-graph.box.fill` and `.box.border`, the
  Viewport's) that selects the nodes it crosses, Shift adding them. The selection is the
  session's, apart from the objects' (`Selection::nodes`), so every Node Graph shows it, and
  each click or box is a step of the history; a node's fields keep their own clicks and drags.
  Selected nodes are drawn over the others, the active one last, and the pointer finds them in
  that order; their border is `component.node-box.border.color.selected`, the active one's
  `.border.color.active`, both `component.node-box.border.width.selected` wide.
- **Objects follow** ([ADR 0032](../adr/0032-editing-across-editors.md)) in Object mode: a
  click on an object's node (a path, a group, an instance) clicks its object as the Viewport
  does, Shift selecting or deselecting it as its node; a box selects the objects among the
  nodes it crosses. The Viewport and the Outliner show them. In Edit and Line Mark modes, the
  objects edited, their points and their marks stay as they are.
- **Moving** ([`moving.rs`](../../apps/koebi/src/editors/node_graph/moving.rs)): a drag from a
  node moves the selected nodes with it, the node selected alone first
  when it is not, what the press grabbed staying under the pointer; G moves them with the
  pointer until a click or Enter. The pointer wraps in the canvas and goes a tenth as far under
  Shift (`editors::pointer::Follow`, the Viewport's modal transforms'); Escape or the right
  button puts everything back. A move places the nodes it moves (`ops::place_nodes`) as one
  undo step, *Move Nodes*, which holds the selection its drag made. Closing the editor, or
  showing another kind in it, puts a move in progress back, as another document does.
- **Linking** ([`linking.rs`](../../apps/koebi/src/editors/node_graph/linking.rs)): a drag from
  an output draws a link to the pointer; dropped on an input, it links them (*Add Link*), the
  link a single input had replaced, a socket taking several links taking it between the ends
  around the pointer. A drag from an input no link enters draws one from it, dropped on an
  output. A drag from a linked input's end takes that link: dropped on an input, the same link
  moves there (*Move Link*, `ops::move_link`), its id and its Merge entry kept; dropped where
  no socket takes it (on nothing, a header, the node it leaves), it goes (*Remove Link*), the
  input keeping its own value, unlike the property editors' unlinking (`ops::unlink_input`),
  which keeps the value the link gave it. The loose end snaps to the socket a drop
  would link: the socket of the row under the pointer, across the node and a reach beyond its
  edges, but those of the node the link leaves; a node whose box lies under the pointer hides
  those below it. Types and cycles refuse nothing (ADR 0028): a
  link whose types do not connect, or that closes a cycle, shows in the error color once made.
  Escape or the right button ends the drag with nothing changed; each drop is one undo step
  (`ops::link_into`, `ops::move_link`, `ops::remove_links`), and none while another editor's
  gesture runs. A press finds a socket
  ([`node/sockets.rs`](../../apps/koebi/src/editors/node_graph/node/sockets.rs)) within half its
  size around it plus half its size on screen, inside its node no farther than the padding, short
  of the labels and fields; sockets come before their node and before an invalid link's
  tooltip. A click there still selects the node. Far out, where headers are too small to read,
  sockets take no press. The link being moved is drawn following the pointer, over the nodes,
  not where it lies.
- **Cutting** ([`cutting.rs`](../../apps/koebi/src/editors/node_graph/cutting.rs)): Ctrl with
  the right button dragged draws a line where the pointer goes, kept within the editor, thin
  and dashed (`component.node-graph.cut.color`, `.cut.width` and `.cut.dash`, on screen whatever
  the zoom; each dash shortened by the line's round ends, so that dashes and gaps look as long
  as each other); releasing the button removes the links the line meets, each taken as it is
  drawn, as one undo step (*Cut Links*, `ops::remove_links`). A line crossing no link changes
  nothing; Escape or Delete ends it with nothing cut, and a gesture running at the drag's start
  or at the release keeps the links.
- **Deleting** ([`operations/node_graph.rs`](../../apps/koebi/src/operations/node_graph.rs)):
  two deletes, each one undo step (`ops::remove_nodes` and its `Reach`).
  - *Delete* (X, Delete) removes the selected nodes alone, objects included. Their links go
    with them; the nodes that fed them stay where they are, unlinked from them, to be used
    again. An object's children stay where they are, their parent cleared, and its
    collections forget it; its place among another object's masks goes with it, and a clip
    stack it leaves empty goes.
  - *Delete with Inputs* (Ctrl+X, and the *Node* menu) removes the selected nodes with what
    only they use: the nodes up their inputs whose outputs feed nothing else. An object goes
    as the Viewport deletes it. Objects on a page stay, whatever they feed.

  Either way, the document's output, its pages and their stacks stay, which the document
  needs, and inside a group its Group Input and Group Output: the Info editor warns when
  nothing else was selected, and says so beside what went otherwise. The Viewport's and the
  Outliner's Delete still remove an object with what only it uses. What went leaves the
  selection in the same step, with Edit mode's points of the objects gone and Line Mark mode's
  marks of their strokes. A field being typed into keeps its keys, and nothing runs while
  another editor's gesture does.
- **Muting** ([ADR 0034](../adr/0034-muted-nodes.md)): M mutes the selected nodes that can be
  muted as one undo step (*Mute*, `ops::mute_nodes`), or unmutes them (*Unmute*) once every one
  is. What cannot be muted (the document's output, pages, objects, Merges, Color, Float and
  Vector values, Previews) is passed over, and the Info editor says so; selected alone, it is
  refused with the reason. A muted node shows its header untinted and its title and labels
  dimmed, but those that number fields and switches draw themselves
  (`component.node-box.header.background.color.muted`, `.text.color.muted`), and what it passes
  through drawn across it under its rows, from the input each output gives to that output,
  where both sockets show (`component.node-cable.color.muted`).
- **Selecting every node:** A selects every node, Alt+A none, Ctrl+I those not selected, each
  one undo step (operations of [`operations/node_graph.rs`](../../apps/koebi/src/operations/node_graph.rs)).
  In Object mode the object of each node that changes follows it, added or removed as a
  Shift+box does, the active object staying; only objects shown, unlocked and on a page are
  selected (`ops::selectable`, a box filtering them alike). In Edit and Line Mark modes the
  objects stay. The active node stays while it is selected.
- **The context menu** ([`context.rs`](../../apps/koebi/src/editors/node_graph/context.rs)):
  the right button opens, where the pointer is, the *Node* menu while nodes are selected
  (*Select All*, *Deselect All*, *Invert Selection*, *Toggle Mute*, *Toggle Hidden Sockets*,
  *Toggle Node Previews*, *Make Group*, *Ungroup*, *Delete*, *Delete with Inputs*, *Arrange*,
  *Frame All*), the *Node
  Graph* menu while none is (*Add* ▸, the Add menu's sections, *Select All*, *Arrange*, *Frame
  All*, and the bar's switch, *Hide All Unused Sockets*, checked while on), and on a link beside
  the nodes the *Link* menu (*Remove Link*, one undo step). What cannot run is dimmed; the operations run
  as their keys would, with what the Info editor says. A link under a node opens the menu of the
  nodes; the right button ending a move, a box or a link drag opens none, and Ctrl with the
  right button cuts links instead.
- **Adding nodes** ([`adding.rs`](../../apps/koebi/src/editors/node_graph/adding.rs), #421):
  Shift+A opens the Add menu where the pointer is.
  - **Sections:** every kind the application knows, each section a submenu: *Objects*,
    *Geometry*, *Modifiers* (those of `ops::MODIFIERS` that change a geometry), *Instancing*,
    *Paints*, *Composition*, *Values*, *Math*, *Conversions*, *Logic*, *Inspection*. The document's
    output and pages are left out: a document has one output, and pages come from the page tools. A
    family of kinds is listed once, by its first kind (a Mix, a Compare or a Switch of numbers, a
    Random Value of numbers among the values), whose Type row gives the others. Names are
    translated, section titles in the `node` context of the node names.
  - **Groups** ([`adding/groups.rs`](../../apps/koebi/src/editors/node_graph/adding/groups.rs)):
    while the document has node groups, a last section lists those of its top graph by name,
    letters compared without their case, each adding a use named after its group. Inside a
    group, those whose use would hold the graph shown, directly or through the groups they use,
    are dimmed, as the document refuses them. Which can be used where, and their order, are
    found again only when the document, its revision, the language or the graph shown changes,
    and the rows live in storage kept from frame to frame (`koebi_ui::MenuItems`): a frame showing the menu allocates nothing.
  - **Searching:** what is typed goes at once into the search field heading the menu, which
    then lists the kinds and the groups whose name holds it, each under its section's title. Up and Down move
    the highlight, Enter opens the section highlighted or adds the kind highlighted, and Escape
    closes the section opened, or the menu (the arrows left and right move the field's caret).
    The kinds are listed once, from the application's kinds alone.
  - **Adding:** the node lands with the pointer on the middle of its header, as wide as the
    narrowest node, then follows it as G moves nodes until a click or Enter puts it down. A
    kind chosen in a menu past the editor's edges lands at the nearest point inside them.
    Escape or the right button removes it again. The node is selected alone and active, its
    object too in Object mode, in one undo step, *Add Node*. Another editor's gesture dims every
    kind, and inside a node group the kinds its graph cannot hold are dimmed: objects and
    swatch references.
- **Node groups** ([ADR 0036](../adr/0036-node-groups.md), #421): Ctrl+G turns the selected
  nodes that can go into a group into one, used in their place (*Make Group*,
  `ops::group_nodes`); Ctrl+Alt+G puts the nodes of the selected uses back (*Ungroup*,
  `ops::ungroup_nodes`). Each is one undo step, refused with the reason when the document
  would draw otherwise.
  - **Entering:** each editor shows the graph at an address of its own
    ([`levels.rs`](../../apps/koebi/src/editors/node_graph/levels.rs)). Tab over the editor
    enters the group the active node uses, nothing selected inside, and on another node leaves
    the group shown; Ctrl+Tab leaves it. Leaving selects the use it left, alone and active.
  - **The breadcrumb:** inside a group, the bar starts with *Document* and the name of each use
    entered, chevrons between them, the current one selected; choosing one goes back to it.
  - **A camera per level:** each level keeps the view it had, and a group entered for the first
    time frames all its nodes.
  - **The document leads:** when an edit, an undo or another editor removes a group or the use
    entered, the editor goes back to the deepest level still there.
  - **Which graph the operations take:** the editor under the pointer names its graph to the
    session (`EditContext::node_graph`), and so does its context menu while it is open; the
    operations act there: selecting, deleting, muting, hiding unused sockets, grouping and
    ungrouping. Nodes selected in another graph count as none, and an editor showing another
    graph than the selection's shows none selected. Another document names its top graph.
  - **Names:** the names a group gives, *Group* for one *Make Group* made, *Group input* and
    *Group output* for its ends, and its sockets' (those of the sockets they were made from),
    stay in English in the document and show translated while they are kept, as the kinds'
    names do.

## Workspace presets

A preset is a named layout of editors (ADR 0033) that a new document can start in, from
File › *New from Preset* (each preset's tooltip says what it is for) or the
[splash screen](koebi-file.md#in-the-application):

| Preset | Layout |
|---|---|
| General | the Viewport over the Timeline, beside the Outliner over the Properties |
| Layout | a large Viewport beside a narrow column, the Outliner over the Properties |
| Data | a large Outliner beside a column: a small Viewport, the Properties, the Info |

Starting from a preset replaces the main window's workspace with the preset's, its editors
new, and the document with a new one; the question about unsaved changes comes first, as for
*New*. The workspace is then saved like any other. Each preset is a few splits of the window
in grid fractions, a `WorkspaceLayout`
([`apps/koebi/src/editors/presets.rs`](../../apps/koebi/src/editors/presets.rs)). Modules give
one too, which a new document of the module starts in (File › *New in Module*, the splash
screen): IOF's Viewport beside the Outliner, the Strokes & Fills and the Properties;
Typographie's Viewport over the Node Graph, beside the Outliner over the Properties.
A first launch, without a saved workspace, still opens the workspace that shows an editor of
every kind (the Gallery, the Outliner, the Properties, the Info and the Timeline), not General.

## Saved workspace and shortcuts

The areas, the editors of each area, each editor's kind and what its Outliner keeps besides
the defaults (mode, filter, sync, search:
`outliner <id> <mode> <kinds> <state> <invert> <sync> <search>`, lines saved before modes
reading in Collections mode; the folds of each list:
`folds <id> <list> <document> <+key|-key>...`), what its Properties editor keeps besides the
defaults (its tab and its panels' folds: `properties <id> <tab> <+panel|-panel>...`) are saved
in `workspace.txt`, and
the shortcuts that differ from their defaults in `shortcuts.txt`, next to `design.kds` in the
data directory ([Gallery](../design-system/gallery.md#saved-state)). The workspace is saved a
second after the last change (one write per pause while a gutter drags), the shortcuts as soon
as the shortcut editor changes them; both files are saved when the application goes to the
background or quits, only when they changed. A shortcut turned off keeps a `!` before it
(`app.quit = Ctrl+Q, !Ctrl+W`), a key held as a modifier comes after the modifiers
(`Ctrl+Space+G`), and a double click with a time of its own carries it
(`LeftMouse double 300ms`). Each
write goes to a temporary file, flushed, then renamed over the file, whose previous version
stays as `.bak`; a damaged or missing file falls back to its backup.

Both files are text keyed by stable names: kinds (`gallery`, `viewport`, `outliner`,
`properties`, `info`, `timeline`) and action identifiers (`viewport.view-all = F`). Lines a version of Koebi does
not know are skipped with a warning, so files survive code changes; a layout that does not
tile the window is refused and the default workspace opens. Editors' views (scrolling, zoom)
are not saved yet, the Outliners' folds and the Properties editors' tabs and folds aside; a sync with an editor gone or no longer a
viewport ends.

## Shortcut rules

The keymap (`koebi-input`) and the shortcut editor apply these rules, the same for the
defaults and for what users make; nothing else decides whether two shortcuts get along.

- **One zone, one input**: two actions of one context never share a shortcut that is on (same
  key or button, same event, modifiers some keys satisfy at once). The keymap refuses it; the
  editor keeps the newcomer off, in red, until one of them changes.
- **Unless they never apply at once**: an action may declare the condition it applies under
  (`ActionDef::when`, a `Condition` on a subject): conditions on one subject exclude each
  other. Two actions whose conditions exclude each other may share a shortcut in one context:
  it triggers both, and each acts only when its condition holds (Fold all when a group is
  unfolded, Unfold all when every group is folded: one key folds, then unfolds). The editor
  says so, as information, not as a conflict. Similar shortcuts of such actions stay
  conflicts: the first may change what the second reads.
- **Zones inside zones** (soft, orange): a shortcut of a zone lying inside another's wins
  there; the editor tells both actions.
- **Similar shortcuts** (soft, orange): the same key or button on another event (press and
  release, click and double click, press and drag) in one zone or zones inside each other: one
  movement triggers both, or one instead of the other.
- **Zones apart never conflict**: two editors, a menu and a text field being edited.
- **Defaults**: they follow the same rules, checked when the keymap is built (a default
  taking another's input is a programming error, as a default repeating for an action that
  does not repeat). Soft conflicts between two defaults are not shown: the application
  designed them together.
- **Repeats**: only actions that repeat (`ActionDef::repeats`: moving through a list,
  zooming) take shortcuts repeating while their key is held; the keymap drops the repeat of
  the others' (folding, quitting), and the editor offers it to those actions only, on a key
  press.
- **Events by device**: a key is pressed or released; a mouse button is also clicked, double
  clicked or dragged; the wheel, a pinch and a pointer move only happen.
- **Double clicks**: a second press of a button near the first (within the drag threshold),
  within the double-click time: the application's (`semantic.input.double-click.time`) or
  the shortcut's own. A third press starts again.
- **Shortcuts being added** have no key yet: they trigger nothing and conflict with nothing
  until they get one.

## Messages

`messages::install` puts a log sink in front of the platform's (stderr, logcat): it keeps
records from `info` up, from any thread, and the interface collects them once per frame. The
Info editor shows the 500 latest.
