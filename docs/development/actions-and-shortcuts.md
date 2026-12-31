# Actions and shortcuts

Rules every feature follows, so that Koebi behaves the same everywhere. The engine is
`koebi-input` ([ADR 0012](../adr/0012-actions-and-shortcuts.md)).

## Declaring an action

Declare each action once, as a `static ActionDef` in an `actions` module of its feature, and
list it in the feature's `ActionGroup`:

```rust
use koebi_core::input::Key;
use koebi_input::{ActionDef, ActionGroup, Context, Shortcut};

/// The canvas of the viewport.
pub const CANVAS: Context = Context::new("viewport.canvas");

/// Frames the whole document.
pub static VIEW_ALL: ActionDef = ActionDef {
    id: "viewport.view-all",
    label: "Frame all",
    description: "Zooms and pans so that the whole document is visible.",
    context: CANVAS,
    defaults: &[Shortcut::key(Key::Home)],
};

pub static GROUP: ActionGroup = ActionGroup { name: "Viewport", actions: &[&VIEW_ALL] };
```

- **Identifiers** are `feature.action` in lowercase kebab case. Saved keymaps refer to them:
  never rename one; deprecate it and add another.
- **Contexts** are `feature.zone`. Pick the narrowest zone where the action makes sense: the
  canvas rather than the whole viewport editor, the gutter rather than the area.
- **Standard shortcuts** (undo, copy, save) use `Shortcut::primary()`: Command on Apple
  platforms, Ctrl elsewhere. Do not take shortcuts the system reserves (Alt+F4, Command+Q,
  Command+Tab).
- A shortcut is unique within its context; an inner context may reuse an outer context's
  shortcut on purpose (the canvas's Ctrl+Z undoes view changes, the application's undoes
  edits). `Keymap::new` refuses conflicting defaults, and a test builds the keymap.

## When actions run

| Trigger | Use it for | Examples |
|---|---|---|
| Press | Every action, unless the press may start a drag; starting an operation from a key, context menus | push a button, choose a menu item, open the area menu on right press, start grabbing with G |
| Click (release without drag) | Items whose button also drags | select a list row when the same button drags rows, type in a number field |
| Release | The end of something held | stop a temporary tool |
| Drag | Operations driven by the pointer | resize a gutter, move an editor, box select |
| Double click | Opening, renaming, framing | open an item, rename a tab |
| Repeat (press held) | Stepping only | arrows in lists, +/- on values |

Components act on press, so that the interface answers at once
([ADR 0044](../adr/0044-act-on-press.md)); [the components' page](../design-system/components.md)
lists those that wait for the release, and why.

## Modal operations

Operations that last (drags, previews) follow the same conventions:

- **Escape, right click and Delete cancel** and restore *exactly* the previous state (Delete
  only when the operation does not delete). **Enter, and the release or click that ends the
  drag, confirm.**
- **What ends an operation ignores the modifiers held** (`ModifierRule::ANY` on its shortcuts):
  the user may hold Shift for precision, or the Ctrl that started it, and still ends it. A tool
  with a context of its own (the pen's, a paste's) declares its confirm and cancel the same way,
  its right button leaving Shift to the 2D cursor (`tools::CANCEL_BUTTON`); a test walks the
  registry for them. The status bar shows such a shortcut by its key alone.
- **Shift gives precision**: slower movement (one tenth), finer steps, one more decimal.
  **Ctrl gives coarse steps or snapping**: bigger increments, one decimal less, snapping to
  the grid or to round values. Both apply as soon as they are pressed, also during the
  operation.
- The operation takes over the input (`Keymap::cancel_presses`), so the release that ends a
  drag is not a click for what is under the pointer.
- **A session** lasts across clicks (the object eyedropper's): its keys come first wherever
  the pointer is (`Ui::session`, `Ui::lead`), but the pointer stays free, so the user scrolls,
  pans and zooms meanwhile, and shortcuts the session does not take still reach what lies
  under the pointer. Confirming or cancelling it ends it; what keeps it calls `Ui::session`
  every frame it lasts.
- Previews show the result before it happens; nothing changes until the confirmation.

## Operations

Every change of the document goes through an operation ([ADR 0032](../adr/0032-editing-across-editors.md),
`apps/koebi/src/operations/`):

- **An operation** has the action that runs it, a poll that says whether it can run now (menus
  grey it out otherwise) and what it does to the `koebi_doc::Session`. List it in its module's
  `OPERATIONS`: the history's in `operations`, Object mode's in `object`, Edit mode's in `edit`
  and `edit::select` (`operations::all` reads them all): each window runs the operations whose
  actions the keymap triggered, and menus ask for one by its action's id
  (`AppCommand::Operation`): the canvas's context menu returns its choice
  (`viewport::Chosen::Operation`), which the window carries out after its frame as a key's. What
  it reports shows in the Info editor, from a key or a menu alike: what it did, or as a warning
  why it changed nothing (`Outcome::Refused`). A poll runs every frame a menu shows it:
  it allocates nothing, and leaves what costs to the run.
- **Menus of operations** (`operations::Menu`) are submenus of the canvas's context menu;
  `operations::MENUS` lists those a key opens where the pointer is, each in its mode.
- **One-shot operations** change the document in one undo step, `Session::run`, committed or
  reverted as a whole.
- **Modal operations** open a gesture's transaction for the editor that starts them
  (`Session::begin` with its `Owner`). Their edits show in every editor at once; only the
  owner edits until it commits (one undo step) or cancels (reverted exactly). Any other
  editor's change, selection or undo is refused (`Busy`) meanwhile. `koebi_doc::ops` functions
  called within the gesture take savepoints and join its transaction.
- **Undo and Redo** (Ctrl+Z, Ctrl+Shift+Z, in the Edit menu) go through the history, which
  keeps selection and mode changes as steps too, without marking the document as changed.

## Tools

A Viewport's canvas answers the pointer through the tool in use (`apps/koebi/src/tools`):

- **A tool** implements `Tool`: its id, name, icon, the action that chooses it, the modes it
  belongs to, its shortcut context and what it does with the canvas's input each frame. List
  it in `TOOLS`; the palette shows the tools of the session's mode, and the tool in use is the
  session's last one for the mode, the mode's first otherwise.
- **Its context** is a zone over the canvas inside its mode's: its keys (the Select tool's
  click and Shift+click) apply only while it is the tool. Its action lies in the mode's
  context, or in the Viewport's for a tool of several modes (W for Select, in Object and Edit
  modes).
- **The palette** stacks the tools in groups (`Tool::group`), a gap
  (`component.tool-palette.group.gap`) between them.
- **A multi-tool** lists its variants (`Tool::variants`); the session remembers the one chosen
  (`koebi_doc::session::Tools::variant`). Its button shows the variant's icon and a mark in
  its corner; a right click on it lists the variants.
