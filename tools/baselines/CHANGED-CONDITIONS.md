# Tests whose condition changed under a kept name

`trial-tests.tsv` holds every test of the trial core by name and state, and `tools/check_test_names.py` checks that
each is still there in the same state. That check cannot see a test whose NAME stayed while the CONDITION it asserts
changed. This page lists those, by the change of the design that moved the condition. One line per test: the crate, the
test, what it asserts now. A test that is renamed moves in `trial-tests.tsv` and is listed here with both names.

## Card T12: an effect outside the vault is declared on a port's operations (the mail wave, Dec 2026)

A verb declares the port operations it may call; "leaves the vault" and "safe to repeat" are read from them. A port
call answers three ways. The far side's answer is one form of the pack contract. An intent keeps the request and the
answer only until the outcome's mark has ended, unless the Setting `gate.keep_what_was_sent` is on.

- core-pack-api `t16_the_golden_declaration_of_version_1_keeps_its_bytes_and_its_pin`: frozen again; the item
  `leaves_store` left the bytes of a declaration.
- core-pack-api `t12_an_effect_outside_is_declared_on_the_verb_and_its_answer_is_no_verb_a_caller_can_name`: reads the
  verb's port operations and the operation's reach.
- core-pack-api `t16_an_item_that_says_nothing_is_not_in_the_bytes_so_older_bytes_keep_their_pin`: the item
  `leaves_store` is gone from its list.
- core-pack-api `a_send_names_its_recipients_in_the_frame_and_leaves_bound_to_the_envelope_that_was_admitted`: the one
  port call in place of the separate send.
- core-pack `t12_the_outcome_entry_is_a_verb_only_the_core_calls_and_a_port_call_names_a_declared_operation`: the case
  "settled by a verb" went with the field it read.
- core-gate-read `ga_10_a_copy_that_has_not_joined_may_read_and_write_inside_and_may_not_send`: its send verb declares
  an operation that leaves (no guess from the class), and a hand-over of a kept value by the core is refused too.
- core-gate `effect::tests::ga_1_the_outcome_its_receipt_and_the_cleared_marker_are_one_commit`,
  `effect::tests::ga_5_an_idempotent_verb_is_sent_again_under_the_same_id`,
  `effect::tests::ga_5_a_look_up_that_finds_it_records_the_outcome_with_no_second_send`,
  `effect::tests::ga_9_after_a_crash_a_look_up_that_does_not_find_it_lets_the_one_send_go`,
  `tick::joined::an_intents_unknown_send_asks_the_owner_and_the_go_routed_at_tick_sends_it_once_more_under_the_same_id`,
  `call::tests_joins::ga_1_an_act_that_asks_for_a_port_ends_intent_written_and_work_sends_it_once`: with no entry to
  hear the outcome, the far side's body leaves the intent in the commit that records the outcome; these expect the
  outcome and the far side's status alone.
- core-gate `effect::tests::ga_3_a_repeat_of_the_call_finds_the_far_sides_answer_kept`: holds with the Setting
  `gate.keep_what_was_sent` on; its first assertions are kept.
- core-gate `walk::ga_across_entries::ga_5_a_send_with_an_unknown_outcome_is_looked_up_then_asked_about_and_never_sent_again_blindly`:
  its test pack's operation declares a look-up; a port is asked only where one is declared.

## A kept value is handed to a port, never to the caller (the mail wave, Dec 2026)

A lend's bytes go to the host's sandbox port and a reveal's bytes to its recipient port. The two older doors that
handed the bytes back to the caller, and the check that believed a proof of a commit with no witness, are deleted.
Each test below proves the same promise at the door that hands to a port, with a witnessed commit and a recording port.

- core-gate `call::tests_joins::se_7_a_lend_and_a_reveal_hand_bytes_over_only_after_their_commit_against_its_proof`
  and `an_erase_whose_commit_is_refused_leaves_the_value_usable_and_one_that_lands_retires_its_keys`: the bytes are
  read at the port; the call's output holds none.
- core-store `trial_store_15_a_proof_made_by_a_type_outside_the_store_hands_no_byte_over` (was
  `trial_store_15_hand_over_believes_any_type_that_implements_commit_proof`): the old door believed a proof made
  outside the store; the door that is left refuses it and no byte leaves. Renamed, because the old name said the
  opposite of what the test holds.
- core-store `se_7_the_bytes_of_a_lend_are_handed_over_only_against_the_proof_of_the_commit_that_put_its_row`,
  `se_7_store_15_a_witnessed_proof_hands_over_a_lend_and_finishes_an_erase_on_each_engine`,
  `se_7_store_15_a_proof_from_another_store_with_the_same_rows_is_refused`,
  `se_7_store_15_a_proof_made_by_a_type_outside_the_store_is_refused`.
- core-secret `se_1_secret_bytes_exist_only_in_custody_or_where_a_lend_or_a_reveal_put_them`,
  `se_5_a_take_back_ends_every_open_lend_and_a_rotation_reaches_a_holder_only_on_renew`,
  `se_7_the_lend_and_its_receipt_come_before_the_bytes`,
  `se_7_store_15_only_the_holder_of_the_witness_key_proves_a_commit`.
- core-gate-bodies `a_lend_writes_its_rows_before_any_byte_and_the_proof_of_the_commit_hands_them_over`.

## A paid job takes its hold on the line of its place (the mail wave, Dec 2026)

- core-run `ln_4_a_paid_firing_is_claimed_only_with_a_hold_that_is_held_for_it`: set-up only; the job says "paid" in
  its declaration, the field that said it at the claim is gone.
- core-line `the_tables_have_no_faults_and_name_every_invariant_they_keep`: the table of a hold has eight rows; a hold
  that was given back is no end: the same act run again takes its hold again (choice C75).

## The encryption switch, piece 6: a recipient's key is a signed record, one per algorithm (the second core wave, Dec 2026)

- core-machine `a_machine_states_its_receiving_key_itself_and_it_is_never_replaced`: the stated key is generation 1 of the
  machine's key records for X25519 and for ML-KEM-1024; `machine.receiving_key` still never replaces it, and a new key
  is a higher generation of a record (`machine.key_record_published`), staged until an Owner's act makes it active.

## An act's frame names its actor (card T23, the second core wave, Dec 2026)

- core-vault `va7_the_act_row_is_in_the_stored_form_and_the_signed_bytes_are_unchanged`: the signed bytes are read from
  the frame's own signing form, no longer from the body's positional copy. An act that names no actor signs the bytes
  it always signed; its positional copy ends in one more byte, which says "no actor".
- core-people `in_start_c_the_invitees_key_speaks_for_them`: no longer ignored. With no root the accept keeps the proof
  it binds in the person's row, and the caller is proved from the rows (card T23, "Before a root").
- core-people `every_kind_counts_when_signed_as_signer_of_says_and_not_by_the_plain_acting_key_elsewhere`: set-up only;
  one more kind, `people.invitee_accepted_by_account`, signed by the machine that signs people in.

## A body's moves beyond a record bring three words (the second core wave, Dec 2026)

- core-memory `the_third_pass_adds_its_kind_words_and_work_to_the_one_lists`: Memory's list holds 23 words, each once
  (it held 20): `memory.source_not_shown`, `memory.no_source_named` and `memory.move_not_made` are added, and the test
  names them.
- core-decls `each_class_and_effect_is_named_once_under_its_prefix`: Check-in's list holds 14 classes; the 14th is the
  class of an entry only the core calls (need G2).
- core-gate `the_steps_run_in_the_designs_order`: the tick has the step "hear" before "due": a pack that hears has its
  job armed when a change waits to be told (need G2).
