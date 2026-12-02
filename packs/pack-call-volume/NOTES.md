# pack-call-volume: notes at the second mend run's tip

## The three numbers (on the builders' machine, a shared machine under load near 20)
- Check after a one-line edit: 0.35 s (4 jobs).
- Tests: 2.7 s to run 29 tests (1.3 s build, 1.3 s run) (`tools/test_change.py`): 16 pure, 13 through the base host; ONE test
  binary `tests/call_volume/main.rs`.
- Lines of Rust: 1,999 by `wc -l`, of them 1,205 code and 794 tests. The code stands for 1,149 old lines; 80 of the
  1,205 are the forms of `tasks` spelt again (NAMES[tasks]), which a pack cannot name. This run added 76 lines of
  code for five rules the old code had (the erase guard of a report, the withdrawal of an ask, the folded names and
  the new check, the lapse of a question nobody answers) and one it did not (the second ask after a "no").

## The gate (the brief, section 6)
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | a caller's tally crosses `volume.per_caller` and is reported: the call answered, one question open | PART | `s1_a_real_callers_crossing_is_reported_its_own_calls_return_their_answers_and_one_question_is_open` proves: a person let in with a Grant makes its own call through the Gate before the crossing, after the report of a crossing about THAT caller and after a second one; each call is done and the last two show the one open question about the caller. NOT proved: the tally is the reporter's number, not the core's (G189) |
| 2 | a known agent under a Grant that covers the verb: "valid burst" by the rule, no model, no person | NOT PASSED | VOL-GRANT-COVERS (a body cannot read a Grant through `core-pack-api`) |
| 3 | the typed path unsure: one question of `tasks` reaches the role that may answer; its answer written with the answerer as source; no call held | NOT PASSED | G9 (`checkin.decide`), VOL-ROLE-HOLDERS (whom `tasks.ask` asks). Proved beside it, against the real `tasks`: `the_ask_this_pack_sends_is_taken_by_the_real_tasks_and_its_stored_settlement_reads_in_this_packs_form` |
| 4 | the same kind of crossing while an answer is in force writes no new question and adds a count | NOT PASSED in a vault (no rung can answer today: VOL-GRANT-COVERS, VOL-ROLE-HOLDERS); the rule is a property (`an_answer_covers_the_next_crossing_for_its_seconds_and_is_kept_when_a_new_question_opens`) and the open-question half is in s1 |
| 5 | after a close and a reopen one tick sweeps the open question again; a replay asks no model again and leaves one question of `tasks` | PART: `a_close_a_reopen_and_ticks_sweep_the_open_question_again_and_leave_one_question` proves the sweep runs once before and once after, with no ask, one question; the `tasks` half is NOT PASSED (VOL-ROLE-HOLDERS) |
| 6 | a Member reads no question; an Admin reads and labels one; the row holds counts and names, no content | PASSED | `s6_a_member_reads_no_question_an_admin_reads_and_labels_one_and_the_row_holds_counts_and_names` (the Member's refusal is the Gate's `grant.missing_power`; out of the question's place it is `volume.no_such_question`) |
| 7 | an erase of the caller reaches the questions about it | PASSED, four cases: (a) `s7_an_erase_of_the_caller_reaches_every_question_about_it_and_no_other`: the questions ABOUT the caller, of every kind, go in the erase's commit, and after a sweep run BEFORE the erase the sweep's place holds no id: a scan of every stored row of both tables of the pack (keys, bodies as stored and read in their form) finds the id's 33 bytes in no row; (b) `s7_an_erase_of_a_caller_takes_its_id_out_of_another_subjects_question_that_names_it`: another subject's question that NAMES the caller, at two places, by the entry that hears, for a caller let in BEFORE the pack's install (VOL-HEARD-ERASE is mended in the core: the test pinned the gap and is turned round); (c) `a_report_after_the_erase_of_a_caller_opens_no_question_about_it_and_names_it_nowhere`: a later report that still counts the erased caller. NOT PASSED: (d) the withdrawal of a queued ask on an erase waits for VOL-ROLE-HOLDERS (no ask can be made in a vault, so no asked question exists; C-9 is mended in the core and the call names the question's place, but it has run in no vault); the rule which asks go is a pure test (`an_erase_withdraws_the_ask_of_each_asked_question_that_named_the_id_and_no_other`). |
| 8 | money: the rule rung takes no hold; the typed question takes its hold below the typed path; the line short. Owner locked out: "a bot" changes no Grant; `volume.on` off: no call treated differently | PART: `s8_with_volume_on_off_no_call_is_treated_differently` PASSED; `s8_the_label_a_bot_changes_no_grant_and_the_caller_under_its_grant_calls_again` proves a LABEL "a bot" on a real caller that holds a Grant (no rung answers "a bot" today): `grant.show` answers the same bytes and the caller's next call is done. The money half is NOT PASSED (G9) |
| 9 | a flood of plain reads inside one machine opens a question | NOT PASSED | G189 |

