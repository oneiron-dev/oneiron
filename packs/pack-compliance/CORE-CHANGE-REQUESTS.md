# Core change requests of the compliance pack

One line each: `id | the signature or behaviour needed | why, in ten words | which sentence it blocks`.
Needs the pack brief already lists by id (G33, G43, G79, G87, G90, G91, G93) and the one the lead filed
(LEAD-CLAIM-READ, a body reads a claim's value back; it has landed) are not filed again; NOTES.md names the sentences they block.

COMP-CC1 | the input form of `memory.withdraw_claim` (Memory's claim reference: subject, id) in `core_pack_api::rows::memory` | a body calls the verb; its form is not in the contract | none of the gate; `compliance.governed.unmark` writes the pair by position meanwhile
