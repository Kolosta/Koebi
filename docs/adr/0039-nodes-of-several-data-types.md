# 0039. Nodes of several data types are families of kinds, one kind per type

- Status: Accepted
- Date: 2026-12-28
- Deciders: @Kolosta

## Context

#521 asks for nodes that work the same way on several data types:

- **Switch**, any type: a boolean chooses between two inputs.
- **Compare**: numbers, whole numbers, vectors (with a mode), colors.
- **Mix**: numbers, vectors, colors.
- **Random Value**: numbers, whole numbers, vectors, booleans.

A node kind declares its sockets statically (ADR 0028): `KindRef::input` and `KindRef::output`
give each socket's type from the kind alone. Several parts of Koebi rely on that:

- links' statuses (`Graph::statuses`) and their conversions;
- evaluation, and the graph-only reader of the editors (`transforms::input_value`);
- node groups' interfaces (ADR 0036) and mute (ADR 0034);
- the checks every kind passes at compile time (`NodeKind::check`: each initial value of its
  input's type).

Files store each node's kind id and its inputs keyed by socket name, with the sockets' types
(ADR 0031). The one type that takes anything, `SocketType::Any`, is the Preview node's input. It
feeds nothing, so it cannot stand for "the type the user chose".

## Decision

**A node of several data types is a family of static kinds, one kind per type. The kinds share
their name and their sockets' names, and only their types differ. A node shows its family's
types in a *Type* choice. Choosing another type replaces the node's kind with its sibling, in
one undo step.**

### Families

`koebi_doc::KindFamily` names a family and lists its kinds, each with its type. The first kind
is the one a new node is made of. `kinds::FAMILIES` lists every family, and
`kinds::family_of(kind)` finds a kind's family; `KindFamily::type_of` gives its type there.

Every kind of a family is an ordinary `NodeKind`, with an id of its own
(`koebi.logic.switch.float`, `koebi.logic.switch.vector`…), in `kinds::ALL`. Kinds with the same
sockets are declared by one macro, so the ten Switch kinds are one declaration. A family's
kinds may differ in more than their types: a Compare of vectors has a mode, a C and an angle
that the others lack. Sockets with the same role share their name across the family, and its
kinds' outputs are named alike, which a test checks.

### Changing a node's type

`ops::set_data_type(doc, at, node, ty)` gives `node`, in the graph at address `at` (ADR 0036),
the kind of type `ty` of its family. It
is one undo step, named *Type*, made of the edits that remove the node and put it back
(`Edit::RemoveNode`, then `Edit::RestoreNode` of `Node::as_kind`, as *Make Single* turns an
instance into a path object). No new edit is needed, and undo puts the old kind back as it was.

- **What the node keeps:** its id, its name, its place, whether it is muted, whether it shows
  its unused sockets and its preview, and its settings.
- **Inputs:** an input keeps its value when the new kind has an input of the same name and the
  same type. Every other input takes the new kind's initial value.
- **Links:**
  - A link stays when the new kind has a socket of the same name, in the same direction.
  - A link that no longer fits the new type is kept and shown invalid, as any other (ADR 0028),
    until the user relinks or changes the type back.
  - A link into or out of a socket that the new kind lacks is removed with the step, and undo
    puts it back.

### What every other part sees

Nothing new: every node has one static kind, so the following are unchanged:
- statuses, conversions and evaluation;
- the graph-only reader, groups and mute;
- files: a file stores the kind id of the sibling, and a reader that does not know it keeps the
  node opaque (ADR 0031).

### In the editors

- **Node Graph:** a node of a family shows a *Type* row below its outputs, a dropdown of its
  family's types, named in a `data type` context of their own (*Boolean*, where a socket type is
  a *switch*). A choice is the *Type* step.
- **Add menu:** the Add menu and its search list a family once, under the family's name, and
  add its first kind. The other kinds are reached through the *Type* row.
- **Node kinds reference:** `docs/development/node-kinds.md` lists each kind of a family, since
  each one is a kind of its own.

## Consequences

- Socket types stay static: nothing that reads them changes, and every kind is still checked at
  compile time.
- Each kind of a family evaluates simply: a Switch of layers reads a layer, and a Switch of
  numbers reads a number.
- There are more kinds to declare. A macro declares the kinds that share their sockets, and the
  reference page lists them all from the code.
- Changing a type can leave links invalid, as any edit of a link's ends can. They stay visible
  and keep the graph's structure, and undo brings the old type back.
- A future type joins a family as one more kind. Old files keep the kinds they name.
- Mute passes an output's first input of its type (ADR 0034), which for a Switch of booleans is
  its Switch. An output may therefore name the input it gives muted (`OutputDecl::muted`): every
  Switch gives its False.

## Alternatives considered

- **Sockets typed by each node.** A node would store a data type, and its sockets would follow
  it. Every reader of socket types (statuses, conversions, evaluation, the graph reader, groups,
  files, the editors) would have to ask the node instead of its kind. Initial values could no
  longer be checked at compile time.
- **Unrelated kinds per type** ("Switch Float", "Switch Vector"…). They would crowd the Add
  menu, and changing a node's type would mean deleting it and linking a new one by hand.
- **A Switch of `Any`.** `Any` feeds nothing, by design (ADR 0037). Letting it feed every input
  would make every link valid until evaluation, and hide wrong links.
