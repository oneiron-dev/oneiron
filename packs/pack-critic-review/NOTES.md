# pack-critic-review: notes of the first build

- Lines of Rust: 1,594 of code (src, tests apart) for 5,036 old lines carried (5,437 with the 401 dropped); 626 of tests.
- `cargo check -p pack-critic-review` after a one-line edit: 0.43 s (median of 3, `tools/crate_seconds.sh`, on the
  builders' machine under load); its tests: 6.4 s (25 tests: 17 on a bench, 8 through the base host); 2,220 lines in all.
- Untangled: the crate names `core-pack-api` and nothing else of the core; dev-dependencies `core-gate`, `core-line`,
  `core-pack`, `core-vault`, `proofs-host`, `proptest`. `check_order.py` 0 faults; `lint_boundaries.py` nothing for
  this crate; `check_budget.py` ok.

## The gate (the brief's section 6)

| # | sentence | state | test |
|---|---|---|---|
| 1 | three critics, two doubles joined, ranked, verdict, a weight for each critic and its source; equal without outcome-attribution | NOT PASSED: waits for the pack agent-dispatch (a finding is written only by a critic's run; G31). Proved apart: the join, the rank, the verdict and the weights on a bench; equal weights named through the host for a review with no finding | `findings_join_on_the_flaw_and_place_and_out_of_scope_ones_are_left_out`, `the_most_cautious_verdict_wins_a_join_and_a_mix_is_a_conflict`, `installed_and_used_with_no_step_by_hand_a_review_starts_one_child_for_each_critic_and_a_triage_names_equal_weights` |
| 2 | stopped after the first critic started; the same act again starts two more, not three | NOT PASSED: waits for the pack agent-dispatch (a real child run and the Gate's repeat of the cut act). Proved apart: a child's id is made from the review and the critic; close, reopen and tick start no child again | `a_child_run_id_is_made_from_the_review_and_the_critic`, `close_reopen_and_tick_give_the_same_review_once_and_no_child_starts_again` |
| 3 | inside its run a critic's write to the reviewed row is a proposal; its `critic.finding.add` lands | NOT PASSED: G31, waits for the pack agent-dispatch. Proved apart: a finding from anyone but a critic's run of the review is refused | `a_finding_from_anyone_but_a_critics_run_of_the_review_is_refused` |
| 4 | no anchor refused `critic.no_anchor`; an Owner's verdict writes one row; a task read as done gives one row through the feed, once | PART: the first two PASSED (the Owner's verdict is its own verb, `critic.outcome.owner_verdict`, whose power no role preset gives: a member of the place is refused `grant.missing_power`, the Owner is not); the feed NOT PASSED, G2 (the entry that hears is not told of the fixture's `tasks.result` row: the Gate's hear moves the cursor and calls no entry) | `outcome_record_with_no_anchor_is_refused_with_critic_no_anchor_and_with_an_owners_verdict_writes_one_outcome_row_a_member_being_refused_by_the_gate` |
| 5 | a second reader with no Grant at the place gets nothing from `critic.get` or `critic.list` | PASSED | `a_second_reader_with_no_grant_at_the_place_of_the_reviewed_row_gets_no_finding_no_triage_and_no_outcome_from_critic_get_or_critic_list` |
| 6 | erasing the reviewed row erases its findings, the triage and the outcome | PASSED (pack switched off; every stored row scanned) | `erasing_the_reviewed_row_erases_its_findings_the_triage_made_from_them_and_the_outcome_of_that_triage` |
| 7 | the hold for the quoted maximum before any critic starts; no room: refused whole, no critic | PART: refused whole and no critic starts on a payer that names no line PASSED; "a line with no room" NOT PASSED, CRIT-LINE-ROOM | `money_leaving_a_review_on_a_line_that_cannot_hold_the_quoted_maximum_is_refused_whole_and_no_critic_starts` |
| 8 | no verb leaves the Store, no request with a secret; after "discard" the reviewed row is there as before | PART: the declaration PASSED; the row as before after a verdict PASSED for "accept"; after "discard" waits for the pack agent-dispatch (no finding without a critic) | `the_declaration_has_no_verb_that_leaves_the_store_and_no_request_with_a_secret`, `after_a_verdict_the_reviewed_row_is_still_there_and_reads_as_before` |

The four every pack owes: installed and used with no step by hand (`installed_and_used_...`); close, reopen, tick
(`close_reopen_and_tick_...`); a second reader (`a_second_reader_...`); an erase with the body switched off (`erasing_...`).

Tests OWED with the real packs after their landing (today against fixture packs in `tests/critic_review/fixtures.rs`
that declare the published forms): `dispatch.spawn` (built against the brief of agent-dispatch, section 2: no names page
yet), `tasks.task` and `tasks.result` (shared names of `tasks`, sections 3 and 4), `attribution.reliability` (built
against its brief: no names page yet). Each then: one request and one answer compared byte for byte.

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
work, and a review that does not read never fails the settlement (the hearing entry).

The numbered fixes of the ported files: FIX 9939 is a case of `the_hard_check_is_answered_exactly_when_the_lens_has_one`;
FIX 12160 (one standing settlement) is a case of the outcome test through the host; FIX 2970, 12106, 12188 (who writes a
team's outcome) are the hearing entry writing as the pack's own act; FIX 4477 (an erased critic's opaque ref), 12105,
12159, 12190, 11368, 12219 (dissent, calibration evidence, receipts re-keyed) belong to the learning rows and side tables
the brief drops or the core replaces: no case is left of them here. FIX 8173 (fair admission, never refused for count) is
the Gate's. The design's three "choices made without asking" (`CHOICE[CRIT-<n>]`) were not identified in this build: the
two marks are `CRIT-anchor` (the brief's) and `CRIT-threshold`.

Changes from the brief, each one line for the lead: a seventh verb `critic.outcome.owner_verdict` (the lead's answer of
2 Dec: the anchor "an Owner's verdict" is the verb judged, and its power sits in no role preset); a fourth kind `critic.review`; the four kinds are derived tables
with the reader rule "readers of sources" (not records), every row naming the reviewed row as its source (a derived row
may name only rows of Memory's); two bound keys kept from the old code (`critic.lens_bytes_max` 64,
`critic.edit_bytes_max` 8192); the brief's receipt words are not declared (no code can say one); the Grant asks
`attribution.reliability` and `tasktype.of` (the triage's nested reads: the type of the work, then each critic's
estimate for that type; a triage names the type it used) and not `tasks.get` (the entry reads the heard row through its view).

## What stays after an erase of the reviewed row
Nothing of the pack's: every row of a review names the reviewed row as its source. The test scans every stored row of
the vault for the review's prompt reference and the outcome's world reference: there before, gone after.

## NOT done
- An erase of ONE finding does not reach the triage that joined it (CRIT-DERIVED-SOURCE). The triage holds no word of a
  finding (ids and counts only: `JoinedFinding::evidence` is a count, `edit_of` the id of the finding whose edit stands),
  so nothing of the erased finding's content is left; the triage still counts it.
- The feed of `tasks.result` is built and not proved (G2).
- A flaw's byte range is checked against the reviewed row's text only for a record of Memory's; an entity's document
  (`read_document`, core news 05, on a branch of the core this base does not hold yet) is not read.

## Names others lean on
`critic.get` (`GetArgs { review }` -> `ReviewSeen`) and `critic.list`, read by `work-planning`. Forms in `src/forms.rs`;
the job folder's NAMES.md has them in plain lines.
