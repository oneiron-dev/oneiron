# pack-claim-extraction: what it needs of the core

Filed by this pack (one line each: id | the signature or behaviour | why, in ten words | the sentence it blocks):

- CE1-N1 | `HookOutcome::Enqueue` from a hook AFTER a read verb (today: only after a write) | an empty reading of `extract.candidates` should mark its span read | none of the gate; the brief's hook `extract.read_when_empty` is not declared
- CE1-N2 | a Memory move that deletes a record of the pack's OWN kind inside its batch (today `gate.not_your_table`) | hint drop needs `memory.delete` in the pack's whole Grant | none; `extract.hint.drop` calls the core's delete nested, one held act per hint
- CE2-N1 | a Memory move that puts a record of the pack's OWN kind once per (source, text): when a record of that kind, written from the same source with the same text, stands beyond the act's view, it writes nothing and answers as a put does (to the body and the caller alike) | a hint put twice is one row, whoever puts it | none of the gate; the second reading's line on `src/body/hints.rs:59` (an origin made from the text is refused by Memory's key rule, `core-memory/src/shapes.rs` 78 to 89)
- CE3-N1 | an edit appended to an entity's document is a version the Gate checks at a yes: a row named in `ActInput::binds` whose document gains an edit between the ask and the yes ends the held act `gate.envelope_changed`, as a put of the row does | a held reading must not send words edited after the ask | sentence 9, the secret half (a held reading of a turn sends its message's words as they stand at the yes)
- CE1-N3 | Memory's learning family declared by the core: a claim kind `learning.reliability` a named job writes (with G132) | the projector writes a provider's reliability as such a claim | none of the gate; `extract.prior.project` is not started
- CE4-N1 | a pack that hears a kind of entity hears an edit of that entity's document (`memory.edit_document` appends a `memory.document_edit` row and rewrites no entity, so no heard change names the entity) | an edited passage must be owed again at once | sentences 4 and 6 in part: the owed list (today the sweep looks again at the next 16 owed rows a stretch, read or not, so an edit is caught only at a later stretch, and none comes on a quiet vault)

Known by the brief's ids, not filed again:

- G41 (EXTR-G7) | a nested call marked "do not wait": `model.generate`'s `nobody_waits` is read by no code | sentence 8
- MW-1 | a paid model call carried inside the act | sentence 8
- G109 (EXTR-G2) | the route and the payer of the nested model call | sentence 9, the secret half
- G2 second half (EXTR-G1) | hearing by the property "source content", not by kind | none (kinds are heard by name)
- G132 (EXTR-G6) | a claim family only a named job writes | `extract.prior.project`, not built
