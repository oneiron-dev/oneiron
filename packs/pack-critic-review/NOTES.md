# pack-critic-review: notes of the first build and of its mend run

- Lines of Rust: 1,706 of code (src, tests apart) for 5,036 old lines carried (5,437 with the 401 dropped); 718 of tests.
- `cargo check -p pack-critic-review` after a one-line edit: 0.38 s (median of 3, on the builders' machine under
  load); its tests: 1.8 s (28 tests: 17 on a bench, 11 through the base host).
- Untangled: the crate names `core-pack-api` and nothing else of the core; dev-dependencies `core-gate`, `core-grant`,
  `core-line`, `core-pack`, `core-vault`, `proofs-host`, `proptest`, and the landed pack `pack-tasks` (the tests
  install the real one). `check_order.py` 0 faults; `lint_boundaries.py` nothing for this crate; `check_budget.py` ok.

## The gate (the brief's section 6)

| # | sentence | state | test |
|---|---|---|---|
| 1 | three critics, two doubles joined, ranked, verdict, a weight for each critic and its source; equal without outcome-attribution | NOT PASSED: waits for the pack agent-dispatch (a finding is written only by a critic's run; G31). Proved apart: the join, the rank, the verdict and the weights on a bench; equal weights named through the host for a review with no finding | `findings_join_on_the_flaw_and_place_and_out_of_scope_ones_are_left_out`, `the_most_cautious_verdict_wins_a_join_and_a_mix_is_a_conflict`, `installed_and_used_with_no_step_by_hand_a_review_starts_one_child_for_each_critic_and_a_triage_names_equal_weights` |
| 2 | stopped after the first critic started; the same act again starts two more, not three | NOT PASSED: waits for the pack agent-dispatch (a real child run and the Gate's repeat of the cut act). Proved apart: a child's id is made from the review and the critic; a close, a reopen and two ticks start no child again; a spawn refused for a later critic ends in a review that names the critics that run and the one that does not | `a_child_run_id_is_made_from_the_review_and_the_critic`, `after_a_close_a_reopen_and_two_ticks_the_review_reads_the_same_and_no_child_starts_again`, `a_spawn_refused_for_the_second_critic_ends_in_a_review_that_names_the_critics_that_run_and_the_one_that_does_not` |
| 3 | inside its run a critic's write to the reviewed row is a proposal; its `critic.finding.add` lands | NOT PASSED: G31, waits for the pack agent-dispatch. Proved apart: a finding from anyone but a critic's run of the review is refused | `a_finding_from_anyone_but_a_critics_run_of_the_review_is_refused` |
| 4 | no anchor refused `critic.no_anchor`; an Owner's verdict writes one row; a task read as done gives one row through the feed, once | PASSED IN PART. The first clause PASSED. The feed PASSED against the landed pack `tasks` (the task is made and finished through its verbs; one outcome row, still one after a reopen). The Owner's verdict PASSED IN PART: the verb's power sits in no role preset (a member is refused `grant.missing_power`), an agent that holds the power by a Grant is refused `critic.not_a_person`, and the anchor names the person who gave it; "the Owner himself and no other person he gave the power to" is the need CRIT-OWNER | `outcome_record_with_no_anchor_is_refused_with_critic_no_anchor_and_with_an_owners_verdict_writes_one_outcome_row_a_member_being_refused_by_the_gate`, `a_reviewed_task_that_reads_as_done_gives_one_outcome_row_through_the_feed_once` |
| 5 | a second reader with no Grant at the place gets nothing from `critic.get` or `critic.list` | PASSED for a review, its triage and its outcome (no finding exists in that vault: the proof holds because the whole review is out of the reader's reach); asked by the reviewed row as well | `a_second_reader_with_no_grant_at_the_place_of_the_reviewed_row_gets_no_finding_no_triage_and_no_outcome_from_critic_get_or_critic_list` |
| 6 | erasing the reviewed row erases its findings, the triage and the outcome | PASSED IN PART: the review, its line under the reviewed row, the triage and the outcome are gone (pack switched off; every stored row scanned for their words). "Erases its findings" is NOT PASSED: waits for the pack agent-dispatch (no finding can exist in a test until a critic's run is an actor) | `erasing_the_reviewed_row_erases_the_review_the_triage_made_in_it_and_the_outcome_of_that_triage` |
| 7 | the hold for the quoted maximum before any critic starts; no room: refused whole, no critic | PASSED: on the Owner's line with a cap of 999 a quote of 1,000 is refused `line.over_cap`, no child and no review row, nothing held; with a cap of 1,000 one hold of 1,000 stands on that line (read in the stored rows) and three critics start. The Gate takes the hold before the body runs, and the body is what starts a critic | `money_leaving_a_review_on_a_line_that_cannot_hold_the_quoted_maximum_is_refused_whole_and_no_critic_starts` |
| 8 | no verb leaves the Store, no request with a secret; after "discard" the reviewed row is there as before | PART: the declaration PASSED; the row as before after a verdict PASSED for "accept"; after "discard" waits for the pack agent-dispatch (no finding without a critic) | `the_declaration_has_no_verb_that_leaves_the_store_and_no_request_with_a_secret`, `after_a_verdict_the_reviewed_row_is_still_there_and_reads_as_before` |

The four every pack owes: installed and used with no step by hand (`installed_and_used_...`); close, reopen, tick
(`after_a_close_a_reopen_...`); a second reader (`a_second_reader_...`); an erase with the body switched off (`erasing_...`).

Other packs in the tests. `tasks` has landed: the tests install the real pack, and
`the_form_a_heard_result_is_read_in_is_the_tasks_packs_own_stored_form` compares the form this pack reads a result in
with that pack's stored form, byte for byte. `dispatch.spawn` is still a fixture pack in `tests/critic_review/fixtures.rs`
that decodes with the form of the brief of agent-dispatch (section 2), spelt in the fixture and not taken from this
pack; `attribution.reliability` is built against its brief. OWED when each lands: the real pack as a dev-dependency.

## The old lines

| piece | mark | old file (lines) | new |
|---|---|---|---|
| a finding's shape and bounds | PORT | `critic/validation.rs` (110), parts of `oneiron-store/src/critic_lens.rs` | `src/rules.rs` `check_*` |
| the join of doubles | PORT | `critic/findings.rs` (179) | `src/rules.rs` `join` |
| the typed question of a lens | PORT | `critic/review/questions.rs` (394) | `check_finding` (the hard check answered exactly when the lens has one; closed verdicts and severities are the forms' enums), `flaw_fits` |
| an outcome only with an anchor | PORT | `critic/review/outcomes.rs` (732), `outcomes/` (95), `team_outcome.rs` (163) | `check_anchor`, `body/verdict.rs` |
| the declaration | REWRITE | `critic.rs` (483, with the triage), `flaw.rs` (10), `tables.rs` (26) | `src/lib.rs`, `src/declaration.rs`, `src/rules.rs` `triage`, `soft_verdict`, `weights` |
| findings, triage, outcome as derived rows | REWRITE | `review/persistence.rs` (796), `persistence/` (437), `review/doors.rs` (577) | `body/mod.rs`, `body/read.rs` |
| running a review, adding a finding | REWRITE | `review.rs` (247), `review/submit.rs` (165) | `body/review.rs` |
| reliability kept beside the review | DROP | `critic/reliability.rs` (70) | read from `attribution.reliability`; the triage names each weight and its source |
| dissent rows | DROP | `review/dissent.rs` (331) | a finding is a row of its own, written once; a verdict removes none |

Rules kept that a second reader should find: FIX 9939 (the count of evidence references refuses nothing; each is
checked); the most cautious verdict of a join and its conflict; a critic's repeated opinion counts once (critic, lens,
opinion); a hard check not passed vetoes (discard); out of scope counts nothing; the rank (severity, confidence, key);
the old weights (0.5 plus the exploration bonus for a critic with no row; mean plus bonus with one); the 0.9 threshold
of a resolve with no person (`// CHOICE[CRIT-threshold]`, the old literal); FIX 12160 (the same settlement asked again
is the row that stands; another stands beside it); a team's settlement is the outcome of every review that judged its
work, and a review that does not read or an outcome that is refused never fails the settlement (the hearing entry).

The numbered fixes of the ported files: FIX 9939 is a case of `the_hard_check_is_answered_exactly_when_the_lens_has_one`;
FIX 12160 (one standing settlement) is a case of the outcome test through the host; FIX 2970, 12106, 12188 (who writes a
team's outcome) are the hearing entry writing as the pack's own act; FIX 4477 (an erased critic's opaque ref), 12105,
12159, 12190, 11368, 12219 (dissent, calibration evidence, receipts re-keyed) belong to the learning rows and side tables
the brief drops or the core replaces: no case is left of them here. FIX 8173 (fair admission, never refused for count) is
the Gate's. The design's three "choices made without asking" (`CHOICE[CRIT-<n>]`) were not identified in this build: the
two marks are `CRIT-anchor` (the brief's) and `CRIT-threshold`.

Changes from the brief, each one line for the lead: a seventh verb `critic.outcome.owner_verdict` (the anchor "an
Owner's verdict" is the verb judged; its power sits in no role preset; it is refused for an actor that is no human
person); a fourth kind `critic.review` and a fifth, `critic.review_of` (ids only: the reviews of one reviewed row,
read by the entry that hears and by `critic.list`); the five kinds are derived tables with the reader rule "readers of
sources" (not records of Memory's: see "NOT done"); two bound keys kept from the old code (`critic.lens_bytes_max` 64,
`critic.edit_bytes_max` 8192); a held-out run and an audit anchor only as a row of Memory's at hand at the call's
place (`critic.no_such_anchor` otherwise); the Grant asks `attribution.reliability` and `tasktype.of` and not
`tasks.get` (the entry reads the heard row through its view). An exploration value below 0 is read as 0 (the old
`critic.rs` refused it; a Setting's value is not refused by a body).

## A critic that cannot start
`critic.review.run` checks everything that can refuse the review's row before the first `dispatch.spawn`. A refusal of
the first spawn refuses the act whole (nothing started, nothing paid). A refusal of a later spawn does not: the review
is written, `ReviewBody::not_started` names the critics that do not run, the answer counts them (`refused`), and a
finding from such a critic is refused. The row is part of the act's own batch (a body answers one batch): a process
that stops between two spawns leaves no review row until the same act is sent again, which names the same children.

## What stays after an erase of the reviewed row
Nothing of the pack's: every row of a review names the reviewed row as its source. The test scans every stored row of
the vault for the review's prompt reference and the outcome's world reference: there before, gone after. A finding
also names every row its critic was served (`FindingArgs::served`) as a source; that is built and not proved (no
finding can be written in a test yet).

## NOT done
- The brief's form of the kinds (a finding, a triage and an outcome as records of Memory's) is not built: they are
  derived tables. With a finding as a record of Memory's a triage could name its findings as sources, and
  CRIT-DERIVED-SOURCE would not be needed. It was left because no test can write a finding today.
- `critic.finding.add` takes its caller for a critic when the proved actor's id is the run's id. The contract's
  holders are a person, a machine and a pack: how a child run is named to the verb it calls is open until
  agent-dispatch lands, and every sentence about a finding waits for it.
- An erase of ONE finding does not reach the triage that joined it (CRIT-DERIVED-SOURCE). The triage holds no word of a
  finding (ids and counts only), so nothing of the erased finding's content is left; the triage still counts it.
- The entry that hears passes a refused outcome by and counts it (`Heard::skipped`); no test provokes such a refusal.
- A flaw's byte range is checked against the reviewed row's text only for a record of Memory's; an entity's document
  is not read.
- `attribution.reliability` and `tasktype.of`: only the Gate's "no such verb" reads as "not installed"; another
  refusal refuses the triage with its own word. The first half is proved (the triage with equal weights in a vault
  without those packs); the second has no test until one of those packs lands.
- An outcome anchored by a heard result is not removed when that result's row alone is erased (it holds the result's
  id and no word of it; it goes with the erase of the task).
- `critic.list` has no cursor: with `count` 0 it reads every review at the place.

## Names others lean on
`critic.get` (`GetArgs { review }` -> `ReviewSeen`) and `critic.list`, read by `work-planning`. Forms in `src/forms.rs`.
Receipt words: `critic.reviewing`, `critic.found`, `critic.triaged`, `critic.anchored`.
