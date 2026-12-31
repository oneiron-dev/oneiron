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
lens is read), drawn with `lens.render`, and taken back with `lens.withdraw`. Standing versions of a slot are listed
with `lens.list`, and the slots with at least one standing version at a place with `lens.slots` (newest standing
version first, paged by `lens.slots.page_max` under the same power `lens.list`).

A lens can also come from a hub: a package of the kind `lens.lens` that `hubs.take` hands to this pack (the port
`hubs.taker`). It passes the same checks as a proposal and always lands as a proposed version at the place of the
take, whatever the hub says of it: no slot draws it until the slot is moved to it, and `lens.withdraw` takes it
back. The lens is the package's main file where that is JSON, else the one `.json` file beside it; a package with
none, or with several and no main one, is refused.

A Member and a Delegate hold `lens.propose` by the pack's preset and do not hold `lens.withdraw`. The receipt of
their proposal still names `lens.withdraw` as its undo: that undo is not theirs to call. The Owner takes such a
proposal back for them, or a person whose Grant from the Owner names `lens.withdraw` at that place. Until then the
version stands and is drawn only where a call names it or a slot is moved to it. `lens.export` names who proposed
a version (`proposer`).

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
The refusal names the word it refused (its first 40 bytes, as the guard read it) beside the Setting. A word shaped
`letters:rest` is read as an address whatever its scheme: `Q3:revenue` is refused, `Q3: revenue` passes, and a
double colon (`std::fmt`) passes. A host with a path or a port (`host.example/x`, `10.0.0.1:8080`, `localhost/x`)
is refused with or without a scheme. A tab or a line break ends a word, and a text is read a second time without
them, as a parser of addresses reads it: a listed mark that stands across one (`javascript`, a tab, `:alert(1)`)
is refused; two plain lines whose words only meet (`Summary:`, a line break, `revenue`) pass.

## Bounds

A text leaf and a token have no bound until somebody sets one: `lens.text_max` and `lens.token_max`, in bytes. A
property expression nests at most 64 deep, so that no file crashes the reader, and less where
`lens.prop_expression_depth` is set. A refusal by a Setting names it.

## Cards

A card is a small tree sent into a conversation in parts (`lens.card.emit`), patched (`lens.card.patch`), answered
(`lens.card.respond`) and archived (`lens.card.archive`). Each change is a new row of the card; the card goes when
its turn is erased.

A card's parts are taken only from its emitter: the writer of its first `card_start`. A part by anyone else is
refused `lens.not_the_emitter` and nothing is stored; anyone who holds the verbs may still patch the card's state
and respond to it. A card is archived by its emitter alone: an archive is for good (no verb opens a card again),
so `lens.card.archive` by anyone else, the Owner too, is refused `lens.not_the_emitter` and nothing is stored. An
Owner ends another writer's card by erasing its turn: the erase takes the turn's cards with it.

Whose a card is, on two machines: on ONE machine the first `card_start` is the emitter's, since a later start by
anyone else is refused. Between two machines that each started the same card id of one turn before they exchanged
rows, the card's order is read from what each writer's machine stamped on its rows (the count of rows its write
read, then the moment), as for every plain row of a pack today: the start that comes first in that order names
the emitter on both machines, and a machine whose clock is slow can come first. The other writer's parts and
archive stay stored and count for nothing; they go with the turn. A part is stored only when the card's stream takes it after the emitter's parts already stored:
a second `card_start`, a part out of order and a part for an archived card are refused and nothing is stored, and
one act writes one part. A card is whole, and `active`, from the part that makes its stream whole. Its rows are
read in the order their writes were accepted. A card holds at most 4,096 rows and 64 MiB of parts and patches.

What a host may trust of a response: that the card was whole and not archived, and that the response named the
tree its clicker saw (`saw`, the fingerprint `lens.card.read` answered). The receipt a response names is recorded
as its caller said it and is checked by nothing, so `responded` means "a response was recorded" and closes
nothing: a later response is taken on the same checks. A host that must know that a click really ran reads the
receipt of the verb call itself. The writer of a response's row is the person or the agent that sent it, and a
writer holds one response row of a card: a later response of the same writer replaces it.

A click on a drawing of a lens (`lens.action.resolve`) names the `fingerprint` that `lens.render` answered for
that drawing. When the lens no longer gives it (the slot moved to a version that reads or resolves otherwise), the
click is refused `lens.stale_ref`, and the host draws again.

## References

`lens.ref.make` answers a reference to a row, or to a span of its text. `lens.ref.resolve` reads it again under the
reader's own view: `lens.not_visible` when the row is not there for that reader, `lens.stale_ref` when what it was
made from has changed. It answers all that the reference covers; `lens.ref.snippet_chars`, not set by default, says
how many characters of it. A reference grants nothing.
