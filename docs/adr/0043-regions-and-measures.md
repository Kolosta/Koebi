# 0043. What paints cover is geometry, and what is measured on geometry is read by the editors

- Status: Accepted
- Date: 2026-12-30
- Deciders: @Kolosta

## Context

A paint turns a geometry into something drawn, and nothing turned it back: the outline of a
stroke could not be cut by another path, offset, or drawn with other paints. A geometry gave no
value either, so nothing could be placed at its corner or sized by its length. #520 asks for
both, live: when the stroke's width changes, so does the geometry made from it.

Two decisions stand in the way.

- **The editors read places from the graph alone** (`transforms::input_value`, a walk along
  links that allocates nothing). [ADR 0042](0042-object-inputs.md) left bounds out for that
  reason: an object placed by them would show its handles away from where it is drawn.
- **Cycles run along links and references.** An object also lies in the space of the object
  holding it, its group, which no link shows. ADR 0042 counted that edge for references only,
  because nothing but Object Info turned a transform into a location. A measure does too: a
  group could be placed by the corner of its own member, through links alone.

## Decision

**A paint's region is geometry that nodes give, computed as evaluation draws the paint. A value
measured on geometry is evaluated, by an evaluator the graph keeps for whoever reads it.**

### The nodes

- **Paint to Geometry** (`koebi.geometry.from_paint`, family Geometry) gives what a paint covers
  of a geometry:
  - a fill gives what its rule fills;
  - a stroke gives its outline, with its joins, caps and dashes, opened by its gaps, joined by
    what its repeats and marks draw, and cut by what they erase. What only fades it leaves it
    covered: a region has no opacity.
- **Object to Geometry** (`koebi.geometry.from_object`, family Geometry) gives what the paints of
  an object cover, by a reference to it: its *Strokes* by default, its *Fills*, or *All*. In its
  own space by default, or the world's. A group gives its members' regions, an instance its
  source's. A muted paint covers nothing. Its masks, its clip and its instancing chain are left
  out, as Object Info leaves them out of its geometry.
- **Geometry Info** (`koebi.value.geometry_info`, family Value) measures a geometry: *Min*, *Max*,
  *Size* and *Center* of its bounds, *Length*, the *Area* its *Fill rule* fills, how many *Points*
  and *Subpaths* it has. Nothing measures zero.

A region is made of loops that neither overlap nor cross, each turning the same way around what
it encloses: whatever rule reads it, it is the same region.

**Three paints have no region of their own**, and give no geometry:

- a stroke measured in the view's pixels, which covers another region at each zoom;
- a pattern and an instanced fill, which draw objects over a region.

The link giving Paint to Geometry one of them stays valid: its sockets agree, and a stroke covers
a region again as soon as its units change. The Node Graph draws it in the error color all the
same, and its tooltip says why it gives nothing (`ops::uncovered`).

### Cycles

- An object without a parent of its own reads the world transform of the object holding it (its
  group, the object it is clipped into, the one it masks). **That edge counts as a link that came
  before every link**, for `Graph::statuses` and `Graph::reached_from`, whatever reads the object.
- An object whose Parent link is invalid lies in its holder's space after all. The statuses are
  worked out again with that edge, until none is missing.
- So a link that would place a group by what its members give in the world is invalid, and so is
  the parent of a group that lies under it. By what they give in their own space it is valid.
- The layer an object gives in its own space reads its placement for what it clips and its masks
  alone, which lie in the world. With neither, showing it elsewhere reads nothing of where it lies:
  the holder's edge, counted for every object, closes no cycle there.
- **An operation that would leave a link closing a cycle that closed none is refused**, whichever
  link that is: moving an object in a group, clearing its parent, releasing or ungrouping it, when
  a measure of it places the group it would lie in. **What takes something away is never
  refused**: deleting a parent, or removing its link in the Node Graph. The link that closes the
  cycle then stays, invalid and shown so.

### Values measured on geometry

- `transforms::input_value` and `transforms::world` walk the graph as before. **A walk that meets
  Geometry Info is given up, and the value evaluated** by an `Evaluator` that the graph keeps
  (`eval::reader`): made when first asked, brought up to date by the graph's own revisions, never
  copied with the graph nor compared.
- A graph where no place is measured keeps none, and its reads cost what they did.
- Asked again while nothing changed, such a value allocates nothing.
- What evaluation keeps of an object it refers to (its place, its regions) follows the links: an
  object going to another holder, by an operation or by a link moved in the Node Graph, and what a
  hidden group holds are read again when the structure changes.
- **A region is worked out once**, in its object's own space, for as long as its geometry and what
  of its paint covers it stay the same. A paint's color, its opacity or the object's place change
  no region, and moving an object computes none again.
- The graph of a node group read by itself does not know what enters the group: what it measures
  is nothing there.

### Clusters

A Paint to Geometry or a Geometry Info reading an object's paint or path does not share it: the
object stays canonical (ADR 0028, *Customized clusters*), and *Reset to Automatic* does not take
its paint away from the region.

### Files

These are new kinds, in graph format 13. A version that does not know them keeps them as opaque
nodes.

## Consequences

- An object placed or sized by a measure shows its handles where it is drawn, and its fields show
  the value evaluation uses.
- A document that places objects by measures evaluates what they read twice, once for the canvas
  and once for the editors, after each change that reaches it.
- A group whose parent is one of its members, which a file could hold, now has an invalid link in
  place of a loop cut short while drawing.
- *Outline to Object* and *Fill to Object* can make a live object from what another draws.

## Alternatives considered

- **The editors read places from the canvas's evaluator.** Every operation would need it at hand,
  up to date in the middle of a transaction, and a document read without a canvas (a file being
  written, a test) would have none.
- **The walk computes geometry itself.** It would be a second evaluation of every geometry node,
  to keep in step with the first.
- **A measure that places nothing.** Only the values an object's place cannot take would be
  offered; placing one object against another is what measures are for.
- **Inputs on Object Info for the paints' region.** It gives what an object *is*; a region is
  computed from it, at a cost its other outputs do not have.
