---
paths:
  - "crates/koebi-geom/**"
  - "crates/koebi-doc/**"
  - "crates/koebi-canvas/**"
---

# Document geometry, graph and canvas

Start with "The model in one page" of `docs/architecture/document-and-canvas.md` and the crate's
`//!` docs; read an ADR's section only when changing what it decides.

- Layers: `koebi-geom` and `koebi-doc` never see the GPU, `koebi-canvas` never sees SDL or the
  interface.
- Geometry is f64 on the CPU (ADR 0029). Test invariants and degenerate cases (empty, coincident,
  collinear, huge, tiny), and compare with an explicit tolerance.
- The graph is the document (ADR 0028). Layers, collections and every editor are views computed
  from it: never a parallel model. Invalid links are kept with their reason, never dropped.
- Change a document only through edits, each returning its inverse, in transactions. Editors
  call `koebi_doc::ops`, which keeps the graph in canonical form.
- One function computes a value for evaluation and for the editors alike (`kinds::computed`): do
  not write it twice. A result that is not finite gives 0.
- Kind, socket and family ids are stored in `.koebi` files (ADR 0031): never rename or reuse one.
  A rename or a split is a migration (`docs/development/koebi-file.md`).
- After changing a kind, `KOEBI_BLESS=1 cargo test -p koebi-doc reference` rewrites
  `docs/development/node-kinds.md`: review and commit it, never edit it by hand.
- The canvas draws from curves, exact at any zoom: no tessellation, no MSAA. A still view records
  nothing, and an edit prepares only what it changed. A change to the shader's coverage or
  compositing goes into the CPU reference (`crates/koebi-canvas/src/reference.rs`) too.
