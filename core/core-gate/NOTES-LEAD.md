# The Gate: the lead's last joins (Mon 30 Nov 2026, after wave 8)

Small changes made by the lead after the last merge, so that the notes of the builders stay true to the final tree.

## Changed

- `src/call/sign.rs`, `signer_for`: for a proved person the Gate's key signs when Grant's rule `core_grant::person_signing` says
  the key speaks for that person (before: only when People bound the key to the person). In a hosted vault (step 2, 4.5 start B)
  our host's key now signs as the first person while no owner key is enrolled, the same rule the fold reads. Point `gate-jb-9`
  is closed by it: `walk::item_04_machines::item_4_a_machine_is_paired_on_the_owners_yes_in_a_hosted_vault` passes through `call`.
  The test that pinned the gap (`in_a_hosted_vault_the_gate_signs_no_act_for_the_signed_in_owner`) is removed.
- `src/call.rs`, `write`: calls `commit::check_side_rows_over` (wave 7's check of Memory's side rows over the rows a body saw).
- `src/core_body/mod.rs`: a test that every verb of the core is declared once; it prints the count (109).
- Tests turned on, because the joins of waves 7 and 8 made them pass: `walk::ga_across_entries::ga_10_a_joining_copy_says_it_has_not_joined`,
  `walk::item_02_people_and_grants::item_2_the_invitee_accepts_the_invitation_in_a_rooted_vault`,
  `call::tests_joins::an_invitee_accepts_on_their_own_proof_and_their_new_key_speaks_for_them`, and the pack's
  `after_the_erase_no_row_of_the_vault_holds_the_notes_words`.

## Not built as designed

- **TRIAL[gate-lead-1].** Step 3's People table ends an answered invitation with `people.invitation_closed`. The build checks the
  invitee's proof before the invitation's state, so a second accept of an answered invitation is refused `people.bad_proof`. The
  test accepts either word. To mend: read the invitation's state before the proof in `call/invitee.rs`, or say in the table that
  a closed invitation proves nobody.

## Still open in the walk (10 tests, each with its cause above it)

Item 1: the root project in start B; a way back in for starts B and C. Item 2: a person given a role in a vault with no root.
Item 4: the hand-over of the home (two tests). Item 5: a reader with less sight. Item 8: a job wanted once on two machines.
Item 9: the Owner's own export held by a policy row; a vault taken in through `call` on an empty store. Item 10: what an agent
can call on another machine.
