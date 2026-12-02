# Core change requests of the pack `trust`

One line each: `id | the signature or behaviour needed | why, in ten words | the sentence it blocks`. Needs the brief
lists by id (G2 with C-2, G16, G29, G146, G116, G10, G71, G82) are not filed again; NOTES.md names them per sentence.

- TRUST-N1 | a `ReaderRule` that admits the two persons a row names (person and contact) and nobody else, the Owner apart | a relation is read by its two parties only | 6
- TRUST-N2 | a pack's own act that ends refused (its ask answered no, or a nested send refused) reaches the pack's body once, as an outcome entry does | a declined notice stays staged and collapses later routes to help | 2, 5
- TRUST-N3 | NARROWED: `core.memory()` (or People through `core-pack-api`) answers whether a person by id is in the vault (admitted, not put out) for a person the act is NOT shown, by a bool and no other fact, and the Gate checks it again at the release of a held send | a shown `people.person` row's kind and standing already serve the naming; the send must recheck both parties at release (FIX 4325) | 3, 5
- TRUST-N4 | `CoreCalls::call_verb` with a `BoundEnvelope::of_row`, as `call_port` has: a nested verb call bound to a row and its revision, refused when that row changed or was erased, and what a hold keeps of its frame leaves with that row's erase | a send and a judged text stay tied to their row | 3, 5, 8
- TRUST-N5 | a row of a kind that declares `goes_with` names the row it goes with for the erase alone, without its writer being shown that row (it gives no read) | a Member names a person their view does not give | 1, 7
- TRUST-N6 | a door by which a party of a row of the pack's own kind ends it without being shown it: `core.memory().row_of_a_party(view, &key, party: Id) -> Option<Row>`, answering the row only when the proved human actor is the id the row's body names at a field the kind declares as its parties (`KindDecl::parties(&["person", "contact"])`), for a write of the pack's own verb, never for a read answered to the caller | a person who lost sight of the contact still ends it | 6