- **Its pointer** over the canvas (`Tool::cursor`) lies under the palette and the pages' names
  (`Ui::cursor_over`): the drawing tools show a crosshair with what they draw
  (`CursorShape::Draw`).
- **Picking** asks the canvas what it drew at a pixel (`CanvasViews::pick`): the target answers
  before the next frame is drawn, and the tool reads the answer then (`CanvasViews::picked`).
- **The Select tool** (W): a click selects (Shift toggles); a drag from an object moves the
  selection (`transform.rs`, a gesture of the viewport whose cursor wraps, Escape or the right
  button putting everything back); a drag from nothing draws a box that selects what it crosses
  (Shift adds). What it draws (the box, the move's pointer) lies over its viewport alone
  (`Tool::draw`).
- **The Shape tool** (B): a drag draws a rectangle, an ellipse or a triangle, its variants,
  across the box from the press to the pointer, in the style new objects take, on the active
  page (`tools/shape.rs`). Shift makes it a square, Alt draws it from its center, Ctrl inverts
  the magnet; a click adds it at 160 × 160 px. The drawing is a gesture: the release or Enter
  keeps it selected, as one step; Escape, Delete or the right button take it away. A
  rectangle and an ellipse stay nodes of their kind (`ops::add_styled_shape`,
  `ops::reshape`); a triangle is a path of three corners. Its Free variant draws an area with
  the pen, as below: a Bézier path closed from its second point on, filled and stroked as new
  objects are (*Draw free shape*), the band running on to the pointer and back to the first
  point.
- **The Curve tool** (C, `tools/curve.rs`): its Bézier, NURBS Path and Poly Line variants
  draw with the pen (`tools/pen.rs`); its Bézier Circle and NURBS Circle variants are drawn
  across a box as the Shape tool draws, stroked and not filled; its Free variant draws by hand
  (below). The pen is a gesture of the viewport, one step whatever it places:
  - a click places a point, snapped (Ctrl inverts the magnet); a drag pulls the point's
    handles out, symmetric by default;
  - a rubber band runs from the last point to the pointer, as the curve would go, in
    `viewport.pen.band`; a NURBS path shows its control polygon;
  - Backspace takes the last point away, the last one taking the curve away;
  - a click on the first point closes the curve and keeps it; a double click, Enter or a
    click with another tool keeps it open; Escape or the right button take it away;
  - the canvas still pans and zooms while drawing; the Add menu and the context menu wait for
    the curve to end (the `pen` context holds its keys over the canvas);
  - the curve keeps the style new objects take, stroked (the default stroke when that style
    has none) and not filled, its origin at its bounds' middle.
- **Tracing along a curve** (`tools/follow.rs`), with the pen of a Bézier path or a free shape,
  from its first point on: while Shift is held, a diamond in `viewport.pen.trace` marks the
  point of the drawing's curves nearest the pointer within `viewport.pen.follow-reach` (a
  stroke's line, a fill's outline; the curve being drawn left out). A click places a point
  there and locks onto that curve: the part traced runs along it to where the pointer
  projects, however far, across the seam of a closed curve the way the pointer went round. A
  click keeps the part traced exactly, the curve's pieces cut at both ends becoming the next
  points and handles (a conic or NURBS span fitted within 0.1 px), and tracing goes on from
  there; releasing Shift lets the curve go. Snapping reads a stroke's line too
  (`Draw::line`), not the edges of its outline.
