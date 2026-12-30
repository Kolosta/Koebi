# The `.koebi` file

Koebi saves documents as `.koebi` files: a binary container of sections, each with its own
checksum, holding the document's graph as keyed records. The design and its reasons are in
[ADR 0031](../adr/0031-koebi-document-file.md); this page is the format itself, version 1, as
`koebi_doc::file` reads and writes it.

Numbers are little-endian. Text is UTF-8. Floats are stored as the bits of their `f64`.

## Container

```text
offset  size  content
     0     8  signature "KOEBI\0\r\n"
     8     2  container version: 1
    10     2  flags: 0
    12     4  section count n (at most 1024)
    16  32·n  section table, one entry per section:
                tag      [u8; 4]
                flags    u32     bit 0: required
                offset   u64     from the start of the file
                length   u64
                CRC-32   u32     of the section's bytes (IEEE 802.3, as PNG)
                reserved u32     0
     …        the sections' bytes, each at an offset that is a multiple of 8, zeros between
```

- **The signature** ends with a carriage return and a line feed: a transfer in text mode changes
  them, and the file is refused as damaged rather than misread.
- **A newer container version** is refused with a message naming it.
- **A tag appearing twice**, an entry pointing past the end, or a count beyond the table's room
  makes the file damaged.
- **A failed checksum** refuses the file when the section is required. Otherwise the section is
  left out and the reader reports it.
- **An unknown section** refuses the file when it is required. Otherwise it is kept and written
  back unchanged.
- **The order of sections** as written: `META`, `GRPH`, `COLL`, `SWAT` (when there are
  swatches), `PZON`, `PREV` (when there is a preview), then the sections kept from the file that
  was read.

## Records

Every section except `PREV` is one record:

```text
record := count u32, field × count
field  := name (u32 length, UTF-8), tag u8, length u32, payload (length bytes)
```

Fields are sorted by name and a name appears once. A reader takes the fields it knows by name
and checks their tags:
- **Unknown fields** (or known ones with another tag) are skipped and reported.
- **Missing fields** take their default.
- **Lengths** come before every payload, so any field can be skipped without knowing its type.

| Tag | Type | Payload |
| --: | --- | --- |
| 1 | bool | one byte, 0 or 1 |
| 2 | int | `i64` |
| 3 | uint | `u64`: ids and counts |
| 4 | float | `f64` bits |
| 5 | text | the UTF-8 bytes |
| 6 | (reserved) | raw bytes, which no field holds yet |
| 7 | record | a nested record |
| 8 | list | a count `u32`, then each record with its length `u32` before it |
| 9 | floats | `f64` bits, as many as the length allows |
| 10 | uints | `u64`s, as many as the length allows |

Enumerations and types are written as stable text ids (`multiply`, `stroke-cap`, `enum:blend-mode`),
never as positions: reordering variants in the code changes no file. An id a reader does not
know leaves the field at its default, with a report.

## Sections

### `META`

| Field | Type | Meaning |
| --- | --- | --- |
| `format` | uint | the format of this record: 1 |
| `application` | text | the version of Koebi that wrote the file |
| `created`, `modified` | uint | seconds since the Unix epoch |
| `name` | text | the document's name |
| `module` | text | the id of the module the document was made in (ADR 0033): empty for the Classic mode, kept as it is when this version does not have the module |
| `units` | text | the unit system lengths are shown and typed in: `metric` (millimetres, the default), `imperial` (inches), `typographic` (points) or `pixel` (96 an inch); lengths are stored in millimetres whatever it is |
| `color-mode` | text | what the colors are made for: `rgb` (screens, the default) or `cmyk` (print) |
| `print-technique` | text | which inks the press lays: `process` (the default), `process-and-spot` or `spot`; older files lack it |

### `GRPH` (required)

| Field | Type | Meaning |
| --- | --- | --- |
| `format` | uint | the format of the graph's records: 13 (12 had no group `Clipped` and `Local layer`, 11 no translation, rotation, scale and pivot in a Transform geometry, 10 no path data `Object`, 9 hid every node's unused sockets unless it showed them, 8 had no live previews shown by node, 7 had no unused sockets shown by node, 6 laid every node unplaced at the origin, 5 had no path object `Arranged` and `Drawing`, 4 no muted nodes, 3 no masks and clips, 2 no object locks, 1 no page `Position` and `Clip`) |
| `next` | uint | the last id given: ids are never given twice, even after removals |
| `graph` | record | `nodes`, `links` and `groups`, three lists |

