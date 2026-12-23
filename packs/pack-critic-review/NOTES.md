# pack-critic-review: notes of the first build and of its three mend runs

- Lines of Rust: 1,891 of code (src, tests apart; the third mend run added 42 and removed 16) for 5,036 old lines
  carried (5,437 with the 401 dropped); 856 of tests.
- `cargo check -p pack-critic-review` after a one-line edit: about 0.4 s on the builders' machine; its tests: 1.6 s
  for 33 tests (21 on a bench, 12 through the base host).
- Untangled: the crate names `core-pack-api` and nothing else of the core; dev-dependencies `core-gate`, `core-grant`,
  `core-line`, `core-pack`, `core-vault`, `proofs-host`, `proptest`, and the landed pack `pack-tasks` (the tests
  install the real one).

## The gate (the brief's section 6), as it stands after the third mend run

| # | sentence | state | test |
|---|---|---|---|
| 1 | three critics, two doubles joined, ranked, verdict, a weight for each critic and its source; equal without outcome-attribution | NOT PASSED: a finding is written only by a critic's run, and no body can prove its caller is one (G76, G31; waits for the pack agent-dispatch and the core). Proved apart: the join, the rank, the verdict and the weights on a bench; equal weights named through the host for a review with no finding | `findings_join_on_the_flaw_and_place_and_out_of_scope_ones_are_left_out`, `the_most_cautious_verdict_wins_a_join_and_a_mix_is_a_conflict`, `installed_and_used_with_no_step_by_hand_a_review_starts_one_child_for_each_critic_and_a_triage_names_equal_weights` |
| 2 | stopped after the first critic started; the same act again starts two more, not three | NOT PASSED: waits for the pack agent-dispatch (a real child run and the Gate's repeat of the cut act). Proved apart: the review keeps the child each spawn answered (the stand-in makes it as the names page says); the spawn key is made from the review and the critic; a close, a reopen and two ticks start no child again; a spawn refused for a later critic ends in a review that names the critics that run and the one that does not | `installed_and_used_...`, `a_spawn_key_is_made_from_the_review_and_the_critic`, `after_a_close_a_reopen_and_two_ticks_the_review_reads_the_same_and_no_child_starts_again`, `a_spawn_refused_for_the_second_critic_ends_in_a_review_that_names_the_critics_that_run_and_the_one_that_does_not` |
| 3 | inside its run a critic's write to the reviewed row is a proposal; its `critic.finding.add` lands | NOT PASSED: G31 (the narrowing binds nothing yet) and G76 (an act names no run). Proved apart: every caller of `critic.finding.add` is refused `critic.not_a_critic_here` | `a_finding_from_a_caller_not_proved_to_be_a_critics_run_of_the_review_is_refused` |
| 4 | no anchor refused `critic.no_anchor`; an Owner's verdict writes one row; a task read as done gives one row through the feed, once | PASSED. No anchor: refused with the key named, 0 rows, while `critic.outcome.needs_anchor` is on (off by default since 23 Dec 2026: then the outcome is recorded as one with none). The Owner's verdict: a member without the power is refused `grant.missing_power`, a member who holds it by a Grant `critic.not_the_owner`, an agent who holds it `critic.not_a_person`; the Owner writes one row that scores, asked again it is the same row. The feed: the real `tasks`, one row, still one after a reopen; its anchor carries the result's state, writer and judgement and it scores none (old `team_outcome.rs`) | `outcome_record_with_no_anchor_is_refused_with_critic_no_anchor_and_with_an_owners_verdict_writes_one_outcome_row_a_member_being_refused_by_the_gate`, `a_reviewed_task_that_reads_as_done_gives_one_outcome_row_through_the_feed_once_and_the_erase_of_the_result_takes_it` |
| 5 | a second reader with no Grant at the place gets nothing from `critic.get` or `critic.list` | PASSED for a review, its triage and its outcome (refused `grant.missing_power` at the row's place; nothing at its own place; asked by the reviewed row as well). No finding exists in that vault (sentence 1's need) | `a_second_reader_with_no_grant_at_the_place_of_the_reviewed_row_gets_no_finding_no_triage_and_no_outcome_from_critic_get_or_critic_list` |
| 6 | erasing the reviewed row erases its findings, the triage and the outcome | PASSED IN PART: the review, its line under the reviewed row, the triage and the outcome are gone with the pack switched off, every stored row scanned; the outcome is written from its triage too, and an erase of the triage alone takes it (`an_outcome_is_written_from_its_triage_...`). "Its findings" NOT PASSED: no finding can exist in a test (G76, G31) | `erasing_the_reviewed_row_erases_the_review_the_triage_made_in_it_and_the_outcome_of_that_triage` |
| 7 | the hold for the quoted maximum before any critic starts; no room: refused whole, no critic | PASSED: cap 999, quote 1,000 refused `line.over_cap`, no child, no review, nothing held; a payer naming no line refused `gate.line_unknown`; cap 1,000: one hold of 1,000 and three critics | `money_leaving_a_review_on_a_line_that_cannot_hold_the_quoted_maximum_is_refused_whole_and_no_critic_starts` |
| 8 | no verb leaves the Store, no request with a secret; after "discard" the reviewed row is there as before | PART: the declaration PASSED; the row as before after a verdict PASSED for "accept"; after "discard" NOT PASSED (no finding without a critic: G76, G31) | `the_declaration_has_no_verb_that_leaves_the_store_and_no_request_with_a_secret`, `after_a_verdict_the_reviewed_row_is_still_there_and_reads_as_before` |

The four every pack owes: installed and used with no step by hand (`installed_and_used_...`); close, reopen, tick
(`after_a_close_a_reopen_...`); a second reader (`a_second_reader_...`); an erase with the body switched off (`erasing_...`).

Other packs in the tests. `tasks` has landed: the tests install the real pack, and the form this pack reads a result in
stands in `forms-tasks`, whose kept line `ResultRow` holds it and that pack's own to the same bytes and the same names.
`dispatch.spawn` is a fixture pack in `tests/critic_review/fixtures.rs` that decodes the forms of `forms-dispatch` and
makes the child's id as agent-dispatch's names page says; refused with its word `dispatch.agent_off`.
`attribution.reliability` is built against its brief. OWED when each lands: the real pack as a dev-dependency.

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
Owner's verdict" is the verb judged; its power sits in no role preset; refused for an actor that is no human person,
`critic.not_a_person`, and for a person who is not an Owner deciding the call, `critic.not_the_owner`); a fourth kind
`critic.review`, a fifth, `critic.review_of` (ids only), and a sixth, `critic.finding_id` (ids only, one row for each
finding: the count); the six kinds are derived tables with the reader rule
"readers of sources" (see "The kinds as records" below); two bound keys kept from the old code
(`critic.lens_bytes_max`, `critic.edit_bytes_max`; like the pack's other three sizes they are not set by default and
then bound nothing); `critic.outcome.needs_anchor` is off by default, so an outcome with no anchor is recorded as one; an outcome carries its `scoring` (only the Owner's verdict
scores, old `critic/review/team_outcome.rs` lines 122 to 126); the Grant asks `attribution.reliability` and
`tasktype.of` and not `tasks.get` (the entry reads the heard row through its view). An exploration value below 0 is
read as 0 (the old `critic.rs` refused it; a Setting's value is not refused by a body).

## The rules of the second mend run
- A served row (`FindingArgs::served`) is a source only as a record or an entity of Memory's at hand in the caller's
  view at the call's place; else `critic.no_such_served_row`. The same helper (`memory_row_at_hand`) checks a held-out
  run's and an audit's row. Built, not proved: no finding can be written (G76, G31).
- A triage whose caller is shown fewer findings than were written for the review is refused `critic.triage.not_whole`
  with the two numbers. The old triage (`critic.rs` `triage_critiques`) takes every critique of its run in-process and
  has no rule for a reader who lacks a source. Proved on a bench (`check_whole`); through the host it waits for a
  finding. (The count is no longer a field of the review's row: see the third mend run.)
- What an outcome weighs (`OutcomeBody::scoring`): `Scores` for the Owner's verdict only; `StatedScoresNone` for a
  held-out run or an audit, stated by the outcome's writer (`by`): THE HELD-OUT RUN'S AND THE AUDIT'S SCORE WAIT FOR THE
  PACK THAT PUBLISHES THEIR KINDS (none has; `experiment-loop` is not built); `ScoresNone` for a task's result, an outcome
  in the world and no anchor. A task's result is an outcome whether Done or Failed (the old `TeamOutcome` carries
  `success` either way); its anchor carries the state, the writer (`by`) and the judgement (`judged`), and the holder's
  own finish, the watch job's automatic Done and a Failed result all weigh nothing.
- `tasks.redo` after the outcome row: `tasks` writes no new result row (the redo sets the result aside), so the row
  stands, written once. A later result of the same task is another heard row with another result id: a second outcome
  row stands beside the first (old FIX 12160: another settlement stands beside; it scores none either way).
- The run's actor: the review keeps the child EACH `dispatch.spawn` answered (`ReviewBody::runs`, `None` for a critic
  held or refused); the spawn key sent as `SpawnArgs::id` is made from the review and the critic only so that a repeat
  answers the same child. `critic.finding.add` refuses EVERY caller, `critic.not_a_critic_here`: at another pack's verb a
  seat's act is the dispatch pack's own holder, the same for every run, and no run id is taken from the input. WHEN THE
  CORE HANDS A BODY THE RUN OF ITS ACT (G76, G31), `proved_critic` will check that the act's run is one of the children
  the review keeps (and not a critic in `not_started`), and nothing else.
