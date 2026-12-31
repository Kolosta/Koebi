# Node kinds

Every node kind the document knows (ADR 0028), by family, with the ids a `.koebi` file stores
for it (ADR 0031): its kind id, its sockets' names and types, and the value each input takes
when a node is made. Inputs marked *several links* take an ordered list of links; inputs
*passed through* have an output of the same name that carries their resolved value. Numbers
are as files store them: lengths in millimetres, angles in radians, percentages as shares (1 is
100 %), colors in linear light with straight alpha.

This page is written from the code by `crates/koebi-doc/src/file/reference.rs`, whose test fails
while the two differ: after changing a kind, run `KOEBI_BLESS=1 cargo test -p koebi-doc
reference` (or `cargo xtask bless`) and commit the page.

## Document

### Document (`koebi.document.output`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Pages | `layer` | none (links only) | several links |

## Pages

### Page (`koebi.page`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Size | `vector` | `(297, 210)` | length, passed through |
| Background | `color` | linear `(1, 1, 1, 1)` | passed through |
| Content | `layer` | none (links only) |  |
| Position | `vector` | `(0, 0)` | length, passed through |
| Clip | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Page | `layer` |

## Objects

### Path object (`koebi.object.path`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Paints | `paint` | none (links only) | several links |
| Location | `vector` | `(0, 0)` | length, passed through |
| Rotation | `float` | `0` | angle, passed through |
| Scale | `vector` | `(1, 1)` | passed through |
| Parent | `transform` | identity |  |
| Opacity | `float` | `1` | percent |
| Visible | `bool` | `true` |  |
| Clipped | `layer` | none (links only) |  |
| Masks | `coverage` | none (links only) | several links |
| Arranged | `layer` | none (links only) |  |

| Output | Type |
| --- | --- |
| Layer | `layer` |
| Local layer | `layer` |
| World geometry | `geometry` |
| Local geometry | `geometry` |
| World transform | `transform` |
| Drawing | `layer` |

### Group object (`koebi.object.group`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Content | `layer` | none (links only) |  |
| Location | `vector` | `(0, 0)` | length, passed through |
| Rotation | `float` | `0` | angle, passed through |
| Scale | `vector` | `(1, 1)` | passed through |
| Parent | `transform` | identity |  |
| Opacity | `float` | `1` | percent |
| Visible | `bool` | `true` |  |
| Clipped | `layer` | none (links only) |  |
| Masks | `coverage` | none (links only) | several links |
| Clip | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Layer | `layer` |
| Local layer | `layer` |
| World transform | `transform` |

### Instance object (`koebi.object.instance`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Source | `layer` | none (links only) |  |
| Location | `vector` | `(0, 0)` | length, passed through |
| Rotation | `float` | `0` | angle, passed through |
| Scale | `vector` | `(1, 1)` | passed through |
| Parent | `transform` | identity |  |
| Opacity | `float` | `1` | percent |
| Visible | `bool` | `true` |  |
| Clipped | `layer` | none (links only) |  |
| Masks | `coverage` | none (links only) | several links |

| Output | Type |
| --- | --- |
| Layer | `layer` |
| World transform | `transform` |

## Geometry

