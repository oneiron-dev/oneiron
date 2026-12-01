# pack-commitments: notes of the first build

- Lines of Rust: 1,380 of code (tests apart) and 628 of tests, against 6,235 old lines (5,714 ported or rewritten, 521
  dropped).
- `cargo check -p pack-commitments` after a one-line edit: 1.31 s, 1.41 s, 1.89 s, then 0.46 s at the tip (`tools/crate_seconds.sh`,
  4 jobs, on the builders' machine at a load of 22 to 35). `cargo test -p pack-commitments`: 3.7 s, 4.7 s, 8.6 s.
- One outside crate beyond the workspace's own: `serde_json` (already in the workspace, at its lock's version): the
  promise's form is JSON text in its record, read with a closed schema.

## The gate (the brief, section 6), sentence by sentence

| # | Sentence | Result | Test (`tests/real_vault/main.rs`) |
| --- | --- | --- | --- |
| 1 | coming due, due and lapsed, each once; the promise unchanged | PASSED | `a_promise_whose_due_time_passes_gets_coming_due_due_and_lapsed_each_once_and_its_claim_is_unchanged` |
| 2 | close and reopen between phases: the late phase once, none twice | PASSED | `with_a_close_and_a_reopen_between_two_phases_the_late_phase_fires_once_at_the_next_tick_and_no_phase_fires_twice` |
| 3 | an interval: one lapses, the next comes due; a second run makes no second occurrence | PASSED | `a_promise_with_an_interval_one_occurrence_lapses_and_the_next_still_comes_due_and_a_second_run_of_project_for_the_same_window_makes_no_second_occurrence` |
| 4 | keep with no reference refused; release on the debtor's own word refused; after a keep no deadline fires | PASSED (on one machine; C-4 filed) | `keep_with_no_reference_is_refused_release_on_the_debtors_own_word_is_refused_and_after_a_keep_no_further_deadline_of_that_occurrence_fires`, and `a_release_on_the_word_of_the_one_it_is_owed_to_lands_and_ends_its_deadlines` |
| 5 | a task's result from the holder whose accept counts keeps the open occurrence; another's changes nothing | NOT PASSED, C-2 (the test fails on today's core) | `a_result_of_a_task_that_a_promise_names_from_the_holder_whose_accept_counts_makes_the_open_occurrence_read_as_kept_and_a_result_from_another_holder_changes_nothing` |
| 6 | a reader with no Grant at the place gets nothing from get or ledger | PASSED | `a_reader_with_no_grant_at_the_promises_place_gets_neither_the_promise_nor_its_occurrences_from_get_or_ledger` |
| 7 | erasing the turn removes promise, occurrences, due rows, evidence; no deadline fires after | PASSED (its ticks allow the core's one `store.feed_gap`, C-3) | `erasing_the_turn_a_promise_was_born_from_removes_the_promise_its_occurrences_its_due_rows_and_its_evidence_and_no_deadline_of_theirs_fires_afterwards` |
| 8 | 8,193 bytes refused naming `commitments.text_max`; raised, it lands | PASSED | `a_text_of_8193_bytes_is_refused_and_names_commitments_text_max_and_with_the_key_raised_the_same_text_lands` |
| 9 | no row that leaves the Store | PASSED | `after_all_of_the_above_the_vault_holds_no_row_that_leaves_the_store_the_pack_sent_nothing_and_woke_nobody` |

The four every pack owes: installed and used with no step by hand (every test: the core's install verb and a tick);
close, reopen and tick with the same result once (2); a second reader who must not see does not see, without the
power and at another place (6); an erase reaches everything with the pack's body switched off, by a scan of every
stored row for the promise's words and for every table of the pack, and no deadline fires after it is switched on (7).

Sentence 5 is proved against `tests/real_vault/tasks_example.rs`, an example pack of this test set-up named `tasks`
that writes `tasks.result` rows and answers `tasks.get` in the form `tasks` published (NAMES at 6ab3d39e). The pack
`tasks` has not landed: THE TEST WITH THE REAL PACK AS A DEV-DEPENDENCY IS OWED AFTER ITS LANDING (compare one
`TaskRef` and one `TaskSeen` byte for byte). Today the entry that hears is never told the row (C-2), so the test fails.

## From the old code (paths in the old repository, `crates/oneiron/src/`)

| Piece | Mark | Old lines | New lines |
| --- | --- | --- | --- |
| The promise (`commitment/types.rs`, `codec.rs`, `mod.rs`) | PORT | 774 | `forms.rs` 312 (all forms of the pack) |
| The writes and the rule of evidence (`commitment/write.rs`, `commitment_lifecycle.rs`, `commitment/instance_state.rs`) | PORT | 1,076 | `body/writes.rs` 263, `body/mod.rs` 191 |
| The schedule and its evaluator (`commitment_schedule.rs`, `commitment_schedule/payload.rs`, `projection/occurrences.rs`) | PORT | 1,096 | `schedule.rs` 135 |
| The ledger (`commitment_ledger.rs`) | PORT | 299 | `body/reads.rs` 62 |
| The declaration and its keys (`commitment/setting_keys.rs`) | REWRITE | 159 | `declaration.rs` 134, `lib.rs` 136 |
| Occurrences and phases (`commitment_schedule/projection.rs`, `projection/doors.rs`, `due.rs`, `commitment/lapse_batch.rs`) | REWRITE | 1,422 | `body/jobs.rs` 142 |
| The due index and its sweep (`store/commitment_due.rs`) | DROP | 521 | none: one deadline per promise and per occurrence |

Rules kept, each with where: a closed schema (unknown, doubled, missing or wrongly typed field refused; a property
caught that serde reads a missing `Option` as none, now refused); a text not empty and within `commitments.text_max`;
a payload or birth reference not empty and within `commitments.reference_max`; an interval's period and a quota's
count positive; a time zone or rule not empty and within `commitments.schedule_text_max`; what an agent promises is a
commitment (`CommitmentStrength::resolve`); only a commitment comes due; an occurrence's id is the fingerprint of its
promise and window, never of a run; a window holds its due moment; a lead longer than the epoch saturates ("visible at
once"); coming due at due minus the lead, due and the lapse check at the due moment (the old `Lead`, `Due`,
`LifecycleDue`); a quota's slots are made at the start of their ISO week, at most `commitments.project.slots_per_pass`
in one run; a keep needs a reference the vault holds; a release needs a row the counterpart wrote; a repeated close adds
nothing; the old `can_transition_to` (not yet open goes to open or released; open goes to kept, released, replaced or
a lapse row; a closed promise moves no more); an occurrence of a released or replaced promise acts no more; a promise found by extraction is a proposal.

Choices (marked in the code): `CHOICE[promise-record]` a promise is a Memory record, not a claim (C-1);
`CHOICE[occurrence-row]` occurrences, states and due rows are tables of the pack's own keyed under the promise;
`CHOICE[deadlines]` one armed job per promise and per occurrence, no scan; `CHOICE[lapse-row]` a lapse is a due row,
the promise is not moved; `CHOICE[calendar-rule]` a calendar rule, and a quota week in a zone other than UTC, are
refused with `commitments.calendar_rule_not_built` (the core names no one place for dates). `commitments.lead` is offered
at the vault only (the guide: a key a job reads sits at the vault alone); the brief said vault and person.

## What stays after an erase, and why

Nothing of the pack's: the promise is a record whose `written_from` names the turn; its occurrences, state and due rows
are keyed under its id and declared `erased_with`; the evidence is a record that names the promise and the row it rests
on as sources. Test 7 scans every stored row for the promise's words and for every table `commitments.*`.

## NOT done

- The promise as a CLAIM, as the design has it: the core can read a claim now (C-1 met at `rebuild` 53543baa), which
  did not reach this worktree in this run; the next run merges it and drops `CHOICE[promise-record]`.
- Sentence 5 (C-2). Doors proved beyond the gate: a replace disarms the old
  promise (`a_replaced_promise_fires_no_deadline_and_its_replacement_comes_due_in_its_place`), a link and its undo
  (`a_link_names_the_task_and_a_link_to_the_task_before_undoes_it`), the ledger's two lists and order
  (`the_ledger_gives_what_is_owed_to_and_by_one_counterpart_sorted_by_due_time`).
- A calendar rule and a zone other than UTC (refused, `CHOICE[calendar-rule]`).
- The witness's guess is marked a proposal (`PromiseSeen.proposal`), and nothing else gates on it yet.

## Names others lean on

`NAMES.md` in the builder's folder; in short: `commitments.make`, `commitments.open`, `commitments.release` (e-sign,
meetings) with the forms of `src/forms.rs`, and the kind `commitments.due` (`DueRow`, stored by name; whoever reminds
hears it).