- A read of `attribution.reliability` or `tasktype.of`: only `gate.no_such_verb` reads as "not installed"; held for a
  person or done with no answer at hand refuses `critic.read_not_at_hand`; any other refusal with its own word.
- `critic.list` answers at most 1,000 reviews in one page (a ceiling in code); `count` 0 gives that many, a larger
  `count` is refused `critic.input_too_large`, naming the ceiling.
- `critic.triage.make` declares `Undo::Unstated`: a second triage removes nothing.

## The rules of the third mend run (CRIT-DERIVED-SOURCE landed with landing 41; the second reading's two MED)
- A triage is written (`put_table_row_in_batch`, the core's page 14) from the reviewed row AND from every finding it
  read (`body::triage_sources`): Memory gives it only to the readers of all of them and of their own sources, so a
  reader barred from one served row of one finding is not given that finding's id, verdict and severity in the
  triage, and an erase of one finding takes the triage. Proved on a bench (the pure rule); through the host it waits
  for a finding (G76, G31).
- An outcome is written from the reviewed row AND the triage it settles: an erase of the triage alone takes it, with
  the pack switched off, every stored row scanned (proved through the host).
- The count of findings written for a review is the number of its rows of `critic.finding_id` (key
  `<review>/<finding>`, ids only, source the reviewed row), one written once with each finding: two findings written on
  two machines are two rows after the exchange. `ReviewBody::findings` stays in the stored form at 0; `critic.get`
  fills it in its answer from those rows. Proved on a bench over a stand-in view (`body::findings_written` and
  `check_whole`); a finding written through the host waits for G76, G31.
- The core's page 21 (landing 53): nothing in the pack, its tests or these notes pins a 7-day wait of an erase, a final
  put-out, a Delegate's 90 days or an unreadable frame that is held: nothing to turn round.

## The kinds as records, and the core's page 14
CRIT-DERIVED-SOURCE LANDED (landing 41, the core's page 14) AND IS USED: each row names its sources:
- a finding (`critic.finding`, key `<review>/<finding>`): the reviewed row and every served row (standing rows of
  Memory's), with `put_table_row`;
- its count row (`critic.finding_id`, key `<review>/<finding>`): the reviewed row;
- a triage (`critic.triage`, key `<review>/<triage>`): the reviewed row AND every finding it read (standing rows of
  the pack's own table), `put_table_row_in_batch`: an erase of one finding takes the triage made from it;
- an outcome (`critic.outcome`, key `<review>/<outcome>`): the reviewed row AND the triage, `put_table_row_in_batch`:
  an erase of the triage (or of a finding, through the triage) takes its outcomes.
The kinds stay typed rows of the pack's own tables where the brief has records of Memory's: a Record cannot yet name
a source that the same batch puts, nor a row of a pack's own table (CAL-N4, filed by the pack calendar).

## A critic that cannot start
`critic.review.run` checks everything that can refuse the review's row before the first `dispatch.spawn`. A refusal of
the first spawn refuses the act whole (nothing started, nothing paid). A refusal of a later spawn does not: the review
is written, `ReviewBody::not_started` names the critics that do not run, the answer counts them (`refused`). The row is
part of the act's own batch: a process that stops between two spawns leaves no review row until the same act is sent
again, which sends the same spawn keys and is answered the same children.

## What stays after an erase of the reviewed row
Nothing of the pack's: every row of a review names the reviewed row as its source. The test scans every stored row of
the vault for the review's prompt reference and the outcome's world reference: there before, gone after. An erase of a
task's result ALONE is told to the entry that hears (VOL-HEARD-ERASE, landed): it deletes every outcome that result
anchored, so nothing the result said stays (proved in the feed's test: 1 outcome row before, 0 after).

## NOT done
- Every sentence about a written finding (1, 2, 3, the first clause of 6, "discard" in 8): G76, G31.
- An erase of ONE finding, or of one served row, takes the triage made from it: built (the triage names every
  finding it read), not proved through the host before a finding can be written (G76, G31).
- A flaw's byte range is checked against the reviewed row's text only for a record of Memory's.
- The held and not-at-hand reads of `attribution.reliability` and `tasktype.of`, the counted passes of the entry that
  hears, and the served-row check have no test (no installed pack answers so; no finding can be written).

## Names others lean on
`critic.get` (`GetArgs { review }` -> `ReviewSeen`) and `critic.list`, read by `work-planning`. Forms in `src/forms.rs`.
Receipt words: `critic.reviewing`, `critic.found`, `critic.triaged`, `critic.anchored`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **read/write beyond grant**: A finding is written only by a caller proved to be a critic run of that review. Guard: `tests/critic_review/main.rs::gate::a_finding_from_a_caller_not_proved_to_be_a_critics_run_of_the_review_is_refused`. Break: in `src/body/review.rs`, `proved_critic`, `Err(Refusal::new(words::NOT_A_CRITIC_HERE, "no caller is proved to be a critic's run of this review: the core hands a body no run of its act (G76, G31)"))` becomes `Ok(0)`.
