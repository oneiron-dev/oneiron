# pack-call-volume: notes of the first build

## The three numbers (on the builders' machine, a shared machine under load near 35)
- Check after a one-line edit: 0.39 s (median of 3, `tools/crate_seconds.sh`, 4 jobs); the workspace check 1.06 s.
- Tests: 4.18 s measured for 13 tests; 14 after the last commit (7 pure, 7 through the base host; ONE test binary `tests/call_volume/main.rs`).
- Lines of Rust: 1,234 (`check_budget.py`), of them 957 code and 285 tests by `wc -l`. The code stands for 1,149
  old lines; 98 of the 957 are the forms of `tasks` spelt again (NAMES[tasks]), which a pack cannot name.

## The gate (the brief, section 6)
| # | sentence | result | test or need |
|---|---|---|---|
| 1 | a caller's tally crosses `volume.per_caller` and is reported: the call answered, one question open | PASSED | `s1_a_callers_tally_crosses_per_caller_and_is_reported_the_call_answered_and_one_question_open` |
| 2 | a known agent under a Grant that covers the verb: "valid burst" by the rule, no model, no person | NOT PASSED | VOL-GRANT-COVERS (a body cannot read a Grant through `core-pack-api`) |
| 3 | the typed path unsure: one question of `tasks` reaches the role that may answer; its answer written with the answerer as source; no call held | NOT PASSED | G9 (`checkin.decide`), VOL-ROLE-HOLDERS (whom `tasks.ask` asks) |
| 4 | the same crossing while an answer is in force writes no new question and adds a count | NOT PASSED in a vault (no rung can answer today: VOL-GRANT-COVERS, VOL-ROLE-HOLDERS); the rule is a property (`an_answer_covers_the_next_crossing_for_its_seconds`) and the open-question half is in s1 |
| 5 | after a close and a reopen one tick sweeps the open question again; a replay asks no model again and leaves one question of `tasks` | PART: `a_close_a_reopen_and_ticks_sweep_the_open_question_again_and_leave_one_question` proves the sweep runs once before and once after, with no ask, one question; the `tasks` half is NOT PASSED with VOL-ROLE-HOLDERS (and `tasks` is not in this tree) |
| 6 | a Member reads no question; an Admin reads and labels one; the row holds counts and names, no content | PASSED | `s6_a_member_reads_no_question_an_admin_reads_and_labels_one_and_the_row_holds_counts_and_names` |
| 7 | an erase of the caller reaches the questions about it | NOT PASSED | G85 (a person's erase cannot name a pack's kind; "a question goes with the caller it is about" does not hold) |
| 8 | money: the rule rung takes no hold; the typed question takes its hold below the typed path; the line short. Owner locked out: "a bot" changes no Grant; `volume.on` off: no call treated differently | PART: `s8_with_volume_on_off_no_call_is_treated_differently` PASSED; the money half NOT PASSED with G9; "a bot changes no Grant" holds by construction (the body calls no verb of Grant) and has no test of its own |
| 9 | a flood of plain reads inside one machine opens a question | NOT PASSED | G189 |

Also: `an_erase_of_a_question_leaves_no_row_of_the_pack`; `an_answer_by_hand_is_refused_and_a_label_past_its_horizon_names_the_key`;
`a_sweep_takes_at_most_its_page_of_open_questions` (the cut, and a sweep by hand cut to the call's place).

## The old lines
| piece | old file (lines) | new | how |
|---|---|---|---|
| the ladder and the label | `crates/oneiron-server/src/wire_health.rs` (588) | `ladder.rs` `rung`, `answered`, `label_in_horizon`; `body.rs` sweep, answer, label | PORT |
| what a crossing is and its fold | `crates/oneiron-server/src/wire_health/evidence.rs` (516) | `ladder.rs` `crosses`, `kept_names`, `covers`, `fold`; `body.rs` report | PORT |
| the thresholds as keys | `crates/oneiron-verb-wire/src/verbs/wire_health.rs` (45) | `declaration.rs` (nine keys, today's numbers) | REWRITE |
| the sentences in a real vault | none | `tests/call_volume/` | REWRITE |

Rules kept: one question per subject; a crossing into an open or still-covering question adds a count and no row
(old `fold`); the cover is `covers_seconds` after the later of the answer and the last crossing (old `covers`); at
most 16 names, largest counts first, the same in any order (old `named`, `MAX_NAMED`); a row gone since the sweep
read it stays gone (old `put_check`: the batch expects the row's version); the rule first, then the typed path, then
a person (old `GrantRule`, `ask`); for a verb's question the rule needs EVERY named caller known (FIX 9531);
"a bot" changes nothing but the row (old `tracing::warn` only); a label is `valid_burst` or `bot` (old
`record_outcome`). Not carried (the lead's ruling on section 9): the tokio task, `Instant::now`, the 30-second ask
budget, the four cursors, the revision sets and their supersede (FIX 10868: a subject here is one key, so no set of
revisions arises), the sources e-sign, limits, scans and own rates (`// CHOICE[vol-sources]`: each owner reports).

## What stays after an erase, and why
- An erase of a question row takes it (tested). The Gate keeps the answers of `volume.report`, `volume.answer` and
  `volume.label`: ids, counts and states, never content.
- A caller's erase does NOT reach the questions about it (G85, sentence 7): the question's key starts with the
  caller's id and the `/question` part, ready for the day a person's erase names the derived kinds.

## What is NOT done, each with its reason
- The rule rung never passes (VOL-GRANT-COVERS) and the person rung names nobody (VOL-ROLE-HOLDERS): every open
  question stays open, the sweep says so in `Swept.left_open`. No stand-in (the lead's ruling).
- The typed rung (G9) is not built: the sweep declares no money loss until it is.
- The settled question is not heard (G2): `tasks` publishes `tasks.settlement` as not heard by design; the sweep reads
  the settlement row by its key `<ask>/settlement` (NAMES[tasks], section 4). `volume.answer` is the pack's own act
  only and waits for that hearing; today nothing calls it.
- `OPEN[vol-not-at-hand]`: when `tasks.ask` answers `DoneNotAtHand`, the question stays open (reachable only after
  VOL-ROLE-HOLDERS).
- A threshold of 0 or below reads as "every report crosses" (G207, no key range).
- A report for a subject whose question stands at a place outside the report's place is refused by the Gate (one
  question per subject in the vault).
- Two machines that report one subject write one key; the store's meeting rule picks one row (no count is summed).
- The forms of `tasks` are spelt again and not yet compared byte for byte: `tasks` has not landed in this tree.

## The names other packs lean on
None lean on this pack. Its names are in the job folder's `NAMES.md`: `volume.report` (`ReportArgs` ->
`Reported`) is what an owner of a crossing calls; kind `volume.question` is not heard by design.

## Undo and class, as declared
Every write is `checkin.class.reversible_work`. `volume.report`, `volume.sweep` and `volume.answer` are
`Undo::Unstated` (the brief named `volume.label`, which takes back no row); `volume.label` is undone by another label.
