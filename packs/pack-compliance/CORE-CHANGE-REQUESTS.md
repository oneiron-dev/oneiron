# Core change requests of the compliance pack

One line each: `id | the signature or behaviour needed | why, in ten words | which sentence it blocks`.
Needs the pack brief already lists by id (G33, G43, G79, G87, G90, G91, G93) and the one the lead filed
(LEAD-CLAIM-READ, a body reads a claim's value back) are not filed again; NOTES.md names the sentences they block.

COMP-CC1 | `MemoryCalls::withdraw_claim(view, cx, subject, claim)` (or `supersede_claim`) for a body, as Memory's own move | unmark must close the claim mark stated, not add another | none of the gate; `compliance.governed.unmark` states a second claim with `ended: true` meanwhile