**A node** (every kind's id, sockets and initial values: [Node kinds](node-kinds.md)):

| Field | Type | Meaning |
| --- | --- | --- |
| `id` | uint | unique in its graph |
| `kind` | text | the kind's id: `koebi.object.path`, `koebi.group` for a use of a node group, `koebi.group.input` and `koebi.group.output` inside one |
| `name` | text | its name |
| `position` | floats | written only when someone placed the node: its place in the Node Graph, x and y; absent, the editor lays it out automatically |
| `sockets` | record | `inputs` and `outputs`: lists of `name` and `type` (`float`, `enum:blend-mode`…), so that a reader that does not know the kind keeps the node |
| `inputs` | record | the value of each unlinked input, by socket name: a bool, an int, a float, floats (2 for a vector, 4 for a linear color with straight alpha, 6 for an affine transform), text, a variant id, or a path record |
| `settings` | record | the kind's structured settings, when it has any: a path (`path`), a stroke's `dashes`, `repeats` and `marks`, an instanced fill's `elements` and `lines`, a Merge's `entries` (`link`, `blend`, `opacity`, `visible`), an object's `parent-inverse` and, when set, its locks (`lock-location`, `lock-rotation`, `lock-scale`), a Swatch node's `swatch` (absent for none) and `color`, the color it gives |
| `group` | uint | for `koebi.group`: the node group it uses |
| `muted` | bool | written only when set: the node is muted, its outputs giving its input of their type or nothing (ADR 0034) |
| `unused-hidden` | bool | written only when set: the Node Graph hides the node's unused sockets, which it shows otherwise (ADR 0040); kept for a kind the reader does not know |
| `unused-shown` | bool | formats 8 and 9 only, written only when set: the Node Graph showed the node's unused sockets, which it hid otherwise (ADR 0035) |
| `preview-shown` | bool | written only when set: the Node Graph shows a live preview above the node's rows (ADR 0037); kept for a kind the reader does not know |

**A link:** `id`, `from` (node) and `output` (socket name), `to` (node) and `input` (socket name),
and `order`, its place among the links into a multi-input. A pass-through output, which carries
an input's value as it resolves, is named after that input.

**A node group:** `id`, `name`, `interface` (`inputs` and `outputs`, each socket with a `name`,
a `type` and a `quantity`), and its own `graph`, with the same three lists.

**A path:** `subpaths`, each with `closed`, `spline` (`bezier`, `poly` or `nurbs`, with `order`,
`endpoint` and `bezier` knots), and `anchors`: `position`, the handles `in` and `out` relative to
it (absent for none), `kind` (`corner`, `smooth`, `symmetric`, `auto`, `vector`), `weight`,
`junction` (absent for none): anchors of one path with the same junction number are one point,
where a branch grows from a curve; and `hidden` (absent when shown), what Edit mode hides. The
handles of `auto` and `vector` anchors follow from their neighbours; they are written as they
are, so that a reader that does not know these kinds draws the same curve. A reader that does
not know junctions draws the same too: their members are written where they lie.

### `COLL`

`collections`: a list of `id`, `name`, `color` (`none`, `red`… `brown`), `visible`,
`selectable`, `parent` (absent at the top) and `members` (uints, node ids).

### `SWAT`

`swatches`, in their order: a list of `id`, `name` and `color` (4 floats, a linear color with
straight alpha). A Swatch node names its swatch by id and keeps its color, which it gives; the
color inputs following the swatch keep it too, as their own values, which a reader that does not
know Swatch nodes shows. Read, a node takes its swatch's color; one naming a swatch that is not
there (its section damaged) keeps its color and follows none, and a swatch whose color cannot be
read takes the color its first node kept (black without one), both reported.

### `PZON`

`zone`: `first-page` (the default), `page` with a `page` node id, or `rect` with `rect`, four
floats in document units (`x0`, `y0`, `x1`, `y1`).

### `PREV`

A PNG, not a record: the preview, read without the rest of the file by a thumbnailer
(`koebi_doc::file::read_preview`).

### `VIEW`

Reserved for per-document session data. This version does not write it and keeps it as any
unknown section.

## Reading

`koebi_doc::file::read` checks everything before handing a document over. What it cannot use,
it reports as an `Issue` while the document still opens:

- **Refused:** a file that is not a Koebi document, is truncated, has a damaged required
  section, holds an id twice, or uses a node group it does not hold.
- **Skipped and reported:** unknown fields, unknown variant ids (the default is kept), links whose
  nodes or sockets are gone, collection members that are not nodes, damaged optional sections.
- **Unknown node kinds** become opaque nodes. They keep their sockets, links and every field,
  evaluate to nothing, and are written back unchanged but for what every node has and the Node
  Graph edits: their place, whether they hide their unused sockets, and the live preview they
  show.
- **Older graph formats** are migrated record by record, by kind, as they are read
  (`content::MIGRATIONS`; none yet). An input a record lacks takes its initial value: format 1's
  pages, without `Position` and `Clip`, lie at the origin and do not clip, as they did. A setting
  a record lacks takes its default: objects of formats 1 and 2 have nothing locked. Objects of
  formats 1 to 3, without the inputs of masks and clips (format 4), clip nothing and have no
  masks, and their groups do not clip to their first child. Nodes of formats 1 to 4 are not
  muted (format 5). A kind that cannot be muted ignores `muted`, reported as a skipped field.
  Every node of formats 1 to 6 lay at the origin, where no one placed it: a node there reads
  as unplaced (format 7). Nodes of formats 1 to 7 hide their unused sockets (format 8), and
  nodes of formats 1 to 8 show no live preview (format 9). Nodes of formats 1 to 9 hide their
  unused sockets unless they have `unused-shown` (format 10, where a node shows them unless it
  has `unused-hidden`). A Path Data of formats 1 to 10, without `Object`, gives its own points
  (format 11), and a Transform geometry of formats 1 to 11, without a translation, a rotation, a
  scale and a pivot of its own, moves by its `Transform` alone (format 12). A group of formats 1
  to 12, without `Clipped`, clips no object (format 13).

A document just opened has nothing to undo and is unchanged.

## Writing

Nodes, links and groups are written sorted by id, fields by name, floats by their bits: the same
content always gives the same bytes.

## In the application

- **Commands:** File › New (Ctrl+N), New from Preset, New in Module, Open… (Ctrl+O), Open
  Recent, Save (Ctrl+S) and Save As… (Ctrl+Shift+S); Command takes Ctrl's place on Apple
  systems. Open and Save As show the system's file dialogs; a name chosen without the extension
  gets `.koebi`.
- **A new document** has one page at the origin: A4 landscape in millimetres for screens, the
  size chosen on the splash screen, or the page, units and color mode its module starts with.
  *New* keeps the workspace and the module of the document it replaces; *New from Preset* and
  the splash screen's presets also replace the main window's workspace with a
  [workspace preset](editors.md#workspace-presets), *New in Module* and the splash screen's
  modules with the module's own.
- **Modules** (ADR 0033): the document's file keeps the module it was made in, and opening it
  restores it. The status bar shows the module's icon and name before the version, its
  version and what it is for in a tooltip. What the module pins (IOF: the CMYK color mode)
  shows disabled in *Properties › Document*, saying why, while the document holds the
  module's value. A document of a module this version does not have opens without it, a
  message saying so, and keeps the module's id when saved.
- **The splash screen** (ADR 0033) floats over the main window at launch (Settings › General ›
  *Show the splash screen at launch*, on by default; not when a document is opened from the
  command line) and from the application's menu, under the logo at the start of the bar. Its
  band shows the logo, the name and the version. *New File* lists the presets, each with its
  icon and what it is for; *Page Size* gives the page of the document they start: the sizes
  of *Resize*, or a width and height typed in millimetres (*Custom Size*). *Modules*, below,
  lists the modules, each with its icon and what it is for: each starts its own page, in its
  own workspace. *Recent Files*
  lists the recent documents, the pinned ones first: each with its preview (the page it was
  saved with, read from its file on a thread of its own at the size it shows at, and again once
  saved anew, then uploaded into an atlas of the window; its icon until then, or without one),
  its name, when it was saved (in the system's local time; in the order and clock of Windows'
  regional settings, ISO 8601 on a 24-hour clock on the other systems, whose preference SDL
  cannot read; left out where it does not fit whole beside the name) and its folder, its whole
  path in a tooltip. Each file is looked at once when the splash screen opens, and again
  whenever the list changes, wherever it was changed. Choosing one opens it; one whose file was
  not found shows greyed, and choosing it asks where the file is now. The row highlighted shows
  its buttons: pin or unpin, remove from the list; *Clear*, at the end of the section's title,
  forgets those not pinned. Its links open the repository and the documentation in the
  system's browser. In a window with room for them, New File and Modules make a column beside
  Recent Files, the list scrolling on its own; otherwise they follow each other. The arrows
  move through its rows (the presets, the modules, the recent documents, the links), Enter
  runs the one highlighted; Escape
  or a press outside closes it, its list's edits do not, and while it shows, nothing behind it
  reacts. It scrolls in a window too small for it.
- **Changes:** before New, Open, a recent document or quitting replaces a document with changes,
  a dialog asks to save them: Save (Enter), Don't Save, or Cancel (Escape). Saving a document
  that has no file yet asks where first, then goes on.
- **Writing:** into `<file>.tmp` beside the document, flushed to the disk, then renamed into
  place. The previous version becomes `<file>.bak` while Settings › General › *Keep the
  previous version when saving* is on (the default).
- **Recent documents:** the last ten opened or saved, and up to ten more pinned, kept first in
  the order they were pinned (opening one does not move it), in the data directory
  (`files.txt`). File › Open Recent lists them, the pinned ones marked. One whose file was not
  found stays in the list, greyed on the splash screen, until it is located again (it keeps
  its place and its pin) or removed; the menu still offers it, and opening it looks again.
  Clearing the list (Open Recent › Clear Recent, Settings › General, the splash screen)
  forgets the documents not pinned. Open and Save As start in the folder of the document last
  opened or saved, when it is still there.
- **The preview:** each save draws the preview zone with the canvas, its longest side 512 px,
  in the next frames of the main window: the drawing and its copy to the host are recorded
  into a frame, and read once that frame's submission has completed, never waiting for the
  GPU. The pixels (linear light, premultiplied) become 8-bit sRGB with straight alpha, encoded
  by `koebi-image`. Without a frame (a minimized window), the file is written with its previous
  preview after a few iterations.
- **The preview zone:** the Viewport's context menu (a right click on the canvas) holds
  *Define Preview ▸ Whole Page* and *Zone…*. *Zone…* starts the zone tool: a rectangle seeded
  with the document's zone or 60 % of the page, the rest shaded; its inside moves it, its eight
  handles resize it, Enter keeps it and Escape leaves the zone as it was. A new zone is a
  change of the document, saved with it.
- **Command line:** `koebi file.koebi` opens the document, as the systems' "Open with" do.
  `koebi --thumbnail file.koebi out.png 256` writes the preview shrunk to fit 256 pixels
  (averaged, weighted by alpha), without a window or a display, and fails for a file without
  a preview.
- **The systems:** a `.koebi` file dropped on a window, or opened with Koebi from a file manager,
  opens the same way; each system knows the type ([platforms](platforms.md#documents-in-the-system)).
- **Reports:** what could not be read, or why a file could not be opened or saved, shows in the
  Info editor.

## Tests

- **Round trips:** byte for byte, and to the same evaluated programs.
- **Damage:** a file cut at every byte, and with each bit of every byte flipped, is refused or
  partly read with a report; it never panics.
- **Newer files:** unknown fields, kinds and sections are read and written back.
- **Older files:** a migration by kind is applied.
- **Kept samples:** every version of the format keeps a sample in `crates/koebi-doc/tests/files/`
  that must still open to its document. `KOEBI_BLESS=1` writes the current version's sample when
  it is missing; an older sample is never written again.
