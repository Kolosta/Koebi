# 0038. Extensions: add-ons add to Koebi, modules specialize it, and every document opens in every module

- Status: Accepted
- Date: 2026-12-28
- Deciders: @Kolosta
- Supersedes: the *Modules* part of [ADR 0033](0033-modules-and-splash-screen.md); its splash
  screen and its workspaces stand.

## Context

ADR 0033 followed Carto's modules. A module was compiled into the application. The document
stored the module's id, and its capabilities switched core features on or off for that
document. Its hooks were Carto's list. Part of it landed:
- the `Module` trait, its identity, workspace and new documents (#444);
- the IOF and Typographie shells (#444);
- the capabilities: pinned unit system and color mode (#444), pages, the Add menu's core items,
  modes and tools (#445).

The maintainer's review of December 2026 asks for another design, not Carto's:
- **Add-ons** made by anyone add features: tools, buttons, editors, nodes. A list in the settings
  enables and disables them. A `.zip` or a link dropped on the window installs one, as in
  Blender.
- **Modules** specialize the whole application:
  - IOF for orienteering maps and course setting;
  - Typographie for type design;
  - others later.

  A module adds editors and tools, blocks some features, and manages parts of the application
  by itself (the Outliner, the graph).
- **A document opens in every module.** The person switches modules while the document is open,
  makes something with one module's tools and reuses it in another. Examples:
  - an IOF map placed in a Classic design and edited again from IOF;
  - glyphs made in Typographie used as single glyphs and as a font in Classic.

  The graph stays on everywhere: everything is reachable and visible through it. A module may
  lock part of it, or all of it, while it is active. Nothing is locked in Classic.
- **One module alone** must also serve its own use: making and exporting a font, or a map, its
  courses and their print.
- **Scripts** as in Blender's Python, and AI agents through MCP and a headless mode.

Constraints:
- Rust has no stable ABI.
- iOS forbids running native code that was downloaded.
- Runtime dependencies need an ADR and the maintainer's approval.
- Performance comes first.

## Decision

### Two kinds of extensions

*Extensions* is the umbrella: one manifest format, one registry, one list in *Settings ›
Extensions*.

- **An add-on** adds to Koebi: operations, tools, menu items, panels, node kinds, editors,
  importers and exporters. It does not take over what the core does.
- **A module** specializes Koebi while it is active. It brings:
  - its workspaces, shown as workspace tabs;
  - its tools, panels, editors and node kinds;
  - what the core hides while it is active (pages, the Add menu's core items, modes, tools: the
    capabilities of #445);
  - the parts of the document it manages and keeps consistent.

### A module is a way of working on a document, not the document's identity

- **The active module belongs to the window.** The person chooses it at any time, the document
  open. Switching edits nothing and makes no undo step: it activates the module's workspaces,
  tools, panels and locks, and releases the previous module's.
- **A module's data is graph data:** nodes of its kinds, and the collections it manages
  (ADR 0028). Every editor shows it in every module. In Classic, nothing is locked.
- **Locks belong to the active module.** A module marks the nodes and collections it manages.
  While it is active, editors offer no action that would break them: IOF keeps its symbols'
  structure and drawing order, and leaves free zones open (a free part of the graph, a free
  collection). The core asks the active module where it offers an action, through one gate,
  instead of reading flags stored in the document.
- **A document records the modules whose data it holds,** so that a file opened without one of
  them says so. The missing module's nodes are kept and saved unchanged, shown as missing, and
  evaluate to nothing until the module is back.
- **What a module needs from the document's setup** (CMYK for IOF), it asks for when it
  activates. It never changes the document silently. It also sets these values for the
  documents started in it (ADR 0033's new documents).

### Built-in modules

IOF and Typographie are Rust crates of this repository, built into the application:
- they are off by default and enabled in *Settings › Extensions*, as Blender's core add-ons are;
- they are versioned and released with Koebi: one repository, one release;
- a Cargo feature leaves them out of a build;
- they reach the application only through the extension API, never its internals.

The extension API is a Rust crate of traits for operations, tools, panels, editors, node kinds,
managed data, locks and lifecycle. Its services are:
- the session, so a module's edits share the undo history;
- placing an object under the pointer, drawing with the core pen;
- previews and the info log.

It is designed with the command API (ADR to come, #534), not from Carto's hook list.

### Community extensions in Python

- Community add-ons, and later community modules, are Python packages.
- They run in the same runtime as the scripts written in Koebi: an embedded CPython 3.13 or
  later, which supports Windows, Linux, macOS, iOS and Android.
- The Python API wraps the command API. Embedding CPython is decided in its own ADR (#567).
- Native community extensions (dynamic libraries) are not supported: Rust has no stable ABI,
  they would be unsafe, and iOS forbids them.

### Packaging and installing

- **The package:** a `.zip` holding a manifest. The manifest gives:
  - the extension's id, kind (add-on or module), version and the Koebi versions it needs;
  - its permissions (files, network, clipboard), shown before it is enabled.

  The manifest's format is set with #541.
- **Installing:** a `.zip` or a link dropped on the window installs it. Repositories publish an
  index listing their extensions, versions and downloads.
- ***Settings › Extensions*** lists the built-in and installed extensions. It enables, disables,
  updates and removes them.

### GitHub

- One repository holds Koebi and its built-in modules, with one release.
- Community extensions live in their own repositories and publish through an index.
- An official index may list them later.

## Consequences

- `DocumentState::capabilities()` reads the window's active module, not the document's `META`.
  `META` keeps the modules whose data the document holds.
- The branch `feature/443-module-locks` is not merged: it locks padlocks and the Outliner's tree
  for the whole document. Its single action gate (`Capabilities::offers`) and its tests return
  with module-scoped locks (#540).
- ADR 0033's table of hooks is replaced by the extension API.
- Workspace tabs (#498) carry the modules' workspaces.
- Typographie keeps its glyphs in the graph: they are editable in Classic, as single glyphs and
  as a font.
- Every build carries the built-in modules unless a feature leaves them out. Python adds about
  15 to 25 MB when it lands.

## Alternatives considered

- **IOF and Typographie as separate downloads:** this needs a C ABI or WebAssembly, is slower to
  build and further from the renderer, and native downloads are not allowed on iOS.
- **Separate repositories for the built-in modules:** versions to keep in step for no gain.
- **Lua, WebAssembly or a language of Koebi's own for scripts:**
  - Lua is light, but less known.
  - WebAssembly is safe, but needs a compiler for scripts written in the application.
  - A language of Koebi's own has no ecosystem, and AI agents do not know it.
- **The module as the document's identity (ADR 0033):** documents could not move between
  modules.
