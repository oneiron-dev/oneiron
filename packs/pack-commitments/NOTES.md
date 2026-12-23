# pack-commitments: notes after the sixth run (a mend on the landed pack)

- The sixth run: +37 lines of code (88 added, 51 taken out: the heard entry hears `tasks.fact` and judges a keep
  again) and +92 of tests; `cargo check -p pack-commitments` after a one-line edit 0.37 s; the pack's tests through
  `test_change.py`: build 0.2 s, run 1.1 s, 56 pass (on the builders' machine). The figures below are the fourth run's.
- Lines of Rust: 1,801 of code (tests apart) and 1,386 of tests, against 6,235 old lines (5,714 ported or rewritten, 521
  dropped). The example pack `tasks` of the test set-up (273 lines) is deleted: the tests run against the real pack.
- `cargo check -p pack-commitments` after a one-line edit: 0.33 s, 0.34 s and 0.29 s; the pack's tests through
  `test_change.py`: build 0.3 s, run 2.7 s (4 jobs, on the builders' machine at a load near 18).
- One outside crate beyond the workspace's own: `serde_json` (already in the workspace, at its lock's version): the
  promise's form is JSON text in its record, read with a closed schema. No door reads JSON: a verb's input is postcard.

## The gate (the brief, section 6), sentence by sentence

| # | Sentence | Result | Test (`tests/real_vault/main.rs`, with `who_ends_a_promise.rs` and `whose_result_keeps.rs` beside it: one binary; every test with the REAL pack `tasks` installed beside it) |
| --- | --- | --- | --- |
| 1 | coming due, due and lapsed, each once; the promise unchanged | PASSED | `a_promise_whose_due_time_passes_gets_coming_due_due_and_lapsed_each_once_and_its_claim_is_unchanged` |
| 2 | close and reopen between phases: the late phase once, none twice | PASSED | `with_a_close_and_a_reopen_between_two_phases_the_late_phase_fires_once_at_the_next_tick_and_no_phase_fires_twice` |
| 3 | an interval: one lapses, the next comes due; a second run makes no second occurrence | PASSED | `a_promise_with_an_interval_one_occurrence_lapses_and_the_next_still_comes_due_and_a_second_run_of_project_for_the_same_window_makes_no_second_occurrence` |
| 4 | keep with no reference refused; release on the debtor's own word refused; after a keep no deadline fires | PASSED on one machine (C-4: who wrote a row is proved on the machine that applied the act). "On the debtor's own word" holds for every path, in any number of calls (the section below). A keep disarms the occurrence's phases, as the brief's section 2 has it; the entry that hears arms them again when the evidence goes | `keep_with_no_reference_is_refused_release_on_the_debtors_own_word_is_refused_and_after_a_keep_no_further_deadline_of_that_occurrence_fires`, `the_one_who_owes_ends_no_open_promise_by_a_replace_nor_by_a_replace_and_then_a_release`, and the two release tests below |
| 5 | a task's result from the holder whose accept counts keeps the open occurrence; another's changes nothing | PASSED, against the REAL pack `tasks` (a dev-dependency since its landing; both packs installed by the core's verb, every task created, accepted, finished, failed and set aside through `tasks`' own verbs). The entry that hears asks `tasks.get` at the heard row's place (C-9, met by the core). The done result of the holder whose accept counts keeps the occurrence that was open when the result that CLOSED the task was written, of every open promise linked to the task, whoever holds it; the owner's failing of the task (a result that is not the holder's) keeps nothing, and `tasks` lets no one else finish it | `whose_result_keeps::a_result_of_a_task_that_a_promise_names_from_the_holder_whose_accept_counts_makes_the_open_occurrence_read_as_kept_and_a_result_from_another_holder_changes_nothing`, the other tests of `whose_result_keeps.rs`, and for the holder's and the fork's rules the two unit tests `whose_done_result_keeps::*` (src/tests.rs) |
| 6 | a reader with no Grant at the place gets nothing from get or ledger | PASSED | `a_reader_with_no_grant_at_the_promises_place_gets_neither_the_promise_nor_its_occurrences_from_get_or_ledger` |
| 7 | erasing the turn removes promise, occurrences, due rows, evidence; no deadline fires after | PASSED (its ticks allow no refusal; C-3 is mended in the core) | `erasing_the_turn_a_promise_was_born_from_removes_the_promise_its_occurrences_its_due_rows_and_its_evidence_and_no_deadline_of_theirs_fires_afterwards` (the body switched off), `erasing_the_turn_a_kept_promise_was_born_from_with_the_body_on_puts_no_occurrence_back_and_no_deadline_fires` (the body on: the entry that hears the evidence go finds the occurrence going with its promise and puts nothing back) |
| 8 | with nothing set a text of 10,000 bytes lands; with `commitments.text_max` set to 8,192 the same text is refused naming the key | PASSED | `hosts/home/tests/limits_agent_packs.rs`: `a_commitment_of_ten_thousand_bytes_is_taken_until_the_owner_sets_a_smaller_size` |
| 9 | no row that leaves the Store, after all of the above | PASSED | `after_all_of_the_above_the_vault_holds_no_row_that_leaves_the_store_the_pack_sent_nothing_and_woke_nobody`: a keep, a release, a replace, a task's result, an erase and their deadlines in one vault, then a scan of every stored row whose table is not the pack's; the same scan ends the test of every other sentence |

The four every pack owes: installed and used with no step by hand (every test: the core's install verb and a tick);
close, reopen and tick with the same result once (2); a second reader who must not see does not see, without the
power and at another place (6); an erase reaches everything with the pack's body switched off, by a scan of every
stored row for the promise's words and for every table of the pack, and no deadline fires after it is switched on (7).

PASSED beside the gate: ANOTHER pack is told each `commitments.due` row and reads it through `commitments.get_due`
(`another_pack_that_hears_commitments_due_is_told_each_phase_row_once`, with an example pack of the test set-up that
hears the kind). While the due row was a row of a plain table that pack was told none of the three (C-2); as the derived
record of Memory's that the brief names, it is told each.

Sentence 5 is proved against the real pack `tasks`; the example pack `tasks` of the earlier runs is deleted. Two of
its rules the real verbs cannot reach on one machine (only the holder of the open try finishes): a DONE result by one
who does not hold the task, and a task that reads as done beside a fork. Both are reached when facts of two machines
meet: a take the owner's Assigned stands over still counts its try, and the fold tests a cancel BEFORE a fork, so a
task cancelled over a fork reads as the done result that landed before the cancel (packs/pack-tasks/src/state.rs,
`state_of`). They are proved in the unit tests on the real fold and its published `TaskSeen`, each red with its rule
deleted (the sixth run): `whose_done_result_keeps::a_done_result_by_one_who_does_not_hold_the_task_keeps_nothing_and_the_same_result_by_its_holder_keeps`,
`whose_done_result_keeps::a_task_cancelled_over_a_fork_reads_as_done_in_the_fold_and_keeps_nothing_while_whose_accept_counts_is_disputed`.

## A heard result: at which moment, in which order, and whose (the third mend run)

- AT WHICH MOMENT. WHETHER the task is done is read from the task as it stands (`tasks.get` at the heard row's
  place); WHEN is the moment of the result that CLOSED it: the latest Gate's stamp of the task's `tasks.result` rows
  the view gives (one row for each try; an earlier one is a try that was set aside), whichever of them the stretch
  tells. The earliest occurrence that is not kept and whose lapse moment came after that moment is kept, also when a
  late tick has committed its lapsed record in between (the brief, section 3: evidence stands over a lapse that did
  not see it); a result written after the lapse moment keeps nothing of that occurrence, also before any tick wrote
  the lapsed record, and so does a try set aside before the due moment whose done try came after the lapse
  (`a_try_set_aside_before_the_due_moment_and_the_done_one_after_the_lapse_told_in_one_stretch_keep_nothing_of_the_lapsed_occurrence`).
  "Open" is one function of moments (`open_at`), for the ledger (at now) and for a heard result.
  What a late tick still changes: in a tick a day after the due moment the armed phase job fires BEFORE the entry
  hears the result, and commits all three `commitments.due` rows (coming due, due, lapsed); the entry then keeps the
  occurrence, which reads as kept and names those records, and a pack that hears `commitments.due` was told a lapse
  (`a_task_done_before_the_due_moment_and_heard_after_it_keeps_the_occurrence_and_a_later_tick_changes_nothing`
  asserts the three rows after the late tick and the same three after a later one).
- A REDO, AND A KEEP JUDGED AGAIN (the sixth run). The entry hears `tasks.fact` as well as `tasks.result`: the
  owner's `tasks.redo` writes an Assigned fact that sets the closing result aside. Whenever a stretch tells a fact or
  a result of a task a promise names, every keep that rests on that task (the evidence records written from its
  entity, `rows_written_from`) is judged again from the task as it stands: it stays only while the task reads as
  done by its holder AND the evidence was written at or after the result that now closes the task. Otherwise the
  occurrence is open again, by the same code as an erased evidence (written without it, its phases armed for now),
  and is then judged as open for this stretch's result. So a keep told in one stretch and set aside in a later one
  is undone (`a_result_the_owner_sets_aside_by_a_redo_after_a_tick_keeps_nothing_and_a_second_finish_after_the_lapse_does_not_keep_the_promise`;
  told in one stretch with a late finish: `a_keep_older_than_the_result_that_now_closes_the_task_is_undone_when_the_redo_and_a_late_finish_are_told_in_one_stretch`),
  which is what the same rows told in one stretch already gave. The old code is silent: a fulfilled promise never
  reopened, and nothing in it set a brief's completion aside (old `commitment_lifecycle.rs`, 270 to 320). The
  evidence record that no longer keeps stays, as a row of what was once said.
- IN WHICH ORDER. The entry reads the view after the whole stretch. A stretch that tells a result and the erase of
  the old evidence of the same occurrence used to put the occurrence row twice (settled, then open again): the last
  put won and the keep was undone (seen in the test with the skip removed). An occurrence a result of the stretch has
  kept is now skipped by the part that opens again. NOT covered: a result heard in an EARLIER stretch, while another
  evidence still kept the occurrence, keeps nothing; when that evidence goes later the occurrence is open again and
  the result, told once, is not asked again.
- WHOSE. The old `fulfill_commitments_for_brief` (old `commitment_lifecycle.rs`, lines 270 to 320: every target of the
  brief's `Fulfills` edges that is open is fulfilled, with no word about who completed the brief) is carried as it
  stands: a done task keeps every open promise linked to it, WHOEVER held and finished it; the Owner's promise
  handed to another as a task is kept by their work. What guards it is the LINK: `commitments.link`, and a
  `commitments.make` that names a task, are the act of the one who owes or of the one it is owed to (anyone else:
  `commitments.not_a_party`; a replace carries the task a party linked). The one who owes is `obligor.entity`, and
  for a promise of kind Owner also an Owner of the vault (`core.owners()`), whatever id the promise names: the old
  ledger allowed one that is not his own (C-10, met). Tests:
  `a_task_linked_by_the_one_who_owes_and_finished_by_another_keeps_and_a_task_nobody_of_the_two_linked_keeps_nothing`,
  `a_link_by_one_who_neither_owes_the_promise_nor_is_owed_it_is_refused_and_the_one_who_owes_and_the_one_owed_link`.
- A WATCHER KEEPS (a stated choice, the lead's call). A watcher task has no holder and no assignee; `tasks`' own job
  writes its result at its due time and the fold reads it as the owner's done. With no holder to differ from, the
  holder's rule passes it: a promise a party links to a watcher reads as kept at the watcher's due time, also one an
  agent owes (a keep by hand is refused to an agent). The link is the guard, as for every task.
- THE MOMENT reads every result row of the task, also one set aside or one that closes nothing (a try's failed
  result); the fold's closing result skips both. On one machine no result is written after the closing done, so they
  agree; with rows merged from another machine a later non-closing row makes the pack judge late (and, since the
  sixth run, judge an older keep as set aside). The mend wants `tasks` to publish the closing result's moment in
  `ResultSeen` (a line for the lead, not filed as a need of the core).

## Who can end what is owed: every path, walked for the one who owes

THE ONE WHO OWES NEVER ENDS WHAT THEY OWE BY THEIR OWN ACTS, in any number of calls.
- `commitments.release` of an OPEN promise: only the own call of the one it is owed to, or a record they wrote whose
  field `commitments.releases` names this promise. The debtor's call, a row the debtor wrote, a row of the counterpart's
  about anything else: `commitments.no_evidence`.
- `commitments.replace`: the replacement is made OPEN (the old write door: "new commitment status must be open"; one not
  yet open: `commitments.not_open`), by a person or by the agent who owes it, and keeps who owes, to whom and how
  strongly. A replacement that changes one of the three ends what was owed: it passes only as the own call of the one
  the promise is owed to (`commitments.no_evidence` otherwise). So a replace and then a release ends nothing: the
  replacement is owed to the same person, and its release asks their word again. A replacement may move the due time
  and the text: the promise is still owed, and the one it is owed to sees it on their ledger.
- A promise NOT YET OPEN was never in force. It is born only as a proposal or as the draft of a signing document
  (birth `EsignDocument`); any other make that states it is refused (`commitments.input_unreadable`), and no move
  takes an open promise back to it. A draft is released by the one who made it (a void, an expiry) or by the one it
  would be owed to (a decline); a proposal by a person, as only a person accepts one. Anyone else:
  `commitments.not_open`. The pack does not read the signing document itself: see NOT done.
- `commitments.link` and a heard result: a link (and a make that names a task) is the act of the one who owes or of
  the one it is owed to, and names a task that `tasks.get` shows the caller; the done result of the holder whose
  accept counts, whoever that is, makes the occurrence that was open as the closing result was written read as KEPT.
  That is a promise done, with the task as its evidence (the old `fulfill_commitments_for_brief`), not a release; a
  failed result keeps nothing; an erase of the task takes the evidence. So the one who owes (a member) may link their
  own promise to their own task and keep it by finishing it, with no word of the one it is owed to: as the old code,
  where the brief's completion fulfilled it.
- `commitments.keep` by hand: a person's act with a row of the vault that is none of the pack's own five kinds (the
  old explicit source of a fulfilment). An agent's keep is a witness's guess and closes nothing; the preset `delegate`
  (an agent's Grant) holds no `commitments.keep` (`the_delegate_preset_holds_every_power_but_keep_and_a_member_holds_keep`).
Tests: `the_one_who_owes_ends_no_open_promise_by_a_replace_nor_by_a_replace_and_then_a_release`,
`a_promise_is_made_not_yet_open_only_as_a_proposal_or_a_signing_draft_and_a_draft_is_released_only_by_its_maker_or_the_one_it_would_be_owed_to`,
`a_proposal_is_released_by_a_person_and_an_agents_release_of_it_is_refused`, and sentence 4's and 5's.

## The old rules, each with its test (old paths under `crates/oneiron/src/`)

| Old rule | Old place | Test |
| --- | --- | --- |
| a release rests on the word of the one it is owed to, about this promise | the brief's rule of evidence | `a_release_that_points_at_a_row_of_the_counterparts_about_anything_else_releases_nothing_and_their_row_about_this_promise_does`, `the_one_a_promise_is_owed_to_releases_it_by_their_own_call_and_that_ends_its_deadlines` |
| a promise not yet open is released on a decline, a void or an expiry (Inert -> Released) | `commitment/write.rs` (the inert birth), `commitment/types.rs` `can_transition_to` | `a_promise_not_yet_open_is_released_with_no_word_as_on_a_decline_a_void_or_an_expiry_of_its_signing_document`, and the two tests of who releases one (above) |
| a link names a stored task and an open promise | `commitment_lifecycle.rs`, the link door's guard | `link_refuses_a_source_that_is_no_stored_task_and_a_promise_that_is_not_open` |
| a count in a week takes the week of now; no skipped week is back-filled | `commitment_schedule.rs` `next_quota_due` | `a_count_in_a_week_takes_the_week_of_now_and_back_fills_no_skipped_week`, and the property `a_count_in_a_week_goes_on_in_the_week_of_now` |
| a promise withdrawn while open never lapses, its phases are dropped (FIX 22383, FIX 23511) | `commitment_lifecycle.rs`, the brief's fulfilment and the lapse sweep | `a_promise_archived_while_open_never_lapses_and_its_phases_are_dropped` |
| a witness's guess is a proposal and takes no effect | `commitment_lifecycle.rs`, the proposal's predicate | `a_promise_found_by_extraction_is_a_proposal_and_takes_no_effect_until_a_person_accepts_it`, `an_agent_opens_no_proposal_and_an_agents_own_promise_lands_as_a_models_output`, `what_an_agent_states_another_owes_is_a_proposal_whatever_flag_it_carries_and_an_agents_keep_or_replace_closes_nothing` (who states is read from the act's proved writer, not from the flag `extracted`) |
| a witnessed fulfilment "cannot close the live obligation" | `commitment_lifecycle.rs`, the fulfilment proposal; `commitment/types.rs`, the explicit sources | the same test: an agent's `commitments.keep` is refused, `commitments.no_evidence` |
| a finished brief fulfils every open commitment linked to it, whoever finished it | `commitment_lifecycle.rs` `fulfill_commitments_for_brief` (lines 270 to 320) | `a_task_linked_by_the_one_who_owes_and_finished_by_another_keeps_and_a_task_nobody_of_the_two_linked_keeps_nothing` |
| a fulfilment settles the instance that is open | `commitment_lifecycle.rs` `fulfill_commitments_for_brief` | `a_tasks_result_keeps_the_occurrence_that_is_open_and_never_one_that_lapsed`, `a_task_done_before_the_due_moment_and_heard_after_it_keeps_the_occurrence_and_a_later_tick_changes_nothing`, `a_task_done_after_the_lapse_keeps_nothing_of_the_lapsed_occurrence`, `a_try_set_aside_before_the_due_moment_and_the_done_one_after_the_lapse_told_in_one_stretch_keep_nothing_of_the_lapsed_occurrence`, `over_a_close_and_a_reopen_across_the_due_moment_a_result_written_before_it_keeps_and_one_written_after_the_lapse_does_not` |
| a keep's reference is a row of the vault that is none of the pack's own | the brief's rule of evidence | `a_keep_that_names_a_due_record_an_evidence_or_another_promise_is_refused` (judged by the row's KIND) |
| what an agent owes is a commitment; a schedule must be present | `commitment/types.rs` `validate` | `an_agents_promise_of_another_strength_and_a_promise_with_no_schedule_are_refused_not_rewritten` |
| lapsed is strictly after the moment (`LifecycleDue.at < now`) | `commitment_lifecycle.rs`, the lapse sweep | `lapsed_is_committed_strictly_after_the_due_moment_and_not_at_it`, and the property of the phases |
| the lead of one promise (`lead_seconds`) | `commitment_schedule.rs`, the schedule's payload | `the_lead_time_of_one_promise_is_carried_and_moves_its_coming_due` |
| the ledger lists open promises; only a third party owes on the owed-by side | `commitment_ledger.rs` | `the_ledger_gives_what_is_owed_to_and_by_one_counterpart_sorted_by_due_time` |
| a repeated close adds nothing; the old `can_transition_to` | `commitment_lifecycle.rs`, `commitment/types.rs` | the release, replace and keep tests |

Also kept, as the first build had them: a closed schema (an unknown, doubled, missing or wrongly typed field is refused);
a text not empty and within `commitments.text_max`; a payload or birth reference not empty and within
`commitments.reference_max`; an interval's period and a quota's count positive; a time zone or rule not empty and within
`commitments.schedule_text_max` (the three are not set by default: no limit until somebody sets one); only a commitment comes due; an occurrence's id is the fingerprint of its promise and
window, never of a run; a window holds its due moment; a lead longer than the epoch saturates; a quota's slots are made
at the start of their ISO week, at most `commitments.project.slots_per_pass` in one run; a keep needs a reference the
vault holds (the old `UserDone` with a row beside it).

## From the old code

| Piece | Mark | Old lines | New lines |
| --- | --- | --- | --- |
| The promise (`commitment/types.rs`, `codec.rs`, `mod.rs`) | PORT | 774 | `forms.rs` 347 (all forms of the pack) |
| The writes and the rule of evidence (`commitment/write.rs`, `commitment_lifecycle.rs`, `commitment/instance_state.rs`) | PORT | 1,076 | `body/writes.rs` 394, `body/mod.rs` 264 |
| The schedule and its evaluator (`commitment_schedule.rs`, `commitment_schedule/payload.rs`, `projection/occurrences.rs`) | PORT | 1,096 | `schedule.rs` 146 |
| The ledger (`commitment_ledger.rs`) | PORT | 299 | `body/reads.rs` 71 |
| The declaration and its keys (`commitment/setting_keys.rs`) | REWRITE | 159 | `declaration.rs` 145, `lib.rs` 151 |
| Occurrences and phases (`commitment_schedule/projection.rs`, `projection/doors.rs`, `due.rs`, `commitment/lapse_batch.rs`) | REWRITE | 1,422 | `body/jobs.rs` 283 (93 of them were the forms of `tasks.get`, now types of `forms-tasks`) |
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
read as open again; the entry that hears the evidence go arms its deadlines again, so it then comes due and lapses
(`an_erase_of_the_row_the_evidence_rests_on_leaves_no_kept_occurrence_behind_and_its_due_and_lapsed_still_fire`).

## NOT done, each with its reason

- Of the readings' lines, what stays. A replacement by the one who owes may move the due time later, as often as
  they like (said under "Who can end"; the lead's call). `commitments.state` holds ONE task: a second link drops the
  first in silence (the old code linked by edges, so several briefs could fulfil one commitment). Each stretch that
  tells an erased evidence scans the vault's occurrence rows once (C-6). A result heard while another evidence kept
  the occurrence is not asked again when that evidence goes (the order part above). A late tick may commit the lapse
  of an occurrence that a result written in time keeps (the moment part above). A signing draft expired by the signing
  pack's own job is not released by this pack's rule (below).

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
- THE SCAN FOR A HEARD RESULT STAYS (C-6), bounded to one scan of the pack's state rows for a stretch; THE KINDS
  STAY (C-7): the promise a record, the occurrence and the state tables of the pack's own.
- AN EVIDENCE ERASED BEFORE THE PACK WAS TOLD OF IT (C-8, met by the core: an erase of a heard kind is always told).
  A keep disarms the occurrence's phases. The pack hears its own kind `commitments.evidence`: when one goes, the entry
  that hears writes the occurrence row again without it and arms the phases for now, so each phase whose moment passed
  is committed once, also when the keep and the erase fall between two ticks
  (`a_keep_and_the_erase_of_the_row_it_rested_on_between_two_ticks_leave_the_occurrence_open_and_it_comes_due_and_lapses`).
  The occurrence that named an evidence is found by one scan of the pack's occurrence rows for a stretch (C-6).
- A WITNESSED FULFILMENT IS REFUSED, NOT STORED: the old code wrote a fulfilment proposal that a person could act on;
  here an agent's keep ends in `commitments.no_evidence` and leaves no row. A stored proposal of a keep is owed.
- WHO STATES A PROMISE: a PERSON's statement of what the Owner or a third party owes lands as stated (the old surface
  action); only an agent's and an outside writer's is forced to a proposal. The Owners are readable now
  (`core.owners()`) and used for the link's rule; this rule does not change with them.
- THE SIGNING DOCUMENT IS NOT READ: a draft is released by its maker or the one it would be owed to, whatever the
  document's state. The check "its document was declined, voided or expired" needs the published read of the
  signing pack. A draft made by a person's call and expired by that pack's own job is not released by this rule.
- Of the second reading's LOW lines, not done: a unit test of `open_slots` with `next_slot` put back (the guard on
  the occurrence's id is still run by no test). The form of `tasks.get` (a type of `forms-tasks`) is decoded from the
  real pack's answer in every test of a heard result.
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

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: An open promise ends only on the word of the one it is owed to, in a record that counterpart wrote naming it. Guard: `tests/real_vault/main.rs::a_release_on_the_debtors_own_word_about_the_promise_is_refused`. Break: in `src/body/writes.rs`, `word_of_the_counterpart`, `.filter(|row| key.table == TABLE_RECORD && row.stamp.who == counterpart)?;` becomes `.filter(|row| key.table == TABLE_RECORD && (row.stamp.who == counterpart || true))?;`.
- **read/write beyond grant**: what an agent or outside writer states another owes is a proposal until a person opens it, never an open promise in that person's name. Guard: `tests/owner_key_commitments.rs::the_parties_tie_their_own_promise_and_an_opening_ties_only_the_owners`. Break: in `src/body/writes.rs`, `make`, `let proposal = extracted || !states_their_own(cx, core, &promise);` becomes `let proposal = extracted && false;`.
