# lens

A view is data. It is a tree of atoms from a closed set, the read verbs it names with their arguments, and the
references that tie an atom to a row. Every row a view shows comes from a read verb called as the viewer, so a view
shows a person what that person may read. A host draws the tree with its own components; an atom the host cannot
draw is shown as its fallback text.

## A lens file

A lens file has five parts:

- `slot`: the pack and the name of the view it is made for.
- `tree`: the JSON of the tree (below).
- `reads`: one entry per handle the tree binds: the handle's name, its role (`claim_set`, `entity_set`, `timeline`,
  `query_result`, `action_target`), a READ verb and that verb's arguments. The tree never holds a row or a row's id.
- `actions`: one entry per command a control of the tree may trigger: the command, ONE verb and its arguments. A
  click resolves to that one verb call; the host makes it as the person who clicked.
- `intent`: the prompt the tree was written from. It travels beside the tree and is never run.

A file is checked with `lens.check`, frozen as a version with `lens.propose` (the caller names the place where the
lens is read), drawn with `lens.render`, and taken back with `lens.withdraw`.

## The tree

`{"kit_version": 3, "apps_contract_version": ..., "root": <node>}`. A node is
`{"id": <token>, "atom": {"kind": <kind>, "props": {...}}, "fallbackText": <text>, "bindings": [{"name": <handle>, "role": <role>}], "children": [<node>...]}`.

The closed set of atom kinds (kit version 3):

- words and lines: `text_block`, `meta_line`, `claim_line`, `voice_line`, `pack_line`, `postmark`
- rows and containers: `ledger_row`, `sheet`, `dossier_section`, `slip`, `charter`, `thread_entry`, `receipt`,
  `answer_sheet`, `result_set`
- marks: `status_dot`, `seal`, `throbber`, `two_clocks`, `asof_scrubber`
- the inspector: `inspector_sheet`, `inspector_rail`, `inspector_trail`
- a graph of neighbours: `neighborhood_graph`
- controls: `self_ui` (button, toggle, segmented, select, slider, text input) and `quick_filter`
- media by a handle of the vault: `media`
- a component of a host's own catalogue: `component` (drawn by that host, fallback text elsewhere)

An atom of any other kind is refused (`lens.unknown_atom`). No atom fetches an address, runs a script or makes a
network call, and a leaf whose text holds one is refused while the Setting `lens.refuse_addresses_in_leaves` is on.

## Bounds

A text leaf holds at most `lens.text_max` bytes, a token at most `lens.token_max` bytes, a property expression
nests at most `lens.prop_expression_depth` deep. A refusal names the Setting.

## Cards

A card is a small tree sent into a conversation in parts (`lens.card.emit`), patched (`lens.card.patch`), answered
(`lens.card.respond`) and archived (`lens.card.archive`). Each change is a new row of the card; the card goes when
its turn is erased.

## References

`lens.ref.make` answers a reference to a row, or to a span of its text. `lens.ref.resolve` reads it again under the
reader's own view: `lens.not_visible` when the row is not there for that reader, `lens.stale_ref` when what it was
made from has changed. A reference grants nothing.
