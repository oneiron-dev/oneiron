# Core change requests of the pack `trust`

One line each: `id | the signature or behaviour needed | why, in ten words | the sentence it blocks`. Needs the brief
lists by id (G2 with C-2, G16, G29, G146, G116, G10, G71, G82) are not filed again; NOTES.md names them per sentence.

- TRUST-N1 | a `ReaderRule` that admits the two persons a row names (person and contact) and nobody else, the Owner apart | a relation is read by its two parties only | 6
- TRUST-N2 | a pack's own act that ends refused (its ask answered no, or a nested send refused) reaches the pack's body once, as an outcome entry does | a declined notice stays staged and collapses later routes to help | 2, 5
- TRUST-N3 | a read a pack can name in `core-pack-api` forms: is this person still admitted to the vault (not put out) | the send rechecks both parties are live persons (FIX 4325) | 5 (a contact put out while a notice is staged)
- TRUST-N4 | `CoreCalls::call_verb` with a `BoundEnvelope::of_row`, as `call_port` has: a nested verb call bound to a row and its revision, refused when that row changed or was erased, and what a hold keeps of its frame leaves with that row's erase | a send and a judged text stay tied to their row | 3, 5, 8
- TRUST-N5 | a row of a kind that declares `goes_with` names the row it goes with for the erase alone, without its writer being shown that row (it gives no read) | a Member names a person their view does not give | 1, 7
