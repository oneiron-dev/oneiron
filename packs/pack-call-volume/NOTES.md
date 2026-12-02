# pack-call-volume: notes at the mend run's tip

## The three numbers (on the builders' machine, a shared machine under load near 28)
- Check after a one-line edit: 0.33 s (4 jobs).
- Tests: 1.6 s to run 23 tests (`tools/test_change.py`; 3.9 s with the build of the test binary): 11 pure, 12
  through the base host; ONE test binary `tests/call_volume/main.rs`.
- Lines of Rust: 1,776 (`check_budget.py`), of them 1,129 code and 647 tests by `wc -l`. The code stands for 1,149
  old lines; 75 of the 1,129 are the forms of `tasks` spelt again (NAMES[tasks]), which a pack cannot name.

## The gate (the brief, section 6)
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | a caller's tally crosses `volume.per_caller` and is reported: the call answered, one question open | PART | `s1_a_real_callers_crossing_is_reported_its_own_calls_return_their_answers_and_one_question_is_open` proves: a person let in with a Grant makes its own call through the Gate before the crossing, after the report of a crossing about THAT caller and after a second one; each call is done and the last two show the one open question about the caller. NOT proved: the tally is the reporter's number, not the core's (G189) |
| 2 | a known agent under a Grant that covers the verb: "valid burst" by the rule, no model, no person | NOT PASSED | VOL-GRANT-COVERS (a body cannot read a Grant through `core-pack-api`) |
| 3 | the typed path unsure: one question of `tasks` reaches the role that may answer; its answer written with the answerer as source; no call held | NOT PASSED | G9 (`checkin.decide`), VOL-ROLE-HOLDERS (whom `tasks.ask` asks). Proved beside it, against the real `tasks`: `the_ask_this_pack_sends_is_taken_by_the_real_tasks_and_its_stored_settlement_reads_in_this_packs_form` |
| 4 | the same kind of crossing while an answer is in force writes no new question and adds a count | NOT PASSED in a vault (no rung can answer today: VOL-GRANT-COVERS, VOL-ROLE-HOLDERS); the rule is a property (`an_answer_covers_the_next_crossing_for_its_seconds_and_is_kept_when_a_new_question_opens`) and the open-question half is in s1 |
| 5 | after a close and a reopen one tick sweeps the open question again; a replay asks no model again and leaves one question of `tasks` | PART: `a_close_a_reopen_and_ticks_sweep_the_open_question_again_and_leave_one_question` proves the sweep runs once before and once after, with no ask, one question; the `tasks` half is NOT PASSED (VOL-ROLE-HOLDERS) |
| 6 | a Member reads no question; an Admin reads and labels one; the row holds counts and names, no content | PASSED | `s6_a_member_reads_no_question_an_admin_reads_and_labels_one_and_the_row_holds_counts_and_names` (the Member's refusal is the Gate's `grant.missing_power`; out of the question's place it is `volume.no_such_question`) |
| 7 | an erase of the caller reaches the questions about it | PASSED: `s7_an_erase_of_the_caller_reaches_every_question_about_it_and_no_other` (the questions ABOUT the caller, of every kind, in the erase's commit) and `s7_an_erase_of_a_caller_takes_its_id_out_of_another_subjects_question_that_names_it` (another subject's question that NAMES the caller, at two places, by the entry that hears). NOT PASSED for a caller let in before the pack's install and not changed since: VOL-HEARD-ERASE |
| 8 | money: the rule rung takes no hold; the typed question takes its hold below the typed path; the line short. Owner locked out: "a bot" changes no Grant; `volume.on` off: no call treated differently | PART: `s8_with_volume_on_off_no_call_is_treated_differently` PASSED; `s8_the_label_a_bot_changes_no_grant_and_the_caller_under_its_grant_calls_again` proves a LABEL "a bot" on a real caller that holds a Grant (no rung answers "a bot" today): `grant.show` answers the same bytes and the caller's next call is done. The money half is NOT PASSED (G9) |
| 9 | a flood of plain reads inside one machine opens a question | NOT PASSED | G189 |

Also: `an_erase_of_a_question_leaves_no_row_of_the_pack`;
`an_answer_by_hand_a_label_past_its_horizon_and_a_report_from_another_place_are_refused_by_their_words`;
`a_report_with_many_names_is_cut_not_refused_and_a_threshold_of_zero_reads_as_the_default`;
`a_sweep_takes_its_page_from_after_the_last_key_swept_so_that_no_open_question_starves` (and a sweep by hand cut to
the call's place).

## The old lines
| piece | old file (lines) | new | how |
|---|---|---|---|
| the ladder and the label | `crates/oneiron-server/src/wire_health.rs` (588) | `ladder.rs` `rung`, `ask_spec`, `asked`, `after_settlement`, `label_in_horizon`, `page_after`; `body.rs` sweep, answer, label | PORT |
| what a crossing is and its fold | `crates/oneiron-server/src/wire_health/evidence.rs` (516) | `ladder.rs` `crosses`, `kept_names`, `covers`, `fold`; `body.rs` report | PORT |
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
changes nothing but the row (old `tracing::warn` only); a label is `valid_burst` or `bot` (old `record_outcome`).
Not carried (the lead's ruling on section 9): the tokio task, `Instant::now`, the 30-second ask budget, the four
cursors, the revision sets and their supersede (FIX 10868: a subject and kind here is one key, so no set of
revisions arises), the sources e-sign, limits, scans and own rates (`// CHOICE[vol-sources]`: each owner reports its
own kind and its crossing opens a question at any tally; that an e-sign ask goes to the sender first is its
owner's to carry when it reports). `// CHOICE[vol-2]`: the count is the core's and is never kept here.

## What stays after an erase, and why
- An erase of a question row takes it (tested by a scan of every stored row for a name only that question
  held). The Gate keeps the answers of `volume.report`, `volume.answer` and
  `volume.label`: ids, counts and states, never content.
- An erase of a caller (a person or an agent) takes every question ABOUT it, of every kind, in the same commit
  (the kind `volume.question` goes with `people.person`; sentence 7, tested by a scan of every stored row for a
  name only that caller's two questions held).
- DECISION (the lead's, on old FIX 3520): the scrub of an erased id out of OTHER subjects' questions is the pack's
  own. The entry `volume.heard` hears `people.person`; on an erase or a delete every question that names the id
  inside its body is written again without it: the name is dropped with its count (the old code folded "without
  that actor"), the subject's own tally stays, an answer (`state`, `earlier.by`) or a label (`label.by`) that
  person gave stands without the id (`ErasedPerson`, `None`). Tested at two places of the vault. The entry reads
  the pack's own table once for each stretch that holds such an erase: linear in the questions kept.
- STAYS: the name of a caller the pack was never told of (let in before the pack's install and not changed
  since): the core tells an erase only of a row it told before (VOL-HEARD-ERASE). And between the erase and the
  next tick the id still stands in those questions (the entry runs at a tick, not in the erase's commit).
- STAYS, not reachable today: the text of an ask of `tasks` this pack made names the subject and the named callers
  as ids; it is a row of `tasks` (the person rung asks nobody until VOL-ROLE-HOLDERS).
- The row `volume.sweep_place` holds one key of a question (a subject's id and a kind's name); it is written over
  by the next sweep that moves and is not reached by a caller's erase.

## What is NOT done, each with its reason
- The rule rung never passes (VOL-GRANT-COVERS) and the person rung names nobody (VOL-ROLE-HOLDERS): every open
  question stays open, the sweep says so in `Swept.left_open`. No stand-in (the lead's ruling).
- The typed rung (G9) is not built and has no rung in the code: the sweep declares no money loss until it is.
- The person rung is built and NOT reachable in a vault: what it sends and reads is proved as values and against
  the real `tasks` (request, answer and stored settlement, byte for byte and by name), but the nested call itself
  (sent in the core's frame at the question's place) and the sweep's own read of `tasks.settlement` under the
  pack's Grant have run in no vault.
- An ask that was made and whose id did not read back leaves its question asked with no id: the sweep never asks
  again and cannot find the settlement; a person's label is its later word, and it covers later crossings until
  then. Reachable only after VOL-ROLE-HOLDERS.
- `volume.answer` is the pack's own act only and nothing calls it today: the sweep reads the settlement row by its
  key `<ask>/settlement` (`tasks` publishes it as not heard by design). The pack asks no power for it.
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
standing-grant work, `Undo::Unstated`, called by the core alone, under the power `memory.write` the pack asks.
