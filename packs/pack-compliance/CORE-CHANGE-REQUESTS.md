# Core change requests of the compliance pack

One line each: `id | the signature or behaviour needed | why, in ten words | which sentence it blocks`.
Needs the pack brief already lists by id (G33, G43, G79, G87, G90, G91, G93) and the one the lead filed
(LEAD-CLAIM-READ, a body reads a claim's value back; it has landed) are not filed again; NOTES.md names the sentences they block.

COMP-CC1 | (answered by the core: `MemoryCalls::withdraw_claim` from a pack's seat; the body calls no verb now) | no longer needed | none
COMP-CC2 | a row a test can read for each hook that RAN before an act and went on (a note on the act's measurement row, or a count of the hooks run), also for an act that is held | a continuing hook leaves nothing; its run cannot be shown | sentence 9, second half: "the hook ran" is shown only by the absence of the Gate's "not run" note
COMP-CC3 | a kind of a pack's own table can declare that only its pack's verbs remove its rows: `memory.delete_own` (and `memory.delete`, `memory.archive` asked by anyone but an Owner) refuse a row of such a kind | `memory.delete_own` deletes any row its caller's act wrote | sentence 3 (COMP-I2): a member who put the row in force of a rule through `compliance.rules.tighten` (a new row, or a tighter version of an Owner's row) deletes it with `memory.delete_own`, and the rule is out of force with no loosen and no Owner's yes; shown as it is today by the test `comp_cc3_today_a_member_deletes_the_row_in_force_his_act_wrote_with_the_cores_memory_delete_own_and_the_owners_rule_is_out_of_force`
