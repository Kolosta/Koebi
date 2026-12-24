# 0034. Muted nodes pass their input of the same type through, or give nothing

- Status: Accepted
- Date: 2026-12-24
- Deciders: @Kolosta

## Context

Several editors switch off one piece of an object without removing it:

- the Properties editor's Paint tab shows a disabled fill or stroke crossed out in its rail;
- its Modifiers tab gives each modifier an *enabled* toggle;
- the Node Graph mutes nodes, as Blender does (`document-and-canvas.md`, phase 4).

The graph of ADR 0028 has no such state. Carto kept an `enabled` flag on each fill and stroke
of its style, and a mute flag on hand-wired inputs that did nothing. Removing a paint and adding
it back would lose its links and its place, and an *Enabled* input on every paint kind would not
serve modifiers, whose links into a chain are single.

## Decision

**A node can be muted. A muted node's declared outputs give what its first input of the same
socket type takes, or nothing when it has none.** This is Blender's rule.

- **Its pass-through outputs** still carry their inputs: they are values the node passes, not
  values it computes.
- **What this gives:**
  - a muted fill, stroke, pattern or instanced fill has no Paint input, so it paints nothing;
  - a muted modifier (Transform geometry today; Offset, Boolean and Array as they come) passes
    its Geometry input through, so the chain reads as if it were not there;
  - a muted Blend gives its backdrop, a muted Mask its content, unmasked;
  - a muted geometry source (path data, rectangle, ellipse, polygon) gives nothing: its object
    draws nothing. Edit mode still edits a muted path's points, which show again once it is
    unmuted;
  - a muted Transform node gives nothing, and the input it feeds then takes nothing, as it does
    from any output that gives nothing: a Parent takes the identity;
  - a muted use of a node group gives its input of each output's type.
- **Who can be muted** (`NodeKind::can_mute`, `KindRef::can_mute`): a kind that gives something
  of its own from what goes through it. Not:
  - the document's output, pages and objects, which hold the rest and have their own
    visibility;
  - a kind whose muted output would pass the first entry of a list, a Merge: its entries, the
    stacks of pages, groups and clips, have their own visibility;
  - a kind whose outputs all pass its inputs through (Color, Float, Vector) or that has none
    (Preview): muting it would change nothing;
  - a group's input and output nodes, and opaque nodes, which keep whatever their record says.
- **The model:**
  - `Node::is_muted`, set by `Edit::Mute { node, muted }` (its inverse sets it back), refused
    with `EditError::NotMutable` for the kinds above;
  - `ops::set_muted`, one step named *Mute* or *Unmute*, nothing when it is already so;
  - the node's revision advances when it changes, so evaluation computes it again. It keeps
    depending on all its inputs, muted or not: evaluation registers what an output reads once
    per structure, which must still hold once the node is unmuted.
- **Evaluation and the static reader agree:** `transforms` reads a muted node as evaluation
  does, so a placement reads the same in both.
- **Operations leave muted nodes aside:**
  - an object's style (`ops::style_of`, the header's fill and stroke chips, *Select Grouped* by
    color) is what paints it: a muted plain fill or stroke is not part of it, and the chips set
    or remove those that paint only;
  - Line Mark mode places no mark on a muted stroke;
  - *Apply Transform* and *Set Origin* never bake into a muted node, which would not read it:
    a Transform geometry node after it takes the change, right muted or not.
- **Files:** a node record has `muted`, written only when set: graph format 5. An older file has
  no muted node, which is what it meant: no migration. A kind that cannot be muted ignores it
  and reports the field as skipped.
- **The interface:**
  - the Paint tab crosses a muted paint out;
  - the Modifiers tab's *enabled* toggle unmutes;
  - the Node Graph will draw a muted node dimmed, with its passed link through it.

## Consequences

- One mechanism switches off paints, modifiers and any processing node, and it keeps their
  links, their places and their values.
- A muted node shared by two objects is muted for both, as a shared paint is the same paint. A
  shared paint cannot be switched off for one object alone; visibility per use stays with
  Merge entries, which only stacks have.
- Graph format 5 needs a new kept sample (`tests/files/version-7.koebi`).

## Alternatives considered

- **An *Enabled* input on each paint kind.** It could be linked, but it covers paints only.
  Modifiers and the Node Graph would each need their own flag, and evaluation three rules.
- **Visibility on the link into an object's paints**, like a Merge entry. Paints are not layers
  of a stack: their blend and opacity are the paint's own inputs. It would not serve modifiers
  either.
- **Removing the node and keeping it aside.** That loses its links, and undo, copies and files
  would have to carry nodes outside the graph.
