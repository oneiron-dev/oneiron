# Core change requests of the compliance pack

One line each: `id | the signature or behaviour needed | why, in ten words | which sentence it blocks`.
Needs the pack brief already lists by id (G33, G43, G79, G87, G90, G91, G93) and the one the lead filed
(LEAD-CLAIM-READ, a body reads a claim's value back; it has landed) are not filed again; NOTES.md names the sentences they block.

COMP-CC1 | the input form of `memory.withdraw_claim` (Memory's claim reference: subject, id) in `core_pack_api::rows::memory` | a body calls the verb; its form is not in the contract | none of the gate; `compliance.governed.unmark` writes the pair by position meanwhile
COMP-CC2 | a row a test can read for each hook that RAN before an act and went on (a note on the act's measurement row, or a count of the hooks run), also for an act that is held | a continuing hook leaves nothing; its run cannot be shown | sentence 9, second half: "the hook ran" is shown only by the absence of the Gate's "not run" note