- **Drawing by hand** (the Curve tool's Free, `tools/freehand.rs`): while the button is down,
  the pointer's path is fitted with a few Bézier cubics within
  `viewport.freehand.tolerance` of it on screen (`koebi_geom::fit`: Schneider's fitting, with
  free handles at the ends and corners and tangent distance steps, corners kept sharp), the
  curve fitted again as the drawing goes. The release keeps it (*Draw free curve*); released
  within `viewport.pen.close-reach` of its start after going farther than twice that away, it
  closes, a ring saying so beforehand. Enter keeps it; Escape, Delete or the right button take
  it away; a click draws nothing; nothing snaps.
- **Tool options** (`Tool::options`) follow the variants in the palette's menu, each checked
  or not and kept by the session (`koebi_doc::session::Tools::option`). The Curve tool's
  *Asymmetric Handles* pulls only the handle going out and turns the one coming in along it,
  a third of the chord long, as Mapper does; the previous point gets a handle going out a
  third of the way, if it had none.
- **A gesture ends with its editor**: an editor closed, or turned into another kind, cancels
  the gesture it owned, so nothing waits for a viewport that is gone.
- **The Add menu** (Shift+A, `editors/viewport/add.rs`) adds, at the 2D cursor once placed
  (the active page's middle otherwise), a rectangle, an ellipse or a triangle in the style new
  objects take, or a curve, stroked and not filled: Bézier, Bézier Circle, NURBS Path, NURBS
  Circle, Poly Line. Each is 160 × 160 px, selected alone, one step. *Free*, last of each
  group, adds nothing: it chooses the Shape tool's or the Curve tool's Free variant, to draw.
  A document's module may leave these items out, or a tool with its *Free* (ADR 0033): Shift+A
  then opens nothing, and the modes and tools it leaves out are not offered either.
- **The canvas's context menu** (the right button, `editors/viewport/context.rs`) follows the
  mode and the selection: in Object mode the *Object* menu when something is selected (*Add ▸*,
  *Select All*, *Deselect All*, *Invert Selection*, *Select Grouped ▸*, *Cut*, *Copy*, *Paste*,
  *Duplicate*, *Group*, *Ungroup*, *Parent ▸*, *Set Origin ▸*, *Convert ▸*, *Join*, *Delete*,
  *Selection to Cursor*, *Cursor to Selected*), the
  *Viewport* menu otherwise (*Add ▸*, *Select All*, *Cursor to World Origin*); both end with
  *Define Preview ▸*. Items that cannot run are dimmed; the palette and the pages' names have
  menus of their own.
- **The sidebar** (N, `viewport.toggle-sidebar`, `editors/viewport/sidebar.rs`) closes, or opens
  again as it was, a panel against the canvas's right side (`koebi_ui::Sidebar`): a handle when
  closed, its tabs alone, or its tabs and the content of the tab shown; a click on the tab shown
  folds it back to its tabs, a drag of its handle or of its inner edge pulls it as wide as the
  pointer goes. It lies outside the mode's and the tool's zones: over it, only the viewport's keys
  apply (N closes it from there), and the canvas leaves it the pointer, the wheel, two fingers and
  the right button (`tools::Blocked`). Its *Item* tab edits the active object's location, rotation
  and scale; lengths count in the rulers' unit. A drag of a field is a gesture of the sidebar, an
  owner of its own beside the canvas's and the header's: one undo step that every viewport follows
  live and that Escape puts back. A typed value, a step or a notch is a step of its own. While
  another gesture runs, a curve the pen draws or a transform, the fields wait as they are. A
  padlock beside the location, the rotation and the scale, in the property group's column of
  decorators, locks that part ([Transforms](#transforms)) as one undo step of its own (*Lock
  Location*, *Unlock Location*): the group's fields turn read-only, as the locks modules force
  do. The locks are the
  document's, kept in the `.koebi` file. A part a link of the node graph drives shows the link's
  value, dimmed like a locked one, and keeps its own value. The dimensions, read-only, are the size of the geometry the object
  draws, without its strokes' widths, along its own axes at its scale in the world. An editor
  closed or turned into another kind ends the gestures of all its owners. In Line
  Mark mode a *Marks* tab joins it (`sidebar/marks.rs`); the tab shown comes back with the mode,
  kept by its id. It shows the first selected mark's position along its subpath (in percent),
  side and distance, what it makes of the dashes (*Neutral*, *Dash*, *Gap*) and the length of the
  dash or gap it centers (the pattern's, or its own), then a folding panel per object: its shape,
  how it composites (*Fusion*, *Blend* with a blend mode and *In Front* or *Behind*, *Subtract*),
  the sizes its shape reads (a circle's radius, a rectangle's half length and half width), its
  turn, its shift along the line and its bend (*Follow* for rectangles only); a blended
  object's color, the stroke's or its own; the opacity of one blended or cut, and of a gap; a
  gap's start and end caps (*Butt*, *Round*, *Square*), and whether it cuts the line's other
  objects too (*Cut Objects*, while its opacity is whole); a side and distance of its own, given
  as the object read its mark's. Where its stroke draws repeats, the mark centers one of their
  groups or the space between two (*Neutral*, *Group*, *Between*), and gives the groups after it
  the repeats' pitch or its own. A cross in an object's header removes it, a menu below the panels
  adds an object of the shape chosen (*Add Mark Object*, *Remove Mark Object*, one step each).
  A gap's panel holds the objects at the two ends of its opening (*Start Objects*, *End
  Objects*): a menu adds one there, of any shape but a gap, and each has its panel, one level
  deeper, with the same rows; without a side of its own, it sits on its gap's.
  An edit sets the value on every selected mark, the object at the same place in each
  (`koebi_doc::marks::edit::ObjectPlace`, `ops::update_marks`): an end is the end of the gap at
  the same place, a mark holding another object there stays as it was. A click on the choice
  shown brings the other marks to it. A typed value
  or a choice is one undo step (*Slide Marks* for the position, *Change Marks* otherwise); a
  drag of a field is one gesture, as on the Item tab, and so are a color picker's changes, kept
  when it closes (`sidebar/fields.rs`, shared by the tabs). Sizes count in percent of the
  stroke's width or in the rulers' unit, as the first mark's object does; a value goes only to
  the objects that count the same way. The *Units* row counts the selected marks one way or the
  other, each from the width its own stroke draws with, a link's included, the drawing staying
  as it was
  (`ops::count_marks_in`); an object added counts as its mark or its gap does
  (`ops::add_mark_objects`),
  and a mark left without objects counts in percent. Letting go of the pattern's length, or of
  the repeats' pitch, each mark keeps the one it had, from its own stroke.
- **A drag ends at the release** without asking for the operation's keys
  (`Ui::operation`): asked on that frame, they would hold the keyboard in the next one.
- **The selection** shows in every Viewport: the document's program with the selected
  objects' contours on top (`selection.rs`), strokes whose widths count the view's pixels,
  which picking never finds; dots at their origins, dashed lines to their parents, and the
  dashed bounds of groups and instances.

Object mode's operations (`operations/object.rs`, `operations/object/copies.rs`,
`operations/object/hierarchy.rs`, `operations/object/origin.rs`); what selects many objects at
once leaves those hidden or locked by their collections (`ops::selectable`):

| Key | Action | Does |
|---|---|---|
| A | Select All | every object; the active one stays |
| Alt+A | Deselect All | no object, and no point either, as a click on nothing |
| Ctrl+I | Invert Selection | the objects not selected; those selected are not, and none is active |
| Shift+G | Select Grouped ▸ | adds the objects related to the active one (below) |
| Ctrl+J | Join | the paths of the selected path objects put into the active one's, where they lie (`koebi_geom::Path::append`, junctions kept apart), their selected points still selected, the objects deleted: one step; objects of another geometry stay as they are |
| Ctrl+C | Copy | keeps the selected objects in the session's clipboard, with all that draws them (`koebi_doc::ops::copy_objects`): no step |
| Ctrl+X | Cut | copies them, then deletes them: one step |
| Ctrl+V | Paste | copies of those on the active page, above all it holds (`koebi_doc::ops::paste_objects`, below) |
| Ctrl+D | Duplicate | copies the selected objects 5 mm right and down, each just above its original (`koebi_doc::ops::duplicate`) |
| Shift+D, Alt+D | Duplicate & Move, Duplicate Linked & Move | copies them, whole or linked, and moves the copies as G does ([Transforms](#transforms)) |
| X, Delete | Delete | the selected objects with what only they use (`koebi_doc::ops::delete`); their children stay where they are |
| Ctrl+G | Group | the selected objects in a new group where the topmost of them lay, the group selected (`koebi_doc::ops::group`, below) |
| Ctrl+Alt+G | Ungroup | the members of the selected groups in their place, what the groups clip and their masks above them, all selected in their stead; a group an instance, an Along Path, a pattern or a node uses stays, and the Info editor says so (`koebi_doc::ops::ungroup`) |
| Ctrl+P | Parent to Active | the other selected objects parented to the active one, each keeping its place and its own location, rotation and scale (`koebi_doc::ops::parent`) |
| Alt+P | Clear Parent ▸ | *Clear Parent*, *Clear and Keep Transformation*, *Clear Parent Inverse* for the selected objects that have a parent (`koebi_doc::ops::clear_parent`) |
| (context menu) | Set Origin ▸ | *Origin to Geometry*, *Geometry to Origin*, *Origin to 2D Cursor* for the selected paths and groups (`koebi_doc::ops::set_origin`, below) |
| (context menu) | Convert ▸ | *Outline to Object*, *Fill to Object*: an object above each selected one, filled with what its strokes or its fills cover (`koebi_doc::ops::paints_to_object`, below) |
| Ctrl+A | Apply ▸ | *Location*, *Rotation*, *Scale*, *All Transforms* baked into the selected paths and groups (`koebi_doc::ops::apply_transform`, below) |

**Copies** (`koebi_doc::ops::copies`) come with the nodes that draw them: geometry, paints, and
for a group every member; links among them are their own, so that a child copied with its parent
follows the copy of its parent. What an object took of one left out (its parent, an instance's
source, a color two paints share), its copy still takes. Linked copies are instances, a group's
one instance of the whole group, which show what becomes of their source. The copies become the selection, the active object's active.

**A paste** puts each copy where its object lay on its own page, all a step (5 mm) further for
each copy of the first still lying there: after a cut, exactly where they were. An object whose
parent or group is gone stays where it was in the world, and one whose space has no inverse (a
parent scaled to nothing) where its copy is made. In a document opened since, copies bring along
what they took of nodes left out, an instance's source or a pattern's motif, in no page's stack:
Select All passes them over, and they go with the last object using them. Node groups do not go
to another document yet.

**Groups and parents** keep every object where it lies in the world (ADR 0028).
A group takes the objects of any stacks into the stack of the topmost of them, in their order;
those a group among them holds go with that group. Its origin is the center of what they show
(`koebi_doc::eval::Evaluator::bounds`), and moving it carries the members that have no parent of
their own. Ungrouping clears the parent of the group's children (*Keep Transformation*), members
or not, and puts what the group clips and its masks above them, objects of the stack again.
Parenting keeps the child's own location, rotation and scale through its parent inverse.
What would close a loop is refused and the Info editor says so: a group lying in what one of its
members shows (an instance of the group holding it) or under one of them (through the parent of
the group it goes in), a parent lying under its child, as under a parent or a group, or showing
it. Parent to Active parents the others still, and says how many it could not. Ungrouping selects
the objects it gives back that Select All would take: neither hidden nor locked.

**Origins and Apply** leave each object where it looks, each a step for all the
selected paths and groups; nothing to do makes no step. *Origin to Geometry* and *Origin to 2D
Cursor* move the origin alone: the object's location changes, what it holds moves the other
way, and its children, its instances and the patterns showing it stay where they lie. The
center of a path is that of its outline, strokes left out, a group's that of what its members
show. *Geometry to Origin* moves what the object holds onto its origin, its children staying,
and what shows it with it. *Apply* bakes the location, the rotation, the scale or all three into
what the object holds and resets them, a mirror excepted: a scale of -1 stays on its axis, as
baked it would swap the sides of the strokes and marks. A path's points take the bake exactly,
as a rectangle, an ellipse or a polygon do when they stay one (a rectangle along its axes, a
polygon turned and scaled evenly); what they cannot take goes through one *Transform Geometry*
node, in its translation, rotation and scale, which its fields show, or, when it skews, in the
transform it applies after them. Under a Boolean, which reads another object in the object's
space, the bake goes to the source of the chain, or to a *Transform* first in it, and the
modifiers after it that move geometry follow, their pivots at the same points of the drawing. A group passes it to its members without a parent
of their own. Strokes in document units scale with the object (their width, taper, dashes and the lengths of their marks), so that they
look as thick, and patterns pinned to it take the bake into their lattices; those in the view's
pixels or pinned to the document need nothing.

What cannot follow is said in the Info editor, as a warning when it leaves every object as it
was. An object stays as it was when a scale of zero flattens it, when links drive its location,
rotation or scale, or, for *Apply*, when other objects show it, through instances, patterns or
its geometry, or links drive what would have to change of the modifiers its geometry is baked
under, or one of these is a Rotate or a Scale that cannot follow: a turn of what a stretch made
is no turn, nor is a scale by two factors one along the axes once turned. An object changes, and is counted, when strokes or patterns other objects
share or links drive keep their own lengths, when instanced fills pinned to it are laid out
anew from its origin, when *Apply* turns it: patterns and instanced fills fill the bounds of
its own geometry, which a turn changes, or when *Apply* stretches or skews a geometry an Offset
grows under a Boolean: no distance grows it alike, and the Offset takes the mean scale. The
patterns showing an object keep each motif where it lay when its origin moves, though motifs
may come or go at the edges of their regions.

**Outline to Object and Fill to Object** add an object just above each selected one and leave the
latter as it is. The new object's geometry is an *Object to Geometry* node reading the selected
one (ADR 0043), so it follows its shape and its paints: a wider stroke makes it wider. It lies at
the same place, under the same parent, in the same collections, with the same opacity; its one
fill takes the color, the opacity and the blend mode of the topmost paint that covers something,
as they are then. What masks or clips the source, and the copies its modifiers make, are left
out. An object that would shape what others show rather than show itself goes above them: above
the object masked, or the group clipped to its first child. The objects added become the
selection, all in one step. An object stays without one, and the Info editor says why, when none
of its paints covers a region (a stroke in the view's pixels, a pattern, an instanced fill), when
a scale of zero flattens it, or when it lies in no stack or in several. From then on *Apply*,
*Origin to Geometry* and *Origin to 2D Cursor* leave the source as it is: they would move or
scale the object made of it.

*Select Grouped* adds, from the active object: *Children*, the objects lying under it however
deep, as under a parent or a group (`koebi_doc::transforms::hierarchy`); *Immediate Children*,
those right under it; *Parent*, what it lies under, made active so that choosing it again
climbs; *Siblings*, the objects lying under what it lies under, or at the top of its stack;
*Same Type*, the objects whose geometry is made as its is, or groups, or instances
(`ops::type_of`, through the transforms applied); *Same Collection*, the objects of its
collections; *Same Color*, those whose fill and stroke colors are its. Each is one selection
step, none when it adds nothing. Its items only ask for an active object: the relations are
found when one runs, from a hierarchy worked out once (`transforms::hierarchy`).

## Transforms

G, R and S over a Viewport's canvas move, turn and scale the selection
(`editors/viewport/modal.rs`, `transform.rs`):

- **A gesture of the viewport:** the selection follows the pointer live in every editor; only
  this viewport takes the transform's keys (its `transform` context, grabbed from the frame it
  starts to the frame it ends) and draws its guides.
- **About the pivot** of the session's edit context (median point by default, the bounds'
  center, the 2D cursor, each object's own origin, the active object), **along the axes** of
  its orientation (global by default, local, view, cursor, parent).
- **Locks** (`koebi_doc::transforms::Locks`, the Item tab's padlocks) keep an object's
  location, rotation or scale as it was: an object whose location is locked
  stays, one whose rotation is locked goes round the pivot without turning. The snap pie's moves
  of the selection leave a locked location too. A part a link drives
  (`koebi_doc::transforms::driven`) is held as a locked one: what shows is the link's.
- **X, Y** keep a move or a scale to an axis, pressed again to free it; **Shift** slows the
  pointer to a tenth; the left button or Enter confirm as one step, Escape or the right button
  cancel exactly.
- **Copies:** Shift+D and Alt+D duplicate the selected objects first and move the copies, in one
  step named after both; Escape takes the copies back, and the redo panel moves them again
  (`transform::Added`). The copies move as G moves a selection (a member whose parent lies
  outside follows that parent), and snap by the points of their objects, which stay targets.
  The Shift of Shift+D slows nothing until it is pressed again.
- **Guides:** a cross at the pivot, the axis across the canvas, a dashed line to the pointer
  for rotations and scales, outlined to show on light pages; the pointer wraps and shows the
  move, rotate or scale glyph.
- **Typed values** replace the pointer's: digits, operators and units
  read by `koebi_core::expr`, a move's in millimeters, a turn's in degrees, a scale's as
  factors; Tab goes from x to y, Backspace takes a character back; a label at the canvas's
  bottom left shows them. Letters are units once a value is started, but x and y, which stay
  the axes' keys.
- **The redo panel** at the canvas's bottom left holds the last transform's values: changing
  one undoes the transform and does it again with the new value, about the same pivot, as one
  step. It stays while the transform is the last step (`Document::last_step`): a transform
  cancelled leaves it, a deselection, another operation or an undo puts it away. The canvas
  leaves it the pointer, as it does the palette (`Blocked`); it does not show during a gesture.
- **A gesture held still edits nothing:** the change applied last, applied again, is skipped
  (`Gesture::update`), so the document and what shows it stay as they are.

## Edit mode

Tab over a Viewport's canvas edits the points and handles of the selected paths
(`elements.rs`, ADR 0032), and goes back to Object mode:

- **The paths edited** are the selected path objects whose geometry is a path
  (`koebi_doc::ops::edited_paths`).
- **Shapes become paths on entering**: a rectangle, ellipse or polygon node has no points, so a
  Path Data node of the same curves takes its place (`koebi_doc::ops::make_path`), for each
  selected object at once. That and the change of mode are one step, *Edit Shape*
  (`Session::edit_paths`): undoing it brings the shape nodes back. What else reads the shape
  reads the path; the nodes that fed only the shape go with it.
- **Without any of these**, Tab leaves Object mode as it is: a group, an instance, or a path or
  shape under modifiers. The header's mode menu reads the same rule
  (`koebi_doc::ops::can_edit_paths`).
- **What shows** in every Viewport: each point, and the handles of the Bézier anchors touched
  (one of their parts selected) in their kind's color (`edit-handle.free`, `.aligned`,
  `.mirrored`, `.auto`, `.vector`); the control lines of NURBS curves
  (`edit-handle.nurbs-hull`). Selected points and handle ends take `edit-handle.selected`, the
  active element `edit-handle.active`.
- **The Select tool** picks within `edit-handle.reach` pixels, the nearest handle shown first:
  a click selects a point or a handle alone and active, Shift+click toggles it as objects
  toggle (`Selection::toggle_element`), a click over nothing deselects every element; a drag
  from one moves the selected elements, a box selects the points and handles shown inside it
  (Shift adds). The objects stay selected.
- **G, R and S** (the `edit.*` actions, in the `viewport.edit-mode` context) and drags map the
  selected parts in their path's space (`koebi_geom::map_parts`): a point carries its
  handles, and so do both handles of an anchor selected without it; a handle alone moves its
  end, and the other handle of its anchor follows its kind: mirrored for a symmetric anchor,
  opposite at its own length for a smooth one, left for a corner. Individual origins turn and
  scale each anchor about its own point; the bounding box and the median are the selected
  parts'; the active element is the pivot of *Active Element*. Moves snap the selected parts
  onto the drawing and onto the points left in place.
- **Handle kinds**: *corner*, *smooth* and *symmetric* handles are the person's; *automatic*
  ones follow the neighbouring points along the curve (four on a square draw the closest
  cubic circle), *vector* ones point a third of the way to them. Every edit sets the automatic
  handles last (`Path::settle`); a handle of an automatic point moved by hand makes it
  smooth, of a vector point a corner.
- **Junctions** (`koebi_geom::Junction`): anchors of several subpaths of a path that share one
  id are one point, where branches meet. Edit mode shows and picks the first of them (in
  subpath and anchor order), the handles of every member once it is touched; every edit takes
  a junction whole (`koebi_geom::joined`): a member selected carries the others along, deleted
  they all go, merged into another point it gives it its junction. Edits of whole subpaths
  (*Spline*, *Toggle Cyclic*, a polyline taking handles) change only the subpaths of the points
  selected themselves: a branch keeps its own. `Path::settle` puts the members on the first
  one's position and lets a member left alone go. A `.koebi` file keeps the ids (`junction` of
  an anchor).
- **E extrudes** the active point (`edit.extrude`, *Extrude*): a new point from it, selected
  alone and active, which the pointer then moves as G does, one undo step
  (`koebi_geom::extrude`). From an open end the curve goes on outward, or a point is put in
  before the end, whichever way the pointer lies; from a point within a curve or on a closed
  one, a new point is put in before or after it, or a branch grows from it through a
  junction. E again while it moves (`transform.extrude-next`) takes the next way, the move
  going on; Escape or the right button take the extrusion away. The redo panel holds it as
  *Extrude*.
- **The Curve tool draws into the paths edited**: a curve started on a point of one goes on
  from it when the point is an open end of its subpath (a click on the subpath's other end
  closes it), and branches from it through a junction otherwise; started elsewhere it is a new
  subpath of the active path edited. Circles and curves by hand become new subpaths too. Kept,
  the curve's last point is selected alone and active, for the next to go on from it
  (`tools/host.rs`).

Edit mode's operations (`operations/edit.rs`) change the points with a part selected, each one
undo step; the selection follows what became of the points (`koebi_geom::Remap`):

| Key | Menu or action | Does |
|---|---|---|
| V | *Handles*: Corner, Smooth, Symmetric, Automatic, Vector, Remove Handles | the selected points' handle kind; points without handles get automatic ones first, a lone handle is mirrored; NURBS are left, polylines become Bézier |
| M | *Merge*: at Center, at Cursor, at Active, by Distance | the selected points into one; neighbours become one point keeping the outer handles; exactly two open ends meeting close their subpath or join two subpaths of one spline kind; *by Distance* fuses points 0.1 mm apart or less |
| X | *Delete*: Points, Segments | points, their subpaths staying whole; or the segments between selected points, splitting there (pieces of one point go) |
| Delete | Delete Points | at once |
| Alt+C | Toggle Cyclic | closes the open subpaths of the selected points, opens the closed ones |
| | *Spline*: Make Bézier, Make Polyline, Make NURBS | Bézier and NURBS turn into each other keeping the curve (control points at the anchors and handle ends, Bézier knots; other NURBS become cubics within 10⁻⁴ of their size); polylines keep their points |

V, M and X open their menu where the pointer is; the canvas's context menu in Edit mode, the
*Path* menu, holds them as submenus with *Select ▸*, *Show/Hide ▸*, *Spline ▸*, *Toggle
Cyclic* and the snap pie's *Selection to Cursor* and *Cursor to Selected*.

Edit mode's selection (`operations/edit/select.rs`, `koebi_geom::select_more` and the others)
chooses among the points shown: a hidden point is never selected, and a junction is its first
member. A point chosen is selected whole, the parts of it already selected staying; selecting
is a step of the history, as in Object mode.

| Key | Action | Does |
|---|---|---|
| A | Select All | every point shown of the paths edited |
| Alt+A | Deselect All | no point or handle |
| Ctrl+I | Invert Selection | the points shown not selected; those selected are not |
| Ctrl+Keypad + | Select More | the selected points' neighbours along their subpaths, around closed ones and through junctions |
| Ctrl+Keypad − | Select Less | the selected points but those beside a point shown and not selected |
| Ctrl+L | Select Linked | every point of the subpaths of the selected points, and of the subpaths joined to them through junctions |
| H | Hide | the selected points: their curves draw as before, but Edit mode neither shows nor picks them |
| Shift+H | Hide Unselected | every point shown not selected |
| Alt+H | Reveal Hidden | the hidden points shown again, selected |

Hiding is kept by the anchors (`Anchor::hidden`, in the `.koebi` file too, a junction's members
sharing their lead's): hiding and revealing are undo steps of the paths, and every edit carries
the hidden points along. A NURBS control polygon breaks where a point is hidden.

The element modes (`operations/edit/element_mode.rs`, `koebi_doc::session::ElementMode`) choose
what clicks and boxes pick: points, segments or faces; three buttons after the
mode dropdown choose them too. The selection stays one of points: a segment is selected when its
two points are, a face (a closed subpath) when all its points are, and every operation of points
works in each mode. The mode is the session's edit context, as the pivot point is.

| Key | Action | Does |
|---|---|---|
| 1 | Point Mode | clicks and boxes pick points and handles |
| 2 | Segment Mode | they pick segments: a click selects the two points of the nearest one, a box the segments wholly inside it; the selection keeps the points of whole segments |
| 3 | Face Mode | they pick faces by their dot or inside them: a click selects all the points of one, a box the faces whose dot it holds; the selection keeps the points of whole faces |

Shift+click on a segment or a face adds its points or, when all were selected, deselects those
no other selected segment or face holds. Segment mode shows the segments alone, the selected
ones wider in the selection's color; Face mode shows them with a dot at each face's center (the
mean of its points). Selected points and handles that no selected segment or face holds (an
undo, Select Less or a merge leaves such) show as in Point mode, so that nothing selected goes
unseen.

## Line Mark mode

Shift+Tab over a Viewport's canvas (`viewport.toggle-line-mark-mode`) goes into Line Mark mode,
and back to Object mode; Tab from it edits the selected paths. It places and edits the marks of
the strokes (`koebi_doc::marks::StrokeMark`, ADR 0032): a place along a contour, as a share of
its length, that centers a dash or a gap, and objects stamped there.

- **What shows** in every Viewport (`line_marks.rs`): the marks of every stroke of the path
  objects one can select, each a handle turned along the line, its phase told by its shape and
  color: a blue dot leaves the dashes be (`line-mark.neutral`), a purple diamond centers a dash
  (`.dash`), a green square a gap (`.gap`). A selected mark has a ring of the selection's color
  (`line-mark.selected`), the mark under the pointer a ring of its own (`line-mark.ring`,
  `.ring-width`). The lines are gathered again only when the document or the canvas's programs
  change, and a line whose geometry stayed is not measured again: sliding marks re-evaluates the
  canvas, not the lines.
- **The Mark tool**, the mode's one tool (`tools/mark.rs`): within `line-mark.pick` pixels of
  a handle the pointer aims at its mark; else the nearest stroked line within `line-mark.reach`
  pixels shows highlighted under the handles (`line-mark.line`), with a see-through ghost of
  the mark a click places (`line-mark.ghost`). New marks go on the object's top stroke drawing
  marks (`koebi_doc::ops::mark_strokes`).
- **A drag from a mark** slides the selected marks along their lines (`line_marks/slide.rs`), the
  mark selected alone first when it was not: it goes to the point of its contour nearest the
  pointer, and the others as far along theirs, measured in the world; they stop at the ends of an
  open contour and go around a closed one, past its start. Where they began shows see-through;
  Escape or the right button puts them back. **A drag from elsewhere** draws a box selecting the
  marks whose handles lie inside it, alone, or added with Shift.
- **The header** chooses what a click places (`koebi_doc::session::NewMark`, the session's edit
  context): the shape of its object (circle, rectangle, diamond, triangle, half circle, line,
  gap), or an empty mark; and Subtract, which makes the object erase the stroke. Subtract does
  not apply to gaps and empty marks.

Each click, slide, box and key is one undo step, the selection with it (`koebi_doc::ops::add_mark`,
`update_marks`, `delete_marks`). The keys act on every selected mark, across strokes and objects
(`operations/line_mark.rs`); the canvas's context menu lists them too, as *Line Marks*:

| Shortcut | Action | Does |
|---|---|---|
| Click | Place or Select Mark | on a line, places a mark there, selected alone; on a mark, selects it alone; over nothing, deselects every mark |
| Shift+click | Add Mark to Selection | places a mark and adds it to the selected marks, or selects or deselects a mark |
| Ctrl+click | Dash Tick or Cycle Phase | on a line, places a mark centering a dash, without objects; on a mark, cycles its phase: nothing, a dash, a gap |
| Alt+click | Delete Mark | deletes the mark; the selected marks after it on its stroke move down one place |
| Drag | Slide or Box Select Marks | from a mark, slides the selected marks along their lines; from elsewhere, a box selecting the marks inside it |
| Shift+drag | Add Marks with a Box | a box adding the marks inside it to the selected marks |
| X, Delete | Delete Marks | deletes the selected marks |
| V | Cycle Side of Marks | moves their objects across the line, to its left, then to its right; inside and outside go back across |
| P | Cycle Phase of Marks | cycles what they make of the dashes: nothing, a dash, a gap |
| G | Slide Marks | slides the selected marks along their lines with the pointer, the one nearest it following it; a distance typed, in millimeters, slides them that far |
| R | Rotate Marks | turns each selected mark's objects about its point, by the pointer's turn about the marks' middle; degrees typed |
| S | Scale Marks | scales their objects along the line (X) and across it (Y), by the pointer's distance to the marks' middle; factors typed, Tab going from one to the other |
| Ctrl+C | Copy Marks | copies the selected marks, with how far apart they lie along their lines |
| Ctrl+V | Paste Marks | shows the marks copied on the line nearest the pointer until a click pastes them there |

G, R and S are modal like the selection's transforms ([Transforms](#transforms)) and share
their code (`editors/viewport/modal/`, the marks' in `marks.rs`): Shift slows the pointer to a
tenth, a click or Enter confirms as one undo step, Escape or the right button puts everything
back, and with the magnet the turns and scales round to the session's increments. They act on
the selected marks the viewport shows. Each object turns the way the pointer does on either
side of its line: an object on the left or the center shows mirrored, so its rotation goes the
other way (`koebi_doc::marks::mirrored`). The objects at a gap's ends turn and scale with it.
Until the pointer moves, G leaves the marks exactly where they were. No redo panel follows
these transforms.

Ctrl+C keeps the selected marks in the session's clipboard (`koebi_doc::clipboard`), each with
how far it lies, in the world, after the first mark of its contour: the one least far along an
open contour; around a closed one, the one after the widest gap between two marks, so that marks
on either side of its start stay together. Marks copied from several contours each keep their
spacing from their own first. Another document pastes them too.

Ctrl+V then shows them see-through on the stroked line nearest the pointer, at any distance
(`line_marks/paste.rs`): the first where the line passes nearest the pointer, the others as far
after it as they were, stopped at the ends of an open contour and around a closed one. Each
keeps its phase, side and objects. While pasting, the paste's own context applies over the
canvas (`tool.mark.pasting`, `tools/mark/paste.rs`):

- a click (*Paste Here*) or Enter (*Confirm Paste*) pastes them there as one undo step, selected
  alone (`koebi_doc::ops::add_marks`);
- Escape or the right button stop pasting;
- the canvas's menus and transforms wait, as while the Pen draws;
- a click while another editor's gesture runs pastes nothing, and the paste goes on;
- the marks follow the lines when they change under a still pointer, as after an undo;
- leaving the mode ends the paste.

## Snapping

Moves, rotations and scales snap as the session's edit context says
(`koebi_doc::session::Snapping`, `snap.rs`), during G, R and S and during the Select tool's
drags alike:

- **The magnet** is off by default; **Ctrl** inverts it while the gesture runs. *Affect* says
  which transforms snap.
- **Increments:** a move rounds to 10 mm steps along the orientation's axes, a turn to 5°, a
  scale to tenths; under Shift, 1 mm, 1° and hundredths.
- **Targets**, gathered once when the gesture begins from what the canvas draws, the moving
  objects left out: the ends of segments (*Vertex*), their middles (*Edge Center*), outlines
  (*Edge*), the grid's dots at the view's zoom (*Grid*) and the inside of filled shapes
  (*Face*). The nearest target within a reach of a few pixels (`viewport.snap.reach`) wins, in
  that order of priority: a corner beats the edge it lies on. A geometric target found, the
  increment is not applied; a constrained move stays on its axis.
- **The base**, the selection's point that lands on the target: the one closest to a target
  (default), the pivot, the median point or the active object's origin.
- **Shown while a move runs:** a ring on the target engaged, and small dots on the corners
  and middles near where the selection lands.

## The 2D cursor

The 2D cursor (`cursor_2d.rs`) lives in the session's edit context: its position, its rotation,
and whether it was placed. It is where things are added, a pivot point and an orientation.

- **Shown** in every Viewport once placed: a ring of white and red arcs outlined in black,
  crossed by ticks along its axes, x's and y's positive ones in their colors
  (`viewport.cursor.*`).
- **The 2D Cursor tool** (E): a press places it under the pointer, and it follows until the
  button is released, snapped as moves are (Ctrl inverts the magnet, Shift makes increments
  finer). R turns it with the pointer's direction about it, by the rotation increments with
  the magnet; a click or Enter confirm, Escape or the right button put it back.
- **Shift+right button** places it the same way under any tool (`viewport.place-cursor`); the
  canvas's context menu does not open then.
- **Not a document change**: placing, turning and the snap pie's moves of the cursor are not
  undo steps.

## The snap pie

Shift+S over the canvas opens the snap pie (`editors/viewport/snap_pie.rs`, the pie menu of
`koebi-ui`) where the pointer is. In Edit mode the selection is the selected points and
handles' ends, each moved on its own (*Selection to Cursor* gathers them without merging), and
the active element stands for the active object. Its items lie as follows:

| Slot | Item | Does |
|---|---|---|
| Left | Cursor to Grid | the cursor onto the nearest point of the grid |
| Right | Selection to Grid | each selected origin onto the nearest point of the grid |
| Bottom | Cursor to Selected | the cursor to the median of the origins, or the bounds' center when the pivot point is the bounding box center |
| Top | Selection to Cursor | each selected origin onto the cursor |
| Top left | Cursor to Page Origin | the cursor to the page's top left corner |
| Top right | Selection to Active | each selected origin onto the active object's |
| Bottom left | Cursor to World Origin | the cursor to the origin, unturned |
| Bottom right | Cursor to Active | the cursor onto the active object's origin |

The grid is the one the viewport shows at its zoom, else the move increment. Moves of the
selection are one undo step each, named after the item. Each item is an operation with its
action (`object.selection-to-cursor`, `view.cursor-to-grid`...), without a default shortcut:
the keymap can bind them, and they run over the canvas at once. Items that cannot run are
dimmed.

## The Viewport's header

A Viewport's top bar holds, after the editor type (`editors/viewport/header.rs`):

- **The mode**, a dropdown: Object, Edit (enabled when the selection holds a path object) and
  Line Mark, each explained in a tooltip. The mode belongs to the session: every Viewport
  shows it. In Edit mode **the element modes** follow, three fused buttons (points, segments,
  faces; 1, 2, 3), the current one pressed; in Line Mark mode, **the shape** of the marks a
  click places (a dropdown of icons, or an empty mark) and **Subtract**
  ([Line Mark mode](#line-mark-mode)).
- **The fill and stroke chips** (`header/paint.rs`), in Object and Edit modes: the active path
  object's top fill (a square of its color) and top stroke (a ring of it), else the style new
  objects take; a chip that paints nothing is crossed by a red diagonal
  (`viewport.chip.none`). A click opens a picker below it, with the opacity, the stroke's width
  in millimeters and *No fill* or *No stroke*. Each change becomes the style of new objects and
  sets the top plain fill or stroke of every selected path object (`koebi_doc::ops::set_fill`,
  `set_stroke`, adding one when there is none): one undo step from the first change to the
  picker's closing.
- **Transform Orientation** (Global, Local, View, Cursor, Parent) and **Pivot Point** (Bounding
  Box Center, 2D Cursor, Individual Origins, Median Point, Active Element), dropdowns of
  icons whose choices are explained in tooltips, then **snapping** (`header/snapping.rs`): the
  magnet, fused to a dropdown showing the first target's icon and opening the settings
  ([Snapping](#snapping)): the targets, the base, the transforms affected, the increments and
  their precision under Shift. The three lie in the middle of the bar when it has room
  (`viewport.header.gap` from the chips), after the chips otherwise.
- **Overlays** (`header/overlays.rs`), a dropdown at the bar's right end, in sections: *Guides*
  (the grid, each ruler and their unit: *Follow Document*, Metric, Imperial, Typographic,
  Pixel), *Objects* (the selection's origins and relationship lines) and *2D Cursor* (shown or
  not, back to the world's origin, onto the selection as the snap pie's *Cursor to Selected*).

The mode, the chips, the orientation, the pivot and snapping change the session, which every
Viewport shares; the overlays belong to this Viewport.

## Pages in the Viewport

Pages lie side by side in the world (`koebi_doc::ops::add_page` places a new one right of the
last, `PAGE_GAP` apart, named *Page N*). A Viewport draws each page's frame
(`viewport.page.border`) and, with several pages, the active one's in its own color
(`viewport.page.border-active`) with its name brighter (`viewport.page-name.color-active`).
Each name lies above its page's top left corner (`editors/viewport/pages.rs`):

- **A press** makes its page the active one, where new objects go: a step of the history,
  like a selection (*Activate page*).
- **A drag** moves the page with what its stack holds (`ops::move_page`, *Move page*, one undo
  step). It is an operation: Escape, Delete or the right button put the page back.
- **A double click** turns the name into a field: Enter renames the page (*Rename*), Escape
  leaves it.
- **A right click** opens the Page menu: *Define Preview* ▸ *Whole Page* (this page) or
  *Zone…* (the zone tool, from this page's middle); *Rename*; *Resize* ▸ A4 landscape and
  portrait, 1920 × 1080, 1280 × 720, 1080 × 1080 and 1080 × 1350 px, or *Custom…*, a popup
  of the width and height whose changes are one undo step until it closes; *Clip Contents to
  Page* (`ops::set_page_clip`: what lies outside the page is hidden and cannot be picked);
  *New Page*, which becomes the active page.

Names take the presses over them: the tools, the transforms, the 2D cursor, the snap pie and
the canvas's context menu leave them alone (`tools::Blocked`). Fit Document and the first
frame show every page with room for the names above them; Reset View shows the active page.

A document whose module manages its pages (Typographie's em square, ADR 0033) shows their
frames without names, so nothing above them offers itself, and framing leaves no room for them.

## Wrapped drags

A drag that must not stop at an edge (a pan, a transform, a drag of handles) wraps its cursor
inside the editor that runs it (`koebi_ui::VirtualCursor`, ADR 0032):

- each frame, `Ui::wrap_pointer(&mut cursor, rect)` keeps the pointer locked, moves the virtual
  cursor by the frame's motion (at the system's speed) and returns that motion: the drag
  follows the virtual cursor, without bounds, so that its guides point past the edges;
- `Ui::cursor_glyph(glyph, cursor, rect)` draws the pointer where the cursor folds into `rect`
  (`koebi_ui::fold`): it leaves by one edge and comes back by the other. `CursorGlyph::Move`,
  `Rotate { pivot }` (along the circle around the pivot) and `Scale { pivot }` (along the line
  from it) are icons of `koebi-icons`' `cursors`, sized and colored by the `icon.cursor.*`
  tokens, outlined to show on any canvas;
- when the drag ends, frames stop asking for the lock and the pointer comes back where the
  cursor was drawn: one warp, no drift.

## Panning

The middle button drags the canvas of the Viewport and of the Node Graph
(`editors/navigation.rs`), whatever modifiers are held: `ModifierRule::ANY` on `viewport.pan` and
`node-graph.pan`, since a pan often follows a precise or snapped move whose key is still down.
Pressed during the drag, modifiers refine it as they do transforms:

- **Shift**: the canvas moves a tenth of the pointer's motion;
- **Ctrl**: it moves by whole steps of the grid's visible spacing, from where the drag started.

A modifier held since before the drag changes nothing until it is released and pressed again:
it belongs to what came before, or to the shortcut when the user gives Pan one with a modifier.
The wheel keeps its own modifiers: Ctrl pans sideways, Shift up and down.

## Hover context

Shortcuts act on what is under the pointer, not on a focused window: the chain of zones under
the pointer (application, area, editor, top bar, content, element) decides which actions
apply, innermost first. Text fields, once they exist, take the keyboard while editing.

The Viewport's canvas is a zone of the session's mode inside the Viewport's: `OBJECT_MODE`,
`EDIT_MODE` or `LINE_MARK_MODE` (`editors/viewport.rs`, `mode_context`). A mode's keys apply
over the canvas and not over the rulers; a tool's context will lie inside its mode's.

## Wiring

- The application builds one keymap from every feature's group (`GROUPS` in
  `apps/koebi/src/actions.rs`): list a new group there, and a test checks that its defaults do
  not conflict.
- For each input event, the keymap receives the chain of `UiState::chain_at`: the contexts
  that grab the keyboard, then the zones under the pointer. Triggered actions reach the next
  frame through `Input::trigger`.
- Components read them with `Ui::triggered(&ACTION)`. An action bound to the wheel or to a
  pinch also carries how much its input asked: `Ui::amounts(&ACTION)` gives, for each trigger
  of the frame, `Amount::Once` (a key, a button), `Amount::Notches(n)` (the wheel, fractions
  for a touchpad, the many small turns of one frame added up) or `Amount::Scale(s)` (a pinch,
  scales multiplied). The Viewport zooms, pans and frames this way, every gesture an action
  the keymap can change.
- A component that must keep the keyboard
  whatever the pointer is over (an open menu, an operation in progress) calls
  `Ui::grab(CONTEXT)` every frame it lasts.
- **Actions keep inputs to themselves**: while an action is in progress (a widget holds the
  pointer, `Ui::hold_pointer`, or a `Ui::grab`), the pointer is nowhere for shortcuts: the chain
  holds only the action's contexts. A press of another button reaches no component, its release
  and any drag that follows trigger nothing (a button keeps the chain of its press), and the
  wheel reaches no zone. A right click cancelling a drag does nothing else. This is automatic;
  only code reading presses or the wheel straight from `Input` for what lies under the pointer
  asks `Ui::pointer_is_free`.

## Input settings

Thresholds and delays are design tokens, so that a theme or the user can change them:
`semantic.input.drag-threshold`, `semantic.input.double-click.time`,
`semantic.input.tooltip.delay` (and `-short`, `-stationary`), `semantic.input.hover.delay`,
`semantic.input.repeat.delay` and `semantic.input.repeat.interval`. Never hard-code a
duration or a distance of interaction.

## Conventions to come

Conventions Koebi will adopt with the components that need them:

- typing a number during a modal operation enters the value; X, Y or Z (or the middle
  button) constrains a move to an axis;
- over a field: Backspace restores its default, Ctrl+C and Ctrl+V copy and paste its value,
  Ctrl+wheel steps it, double click edits it, Alt applies an edit to every selected item;
- dragging across toggles toggles them all;
- Ctrl+Space maximizes the area under the pointer; F3 searches every action by name.