### Path data (`koebi.geometry.path`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Object | `object` | no object |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Rectangle (`koebi.geometry.rectangle`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Size | `vector` | `(100, 100)` | length, passed through |
| Corner radius | `float` | `0` | length, passed through |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Ellipse (`koebi.geometry.ellipse`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Radii | `vector` | `(50, 50)` | length, passed through |
| Exact | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Polygon (`koebi.geometry.polygon`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Radius | `float` | `50` | length, passed through |
| Sides | `int` | `6` | passed through |
| Rotation | `float` | `0` | angle |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Paint to Geometry (`koebi.geometry.from_paint`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Paint | `paint` | none (links only) |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Object to Geometry (`koebi.geometry.from_object`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Object | `object` | no object |  |
| Paints | `enum:object-paints` | `strokes` |  |
| Space | `enum:object-space` | `local` |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Transform geometry (`koebi.geometry.transform`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Translation | `vector` | `(0, 0)` | length |
| Rotation | `float` | `0` | angle |
| Scale | `vector` | `(1, 1)` |  |
| Pivot | `vector` | `(0, 0)` | length |
| Transform | `transform` | identity |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Translate geometry (`koebi.geometry.translate`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Translation | `vector` | `(0, 0)` | length |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Rotate geometry (`koebi.geometry.rotate`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Angle | `float` | `0` | angle |
| Pivot | `vector` | `(0, 0)` | length |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Scale geometry (`koebi.geometry.scale`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Scale | `vector` | `(1, 1)` |  |
| Pivot | `vector` | `(0, 0)` | length |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Boolean (`koebi.geometry.boolean`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Operand | `geometry` | none (links only) |  |
| Operation | `enum:boolean-op` | `subtract` |  |
| Fill rule | `enum:fill-rule` | `non-zero` |  |
| Space | `transform` | identity |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

### Offset (`koebi.geometry.offset`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Distance | `float` | `5` | length |
| Join | `enum:stroke-join` | `round` |  |
| Miter limit | `float` | `4` |  |
| Fill rule | `enum:fill-rule` | `non-zero` |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |

## Instancing

### Array (`koebi.instancing.array`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Layer | `layer` | none (links only) |  |
| Mode | `enum:array-mode` | `line` |  |
| Count | `int` | `3` |  |
| Step | `transform` | move by `(110, 0)` |  |
| Line | `enum:array-line` | `relative` |  |
| Relative offset | `vector` | `(1, 0)` |  |
| Offset | `vector` | `(110, 0)` | length |
| End | `vector` | `(220, 0)` | length |
| Spin | `float` | `0` | angle |
| Growth | `vector` | `(1, 1)` |  |
| Radius | `float` | `100` | length |
| Spread | `enum:array-spread` | `full` |  |
| Sweep | `float` | `3.141592653589793` | angle |
| Angle | `float` | `0.5235987755982989` | angle |
| Align | `bool` | `true` |  |

| Output | Type |
| --- | --- |
| Layer | `layer` |

### Along Path (`koebi.instancing.along_path`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Layer | `layer` | none (links only) |  |
| Path | `geometry` | none (links only) |  |
| Content | `layer` | none (links only) |  |
| Distribution | `enum:along-distribution` | `count` |  |
| Count | `int` | `5` |  |
| Spacing | `float` | `20` | length |
| Gap | `float` | `5` | length |
| Density | `float` | `5` |  |
| Align | `bool` | `true` |  |
| Rotation | `float` | `0` | angle |
| Scale | `float` | `1` |  |
| Side | `enum:along-side` | `center` |  |
| Offset | `float` | `0` | length |
| Group count | `int` | `1` |  |
| Group pitch | `float` | `10` | length |
| Phase | `float` | `0` | length |
| Start trim | `float` | `0` | length |
| End trim | `float` | `0` | length |
| Blend mode | `enum:blend-mode` | `normal` |  |
| Opacity | `float` | `1` | percent |

| Output | Type |
| --- | --- |
| Layer | `layer` |

## Paints

### Fill (`koebi.paint.fill`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(0, 0, 0, 1)` | passed through |
| Opacity | `float` | `1` | percent, passed through |
| Fill rule | `enum:fill-rule` | `non-zero` |  |
| Blend mode | `enum:blend-mode` | `normal` |  |

| Output | Type |
| --- | --- |
| Paint | `paint` |

### Pattern Fill (`koebi.paint.pattern_fill`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Motif | `layer` | none (links only) |  |
| Spacing | `vector` | `(40, 40)` | length |
| Phase | `vector` | `(0, 0)` | length |
| Rotation | `float` | `0` | angle |
| Motif rotation | `float` | `0` | angle |
| Scale | `float` | `1` |  |
| Clip | `enum:pattern-clip` | `bounds` |  |
| Anchor | `enum:pattern-anchor` | `object` |  |
| Opacity | `float` | `1` | percent |
| Blend mode | `enum:blend-mode` | `normal` |  |

| Output | Type |
| --- | --- |
| Paint | `paint` |

### Instanced Fill (`koebi.paint.instanced_fill`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(0, 0, 0, 1)` | passed through |
| Layout | `enum:instanced-layout` | `grid` |  |
| Triangular | `bool` | `false` |  |
| Spacing | `vector` | `(24, 24)` | length |
| Axis angles | `vector` | `(0, 1.5707963267948966)` | angle |
| Scatter | `enum:scatter-mode` | `distance` |  |
| Count | `int` | `200` |  |
| Least distance | `float` | `8` | length |
| Most distance | `float` | `24` | length |
| Avoid collisions | `bool` | `true` |  |
| Position jitter | `float` | `0` | length |
| Rotation jitter | `float` | `0` | angle |
| Seed | `int` | `1` |  |
| Rotation | `float` | `0` | angle |
| Clip | `enum:pattern-clip` | `contour` |  |
| Anchor | `enum:pattern-anchor` | `object` |  |
| Opacity | `float` | `1` | percent |
| Blend mode | `enum:blend-mode` | `normal` |  |

| Output | Type |
| --- | --- |
| Paint | `paint` |

### Stroke (`koebi.paint.stroke`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(0, 0, 0, 1)` | passed through |
| Opacity | `float` | `1` | percent, passed through |
| Width | `float` | `1` | length, passed through |
| Align | `enum:stroke-align` | `center` |  |
| Offset | `float` | `0.5` | percent |
| Cap | `enum:stroke-cap` | `butt` |  |
| Cap tilt | `float` | `0` | angle |
| Taper length | `float` | `0` | length |
| Join | `enum:stroke-join` | `miter` |  |
| Miter limit | `float` | `4` |  |
| Blend mode | `enum:blend-mode` | `normal` |  |
| Units | `enum:stroke-units` | `document` |  |

| Output | Type |
| --- | --- |
| Paint | `paint` |

## Composition

### Merge (`koebi.composition.merge`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Layers | `layer` | none (links only) | several links |

| Output | Type |
| --- | --- |
| Layer | `layer` |

### Blend (`koebi.composition.blend`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Backdrop | `layer` | none (links only) |  |
| Source | `layer` | none (links only) |  |
| Mode | `enum:blend-mode` | `normal` |  |
| Opacity | `float` | `1` | percent |
| Isolate | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Layer | `layer` |

### Mask (`koebi.composition.mask`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Content | `layer` | none (links only) |  |
| Coverage | `coverage` | none (links only) |  |
| Invert | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Layer | `layer` |

### Coverage (`koebi.composition.coverage`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Fill rule | `enum:fill-rule` | `non-zero` |  |

| Output | Type |
| --- | --- |
| Coverage | `coverage` |

### Layer coverage (`koebi.composition.layer_coverage`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Layer | `layer` | none (links only) |  |

| Output | Type |
| --- | --- |
| Coverage | `coverage` |

## Values

### Color (`koebi.value.color`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(1, 1, 1, 1)` | passed through |

### Swatch (`koebi.value.swatch`)

| Output | Type |
| --- | --- |
| Color | `color` |

### Float (`koebi.value.float`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Value | `float` | `0` | passed through |

### Vector (`koebi.value.vector`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Vector | `vector` | `(0, 0)` | passed through |

### Transform (`koebi.value.transform`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Location | `vector` | `(0, 0)` | length |
| Rotation | `float` | `0` | angle |
| Scale | `vector` | `(1, 1)` |  |

| Output | Type |
| --- | --- |
| Transform | `transform` |

### Object Info (`koebi.value.object_info`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Object | `object` | no object |  |
| Space | `enum:object-space` | `local` |  |

| Output | Type |
| --- | --- |
| Geometry | `geometry` |
| Transform | `transform` |
| Location | `vector` |
| Rotation | `float` |
| Scale | `vector` |
| Layer | `layer` |

### Geometry Info (`koebi.value.geometry_info`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Geometry | `geometry` | none (links only) |  |
| Fill rule | `enum:fill-rule` | `non-zero` |  |

| Output | Type |
| --- | --- |
| Min | `vector` |
| Max | `vector` |
| Size | `vector` |
| Center | `vector` |
| Length | `float` |
| Area | `float` |
| Points | `int` |
| Subpaths | `int` |

### Integer (`koebi.value.int`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Integer | `int` | `0` | passed through |

### Boolean (`koebi.value.bool`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Boolean | `bool` | `false` | passed through |

### Angle (`koebi.value.angle`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Angle | `float` | `0` | angle, passed through |

### Length (`koebi.value.length`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Length | `float` | `10` | length, passed through |

### String (`koebi.value.string`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| String | `text` | `""` | passed through |

### Random Value (`koebi.value.random.float`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Min | `float` | `0` |  |
| Max | `float` | `1` |  |
| Seed | `int` | `0` |  |

| Output | Type |
| --- | --- |
| Value | `float` |

### Random Value (`koebi.value.random.int`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Min | `int` | `0` |  |
| Max | `int` | `100` |  |
| Seed | `int` | `0` |  |

| Output | Type |
| --- | --- |
| Value | `int` |

### Random Value (`koebi.value.random.vector`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Min | `vector` | `(0, 0)` |  |
| Max | `vector` | `(1, 1)` |  |
| Seed | `int` | `0` |  |

| Output | Type |
| --- | --- |
| Value | `vector` |

### Random Value (`koebi.value.random.bool`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Probability | `float` | `0.5` | percent |
| Seed | `int` | `0` |  |

| Output | Type |
| --- | --- |
| Value | `bool` |

## Math

### Math (`koebi.math.math`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:math-operation` | `add` |  |
| A | `float` | `0.5` |  |
| B | `float` | `0.5` |  |
| C | `float` | `0.5` |  |
| Clamp | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Value | `float` |

### Vector Math (`koebi.math.vector`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:vector-math-operation` | `add` |  |
| A | `vector` | `(0, 0)` |  |
| B | `vector` | `(0, 0)` |  |
| Scale | `float` | `1` |  |
| Angle | `float` | `0` | angle |

| Output | Type |
| --- | --- |
| Vector | `vector` |
| Value | `float` |

### Map Range (`koebi.math.map_range`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Mode | `enum:map-range-mode` | `linear` |  |
| Value | `float` | `1` |  |
| From min | `float` | `0` |  |
| From max | `float` | `1` |  |
| To min | `float` | `0` |  |
| To max | `float` | `1` |  |
| Steps | `int` | `4` |  |
| Clamp | `bool` | `true` |  |

| Output | Type |
| --- | --- |
| Result | `float` |

### Clamp (`koebi.math.clamp`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Mode | `enum:clamp-mode` | `min-max` |  |
| Value | `float` | `1` |  |
| Min | `float` | `0` |  |
| Max | `float` | `1` |  |

| Output | Type |
| --- | --- |
| Result | `float` |

### Mix (`koebi.math.mix.float`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Factor | `float` | `0.5` | percent |
| A | `float` | `0` |  |
| B | `float` | `1` |  |
| Clamp factor | `bool` | `true` |  |

| Output | Type |
| --- | --- |
| Result | `float` |

### Mix (`koebi.math.mix.vector`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Factor | `float` | `0.5` | percent |
| A | `vector` | `(0, 0)` |  |
| B | `vector` | `(1, 1)` |  |
| Clamp factor | `bool` | `true` |  |

| Output | Type |
| --- | --- |
| Result | `vector` |

### Mix (`koebi.math.mix.color`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Blend mode | `enum:blend-mode` | `normal` |  |
| Factor | `float` | `0.5` | percent |
| A | `color` | linear `(0, 0, 0, 1)` |  |
| B | `color` | linear `(1, 1, 1, 1)` |  |
| Clamp factor | `bool` | `true` |  |
| Clamp result | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Result | `color` |

## Conversions

### Combine XY (`koebi.convert.combine_xy`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| X | `float` | `0` |  |
| Y | `float` | `0` |  |

| Output | Type |
| --- | --- |
| Vector | `vector` |

### Separate XY (`koebi.convert.separate_xy`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Vector | `vector` | `(0, 0)` |  |

| Output | Type |
| --- | --- |
| X | `float` |
| Y | `float` |

### Float to Integer (`koebi.convert.float_to_int`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Rounding | `enum:rounding` | `round` |  |
| Value | `float` | `0` |  |

| Output | Type |
| --- | --- |
| Integer | `int` |

### Combine RGB (`koebi.convert.combine_rgb`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Red | `float` | `0` |  |
| Green | `float` | `0` |  |
| Blue | `float` | `0` |  |
| Opacity | `float` | `1` | percent |

| Output | Type |
| --- | --- |
| Color | `color` |

### Separate RGB (`koebi.convert.separate_rgb`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(1, 1, 1, 1)` |  |

| Output | Type |
| --- | --- |
| Red | `float` |
| Green | `float` |
| Blue | `float` |
| Opacity | `float` |

### Combine HSV (`koebi.convert.combine_hsv`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Hue | `float` | `0` | angle |
| Saturation | `float` | `1` | percent |
| Brightness | `float` | `1` | percent |
| Opacity | `float` | `1` | percent |

| Output | Type |
| --- | --- |
| Color | `color` |

### Separate HSV (`koebi.convert.separate_hsv`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(1, 1, 1, 1)` |  |

| Output | Type |
| --- | --- |
| Hue | `float` |
| Saturation | `float` |
| Brightness | `float` |
| Opacity | `float` |

### Combine OKLCH (`koebi.convert.combine_oklch`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Lightness | `float` | `0.7` | percent |
| Chroma | `float` | `0.15` |  |
| Hue | `float` | `0` | angle |
| Opacity | `float` | `1` | percent |

| Output | Type |
| --- | --- |
| Color | `color` |

### Separate OKLCH (`koebi.convert.separate_oklch`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Color | `color` | linear `(1, 1, 1, 1)` |  |

| Output | Type |
| --- | --- |
| Lightness | `float` |
| Chroma | `float` |
| Hue | `float` |
| Opacity | `float` |

## Logic

### Boolean Math (`koebi.logic.boolean`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:boolean-math-operation` | `and` |  |
| A | `bool` | `false` |  |
| B | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Boolean | `bool` |

### Compare (`koebi.logic.compare.float`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:compare-operation` | `less-than` |  |
| A | `float` | `0` |  |
| B | `float` | `0` |  |
| Epsilon | `float` | `0.001` |  |

| Output | Type |
| --- | --- |
| Result | `bool` |

### Compare (`koebi.logic.compare.int`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:compare-operation` | `less-than` |  |
| A | `int` | `0` |  |
| B | `int` | `0` |  |

| Output | Type |
| --- | --- |
| Result | `bool` |

### Compare (`koebi.logic.compare.vector`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:compare-operation` | `less-than` |  |
| Mode | `enum:vector-compare-mode` | `element-wise` |  |
| A | `vector` | `(0, 0)` |  |
| B | `vector` | `(0, 0)` |  |
| C | `float` | `0` |  |
| Angle | `float` | `0` | angle |
| Epsilon | `float` | `0.001` |  |

| Output | Type |
| --- | --- |
| Result | `bool` |

### Compare (`koebi.logic.compare.color`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Operation | `enum:color-compare-operation` | `equal` |  |
| A | `color` | linear `(0, 0, 0, 1)` |  |
| B | `color` | linear `(1, 1, 1, 1)` |  |
| Epsilon | `float` | `0.001` |  |

| Output | Type |
| --- | --- |
| Result | `bool` |

### Switch (`koebi.logic.switch.float`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `float` | `0` |  |
| True | `float` | `0` |  |

| Output | Type |
| --- | --- |
| Output | `float` |

### Switch (`koebi.logic.switch.int`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `int` | `0` |  |
| True | `int` | `0` |  |

| Output | Type |
| --- | --- |
| Output | `int` |

### Switch (`koebi.logic.switch.bool`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `bool` | `false` |  |
| True | `bool` | `false` |  |

| Output | Type |
| --- | --- |
| Output | `bool` |

### Switch (`koebi.logic.switch.vector`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `vector` | `(0, 0)` |  |
| True | `vector` | `(0, 0)` |  |

| Output | Type |
| --- | --- |
| Output | `vector` |

### Switch (`koebi.logic.switch.color`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `color` | linear `(0, 0, 0, 1)` |  |
| True | `color` | linear `(0, 0, 0, 1)` |  |

| Output | Type |
| --- | --- |
| Output | `color` |

### Switch (`koebi.logic.switch.transform`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `transform` | identity |  |
| True | `transform` | identity |  |

| Output | Type |
| --- | --- |
| Output | `transform` |

### Switch (`koebi.logic.switch.geometry`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `geometry` | none (links only) |  |
| True | `geometry` | none (links only) |  |

| Output | Type |
| --- | --- |
| Output | `geometry` |

### Switch (`koebi.logic.switch.paint`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `paint` | none (links only) |  |
| True | `paint` | none (links only) |  |

| Output | Type |
| --- | --- |
| Output | `paint` |

### Switch (`koebi.logic.switch.layer`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `layer` | none (links only) |  |
| True | `layer` | none (links only) |  |

| Output | Type |
| --- | --- |
| Output | `layer` |

### Switch (`koebi.logic.switch.coverage`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Switch | `bool` | `false` |  |
| False | `coverage` | none (links only) |  |
| True | `coverage` | none (links only) |  |

| Output | Type |
| --- | --- |
| Output | `coverage` |

## Inspection

### Preview (`koebi.inspection.preview`)

| Input | Type | Initial value | Notes |
| --- | --- | --- | --- |
| Value | `any` | none (links only) |  |
