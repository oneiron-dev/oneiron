# pack-call-volume: notes at the fifth run's tip (after landing 40)

## The three numbers (on the builders' machine, shared with other builders)
- Check after a one-line edit: 0.63 s (4 jobs, while the tests of another run were building).
- Tests: 44 tests (19 pure, 25 through the base host), about 1.7 s to run; ONE test binary
  `tests/call_volume/main.rs`. `tools/test_change.py`'s seconds are in the hand-in.
- Lines of Rust: 2,513 by `wc -l`, of them 1,316 code and 1,197 tests. The code stands for 1,149 old lines; 92 of the
  1,316 were the forms of `tasks` spelt again (NAMES[tasks]): since then they are the types of `forms-tasks`, the
  crate `tasks` publishes them in, which `forms.rs` names in one place (`tasks`). The fourth mend run added 60
  lines of code net (79 added, 19 taken out): an ask that ended in `tasks` frees its question, an answer settled
  before a withdrawal is kept, a cancelled ask is read with `tasks.get` past the covers seconds, and an answered
  question that a new caller reopens is asked anew. The fifth run (after landing 40) added 8 lines of code net: the
  ask of a caller's question is `about` that caller.

## The gate (the brief, section 6)
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | a caller's tally crosses `volume.per_caller` and is reported: the call answered, one question open | PART | `s1_a_real_callers_crossing_is_reported_its_own_calls_return_their_answers_and_one_question_is_open`: a person let in with a Grant makes its own call through the Gate before the crossing, after the report of a crossing about THAT caller and after a second one; each call is done and the last two show the one open question. NOT proved: the tally is the reporter's number, not the core's (G189) |
| 2 | a known agent under a Grant that covers the verb: "valid burst" by the rule, no model, no person | NOT PASSED | VOL-GRANT-COVERS (a body cannot read a Grant through `core-pack-api`) |
| 3 | the typed path unsure: one question of `tasks` reaches the role that may answer; its answer written with the answerer as source; no call held | PART | `s3_one_question_of_tasks_reaches_the_owners_and_their_answer_is_written_with_the_answerer_as_its_source`, against the real `tasks`, under the Owner's row "reversible work never asks": the sweep asks ONE question of the vault's Owners (`core.owners()`), the Owner answers through `tasks.answer`, the next sweep writes the answer with the Owner as its source, the caller's own calls are done meanwhile. The Owner's other words in `tasks` are heard as well (fourth mend run): a cancelled ask frees its question (`an_ask_the_owner_cancelled_frees_its_owed_question_at_the_next_sweep_and_no_withdrawal_is_tried_again`, `an_asked_question_whose_ask_the_owner_cancelled_opens_past_the_covers_seconds_and_is_asked_once_more`), an answer given before a withdrawal is kept (`an_answer_given_before_the_ask_is_withdrawn_is_kept_as_the_earlier_answer_and_the_new_check_is_asked`), and a new caller after the Owner's answer is asked anew (`an_answered_question_a_new_caller_reopens_after_two_asks_is_put_to_the_owner_once_more`). NOT PASSED: the Admin step before the Owners (VOL-ROLE-HOLDERS: the holders of a role are not told to a body); the typed path (G9); under the default policy the sweep's nested `tasks.ask` is held and opens no ask of the Owner's (TAG-N10, the chief's) |
| 4 | the same kind of crossing while an answer is in force writes no new question and adds a count | PASSED (under the Owner's row, as 3) | `s4_the_same_kind_of_crossing_while_an_answer_is_in_force_writes_no_new_question_and_adds_a_count`; the rule is also a property (`an_answer_covers_the_next_crossing_for_its_seconds_and_is_kept_when_a_new_question_opens`) |
| 5 | after a close and a reopen one tick sweeps the open question again; a replay asks no model again and leaves one question of `tasks` | PASSED (the `tasks` half under the Owner's row, as 3) | `a_close_a_reopen_and_ticks_sweep_the_open_question_again_and_leave_one_question` (the sweep runs once before and once after, no ask); `s5_after_a_close_and_a_reopen_the_sweep_runs_again_and_leaves_one_question_of_tasks` (asked, closed, reopened, swept twice: the same one ask of `tasks` stands, `asks` 1) |
| 6 | a Member reads no question; an Admin reads and labels one; the row holds counts and names, no content | PASSED | `s6_a_member_reads_no_question_an_admin_reads_and_labels_one_and_the_row_holds_counts_and_names` (the Member's refusal is the Gate's `grant.missing_power`; out of the question's place it is `volume.no_such_question`) |
| 7 | an erase of the caller reaches the questions about it | PASSED: (a) `s7_an_erase_of_the_caller_reaches_every_question_about_it_and_no_other`: the questions ABOUT the caller, of every kind, go in the erase's commit; after the hearing a scan of every stored row of both tables finds the id's 33 bytes in no row, and the sweep's place is written back to empty; (b) `s7_an_erase_of_a_caller_takes_its_id_out_of_another_subjects_question_that_names_it` (at two places, a caller let in BEFORE the install); (c) `a_report_after_the_erase_of_a_caller_opens_no_question_about_it_and_names_it_nowhere`; (d) PASSED under the Owner's row: `s7_an_erase_marks_the_ask_that_named_the_caller_owed_and_the_sweep_withdraws_it_leaving_one_ask` (the hearing marks the ask owed and calls nothing; the sweep withdraws it, the row no longer says owed, the question is asked again over the scrubbed names, one ask stands, `asks` 2) and `s7_a_held_withdrawal_leaves_the_ask_owed_and_one_ask_standing_and_sends_no_second_ask` (the Owner's row back to "always ask": the sweep's act is held, the question stays owed, one ask stands, two sweeps send no second). (e) PASSED against the real `tasks`: `s7_the_erase_of_a_caller_takes_the_ask_about_it_in_tasks_and_nothing_of_the_pack_waits_on_it` (the ask is `about` the caller; it stands and is in the Owner's list; the erase, with this pack's body switched off, takes it: no stored row holds its id, the Owner's list holds none, no question waits on it, and a sweep after it makes no nested call, counted from the stored receipts) |
| 8 | money: the rule rung takes no hold; the typed question takes its hold below the typed path; the line short. Owner locked out: "a bot" changes no Grant; `volume.on` off: no call treated differently | PART: `s8_with_volume_on_off_no_call_is_treated_differently` PASSED; `s8_the_label_a_bot_changes_no_grant_and_the_caller_under_its_grant_calls_again` (`grant.show` answers the same bytes, the caller's next call is done). The money half is NOT PASSED (G9) |
| 9 | a flood of plain reads inside one machine opens a question | NOT PASSED | G189 |

Also: `an_erase_of_a_question_leaves_no_row_of_the_pack`;
`a_label_past_its_horizon_and_a_report_from_another_place_are_refused_by_their_words`;
`a_report_with_many_names_is_cut_not_refused_and_a_threshold_of_zero_reads_as_the_default`;
`a_sweep_takes_its_page_from_after_the_last_key_swept_so_that_no_open_question_starves`;
`a_report_naming_a_tasks_id_opens_no_question` (a row of `memory.entity` that is no `people.person` is no caller);
`a_caller_not_named_before_keeps_the_ask_owed_until_the_sweep_withdraws_it_and_no_third_ask_goes_out` (the new check
in a vault, under the Owner's row: owed, withdrawn, asked anew, at most two asks);
`the_ask_this_pack_sends_is_taken_by_the_real_tasks_and_its_stored_settlement_reads_in_this_packs_form`. Pure:
`a_flood_whose_callers_churn_through_the_kept_names_is_asked_at_most_twice_and_never_twice_at_once` and its property
`under_any_churn_of_callers_a_question_is_asked_at_most_twice_and_never_twice_at_once` (the reader's case as the seed),
`a_covered_crossing_folds_its_names_in_and_a_caller_not_named_before_opens_the_question_again` (with an ask: kept,
owed), `an_erase_marks_the_ask_of_each_asked_question_that_named_the_id_owed_a_withdrawal_and_no_other`,
`the_ask_names_no_callers_id_and_its_forms_are_those_of_tasks_byte_for_byte`.

The rule rung, old and new: old `wire_health.rs:219-225` (`known_under_grant`) took a caller that was authenticated
and the owner or a live entity. The brief words it stricter, "a known agent under a Grant that covers the verb", so
it waits for a read of the Grant (VOL-GRANT-COVERS) and the rung answers false until then.

## The old lines
| piece | old file (lines) | new | how |
|---|---|---|---|
| the ladder and the label | `crates/oneiron-server/src/wire_health.rs` (588) | `ladder.rs` `rung`, `ask_spec`, `asked`, `after_settlement`, `due`, `moved`, `label_in_horizon`, `sweep_order`, `page_after`, `ask_to_withdraw`, `withdrawn`; `body.rs` sweep, label, heard | PORT |
| what a crossing is and its fold | `crates/oneiron-server/src/wire_health/evidence.rs` (516) | `ladder.rs` `crosses`, `kept_names`, `covers`, `fold`, `counted`, `without`; `body.rs` report | PORT |
| the thresholds as keys | `crates/oneiron-verb-wire/src/verbs/wire_health.rs` (45) | `declaration.rs` (nine keys, today's numbers) | REWRITE |
| the sentences in a real vault | none | `tests/call_volume/` | REWRITE |

Rules kept: one question per subject AND kind (old `evidence.rs`); a crossing into an open or still-covering
question adds a count and no row (old `fold`); the cover is `covers_seconds` after the later of the answer and the
last crossing (old `covers`); at most 16 names, largest counts first, the same in any order, the rest cut and never
refused (old `named`, `MAX_NAMED`); a row gone since the sweep read it stays gone (old `put_check`: the batch
expects the row's version); the rule first and for the kind of calls alone (a spend or an own rate is not cleared
by a Grant), then a person (old `GrantRule`, `ask`); for a verb's question the rule needs EVERY named caller known
(FIX 9531); the sweep reads every open question, a page at a time: it keeps the last key it took in the row
`volume.sweep_place` and starts after it (FIX 10866); an answered question's answer, answerer and label are kept on
the question that replaces it (`earlier`: the old decision "outlives the check"); the label's horizon runs from the
answer's moment (old `OUTCOME_HORIZON_SECS`); the answer's moment is the settlement's own, not the sweep's; a
threshold of 0 or below is not taken (the old verb refused it; here it reads as the default until G207); "a bot"
changes nothing but the row (old `tracing::warn` only); a label is `valid_burst` or `bot` (old `record_outcome`);
a report about a caller an erase took opens nothing and a name of such a caller is dropped (old `still_kept`,
`health_crossing_drop_erased_in_write_txn`, FIX 3520: the old code judged every actor named by an entity id and
left a name that was no entity id alone; here every `Subject::Caller` is a person or an agent, the form's one kind
of caller, so every one is judged, by whether the act's view gives its row of `people.person`); a covered crossing
folds its names in and a caller not named before makes the question a new check, open again, its answer kept as
`earlier` (old `superseded`, FIX 10868; every caller the crossing keeps is judged, FIX 9531); the queued ask of a
question an erase scrubbed is withdrawn and the question asked again over the scrubbed row (old `wire_health.rs`
FIX 3520, through `tasks.ask.withdraw`): the entry that hears marks the ask OWED (`QuestionState::Withdrawing`) and
calls nothing; the sweep withdraws it, counts a done withdrawal as made and waits on a held one; a withdrawal that
`tasks` refuses because the ask no longer stands (`tasks.not_in_that_state`, `tasks.no_such_task`: settled,
cancelled by the Owner, gone) frees the question too, and an answer its settlement holds is kept as `earlier`; only
the Gate's refusal keeps it owed; a caller not named before keeps an asked question's ask on the row, owed the same
way (old `Superseded { question, unit }`), and never resets the count of asks while it is asked or owed (at most
two per round); an ANSWERED question that a caller not named before reopens starts a new round (`asks` 0, old
`superseded`, FIX 10868 with FIX 9531: the new caller's check is asked), so a round ends only at a person's answer.
An asked question with no settlement past `volume.answer.covers_seconds` since its ask reads its ask with
`tasks.get`; one the Owner cancelled (Withdrawn) opens as after a settlement with no answer. NEW, not in the old code (the lead's rule): an ask settled with no answer
of the two is asked again ONCE, `volume.answer.covers_seconds` after the ask (old `poll` left such a check asked for
good and had no number of its own; `COVER_SECS`, 3,600, is that key's default), then left to a label; a question
asked with no id, or asked twice with no answer, lapses that many seconds after its last crossing.
Not carried (the lead's ruling on section 9): the tokio task, `Instant::now`, the 30-second ask budget, the four
cursors, the revision sets as rows (a subject and kind here is one key: the new check is the same row opened again),
the sources e-sign, limits, scans and own rates (`// CHOICE[vol-sources]`: each owner reports its
own kind and its crossing opens a question at any tally; that an e-sign ask goes to the sender first is its
owner's to carry when it reports). `// CHOICE[vol-2]`: the count is the core's and is never kept here.

## What stays after an erase, and why
- An erase of a question row takes it (tested by a scan of every stored row for a name only that question
  held). The Gate keeps the answers of `volume.report` and `volume.label`: ids, counts and states, never content.
- An erase of a caller (a person or an agent) takes every question ABOUT it, of every kind, in the same commit
  (the kind `volume.question` goes with `people.person`; sentence 7 (a)).
- The row `volume.sweep_place` holds no id (way A of the lead's line: a fingerprint of the whole key of the last
  question swept, `ladder::sweep_order`, and the page ordered by it). Why way A: three lines and no new dependency
  (`Id::of` is the contract's own fingerprint); way B would have left an id in the row until the hearing ran.
- DECISION (the lead's, on old FIX 3520): the scrub of an erased id out of OTHER subjects' questions is the pack's
  own. The entry `volume.heard` hears `people.person`; on an erase every question that names the id inside its body
  is written again without it: the name is dropped with its count, the subject's own tally stays, an answer
  (`state`, `earlier.by`) or a label (`label.by`) that person gave stands without the id (`ErasedPerson`, `None`).
  The core tells the erase also of a person the pack was never told of (VOL-HEARD-ERASE, mended). The entry reads
  the pack's own table once for each stretch that holds such an erase: linear in the questions kept.
- A report after the erase that still counts the caller opens no question under its id and names it in no
  question: `volume.report` keeps no caller whose row of `people.person` the act's view does not give.
- STAYS between the erase and the next tick: the id in other subjects' questions (the entry that hears runs at
  the tick after the erase, not in its commit).
- The row `volume.sweep_place` is written back to empty by the entry that hears an erase (its fingerprint may be
  of a key that began with the id; the next sweep starts at the first question).
- The ask of a question that NAMED the caller is marked owed by the entry that hears and withdrawn by the next
  sweep (7 (d)); until that sweep (or while the withdrawal is held) the one ask stands in `tasks`. The ask's text
  never names a caller's id (only "a caller" with its count, verbs by their names, and where to read the question).
- The ask of a question ABOUT the caller is `about` that caller (`AskSpec::about` of `tasks`, landing 40): the
  erase takes the ask, its answers and its settlement in `tasks`, as it takes the question in this pack; nothing of
  this pack waits on it after. Its text names no person (no id; "a caller" with its count, verbs by name). A verb's
  question names several callers: its ask is about nobody (the bytes of the first form) and goes on as above.
- An `about` the sweep's act is not shown (Memory refuses it): the code does NOT fall back; the refused ask leaves
  the question open and unlabelled, tried again at each sweep. The old code (`wire_health.rs`, `ask`) asked the
  Owner's ladder with no condition on who was shown the caller, so by the lead's line the ask should then go out with
  `about: None`: NOT DONE (no test yet reaches a caller the sweep is not shown; LEAD line ABOUT-NOT-SHOWN).

## What is NOT done, each with its reason
- The rule rung never passes (VOL-GRANT-COVERS). The person rung asks the Owners; the Admin step before them waits
  (VOL-ROLE-HOLDERS). Under the default policy a nested `tasks.ask` from the sweep is held and opens no ask of the
  Owner's (TAG-N10): the vault doors run under the Owner's row "reversible work never asks".
- The typed rung (G9) is not built and has no rung in the code: the sweep declares no money loss until it is.
- The pack hears `tasks.settlement` so that the sweep's view gives that row (the core gives another pack's row only
  of a heard kind); its entry that hears is called for each settlement and does nothing with it.
- An ask that was made and whose id did not read back leaves its question asked with no id: the sweep never asks
  again and cannot find the settlement; a person's label is its later word, and the question lapses
  `volume.answer.covers_seconds` after its last crossing, so the next crossing opens a new one (ASK-NO-ID, its
  mend for today). Reachable now that the Owners are asked.
- The verb `volume.answer` is taken out with its form and its two words: nothing called it (the sweep reads the
  settlement row by its key `<ask>/settlement`; `tasks` publishes it as not heard by design). It comes back when a
  heard settlement (G2) calls it.
- One earlier answer only: when a second answer lapses, the answer before it leaves the store (`earlier` holds the
  last answer only).
- A report of any kind is taken from a holder of `volume.report`: the kind is a free name and no declared list
  bounds it (one row for each subject and kind). It bites when another pack reports; only the Owner holds
  `volume.report` today.
- No receipt word is declared: no act of the pack ends in one.
- Open after the fourth mend run (the lead kept them out of it): a hold in the middle of a page (the reading's LOW:
  after a nested call comes back done, a later question of the same act that needs one could wait for the next
  sweep); the test that pins the default policy (TAG-N10: under it the sweep's receipt is Held and the Owner has no
  open ask); the fall-back to `about: None` when Memory refuses an `about` (above, ABOUT-NOT-SHOWN).
- The churn properties drive a copy of the sweep's ORDER of steps (`due`, the withdrawal's `reopened`, `may_ask`,
  `moved`); each step is the body's own function of `ladder`. One pure function for the whole step would take the
  two nested calls and the rule rung as closures with the held branch: more than the 30 lines the lead allowed.
- An asked question whose ask stands unanswered past `volume.answer.covers_seconds` is read with `tasks.get` at
  each sweep (one nested read for each such question in the page) until its settlement comes.
- Two machines that report one subject and kind write one key; the store's meeting rule picks one row (no count is
  summed).
- A read and a sweep read every row of the table (linear in the questions kept); no key removes an answered one.

## The names other packs lean on
None lean on this pack. Its names are in the job folder's `NAMES.md`: `volume.report` (`ReportArgs` with its
`kind` -> `Reported`) is what an owner of a crossing calls; kind `volume.question` is not heard by design.

## Undo and class, as declared
Every write a person or a job calls is `checkin.class.reversible_work` and `Undo::Unstated`: a report takes back
no row, and a label replaces a label but cannot be taken back to none. `volume.heard` is the entry that hears:
standing-grant work, `Undo::Unstated`, called by the core alone, under the power `memory.write` the pack asks; it
makes no nested call. The sweep's nested calls are `tasks.ask` and `tasks.ask.withdraw`, which the pack asks for
itself. A second ask after a "no" waits `volume.answer.covers_seconds` from the first ask (a deliberate change: the
old `poll` never asked again).