- core-memory `the_third_pass_adds_its_kind_words_and_work_to_the_one_lists`: Memory's list holds 24 words, each once
  (it held 23): `memory.side_rows_not_handed` is added (a door that was handed no side rows refuses a plain row's
  put), and the test names it.
- core-secret `a_capsule_is_read_under_the_class_its_seal_wrote_it_under`, `a_seal_to_a_public_key_is_written_under_the_policy_read_for_it_and_stamps_its_revision`,
  `every_door_that_seals_to_a_public_key_answers_the_capsule_with_its_registration` and
  `a_packs_declared_class_reaches_the_seal_the_open_and_the_registration`: a capsule that carries no class is of the
  one class its purpose maps to in this build, "between your machines" for every purpose, and no open takes a class
  from its caller (`Keystore::open_sealed_as` is gone). A purpose declared "kept for years" made such a capsule
  before; now its seal waits for the list form (the reading of the inventory's hand-in, HIGH on `keystore.rs`).
- core-secret `every_door_that_seals_to_a_public_key_answers_the_capsule_with_its_registration`: a registration's
  `key_records` are the ids of the recipient's signed key records that the seal's caller hands in; with none handed
  the list is empty. It held the keystore's handles of the parts before, which are no record's id (the reading of
  the inventory's hand-in, HIGH on `inventory.rs`).
- core-secret `a_keystore_file_whose_part_key_is_of_no_row_or_of_another_length_or_out_of_order_does_not_open` and
  `a_keystore_file_with_an_empty_or_a_repeated_list_of_part_keys_does_not_open`: a keystore file that opens and whose
  part keys are not as this build writes them is refused with `secret.keystore_part_keys_not_read`, which says that
  the file is left as it is for the build that wrote it; it was `secret.keystore_damaged` (the reading of the
  inventory's hand-in, MED on `part_keys.rs`, the stricter tail).
- core-secret `a_registration_carries_the_signed_key_records_handed_in_and_never_a_keystore_handle`: a set of key
  records that is partial, ambiguous, mismatched or not active is refused with
  `secret.key_records_not_one_active_set` before anything is sealed; it was registered as "no record handed"
  (the reading of the renewal piece, HIGH on `inventory.rs`). "No record handed" stays its own case.
- core-gate `tick::tests::the_steps_run_in_the_designs_order`: the tick has one more step, `pack_work`, after `due`
  and before `waits`: the queued work of packs' own declared kinds is claimed, run and ended there (need G4). The
  other steps keep their order.
- core-secret `a_registration_carries_the_signed_key_records_handed_in_and_never_a_keystore_handle`: a set of key
  records must also state the slot the seal expects (`CapsuleContext::expected_slot`: the recipient and the key's
  purpose), each record under its own id; a set that agrees only with itself, one id handed for two algorithms,
  and a set with no slot named are refused (the second reading of the mend, MED on `inventory.rs:183`).
- core-secret `a_deposit_a_save_and_a_seal_draw_every_random_byte_from_the_draw_handed_in`: a travelled deposit
  takes no registration, so a value opened for another binding is refused with
  `secret.not_sealed_for_this_machine` (it was `secret.registration_of_another_capsule`); and a successful disk
  save is held to its draw byte for byte (the second reading of the mend, HIGH 1 and LOW).
- core-secret `an_unstamped_capsule_is_judged_by_the_class_its_registration_states_when_the_open_is_handed_it` is
  replaced by `no_registration_present_absent_or_changed_moves_the_class_an_unstamped_capsule_is_judged_by`: the
  ruling its name states was reversed (a capsule that carries no class is always of its purpose's fixed class),
  and the new test asserts the refusal of the relabelled row (the second reading of the mend, HIGH 1 and LOW).
- core-secret `no_row_receipt_answer_or_debug_text_holds_the_clients_secret_the_refresh_value_or_the_short_lived_value`
  and `a_short_lived_value_that_repeats_the_kept_value_or_the_clients_secret_is_not_placed`: a login that names a
  client's secret is placed through the checked door alone; the door without a client refuses it (the second
  reading of the mend, HIGH 2).
- core-secret `a_registration_carries_the_signed_key_records_handed_in_and_never_a_keystore_handle`: no record
  carries a flag that calls it active. The seal is handed the state of key records (`ActiveKeyRecords`) and looks
  the expected slot up in it itself; the answer must be the one whole set. A state that answers nothing for the
  slot is refused with `secret.key_records_not_one_active_set` (an empty set with a slot named was "no record
  handed"); "no record handed" is the case of no state handed. A staged record is one the lookup does not answer,
  so the staged cases of the test became "one part's alone" and "two records of one algorithm" (the reading of
  the second mend, MED on `inventory.rs:190`).
- core-gate-bodies `core_body::part_a::memory::tests::erase_gives_the_first_commit_and_the_statement`: the output of
  `memory.erase` is the statement AND the large bytes the reached rows use (`Erased { statement, large_bytes }`, join
  line B8); the test reads the statement from that form and also holds that the bytes named are those of the rows
  the erase reaches and no other row's. What it held of the statement, the marks and the report stands.

## The erase marks are found by a row's key (the second core wave, Dec 2026)

- core-memory `rows::the_kinds_and_words_are_declared_once`: the kinds of Memory's that stay on one machine are the
  archive mark, the record of a sweep, every index kind but the vector, AND the rows beside the erase marks
  (`memory.erased_by_key`): each machine builds those from the marks it holds. What it held of every other kind stands.
- core-gate-bodies `core_body::part_b::grant::tests::the_owner_role_is_given_only_by_the_verb_that_declares_the_hand_over`:
  the person made an Owner holds a key of their own before the give (card T23: "an invitation to be an Owner asks
  for a key"; join line D14). The set-up binds one for bob; what the test holds of the two verbs and of the two
  Owners stands.
- core-gate `walk::item_02_people_and_grants::item_2_the_person_given_a_role_acts_under_it_until_it_is_taken_back`:
  the ignore is LIFTED (card T23, "Before a root"; join line D11). Bob is invited by a link and accepts by his own
  proof, on a device of his own; the accept binds his key in his row, the rows of the one machine are the roster,
  and his call is proved by that key. The read is asked at the place his role reaches (it was asked at the place
  of the vault's own rows, which a role at one world does not reach), and the test also holds that the act runs
  under a Grant.

## The reader of an answer takes two versions (the second core wave, Dec 2026)

- host-node `outside::http::tests::a_head_that_starts_with_no_http_version_and_status_of_three_digits_is_no_answer`: a
  first line that names a version other than `HTTP/1.0` or `HTTP/1.1` is no answer (it asserted that `HTTP/2.0 200 `
  is read as 200); `HTTP/1.0 200` and `HTTP/1.1 200`, with no blank and no reason, are still read.
## The stack promise of the crypto leaf's combine, for an optimized build (the second core wave, Dec 2026)

A list's wrap secret is written by reference into wiped heap storage and is no longer returned by value. The two
tests assert no depth that a build's frame layout decides, so they hold or fail for the build they are compiled in.

- leaf-crypto `envelope::parts::tests::the_loop_and_the_combine_copy_no_parts_secret_to_the_stack`: it asserted that
  the wrap secret lay less than 512 bytes below the loop's caller; it asserts now that no copy of the wrap secret
  lies anywhere in the 64 KB below the caller. The parts' secrets and the bound of the wipe are held as before.
- leaf-crypto `envelope::parts::tests::refusal::a_refused_seal_and_a_refused_open_leave_no_parts_secret_on_the_stack`:
  as before, and also that a seal, an open, a refused seal and a refused open leave no copy of the capsule's wrap
  secret below their caller.
- core-gate `open::tests::va_12_start_c_opens_with_exactly_the_rows_of_the_first_commit_and_no_root`: the first
  commit writes one more row, in the table `memory.erased_by_key`: Memory's row that says the rows beside its erase
  marks are all there (`core_memory::erase_marks_by_key`; a new vault holds no mark, so it is that one row). A vault
  made from now on reads the marks at the keys a put hangs on and never scans every mark. The list of tables holds
  that one more line; nothing else of the test changed.

## Our host's vouch for a sign-in names the account (the second core wave, Dec 2026)

- core-people `tests::sign_in::t23_a_member_with_an_account_and_no_key_is_proved_by_the_machines_word`: as a caller the
  member is proved by our host's vouch that NAMES the account her record binds (`Presented::Account`, join line D16).
  A vouch that names no account, or another account of the same machine, proves nobody whose record binds one. What
  the test held of the accept, of the machine's word and of the put-out stands.
- core-gate `walk::item_08_settings_and_schedule::item_8_every_setting_is_changed`: the key `vault.crypto_policy` is
  in the tables (the encryption switch's join line C1). It has no value "set to its strictest": an act states the
  whole policy at the next revision, and Secret's supplied check refuses every other. For that one key the test
  sets the next revision of the declared default; every other key is set as before, and the test still holds that
  every key changes and reads back as set.
- core-gate `walk::bytes_on_two_machines::g3_a_row_that_uses_large_bytes_reaches_a_second_machine_with_them`:
  the exchange between machines now carries a row's large bytes with the row (need G3 on a second machine;
  Replica's join lines A to F and H). The test pinned that the row arrived WITHOUT its bytes; it now holds the
  opposite, and is renamed for it (it ended in `without_them`): the row is on the second machine with its bytes,
  and a stretch of them is read back there. A body's plain delete does NOT travel: Replica's delete mark (join
  line I) is kept out of a body's batch, because it took away a row written again later under the same key; the
  delete's own test beside it (`g3_the_delete_of_a_row_frees_its_large_bytes_on_both_machines`) is ignored with
  that reason, and `g3_a_row_deleted_and_made_again_later_reaches_the_second_machine` holds.
- proofs-host `example_packs::heard_change::a_note_the_owner_erased_is_told_to_labels_and_leaves_no_content_and_no_row_or_mark_of_the_packs`:
  the list of the core's own tables that may still hold the erased note's id names `replica.delete_mark` too. No
  row is written there by a body's delete today (Replica's delete mark is kept out of a body's batch: the entry
  above says why); the name stands in the list for the day it is. The test still holds that no stored row holds
  the note's words and that no row of the pack and no mark of what it was told holds the id.
- core-gate `tick::hear_tests::g2_what_the_entry_writes_itself_is_not_told_back_to_it`: the Owner's write of the
  note "echo", which the hearing's entry wrote at the vault's level, is now called at that place. Called in the
  home world it would write over a row that stands outside the place the act was judged at, which the commit
  check refuses (finding H7 of the read of the whole core). The test still holds that the entry is not told of
  its own note and is told of another act's write of the same row.
- core-gate `g1::t13_a_packs_job_asks_for_a_send_and_for_reversible_work_the_owners_row_holds` and
  `g1::the_door_asks_the_sure_model_port_once_and_only_under_ask_when_unsure` (the fan-out, the Gate's chain, second
  run): the test's own firing of the job `gatecase.sweep`, a job at the vault's level, is made at the vault's own
  place, where the tick fires it and where its row stands. Fired by hand in a world, it put that row again in the
  world, which a job at the vault's level may no longer do at a place its act read nothing at (the second reading
  of finding H7). Names, states and assertions are kept.

## An Owner is put out only with an owner key (the fan-out, Dec 2026)

People's fold counts a removal of an Owner only from a signer proved at owner grade: a bound owner key that is not
limited, the kit, or on our host the first Owner's own sign-in while the vault holds no owner key. The power to remove
no longer carries it alone (finding H4 of the fan-out's read of the core).

- core-gate-read `fold::tests::t2_two_owners_who_put_each_other_out_at_the_same_moment_leave_the_holder_of_the_root`:
  the second Owner signs the put-out of the first with an owner key taken by their kit; their first key, bound when
  they were no Owner, is of no owner grade. What it asserts of the root's holder is unchanged.
- core-gate-read `fold::tests::t2_two_owners_of_whom_neither_holds_the_root_never_leave_the_vault_without_an_owner`:
  the same key; and first, the put-out signed with the key of no owner grade counts for nothing with
  `people.not_an_owner_key`, where it counted before.

## The packs' need TRAIN-N2: a heard kind of a pack that is not in the build waits for it (the fan-out, Dec 2026)

A kind a pack names in `hears`, and the verb a hook names exactly, wait for a pack that is not installed, as the names
of card T15 do: the hearing tells nothing and the hook stays idle until that pack is there.

- core-pack `tests::a_reference_nobody_declares_is_refused`: a heard kind under a pack that is NOT in the build is no
  longer refused: the build is taken. It still asserts the refusal of an effect and of a Setting key nobody declares,
  and now of a heard kind nobody declares under a pack of the build, under the pack's own name and under a notion of
  the core.

## The packs' needs SUM-HELD-ORPHAN and MR-5: an inner held act ends with its outer act (the fan-out, Dec 2026)

A held or waiting act that a body started ends when the act of that body ends REFUSED or dropped without waiting on
it: it is dropped with `gate.outer_act_ended` and its ask is withdrawn. Before, it stood on alone and the Owner's yes
ran it for an act nobody waited for. An act that ends done and left its inner act held keeps it, as before. And an act may now wait on an inner act that itself waits (a wait two deep):
it is kept waiting where it was refused `gate.nested_act_held` while its inner acts stood on. An entry that hears and
a try of a pack's work, which the core tells again under the same call, keep their held inner acts as before.

- core-gate `call::fill_tests::g1_a_held_fill_no_act_waits_on_is_still_narrowed_by_the_outer_audience_when_it_resumes`:
  the fill of the body that does not wait is asserted dropped with its outer act; the fill that resumes, narrowed by
  the outer audience as before, is the one its calling act waits on.
- core-gate `call::fill_tests::g1_a_held_fill_no_act_waits_on_does_not_resume_after_a_grant_on_the_way_was_taken_back`:
  the fill is asserted dropped with its outer act (no held row, the word above); no go is said, there is no ask. It
  still asserts that the entry did not run and was never applied.
- core-gate `call::fill_tests::g1_a_middle_fill_that_is_run_again_is_still_narrowed_by_the_outer_audience`: the outer
  act is asserted held (it waits on the middle fill), where it was asserted refused. The rest is unchanged.
- core-gate `call::fill_tests::g1_a_self_fill_that_is_held_at_each_hop_ends_at_the_bound_on_calls_inside_calls` and
  `call::fill_tests::g1_a_fill_reached_again_through_a_verb_of_the_fillers_pack_ends_at_the_bound`: the fill a go lets
  run ends refused and the fill it opened ends with it, so the chain ends inside the bound (asserted: at most the
  bound, and no held fill left), where it was asserted to reach the bound exactly, one orphaned fill for each go.

## The packs' needs SUM-HELD-UNKEPT and MR-6: an answer that is not kept is handed once to the act that waited (the fan-out, Dec 2026)

A held inner act whose verb says its answer is not kept, run after its ask was answered, writes its answer once on
the row of the act that waits on it; that act's next run is handed it, and the commit that ends the wait deletes it.

- core-gate `call::fill_tests::g1_an_inner_act_whose_verb_keeps_no_answer_is_told_as_done_and_not_at_hand`: the act
  that waited is asserted to be handed the inner act's answer at its run after the yes, where it was asserted to be
  told "done, not at hand: NotKept". It still asserts that the inner act was applied once, and now also that the
  waiting row is gone and the inner call's own row keeps no answer.
- core-memory (need SUM-ERASED-KEY, ENTRES-N6, ENTRES-N7; the lead's ruling of 2 Dec 2026, as taken back that evening:
  a key closed by an erase stays closed for good, for the erased row and every row that went with it): a put at such
  a key of the calling pack's own table, or under an erased row of that same table, now answers `memory.row_erased`
  where these tests asserted the one word `memory.not_shown`; a deleted key, a key that hangs only on an erased row of
  another table (a person), a row that stands unseen and a lineage that names a row not shown still answer
  `memory.not_shown`, one answer among them:
  `second_reading::a_body_whose_view_hides_a_plain_rows_side_rows_rewrites_it_and_never_makes_a_removed_one_again`,
  `third_reading::a_body_puts_no_row_under_the_key_of_an_erased_row`,
  `third_reading::a_door_made_for_one_pack_answers_a_body_one_word_and_no_byte_of_what_it_read_in_the_side_rows`,
  `body_moves::a_row_of_a_plain_table_names_its_sources_and_is_sealed_and_erased_with_them`.
  Two keep their names by the lead's ruling of 2 Dec 2026 20:40, and assert the word at the erased key (the
  caller's judged place holds it, and it is the pack's own table) beside the one word for the rest:
  `fifth_mend::a_body_that_hands_the_very_row_that_stands_unseen_is_answered_as_for_an_erased_row`,
  `fourth_reading::two_calls_with_two_views_do_not_tell_a_row_that_stands_unseen_from_an_erased_or_a_deleted_one`.

## The Gate's door over a key an erase closed (fan-out, need ENTRES-N6, Dec 2026)

The commit check answers the erase's word for a draft at the key of an erased row or under it (`core_memory::closed_by_a_mark`).
- proofs-host `example_packs::memory_from_a_body::a_bare_draft_at_an_erased_rows_key_and_one_under_it_are_refused`: both
  drafts are still refused, now with `memory.row_erased` where the test asserted `memory.not_shown`.

## The owner's rulings ERASE-WAIT and T23-FIRST-KEY (2 Dec 2026): no default wait before an erase; a sudo mode

With two or more Owners an erase or a vault's delete goes on its ordinary confirm: the Setting `checkin.veto_window_ms`
is 0 (off) by default, and a vault turns the wait on by giving it a length. No baseline test pinned the default value:
the tests of the window hand it in as 7 days, and now prove the window as a vault that turned it on has it
(core-checkin `with_two_owners_erase_waits_out_the_veto_window`,
`second_pass::an_owners_erase_with_two_owners_waits_for_his_confirm_and_the_veto_window`,
`second_pass::a_guard_switched_off_lets_the_owners_own_act_go_but_never_skips_the_veto_window`; condition unchanged).
Check-in keeps a fourth kind of row, a person's sudo mode (card T23-FIRST-KEY).

- core-checkin `standing_yes::a_standing_yes_is_a_grant_that_names_the_guard_and_covers_nothing_else`: Check-in's kinds
  are five (the ask, an answer passed on, a mode row, a sudo mode, and the activity entry of an erase, which the
  ruling ERASE-WAIT asks for: "written to the vault's activity log, where any owner sees it"); still none for a
  standing yes.

The lead accepts, as the owner's ruling, that with two or more Owners and the wait at 0 an erase under an Owner's
explicit Grant that names the guard goes at once, an agent's erase too (S34's standing exception: an Owner's Grant is the Owner's answer
given ahead), and under an Owner's loosening row to "never ask" goes with no ask; before the ruling, the window
stood between that act and the other Owners. What stands between them now is the erase's entry, which every Owner
reads. No code; no baseline test changes its condition by it.
## Held acts in depth: an act above waits at any depth (ruling R2 of the Gate's chain, the fan-out, Dec 2026)

An act that was itself held, resumed, and that a further act waits on is now kept waiting on a held act below it,
where it ended refused `gate.nested_act_held`; a waiting act has a "held" receipt and no held row.

- core-gate `call::fill_tests::g1_a_self_fill_that_is_held_at_each_hop_ends_at_the_bound_on_calls_inside_calls` and
  `call::fill_tests::g1_a_fill_reached_again_through_a_verb_of_the_fillers_pack_ends_at_the_bound`: the next go is
  said to an unanswered "held" receipt that has a held row (a waiting act has none), where any unanswered "held"
  receipt was taken and the loop stopped at one without a row. The three assertions stand as they were: at most
  the bound answered, no held fill left, nothing applied.

## How long access lasts: no ceiling of 90 days on a Delegate's end, a pause of an unused app or agent (the re-check's row S19, the fan-out, Dec 2026)

The design makes a Delegate's end one its giver chooses ("an end you choose, a default you can switch off", the
design's register of the Delegate's envelope); the rebuilt fold refused an end more than 90 days after the give, the
ceiling of ARCH-0093 1.2. The owner's ruling of 2 Dec 2026 on how long access lasts ("make it configurable and those
the defaults") replaces that ceiling with the Setting `grant.delegate_ends_after_ms` (default 90 days, absent: none):
a Delegate may have no end. The refusal and its word `grant.end_too_far` are gone; an end the giver writes still binds.
- core-grant `tests::gr_7_an_ordinary_grant_has_no_end_date_and_an_end_is_an_entry`: a Delegate's give ending 1,000
  days on is folded, where one ending 91 days on was refused with `grant.end_too_far`. The rest stands as it was: an
  ordinary Grant's lapse is refused, a Delegate's Grant counts until its end and is ended by the lapse entry after it.
- core-grant `tests::act_kinds_words_and_kinds_are_declared_once_under_grant`: Grant's tables are five, with
  `grant.last_use` (the row of a Grant's last use, which the pause of an app's or agent's Grant reads), where they
  were four; the names declared once under `grant` take in the three access keys too.
## One yes covers what it showed (ruling R1 of the Gate's chain, the reading of c-gate-10, Dec 2026)

Everything that leaves under one yes, the held act's own hold with every act below it, is at most what the yes named.

- proofs-host `example_packs::held_cover_limits::a_second_verb_that_holds_the_amount_of_the_ask_again_asks_again`,
  now `a_paid_verb_below_a_held_act_whose_own_hold_is_the_amount_of_the_ask_asks_again` (c-gate-11, the reading of
  c-gate-10, its money line): the held act's own hold is in the sum of what leaves under one yes, so the FIRST paid
  verb below it asks again where it went under the yes, and the second asks too (three asks where there were two).
## The sudo mode at the Gate and the erase entry of every erase (card T23-FIRST-KEY, ruling ERASE-WAIT; run c-gate-12, Dec 2026)

A hosted Owner who holds no key proves a risky change by a fresh login, which opens a sudo mode; every erase writes
its entry in the vault's activity log.

- proofs-host `sign_in::the_same_owners_change_of_a_risky_setting_is_refused_with_the_word_that_asks_for_the_key`
  and `sign_in::a_packs_change_of_a_risky_setting_at_a_row_inside_the_call_of_an_owner_who_only_signed_in_asks_for_the_key`:
  the hosted Owner holds no key, so the word of the Owner's own call is `checkin.sudo_lapsed` (it asks for a fresh
  login, names a passkey, the mode's length and `people.sign_in_changes_risky_settings`) where it was
  `people.owner_key_asked`; a pack's call inside the Owner's keeps `people.owner_key_asked` (no mode is carried).
- proofs-host `example_packs::heard_change::a_note_the_owner_erased_is_told_to_labels_and_leaves_no_content_and_no_row_or_mark_of_the_packs`:
  `checkin.activity` joins the core's tables that hold the erased note's id: the erase's entry names the erased row's
  key (never its words), as the ruling ERASE-WAIT asks.
- MED 18 of the second reading of c-people-4 (a People part folded before the let-back-in's records): accepted, no
  stored part of that kind exists; every part is folded from the log.
- proofs-host `sudo_mode::an_owner_with_no_key_makes_risky_changes_in_a_sudo_mode_a_fresh_login_opened_until_it_lapses`
  and core-checkin's `tests_sudo` (the HIGH line of the readings of c-gate-12): a fresh login is our host's signed
  attestation of a login moment (`core_people::proof::FreshLogin`, `Gate::attest_fresh_login`), handed in
  `OpenSudoArgs::login`, and `core_checkin::open_sudo` takes that moment; the tests open the mode with one, where the
  caller's own claim of a fresh login opened it before. What the tests assert after the opening is unchanged.
- proofs-host `erase_wait::every_erase_class_verb_of_the_register_writes_its_entry_that_the_other_owner_reads`: the
  walk reads the build's register (every compiled declaration) and drives a pack's verb of the class too; the Gate
  joins the entry for the class (MED 28 of the readings of c-gate-12).
- core-memory `fourth_reading::two_calls_with_two_views_do_not_tell_a_row_that_stands_unseen_from_an_erased_or_a_deleted_one`,
  `fifth_mend::a_body_that_hands_the_very_row_that_stands_unseen_is_answered_as_for_an_erased_row` and
  `third_reading::a_door_made_for_one_pack_answers_a_body_one_word_and_no_byte_of_what_it_read_in_the_side_rows`
  (c-memory-8, the readings of c-memory-7): the erase's word is given only where the reader's judged place holds the
  place the erase mark keeps (the whole world of the row) and the kept kind is the pack's own. Their reader sees one
  room, so the erased key answers the one word again, as each name says. The case of the pack's own kind inside the
  place is proved by `erase_word_by_place::an_erased_key_of_the_packs_own_kind_answers_the_erases_word_only_to_a_reader_whose_place_holds_it`.
- core-memory `second_reading::a_body_whose_view_hides_a_plain_rows_side_rows_rewrites_it_and_never_makes_a_removed_one_again`
  and `erase_word_by_place::an_erased_key_of_the_packs_own_kind_answers_the_erases_word_only_to_a_reader_whose_place_holds_it`
  (c-memory-9, MED 5 of the reading of c-memory-8): the erase mark keeps neither the erased row's written moment nor
  its band, so the erase's word goes only to a reader one of whose sights holds the place from the start through the
  ask at the sealed band (`could_see_erased`). Their whole-world reader's floor was RESTRICTED: the first now asserts
  the one word for it and the erase's word for the Owner's sight; the second's reader is the Owner's sight.
- core-memory `source_lineage_not_shown::a_plain_source_hands_no_stored_reading_the_act_does_not_show_whatever_the_batch_puts`
  (c-memory-9, PIECE 3 of c-memory-8's order; needs CRIT-DERIVED-SOURCE, SKILL-N1, BCACHE-N6): a plain source whose
  own source was written again IN PLACE (a later moment, the same place, a band no higher) is shown as the act's view
  gives it now, so the row derived from it is made; before, every derived-from-derived row stopped at the first edit
  of its root. Its last assert now proves that, and that the same row moved to another place still refuses.
- core-memory `source_lineage_not_shown::a_plain_source_hands_no_stored_reading_the_act_does_not_show_whatever_the_batch_puts`
  (c-memory-10, MED 15 of the reading of c-memory-9): the stored reading of an OLDER version of a plain source's own
  source is handed only to a reader judged to see that reading (its place, moment and band): the form that judges no
  reader (`put_table_row_in_batch`) now refuses it with the one word, and `put_table_row_in_batch_judged` with a
  reader of every moment and band makes the row. Its assert on the source written again in place now proves both.
- core-memory `body_moves::a_body_s_move_takes_no_source_no_subject_and_no_entity_its_reader_is_not_shown`
  (c-memory-11, needs TAKEN-ID-NOT-GIVEN and P2-ENTITY-WITHHELD): an entity put by a body at an id where a row stands
  that its reader is not shown is refused `memory.id_taken`, the word of every id taken by a row the act is not given
  (its view does not give it, or gives it and the reader is not shown it), where it was `memory.row_exists`. Its
  assert holds the new word; the entity is still not rewritten.

## c-gate-14: a held call names the rows its run binds (need BOUND-KEYS, the chief's ruling of 3 Dec 2026 03:10)

- pack-tagging `rules::while_a_firing_waits_for_a_person_tag_turn_by_hand_marks_its_row_and_the_held_reading_ends_at_the_yes_with_no_second_ask`
  (was `..._and_an_edit_arms_no_second_firing`; not a baseline test): under one yes, a row bound below the held act goes
  with no second ask only when the held call names it. pack-tagging's `model.tag` call now names the serving pack's
  fill turn at its place (`ActInput::binds`). The call by hand puts that row between the ask and the yes, so the yes
  runs nothing: the pin asserted (1 call, 1 open ask: a dead ask whose yes sent nothing) and now asserts (1 call, 0).
  The six TAG-N10 pins hold unchanged with the named row.

## The pack tap: one act per pack names its agents

- core-gate `call::tests::the_verbs_that_need_the_gates_hands_are_routed` (baseline): the routes count 21, not 19:
  `pack.admit_agent` is the Gate's step, because the admission a pack's body asks for is signed with the key of the
  person whose install act named the agent; `checkin.open_asks` is the Gate's step, because each open ask shows the
  rows its held call names, which only the Gate's held acts carry (need BOUND-KEYS).
- core-gate `call::tests::a_call_naming_a_row_the_callers_view_does_not_give_is_refused_at_the_ask` (not a baseline)
  is now `..._is_held_and_answered_as_for_a_row_not_there`: a named row the caller cannot read is answered as a row
  not there at the ask and at the yes, so neither end tells of it; the word `gate.named_row_not_seen` is gone.
- core-gate `call::fill_tests::a_waiting_row_written_before_the_handed_answer_reads_as_before`: a waiting row with no
  answer is now the bytes written before and ONE byte for no answer, so the seed of the act's random bytes after it
  reads in its place (needs HEALTH-RANDOM, ESIGN-LINK); a row written before still reads as it did, and a row with a
  seed reads back whole.
- core-gate `call::fill_tests::a_fill_outcome_made_from_a_row_the_fill_was_served_is_told_as_withheld`: `fill_outcome`
  now hands the kept answer of a fill made from served rows, judged as `call_port` judges it on a run again, for the
  fill's own request (need MR-9); before, it was told withheld and the body's `call_port` handed it.
- core-secret `scan::on_put::tests::a_stored_rows_fields_are_read_each_by_itself_so_framing_hides_no_phrase`: a read of
  the raw stored bytes by `first_pattern_in` now NAMES the phrase (its framing-blind finder of recovery phrases reads no
  framing); before, the test asserted that the framing hid it there. The phrases of this test and of
  `a_positional_phrase_is_named_after_a_printable_field_an_id_or_a_number` are now made from their entropy.

## Code an install brings runs at once unless the Owner turns the hold on (design rows PK-2, PK-3, CF-13; run c-pack-1, Dec 2026)

Pack's Setting `pack.hold_code_until_its_tests_pass` (risky, off by default): off, code an install brings is active at
once, its answer carries the warning `pack.code_not_tested_yet`, its test run is still owed and its verdict is recorded
on the active row (a failed one switches nothing off). On, the code waits as a candidate as before. `pack.lift_hold` on
a pack nothing holds writes nothing and answers `pack.nothing_was_held`. One name and version stand for one hash (CF-13):
another hash under them is refused at install, for a removed pack too.
- core-pack `tests::pk2_pk9_a_reinstall_honours_a_passed_verdict_only_for_the_hash_it_judged`: other bytes under the
  removed pack's name AND version are now refused (CF-13); "tested again as a candidate" is asserted for other bytes
  under a new version.
- core-gate-bodies `core_body::part_a::pack::tests::the_commit_that_brings_a_pack_into_force_gives_what_the_mover_may_give_and_answers_the_rest`,
  `..::the_give_is_the_installers_whoever_brings_the_pack_into_force`,
  `..::in_a_rooted_vault_the_installer_signs_the_give_in_the_installs_own_commit`: the Owner turns the hold on in the setup
  (they are about code held until its verdict).
- pack-notes `real_vault` (every test through `Host::install_and_make_active`): the install lands the pack active with
  `pack.code_not_tested_yet`, and the lift after it writes nothing and answers `pack.nothing_was_held`;
  `it_is_installed_with_the_cores_install_verb_and_its_verbs_run_once_the_owner_lifts_the_hold`: the Owner turns the
  hold on first; `the_job_fires_at_tick_with_no_step_of_the_host_after_the_install`: the install lands active, and after
  the ticks the catalogue lists a passing verdict for its hash (the tick ran its test; run c-pack-1b, with the Gate's lines).
- core-gate (with the Gate's lines of this run): `g1::t13_a_packs_grant_is_bound_to_the_hash_it_came_with_and_another_hash_does_not_act_under_it`
  and `g1::t13_a_replace_signs_the_replacements_grant_and_it_is_bound_to_the_replacements_hash` (through `candidate`),
  `tables::joins_bodies::role_presets::a_member_calls_the_verb_a_packs_preset_names_while_the_pack_is_in_force_and_only_then`,
  `walk::item_10_packs::item_10_a_candidate_is_made_active_by_the_verdict_of_its_test_run`: the Owner turns the hold on
  first. The tests through `g1::installed_with`: the code is active at the install, and the tick runs its owed test run
  and records the verdict on the active row (`g1::g1_1_an_installed_pack_runs_its_job_at_the_first_tick_under_its_own_power`
  asserts it). The walk's tests through `install_walknote` (item 10 and
  `walk::item_09_export_import::item_9_the_whole_vault_is_taken_out_with_the_rows_of_packs_not_installed_and_what_is_missing`):
  active at the install with the warning; the lift after it answers `pack.nothing_was_held`.
- core-memory `third_pass::the_third_pass_adds_its_kind_words_and_work_to_the_one_lists`: Memory's one list of words
  holds 25, not 24: `memory.children_need_a_pick` (need TASK-DEL) refuses the delete or erase of a parent asked with
  no pick for its children.
- core-memory `unknown_reading::a_row_one_write_made_from_a_source_in_two_states_opens_when_written_again_from_one_at_the_higher_band`:
  a put again of a plain row REPLACES its sources (need CHID-N8): the summary the write at 40 named is no source of
  the card written again from the note alone; before, "no source is shed". A source named again still keeps the
  highest band any write read it at.
- host-node `outside::declared_request::an_effect_that_names_a_login_leaves_only_to_the_destination_its_binding_names`:
  a pack's request that names a kept login leaves only under a row of the pack's own requests (the core audit's H6):
  an undeclared shape at the bound destination, and the login sent to another host, are refused at the call with
  `gate.request_not_declared`; before, the binding alone fenced it and the undeclared shape left.
- host-node `outside::declared_request::a_request_the_pack_declared_is_sorted_by_its_row_and_an_undeclared_one_by_none`:
  the undeclared request under a login is refused at the call and nothing of it leaves (the core audit's H6); before,
  it left and its receipt named no class. The name is kept as the rule asks.
- core-gate `call::tests::the_verbs_that_need_the_gates_hands_are_routed`: 22 routes, not 21: the admission of one
  agent inside a person's own act (`pack.admit_agent_of_act`, need ADEF-NEW-6) is signed by the Gate's hands with
  that person's key, as the pack tap's admission is with the installer's.
- pack-lane-economy `today_a_lane_is_unknown_on_a_paired_machine_because_the_projects_state_in_force_is_not_there`:
  turned round as its doc line asked (need LANE-N4): a machine that holds a full copy folds the projects' state in
  force for itself, so it holds as many rows of `project.in_force` as the first machine and the lead's read at the
  lane's place is done on both machines.
- proofs-host `example_packs::heard_plain_table::a_row_of_another_packs_plain_table_read_by_anyone_in_the_place_is_told_once_to_the_pack_that_hears_it`:
  the library's card (a plain row read by the readers of its sources) is now told to the hearing pack and read, beside
  the shelf, because the pack may read its page (need CHID-N4 = CRM-N1); before, a kind with that rule was told to no
  hearer. The name is kept as the rule asks.
- core-gate `call::tests_joins::the_steps_not_built_are_refused_with_the_word_that_names_what_is_missing`: the step of
  `replica.hand_over_home` is built (card T26, the hand-over on the record of the compare, sealed under the encryption
  policy), so a call with an input that is no such record is refused `gate.verb_input_unreadable` by the step itself
  and no longer `gate.hands_not_built`; `replica.export_with_secrets` still is. The name is kept as the rule asks.
- core-vault `tests_frame::{own_open_a_root_key_or_a_way_to_appoint_one_remains_after_a_change,
  t1_vaults_rule_reads_an_acts_parts_and_keeps_the_root_by_key_id, the_holder_of_the_root_always_stays_when_two_owners_remove_each_other,
  the_root_is_handed_on_by_the_root_alone, va_11_an_act_of_the_root_counts_only_when_the_act_that_made_it_the_root_is_among_its_ancestors,
  va_6_two_hand_overs_of_the_root_that_shut_each_other_out_install_neither,
  va_7_a_root_is_appointed_only_by_the_owners_kit_on_a_vault_he_roots_and_never_by_our_host,
  vault_8_two_hand_overs_by_one_root_key_on_two_copies_split_the_log_today}`: a root whose keys are pinned (every vault
  rooted since the switch's piece 11) now hands the root on only in format 2 under the root's rule, naming the incoming
  root's pins with that root's proof (`part::PinnedRootHandedOn`); the tests' hand-overs are made so (`handed_on`), with
  every assertion kept. In `t1_...`, the frame's parts are compared with the act's framed parts (a format-2 act has no
  parts without its signer's pins), and the non-root's refused hand-over stays format 1. Names kept as the rule asks.
- core-secret `tests::se_2_custody_rows_stay_on_one_machine`: Secret's `kinds()` now holds a third kind, a capsule's
  registration (`secret.capsule_registration`, the encryption switch's inventory), which TRAVELS and holds no key byte;
  the test still holds SE-2 for the custody's two kinds (each stays on one machine, with its reason) and counts three
  kinds in all. Before, the Gate declared that kind beside the list. The name is kept as the rule asks.
- core-gate `call::tests_joins::the_steps_not_built_are_refused_with_the_word_that_names_what_is_missing`: the line on
  `replica.hand_over_home` called with no input asked only that the word was not "not built"; it now asks the word the
  step gives, `gate.verb_input_unreadable` (any other refusal, a refusal of the Grant among them, no longer passes).
  A stricter condition; the name is kept as the rule asks.
- core-memory `text_ops_mend::an_unplaceable_operation_is_skipped_and_named_and_the_head_still_reads`: the fold it
  builds by hand is asked of `Loaded::folded_at`, not of `closure` over the operation rows alone: a version now names
  the old door's edits it was read on (each a link of the head's line, need G37, the HALF of the second reading of
  run 2), so the rows alone are no closed set. Its assertions are as they were. The name is kept as the rule asks.
- core-grant `tests::tests_second::tests_rule::t2_each_kind_of_grant_says_which_standing_it_ends_and_agrees_with_the_act`:
  the new kind `grant.act.pact_end_v2` (need G52) ends a pact's standing, so it joins the list of ending kinds the
  test checks (with an end by this vault's Owner); before, every kind outside the list ended nothing. The name is kept.
- `core-schedule` `tests::a_cadence_reads_back_from_its_setting_value_and_a_bad_one_is_refused` (cw/c-jobs-2, need DREAMER-PERIOD-KEY): `Value::Int(5)` was a bad cadence; an Int is now a period in milliseconds (`Every { period_ms: 5, first: None }`), so the test asserts that, and `Int(0)` and `Int(-1)` are the bad ones in its place.
- core-secret `policy::tests::a_hand_made_list_capsule_over_any_roster_is_refused_at_the_reader`: the reader admits
  a well-formed list other than the pair, which the policy names as `0x0101` alone; the pair in the list form is
  still refused at the reader, and every other hand-made roster is refused at the open by the policy's read of its
  point, before any key record is asked (a record lookup that panics proves the order). No permission is inferred
  from a header, as before. The name is kept.
- core-gate-tests `call::fill_tests::g1_a_fill_whose_filler_changed_on_a_retry_of_the_outer_act_is_refused_and_not_done_twice`:
  a body's inner calls and fill slots are now named by the outer act's id AND its request's digest (second reading of
  the switch's join 5, HIGH), so a retry with another input is another act with fills of its own. The test changed the
  filler through the outer INPUT; it now keeps the input and changes the filler through a note of the board's own, as
  its comment says a pack does. Same promise (FILL_CHANGED, no second fill, the first filler found done). The name is kept.
- core-gate-tests `tick::hear_tests::retry::g2_a_firing_tried_again_after_a_refusal_is_the_same_act_though_its_stretch_grew`:
  `every_receipt` lists receipts by id; the test took the first applied receipt as the earlier act, which held only by
  the ids' order. It now asks that the applied acts CONTAIN the refused one. The name is kept.

## The text door reads a document through the Gate (run J3, the third text-door run, Dec 2026)

- pack-document-editing `gate::installed_with_no_step_by_hand_the_body_answers_through_the_gate_and_a_member_holds_no_power_to_settle`:
  the Owner's `documents.write_whole` was pinned at `documents.not_shown` while no text was read through the Gate. The
  door now reads the text, so the body goes on to `memory.edit` of the page, whose kind is the test pack `pages`'s and
  admits no write by documents (`KindDecl::writer_admission`): the door answers `memory.wrong_shape`. Its other
  assertions are as they were. The name is kept as the rule asks.
- core-gate `walk::bytes_on_two_machines::g3_the_delete_of_a_row_frees_its_large_bytes_on_both_machines`: no longer
  ignored. A body's plain delete travels (need ART-N5): the commit door applies `core_replica::deletes_that_travel`,
  whose delete mark of a plain row is ordered by stamps, so it no longer takes away a row written again later under
  the same key (`g3_a_row_deleted_and_made_again_later_reaches_the_second_machine` holds beside it). The name is kept.
- pack-speaker-recognition `on_two_machines_a_print_travels_and_a_forgotten_print_comes_back_at_the_next_exchange_until_a_bodys_delete_travels`:
  it pinned the limit its name gives; a body's delete travels now, so after the exchange the forgotten print is gone
  on both machines (the exchange right after the forget lets its one late copy through). The name is kept as the
  rule asks.
- pack-affect `gate::its_acts_change_only_its_own_rows_and_memorys_rows_through_memorys_moves`: the rows the removal
  changes name `replica.delete_mark` (the mark that makes the delete travel) and the deleted reading's
  `memory.lineage` (it goes with the reading on the writer as on every machine the mark reaches). The name is kept.
- pack-artifacts `trees::marker_art_n5_an_unpublished_pointer_comes_back_from_a_second_machine_at_the_exchange_until_the_core_gives_a_delete_that_travels`:
  it pinned the fault its name gives; a body's delete travels now (need ART-N5), so after the exchange the unpublished
  pointer is refused to the tier's readers on both machines (the exchange right after the unpublish lets the second
  machine's one late copy through). The name is kept as the rule asks.
- core-replica `tests_second_pass::rp_3_a_delete_here_outranks_an_approval_of_retained_rows_and_a_relink`: the approval
  is applied by `Approved::into_change` (each row under the stamp it had in the copy, need ART-N5) instead of as a
  batch under the approving act's stamp; what it asserts is unchanged. The name is kept.
- pack-artifacts `trees::a_tree_row_a_publish_of_a_file_deleted_and_the_second_machine_brought_back_is_no_tree_to_the_serve_the_read_or_any_member`:
  the tree's row deleted by the publish of a file no longer comes back from the second machine (a body's delete
  travels, need ART-N5): after the exchange it is gone on both machines; every read the test asks after it holds as
  before. The name is kept as the rule asks.
- pack-context-board `gate::a_drop_a_fold_and_a_pin_dropped_change_rows_of_the_packs_three_kinds_only`: the rows a drop
  changes include Replica's delete mark of the pack's own dropped row (the mark that makes a body's delete travel, need
  ART-N5), counted with the row's lineage as the pack's own side rows; no row of another pack may change, as before.
  The name is kept.
- core-gate-bodies `core_body::part_a::memory::tests::{a_newer_claim_stands_beside_the_old_one_which_is_closed,
  archive_restore_and_delete_move_a_row_as_memory_says, a_move_on_a_row_outside_the_acts_place_is_refused,
  an_own_delete_that_reaches_a_row_someone_else_wrote_is_refused_whole, erase_gives_the_first_commit_and_the_statement,
  a_redaction_replaces_the_words_in_place, an_erase_out_of_reach_is_reported_exactly_as_one_never_asked}`: a write verb
  of Memory's reads its target through the caller's own reader first (the row only named holders read, piece 0: a row
  a caller is not shown is a row that caller cannot write), so each test's actor is now a caller the Gate shows the
  row (the Owner); in the second, the dreamer, shown nothing, is answered `memory.no_such_row`; in the last, the Owner
  erases the row. The names are kept.
- core-gate-bodies `core_body::part_a::memory::tests::an_own_delete_that_reaches_a_row_someone_else_wrote_is_refused_whole`
  (the mend of the row only named holders read, its part 2.1: a claim is a write on its subject): ben, who states the
  claim about ana's entity, must now be shown that entity, so he states it while the bench's Owner, and ana is the
  Owner for her delete. What the test proves is unchanged: an own delete that reaches another's claim is refused
  whole. The name is kept.
- core-memory `rows::the_kinds_and_words_are_declared_once` (the owner's ruling PERSONBAND-OWNER-READ, its second half:
  the Owner's access to a held row is logged): Memory declares one more kind, `memory.owner_access`, the Owner's access
  log of this machine's acts, and it stays on one machine; the test's list of the kinds that stay names it. What the
  test proves is unchanged: each kind is declared once and every kind travels unless it is one named to stay. The name
  is kept.
- `g50_a_private_threads_turn_is_read_by_its_roster_and_the_owner_alone` (core-memory, cw-c-keeper-3): a member who left a private thread now reads the turns written while they were in and none after (Scope's SP-3, core-scope room.rs sights_of), where c-keeper-2 pinned that they read none; the assert on `dee` is turned, the rest stands.
- core-gate-tests `carried_call::{the_owners_forwarded_send_asks_as_a_members_and_is_refused_would_hold,
  a_write_nested_under_a_reads_only_forward_is_refused_not_a_read}` and
  `carried_probe::forward::a_grant_change_nested_inside_a_forward_is_refused_direct_only` (need G34, the carried
  call's second short mend: a refused forward is a carried answer too): in each, the TARGET's body ends with the
  refusal of an act nested in it, so the step is now handed the Gate's one word `gate.carry_target_refused` and keeps
  nothing; the nested word (`gate.carry_would_hold`, `gate.carry_not_a_read`, `gate.direct_only`) is read on the
  caller's receipt of the forward in place of the bridge's own row. What the tests prove is unchanged: the nested act
  is refused by that word and nothing lands. The names are kept.
- core-gate-tests `walk::held_row_on_two_machines::the_list_that_stands_is_the_list_of_the_write_that_stands` (the
  served floor, run 2: every put of an act carries the readers it was served, and a row born of a held kind names its
  writer): B's page of the same origin on machine 2 writes its operation into the same document under B's field, so
  the document (given whole or not at all) is given to neither A nor B; A is still given its page's row on both
  machines and B nothing. Before, A was handed B's words under A's list. What the test proves is unchanged: the list
  that stands is the list of the write that stands, and B is given nothing of A's page. The name is kept.

## Row checkin-reversible-work-never-asks: a person with no role is not asked about reversible work (22 Dec 2026)

A person (a human or an agent) whose Grant carries no role with a cell now does the reversible work inside the vault
with no ask; before, `AlwaysAsk` stood wherever no role had a cell. The tests below used a person with no role only as
a way to get an act that asks. Each now says so itself: the Owner's own `AlwaysAsk` row about reversible work stands
for that person. What each test proves is unchanged and every name is kept.

- core-gate-tests `g1::{g1_3_a_held_inner_call_resumes_as_the_same_act,
  g1_3_a_held_inner_call_is_the_same_act_when_its_caller_runs_again_after_the_answer,
  g1_3_a_denied_inner_call_ends_the_outer_act_that_waited_on_it}`,
  `g1::ports::t12_a_grant_taken_back_between_the_judgement_and_the_read_stops_the_read`,
  `call::fill_tests::g1_a_fill_started_by_a_packs_own_job_answers_a_read_at_once_and_holds_a_write_for_an_ask` and the
  five tests of `tick::joined` that let Bob in through `two_people`: the row is written before the act that waits.
- core-gate-tests `exact_act_grants::held_basis_is_not_exchangeable`, `owner_key_upgrade` (Birch's widening accept) and
  `rename_person::rename_write_time_recheck_refuses_ended_standing` (its two agents): the same row, before the held call.
- core-gate-tests `opening_yes_runs_attached_act`, its three tests: the agent's work asks by the Owner's row, so the
  count of mode rows each test pins is 1 where it was 0; it still does not grow, which is what the count is there to
  show (an "Approve always" is a Grant and never a mode row).
- proofs-host `run_cut::post_launch_extra_grants_session_place_cut_and_checkin_widening`: the row stands at launch and
  is taken back before the later acts.
- host-home `mcp_form::{facts_do_not_authorise, form_dispatch_with_tasks_extension_uses_ordinary_path}`: the harness
  whose seat has no role writes the row for that seat, so its `tasks.create` is still answered "held".
- pack-affect `gate::a_read_answers_nothing_for_an_unrated_or_unshown_claim_and_a_rating_by_hand_clears_only_what_it_is_shown`.
- pack-agent-dispatch `runs::custom_named_write_seat_weaker_parent_shared_power_and_held_spawn_matrix` (Alice's row is
  taken back before the seats run).
- pack-booking `readers`, its six tests of a confirm, a move and a cancel that wait on the calendar's held act.
- pack-build-cache `a_remove_takes_the_callers_own_result_and_its_row_of_ids_in_one_commit_and_refuses_another_storers`
  and the two tests of `held_remove`.
- pack-egress-policy `sentences`, the test of sentence 8 (a member's change of a normal key is admitted and held).
- pack-experiment-loop, every test on `bed_asking(true)`: the writer's fork asks by the row; the pack's own work asks
  as in a new vault, as before.
- pack-git-bridge `owner_key_origin::opening_signal_origin`, pack-tool-connectors
  `owner_key_tools::opening_signal_tools` and pack-work-planning `owner_key_market::opening_signal_market`: the caller
  of the "ask policy" half.
- pack-gpu-jobs `gate`, the two tests in which Bea changes a normal key, and the four tests of `held_create`.
- pack-grant-slate `sentences::{an_agent_proposes_a_wider_row_for_itself_and_its_own_accept_is_refused,
  with_the_key_at_its_default_no_draft_proposes_never_ask_and_an_agent_cannot_switch_it}`.
- pack-model-routing
  `held_first_caller::{a_callers_verb_held_first_at_the_depth_a_pack_calls_is_served_after_two_yeses_by_one_request,
  an_attempt_of_a_caller_held_first_made_after_a_bind_names_the_places_turn_and_its_one_yes_carries_the_fill}`.
- pack-span-summary `gate`, the test of a request held first.
- pack-trusted-contact `gate::{a_held_accept_that_ends_done_keeps_no_held_row_past_its_end,
  today_a_contact_who_is_not_shown_their_own_row_is_not_given_the_relation_and_cannot_accept_it}`.

In these nine a member who holds `setting.set` changes a normal key, the control beside the refusal of a risky one. The
call was not signed, and was held for the Owner's yes before the Gate came to the signature; with no ask the Gate wants
the signature at once (`gate.sign_this_first`), so the member's own device signs it (`set_signed`, `call_signed`). The
refusal of the risky key, which each test is there for, is unchanged.

- pack-browser-automation `gate::on_a_signed_in_origin_a_click_that_cannot_be_classed_is_no_act_and_only_the_owner_changes_that_rule`,
  pack-clipboard `gate`, the test of sentence 8, pack-context-board
  `owed::the_fence_of_outside_text_is_changed_by_the_owner_only_and_the_change_stands_in_a_stored_row`, pack-lens
  `versions::a_tree_whose_leaf_holds_an_address_is_refused_and_names_the_setting_and_a_member_cannot_switch_the_key`,
  pack-persona `a_member_cannot_set_either_risky_key_and_the_owner_can`, pack-rented-machine-providers
  `gate::a_member_cannot_change_the_boot_image`, pack-sandbox-runner
  `gate::the_three_risky_keys_are_changed_by_the_owner_only`, pack-speaker-recognition
  `speaker_enroll_needs_yes_is_changed_by_the_owner_only_and_a_caller_is_matched_and_never_enrolled` and pack-tasks
  `gate`, the test of its sentence 8.

These assert something else now:

- core-checkin `t13_a_packs_standing_grant_is_the_default_of_its_reversible_work_and_a_row_still_decides`: a pack with
  no standing Grant is still asked, read through `mode_in_force_by_row_or_role` (the composition for a holder that is
  not a person); the plain `mode_in_force` now answers for a person.
- core-gate-read `judge::tests::{ga_8_a_read_never_waits,
  the_payer_of_a_pending_hold_is_asked_first_and_alone_when_the_act_itself_would_go}`: the act that asks beside the
  read, and the act whose payer is asked first, is a send; a plain write by a person with no role no longer asks.
- proofs-host `asked_by_packs::a_members_own_signed_set_of_a_risky_key_is_refused_until_a_grant_of_the_owners_names_it`:
  once the Owner's Grant names the key, the member's own signed set lands with no ask and with no never-ask row; the
  refusal before that Grant is unchanged.
- host-home `code_mode_finished_e2e`, the test of a member's TypeScript program: the member's first note is done at
  once, where it was held first and the never-ask row came with the answer; the program's erase still waits.
