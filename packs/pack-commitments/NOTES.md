# pack-commitments: notes after the mend run

- Lines of Rust: 1,667 of code (tests apart) and 1,172 of tests, against 6,235 old lines (5,714 ported or rewritten, 521
  dropped).
- `cargo check -p pack-commitments` after a one-line edit: 0.42 s, 0.57 s and 0.52 s; `cargo test -p pack-commitments`,
  build and run: 3.77 s, 4.60 s and 4.78 s (`tools/crate_seconds.sh`, 4 jobs, the median of 3, three times, on the
  builders' machine at a load of 17 to 36).
- One outside crate beyond the workspace's own: `serde_json` (already in the workspace, at its lock's version): the
  promise's form is JSON text in its record, read with a closed schema. No door reads JSON: a verb's input is postcard.

## The gate (the brief, section 6), sentence by sentence

| # | Sentence | Result | Test (`tests/real_vault/main.rs`) |
| --- | --- | --- | --- |
| 1 | coming due, due and lapsed, each once; the promise unchanged | PASSED | `a_promise_whose_due_time_passes_gets_coming_due_due_and_lapsed_each_once_and_its_claim_is_unchanged` |
| 2 | close and reopen between phases: the late phase once, none twice | PASSED | `with_a_close_and_a_reopen_between_two_phases_the_late_phase_fires_once_at_the_next_tick_and_no_phase_fires_twice` |
| 3 | an interval: one lapses, the next comes due; a second run makes no second occurrence | PASSED | `a_promise_with_an_interval_one_occurrence_lapses_and_the_next_still_comes_due_and_a_second_run_of_project_for_the_same_window_makes_no_second_occurrence` |
| 4 | keep with no reference refused; release on the debtor's own word refused; after a keep no deadline fires | PASSED on one machine (C-4: who wrote a row is proved on the machine that applied the act) | `keep_with_no_reference_is_refused_release_on_the_debtors_own_word_is_refused_and_after_a_keep_no_further_deadline_of_that_occurrence_fires`, and the two release tests below |
| 5 | a task's result from the holder whose accept counts keeps the open occurrence; another's changes nothing | PASSED against the example pack `tasks` of the test set-up (the real pack has not landed) | `a_result_of_a_task_that_a_promise_names_from_the_holder_whose_accept_counts_makes_the_open_occurrence_read_as_kept_and_a_result_from_another_holder_changes_nothing` |
| 6 | a reader with no Grant at the place gets nothing from get or ledger | PASSED | `a_reader_with_no_grant_at_the_promises_place_gets_neither_the_promise_nor_its_occurrences_from_get_or_ledger` |
| 7 | erasing the turn removes promise, occurrences, due rows, evidence; no deadline fires after | PASSED (its ticks allow the core's one `store.feed_gap`, C-3) | `erasing_the_turn_a_promise_was_born_from_removes_the_promise_its_occurrences_its_due_rows_and_its_evidence_and_no_deadline_of_theirs_fires_afterwards` |
| 8 | 8,193 bytes refused naming `commitments.text_max`; raised, it lands | PASSED | `a_text_of_8193_bytes_is_refused_and_names_commitments_text_max_and_with_the_key_raised_the_same_text_lands` |
| 9 | no row that leaves the Store, after all of the above | PASSED | `after_all_of_the_above_the_vault_holds_no_row_that_leaves_the_store_the_pack_sent_nothing_and_woke_nobody`: a keep, a release, a replace, a task's result, an erase and their deadlines in one vault, then a scan of every stored row whose table is not the pack's; the same scan ends the test of every other sentence |

The four every pack owes: installed and used with no step by hand (every test: the core's install verb and a tick);
close, reopen and tick with the same result once (2); a second reader who must not see does not see, without the
power and at another place (6); an erase reaches everything with the pack's body switched off, by a scan of every
stored row for the promise's words and for every table of the pack, and no deadline fires after it is switched on (7).

PASSED beside the gate: ANOTHER pack is told each `commitments.due` row and reads it through `commitments.get_due`
(`another_pack_that_hears_commitments_due_is_told_each_phase_row_once`, with an example pack of the test set-up that
hears the kind). While the due row was a row of a plain table that pack was told none of the three (C-2); as the derived
record of Memory's that the brief names, it is told each.

Sentence 5 is proved against `tests/real_vault/tasks_example.rs`, an example pack of this test set-up named `tasks`
that carries the PUBLISHED rows of `tasks` whole (the task as an Entity of Memory's, `ResultRow` with `behind` and
`judged`, `TaskSeen` in its order), lets only the holder finish and only the owner fail. The entry that hears reads
the task through `tasks.get` and rests the evidence on the task's entity ("a task with a result" in the brief): Memory
takes no row of a plain table, as `tasks.result` is, as a source of a record. The pack `tasks` has not landed: THE TEST WITH THE REAL PACK AS A
DEV-DEPENDENCY IS OWED AFTER ITS LANDING (compare one `TaskRef` and one `TaskSeen` byte for byte).

## The old rules, each with its test (old paths under `crates/oneiron/src/`)

| Old rule | Old place | Test |
| --- | --- | --- |
| a release rests on the word of the one it is owed to, about this promise | the brief's rule of evidence | `a_release_that_points_at_a_row_of_the_counterparts_about_anything_else_releases_nothing_and_their_row_about_this_promise_does`, `the_one_a_promise_is_owed_to_releases_it_by_their_own_call_and_that_ends_its_deadlines` |
| a promise not yet open is released on a decline, a void or an expiry (Inert -> Released) | `commitment/write.rs` (the inert birth), `commitment/types.rs` `can_transition_to` | `a_promise_not_yet_open_is_released_with_no_word_as_on_a_decline_a_void_or_an_expiry_of_its_signing_document` |
| a link names a stored task and an open promise | `commitment_lifecycle.rs`, the link door's guard | `link_refuses_a_source_that_is_no_stored_task_and_a_promise_that_is_not_open` |
| a count in a week takes the week of now; no skipped week is back-filled | `commitment_schedule.rs` `next_quota_due` | `a_count_in_a_week_takes_the_week_of_now_and_back_fills_no_skipped_week`, and the property `a_count_in_a_week_goes_on_in_the_week_of_now` |
| a promise withdrawn while open never lapses, its phases are dropped (FIX 22383, FIX 23511) | `commitment_lifecycle.rs`, the brief's fulfilment and the lapse sweep | `a_promise_archived_while_open_never_lapses_and_its_phases_are_dropped` |
| a witness's guess is a proposal and takes no effect | `commitment_lifecycle.rs`, the proposal's predicate | `a_promise_found_by_extraction_is_a_proposal_and_takes_no_effect_until_a_person_accepts_it`, `an_agent_opens_no_proposal_and_an_agents_own_promise_lands_as_a_models_output` |
| what an agent owes is a commitment; a schedule must be present | `commitment/types.rs` `validate` | `an_agents_promise_of_another_strength_and_a_promise_with_no_schedule_are_refused_not_rewritten` |
| lapsed is strictly after the moment (`LifecycleDue.at < now`) | `commitment_lifecycle.rs`, the lapse sweep | `lapsed_is_committed_strictly_after_the_due_moment_and_not_at_it`, and the property of the phases |
| the lead of one promise (`lead_seconds`) | `commitment_schedule.rs`, the schedule's payload | `the_lead_time_of_one_promise_is_carried_and_moves_its_coming_due` |
| the ledger lists open promises; only a third party owes on the owed-by side | `commitment_ledger.rs` | `the_ledger_gives_what_is_owed_to_and_by_one_counterpart_sorted_by_due_time` |
| a repeated close adds nothing; the old `can_transition_to` | `commitment_lifecycle.rs`, `commitment/types.rs` | the release, replace and keep tests |

Also kept, as the first build had them: a closed schema (an unknown, doubled, missing or wrongly typed field is refused);
a text not empty and within `commitments.text_max`; a payload or birth reference not empty and within
`commitments.reference_max`; an interval's period and a quota's count positive; a time zone or rule not empty and within
`commitments.schedule_text_max`; only a commitment comes due; an occurrence's id is the fingerprint of its promise and
window, never of a run; a window holds its due moment; a lead longer than the epoch saturates; a quota's slots are made
at the start of their ISO week, at most `commitments.project.slots_per_pass` in one run; a keep needs a reference the
vault holds (the old `UserDone` with a row beside it).

## From the old code

| Piece | Mark | Old lines | New lines |
| --- | --- | --- | --- |
| The promise (`commitment/types.rs`, `codec.rs`, `mod.rs`) | PORT | 774 | `forms.rs` 342 (all forms of the pack) |
| The writes and the rule of evidence (`commitment/write.rs`, `commitment_lifecycle.rs`, `commitment/instance_state.rs`) | PORT | 1,076 | `body/writes.rs` 325, `body/mod.rs` 255 |
| The schedule and its evaluator (`commitment_schedule.rs`, `commitment_schedule/payload.rs`, `projection/occurrences.rs`) | PORT | 1,096 | `schedule.rs` 146 |
| The ledger (`commitment_ledger.rs`) | PORT | 299 | `body/reads.rs` 70 |
| The declaration and its keys (`commitment/setting_keys.rs`) | REWRITE | 159 | `declaration.rs` 142, `lib.rs` 145 |
| Occurrences and phases (`commitment_schedule/projection.rs`, `projection/doors.rs`, `due.rs`, `commitment/lapse_batch.rs`) | REWRITE | 1,422 | `body/jobs.rs` 242 (93 of them the published forms of `tasks.get`) |
| The due index and its sweep (`store/commitment_due.rs`) | DROP | 521 | none: one deadline per promise and per occurrence |

## The kinds, and what `commitments.state` holds

Five kinds. `commitments.promise` is a record of Memory's; `commitments.due` and `commitments.evidence` are DERIVED
records of Memory's (the brief's shape: their source is the promise, so its readers read them, its erase takes them and
a pack that hears them is told); `commitments.occurrence` and `commitments.state` are tables of the pack's own, keyed
under the promise. An occurrence row names the due record of each phase it passed and the evidence that settled it.
- `commitments.state` holds, for one promise: the state a move set (not yet open, open, released, replaced; NEVER kept),
  the id of the task that works for it, the id of the promise that replaced it, the index of the next slot
  `commitments.project` makes, and the moment it was opened. Ids, a number, a moment and a state: no word of content.
  It is needed while the promise is a record: a record is written once, and these five change after its birth.
- "Kept" is stored nowhere. An occurrence row names its evidence; it READS as kept while that evidence record stands
  in the reader's view, and a promise of one occurrence reads as kept from the same evidence. `keep` and the heard
  result both go through `settle` (`body/writes.rs`), the one place an occurrence is settled.

Choices (marked in the code): `CHOICE[promise-record]` a promise is a Memory record, not a claim (see NOT done);
`CHOICE[occurrence-row]` occurrences and states are tables of the pack's own keyed under the promise (the brief has
the occurrence as a derived claim: see NOT done);
`CHOICE[deadlines]` one armed job per promise and per occurrence, no scan; `CHOICE[lapse-row]` a lapse is a due row,
the promise is not moved; `CHOICE[calendar-rule]` a calendar rule, and a quota week in a zone other than UTC, are
refused with `commitments.calendar_rule_not_built`; `CHOICE[release-word]` a row is "about this promise" by the field
`commitments.releases` (a row's sources cannot be read through the contract).

`commitments.lead` is offered at the vault alone, against the brief's "vault and person": a job reads the values of its
one act (the guide, part 3), so a value at a person's place would never be applied. One promise's own lead is a field of
the promise.

## What stays after an erase, and why

Nothing of the pack's: the promise is a record whose `written_from` names the turn; its occurrences and its state row
are keyed under its id and declared `erased_with`; a due row is a record that names the promise as its source; the
evidence is a record that names the promise and the row it rests on as sources. Test 7 scans every stored row for the promise's words and for every table `commitments.*`, with the
pack's body switched off. An erase of the row a keep rested on takes the evidence, and the occurrence and the promise
read as open again (`an_erase_of_the_row_the_evidence_rests_on_leaves_no_kept_occurrence_behind`).

## NOT done, each with its reason

- THE PROMISE AS A CLAIM and the occurrence as a derived claim (the brief, section 2); the due row IS the derived
  record the brief names. The claim's form reads now (C-1 is met), and a claim is accepted and withdrawn from a pack's
  seat. Two things are missing: a claim is about an ENTITY the reader is shown, and the brief names no entity a promise
  is about (a question for the lead); and a move of a promise as "a newer claim" needs a move of the contract that
  supersedes a claim (C-7: the core's verb `memory.supersede_claim` takes a form a pack cannot name).
  `CHOICE[promise-record]` stays.
- NO INDEX BY TASK: the entry that hears scans the pack's own state rows, once for each stretch of heard changes
  that tells a result, however many results it tells (C-6). An index row
  `<task>/<promise>` must go with its promise in an erase with the body switched off, so it must name the promise as
  its source; a row cannot name a source put in the same batch, which is where `make` and `replace` would write it.
- The deadlines of an occurrence whose evidence was erased are not armed again: it reads as open and will not lapse.
  The pack is not told of the erase of a row it only named as a source.
- A promise archived and later restored is armed for nothing: its phases were dropped while it was archived.
- "Released" and "replaced" are states the state row holds, as the old code's terminal statuses were: a release whose
  word was erased afterwards still reads as released (its evidence is gone with the word). Only "kept" is read from
  the evidence that stands. Whether a release should fall with its evidence is a question for the lead.
- A counterpart who is no person of the vault (a contact outside) can give no word this pack can check: the one who
  wrote a row is the person whose call it was. Such a promise is released while it is not yet open, or kept.
- A calendar rule and a zone other than UTC (refused, `CHOICE[calendar-rule]`).

## Names others lean on

`NAMES.md` in the builder's folder; in short: `commitments.make`, `commitments.open`, `commitments.release` (e-sign,
meetings) with the forms of `src/forms.rs`; the kind `commitments.due` (a record of Memory's; whoever reminds hears it,
takes the record's id from the heard key and reads `DueRow` through `commitments.get_due`, the promise through
`commitments.get`); the field `commitments.releases` of a record that releases a promise.