Also: `an_erase_of_a_question_leaves_no_row_of_the_pack`;
`a_label_past_its_horizon_and_a_report_from_another_place_are_refused_by_their_words`;
`a_report_with_many_names_is_cut_not_refused_and_a_threshold_of_zero_reads_as_the_default`;
`a_sweep_takes_its_page_from_after_the_last_key_swept_so_that_no_open_question_starves` (and a sweep by hand cut to
the call's place). Pure: `a_question_asked_with_no_id_lapses_its_seconds_after_its_last_crossing`,
`a_question_settled_with_no_answer_is_asked_again_once_after_its_seconds_then_left_to_a_label`,
`a_covered_crossing_folds_its_names_in_and_a_caller_not_named_before_opens_the_question_again`,
`the_sweep_order_of_a_question_is_a_fingerprint_of_its_whole_key_with_no_byte_of_the_id`.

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
FIX 3520, through `tasks.ask.withdraw`). NEW, not in the old code (the lead's rule): an ask settled with no answer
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
- STAYS, not reachable today (VOL-ROLE-HOLDERS: nobody can be asked, so no ask exists): (1) the ask of a question
  that NAMED the caller is withdrawn by the entry that hears through `tasks.ask.withdraw` (a nested call at the
  question's place), built and proved as a pure rule, run in no vault; (2) the ask of a question ABOUT the caller:
  that question goes in the erase's commit, so the entry that hears no longer reads its ask's id, and the ask's
  text (which names the caller's id) stays in the row of `tasks` (a line for the lead: ASK-ABOUT-ERASED).

## What is NOT done, each with its reason
- The rule rung never passes (VOL-GRANT-COVERS) and the person rung names nobody (VOL-ROLE-HOLDERS): every open
  question stays open, the sweep says so in `Swept.left_open`. No stand-in (the lead's ruling).
- The typed rung (G9) is not built and has no rung in the code: the sweep declares no money loss until it is.
- The person rung is built and NOT reachable in a vault: what it sends and reads is proved as values and against
  the real `tasks` (request, answer and stored settlement, byte for byte and by name), but the nested call itself
  (sent in the core's frame at the question's place) and the sweep's own read of `tasks.settlement` under the
  pack's Grant have run in no vault.
- An ask that was made and whose id did not read back leaves its question asked with no id: the sweep never asks
  again and cannot find the settlement; a person's label is its later word, and the question lapses
  `volume.answer.covers_seconds` after its last crossing, so the next crossing opens a new one (ASK-NO-ID, its
  mend for today). Reachable only after VOL-ROLE-HOLDERS.
- The verb `volume.answer` is taken out with its form and its two words: nothing called it (the sweep reads the
  settlement row by its key `<ask>/settlement`; `tasks` publishes it as not heard by design). It comes back when a
  heard settlement (G2) calls it.
- One earlier answer only: when a second answer lapses, the answer before it leaves the store (`earlier` holds the
  last answer only).
- A report of any kind is taken from a holder of `volume.report`: the kind is a free name and no declared list
  bounds it (one row for each subject and kind). It bites when another pack reports; only the Owner holds
  `volume.report` today.
- No receipt word is declared: no act of the pack ends in one.
- Two machines that report one subject and kind write one key; the store's meeting rule picks one row (no count is
  summed).
- A read and a sweep read every row of the table (linear in the questions kept); no key removes an answered one.

## The names other packs lean on
None lean on this pack. Its names are in the job folder's `NAMES.md`: `volume.report` (`ReportArgs` with its
`kind` -> `Reported`) is what an owner of a crossing calls; kind `volume.question` is not heard by design.

## Undo and class, as declared
Every write a person or a job calls is `checkin.class.reversible_work` and `Undo::Unstated`: a report takes back
no row, and a label replaces a label but cannot be taken back to none. `volume.heard` is the entry that hears:
standing-grant work, `Undo::Unstated`, called by the core alone, under the power `memory.write` the pack asks; its
one nested call is `tasks.ask.withdraw`, which the pack asks for itself.
