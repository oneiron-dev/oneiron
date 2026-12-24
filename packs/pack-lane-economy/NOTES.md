# The lane economy (`lane`): notes of the first build, the three mend runs and the run after landing 88

THE RUN AFTER LANDING 94 (need LANE-N4): the pin of the lane unknown on a paired machine is turned round into the
door `a_lane_started_on_the_first_machine_is_known_on_a_paired_machine_with_a_full_copy_and_its_verbs_are_done_there`
(the second machine folds `project.in_force`, the same count of `grant.grant` rows on both, a member's read done on
both). LANE-N4 is MET; a write on the second machine is NOT DONE (see "Two machines"). Numbers on the builders'
machine: no line of Rust added to the code, 3 net in tests; the pack's tests 3.3 s warm (19 doors, 50 properties).

THE RUN AFTER LANDING 88 (need LANE-N2 and the brief's shapes): the Owner's erase of a seated FAMILY's project now
takes its seat on every lane (a seat is keyed `<family>/<lane>` and its kind goes with `project.project`) and, by
their lineage from the seat, the family's arms with their reviews, notices and claims, the pack's body switched off.
Every write of an arm names the lane's project and the seat (a put again replaces a row's sources). Doors, each red
before its mend: `an_erase_of_a_seated_familys_project_takes_its_seat_with_the_packs_body_switched_off`,
`an_erase_of_a_seated_familys_project_takes_its_arms_and_their_words_with_the_packs_body_switched_off`. NOT DONE: the
brief's Entity and Record shapes (an Entity beside the arm's row was tried and reverted: need LANE-N9). Numbers on
the builders' machine: 22 lines of Rust added net (34 added, 12 removed), 51 net in tests; `cargo check` after a
one-line edit 0.6 s, the pack's tests 2.4 s warm (69 pass).

THE THIRD MEND RUN: the strictest of `lane.managed_offers`, which the core reads for a vault slot it cannot read
(SG-2) and for two heads of it at the vault, is a list holding the one name `lane.managed_offers_not_read`; the hook
reads it as EVERY OFFER MANAGED and skips every order with no claim, naming that word (it was the empty list, which let
every order through). The plain empty list, by default or the Owner's, still lets an order run. Door:
`the_strictest_of_the_vaults_managed_offers_skips_an_unclaimed_order_and_the_empty_list_lets_it_run`. The take-back: the Owner removes the offer from `lane.managed_offers` at the vault, then from the lane's `lane.offers`.

THE SECOND MEND RUN (the second reading of the first mend; each line's answer is in the hand-in): the hook judges
every order by ONE list of managed offers at the vault, `lane.managed_offers` (a key set at the vault only, so a hook
at any place reads the same list); a lane's own `lane.offers` must lie inside it, and an offer outside is refused on
the lane's acts with `lane.offer_managed_by_no_lane`; an unclaimed order placed anywhere that its limits do not bind
away from every managed offer is skipped, naming the managed offers it could land on. A seat reads its family through
`project.read_parent_chain` and refuses an id that names no project the act can read (`lane.family_not_under_lane`);
the rest of the rule (not UNDER the lane, for every actor) waits on LANE-N3. A review whose project's seats cannot be
read is refused (`lane.seats_unreadable`). The false `#[serde(default)]` claims are gone (no stored rows exist; every
field of a stored form is written and read in its place); a stored row that does not decode is named
(`lane.row_unreadable`, its kind and count), never dropped. The overdue door asserts the job's one firing.
- THE THREE RECEIPTS AT THE DUE TICK (LANE-F1): traced. The body of `lane.review.overdue` is entered ONCE at the due
  tick; the job's two other applied receipts there are the core's run of the job (Run's own bookkeeping under the
  job's verb) and change no row of the pack. Not the pack's.
- THE ADMIT'S UNDO, by the ruling: AS BUILT. The inverse of `lane.arm.admit` is `lane.arm.invalid` (withdrawn),
  which closes the arm unscored; a kill would score a loss the family did not earn.
- THE COHORT: a two-rule lane draws by the arm's hash, not by seeded blocks: this is the old code's behaviour (the
  old admit drew by the arm's hash too and assigned no block); `cohort::cohort_rule` is ported and not called.
- AN ERASED PERSON'S ID in arm, forecast, verdict, seat and review rows stays: the core offers a pack no hearing of
  a person's erase for a row that NAMES an actor and is keyed by something else (`goes_with` is for a row keyed by
  the person). Need LANE-N8.


THE FIRST MEND RUN (the second reading of the first build, line by line; each line's answer is in the hand-in): every
row is now written through Memory with the lane's project as its source; the hook judges an order by its binding
limits and fails closed (a names gap of `gpu-jobs`); the lane's lead is refused as a reviewer (read through
`project.read_seats`); a replaced seat keeps its late floor; a verdict names its result and is kept; a new idea's
lapse is fixed at its seat; a minted period is followed by one sequential schedule; the pinned step follows the
pinned track; offers are named by full id; the keys sit at the lane's project; only the proved runner declares a
forecast. After it: `cargo check` 1.9 s after a one-line edit, build and tests 6.5 s, 65 tests (48 unit, 17 doors).

The three numbers, on the builders' machine (shared with other builders):
- `cargo check -p pack-lane-economy` after a one-line edit: 2.2 s, 1.1 s, 0.5 s in three runs (median 1.1 s).
- `cargo test -p pack-lane-economy`: 3.5 s built and run after a one-line edit; 1.6 s run again (48 unit tests in
  0.1 s, five of them properties; 13 doors through the base host in about 1 s, one of them a pin named for today).
- Lines of Rust: 3,539 of code and 1,526 of tests. Of the code, 2,049 lines are the pure modules ported ahead of
  this build (`PORTED.md`) and 1,490 are this build's (the declaration 164, the forms 309, the names 190, the body 827).

What this build is: the declaration, the period and its mint (with the seed of a two-rule period), the seats, the
proposal, the arm with its first allowance, forecast, verdicts and review, the notice of an overdue review, the hook
before the two placing verbs of `gpu`, four reads, one port that another pack's body reads, the lead's skill and one
preset as a file of values.
What it is not: THE CLAIM IS NOT BUILT. A claim is a hold in seconds on a line of the core (need G57), and no table
of seconds of this pack stands in for that line.

## The gate, sentence by sentence (the pack's brief, section 6)

| # | Sentence | Result | Test, or the need |
|---|---|---|---|
| 1 | one claim: the hold on the period's line, the order a nested act, no second hold on a replay; a forecast after the claim refused | NOT PASSED | G57. The late rule itself (`lane.forecast_late` when a claim was ever made at the rung) is wired: `lane.arm.forecast` reads the rows of `lane.claim`; no verb writes one yet. The rule's cases are the properties of `arm::tests`. |
| 2 | fewer seconds billed than held: settled once, the smaller charged | NOT PASSED | G57 |
| 3 | a claim that does not fit is refused with the short pool and the largest amount; an order with no claim on a managed offer is skipped, an Owner's too; the same order on an offer no lane names runs | NOT PASSED as a whole | First half: G57 (the same refusal is proved for an ADMIT whose first allowance does not fit: `an_arm_holds_its_first_allowance_from_its_admit_and_an_admit_that_does_not_fit_is_refused_with_the_short_pool_and_the_largest_amount_that_fits`). Second half NOT PASSED: NAMES-GAP[gpu-jobs] (no read of the offers an order may land on, no placement that leaves out another pack's offers, the chosen machine not told before the send). What is proved, failing closed (`an_order_with_no_claim_that_could_land_on_a_managed_offer_of_the_vault_is_skipped_at_any_place_and_one_bound_to_offers_no_lane_names_runs_whatever_it_wishes`): an order bound to the managed offer and one that names nothing are skipped with `lane.offer_managed`, naming the offer, an Owner's too, at the lane and at a project with no lane; a wish alone neither blocks nor frees; an order whose limits bind it to an offer no lane names runs. Its limits are below ("The hook's reach"); the claim's own order passing the hook is need LANE-N1. |
| 4 | two machines claim the last seconds: one stands | NOT PASSED | G57 (the line's issuer). The lane itself on the second machine (LANE-N4) is MET by landing 94: the lane is known there and a member's read is done there: `a_lane_started_on_the_first_machine_is_known_on_a_paired_machine_with_a_full_copy_and_its_verbs_are_done_there`. No claim exists to try there (G57). |
| 5 | an unknown end: the hold stays; a late receipt charges it; the Owner's write-off | NOT PASSED | G57 |
| 6 | the admitter, the verdict's author, the reserver, the declared runner (also under a second credential) and a lead cannot confirm a promote; a reviewer who is none of them can; the confirm opens the next rung and publishes nothing | NOT PASSED as a whole | G76, LANE-N5, G57. Proved with three distinct proved actors, each refused with what it is (`the arm's admitter`, `the verdict's author`, `the declared runner`), an independent reviewer confirms, the next rung opens, the pack declares no request, and its one port, `lane.share_used`, answers inside the vault: `the_arms_admitter_the_verdicts_author_and_the_declared_runner_cannot_confirm_a_promote_and_a_reviewer_who_is_none_of_them_can_and_the_confirm_opens_the_next_rung`. The lane's LEAD is refused by the body (read through `project.read_seats`), but no door can seat a lead (LANE-N5). The runner under a second credential is G76; the one who reserved a claim is added where claims exist (G57). |
| 7 | after a close and a reopen one tick releases a claim whose order did not start, once; `lane.preview` and `lane.get` make no period | NOT PASSED as a whole | First half: G57. Second half PASSED: `lane_preview_and_lane_get_make_no_period_and_a_period_is_made_once_at_the_first_write_inside_it`. The same promise of a job (close, reopen, one tick, once) is proved for the job this build has: `after_a_close_and_a_reopen_one_tick_writes_the_notice_of_an_overdue_review_once`. |
| 8 | a member with no role on the lane reads no period, arm or claim of it; an erase of a family reaches its seats, arms, claims and reviews | NOT PASSED as a whole | First half PASSED: `a_member_with_no_role_on_the_lane_reads_no_period_and_no_arm_of_it`. Second half for the LANE'S PROJECT PASSED: `an_erase_of_the_lanes_project_takes_every_row_of_the_lane_with_the_packs_body_switched_off`. For the FAMILY, its seats and arms PASSED: `an_erase_of_a_seated_familys_project_takes_its_seat_with_the_packs_body_switched_off` (the seat is keyed `<family>/<lane>` and its kind goes with `project.project`) and `an_erase_of_a_seated_familys_project_takes_its_arms_and_their_words_with_the_packs_body_switched_off` (every write of an arm names the seat as a source; the arm's reviews, notices and claims go with the arm by their keys); a review under a family's erase is not tried in its own door. NOT DONE: the brief's Entity and Record shapes (section 2); the period row keeps the ids of seated families until the lane's project is erased (the brief: erased with the lane's project). |
| 9 | the losses: no hold on a line of money on the owner's machines; the Owner takes an offer back by one Setting and his next order runs | NOT PASSED as a whole | Money: G57 (nothing of this build takes any hold; the pack declares no money effect). The owner locked out: PASSED in the test of sentence 3 (the vault's list emptied, his next order on that machine is placed). The take-back: the Owner removes the offer from `lane.managed_offers` at the vault, then from the lane's `lane.offers`. |

The pure parts, as properties (`src/tests.rs`): no sequence of asks for room overdraws a pool; the same seats and
tallies in any order give the same period and it balances; a moment lies inside the bounds of the period that holds it; a window's tallies do not depend on the order
of its rows; bytes that are no order never stop the reader of an order's machines.

Beside the gate: `a_restored_copy_holds_the_lanes_rows_as_they_stood_and_reopens_no_job` (#10515),
`a_period_of_two_rules_stores_the_commit_of_its_seed_and_a_read_shows_the_seed_only_once_the_period_has_ended`,
`the_lead_seats_a_family_inside_the_seat_keys_and_a_seat_beyond_them_is_the_owners`,
`the_planners_proposal_for_the_next_period_is_checked_at_its_mint_and_a_later_one_replaces_it` (#10524; one share
larger than the lane's own allowance is refused at the verb with `lane.no_room`, tested with a direction of a project
in `hosts/home/tests/directions_of_a_project.rs`; the sum of the shares is still judged at the mint),
`the_leads_verdict_is_one_write_a_hold_keeps_the_rung_open_once_a_kill_scores_at_once_and_an_invalid_closes_it_unscored`
(#10446), and the four every pack owes: installed and used with no step by hand (every door), close, reopen and
tick with the same result once (the two tests of sentence 7), the second reader (sentence 8), and
`an_erase_of_an_arm_takes_its_row_its_review_and_its_notice_with_the_packs_body_switched_off`.

## Old lines (the old repository, `crates/oneiron/src/`, at commit fc850abbb26)

| Piece | Old files | Old lines | New lines of code | State |
|---|---|---|---|---|
| The division: pools, draw order, sharing rules | `gpu_line/mint.rs`, `fold.rs`, `cohort.rs` | 2,079 | 1,430 (`policy`, `division`, `room`, `cohort`) and the mint in `body/mod.rs` | PORT, done |
| The arm, its rungs, the forecast and its score | `experiment_arm/mod.rs`, `admit.rs`, `forecast.rs`, `score.rs`, `read.rs` | 1,514 | 619 (`arm`, `forecast_score`) and `body/arms.rs` 314 | PORT, done but the contract note's check |
| The declaration: kinds, the policy as keys | `gpu_line/defaults.rs`, `wire.rs`, `mod.rs`, `tables.rs`, `claim/tables.rs`, `experiment_arm/wire.rs`, `tables.rs` | 421 | 663 (`declaration`, `forms`, `lib`) | REWRITE, done without the claim's names |
| The verbs of a lane | `gpu_line/doors.rs` | 482 | `body/mod.rs` 513 (with the mint, the reads and the hook) | REWRITE, done |
| The claim as a hold, the order as its nested act | `gpu_line/claim/mod.rs`, `claim/allocation.rs`, `store.rs` | 1,356 | 0 | NOT STARTED (G57) |
| A repeat-safe key and a role check of its own | `gpu_line/intent.rs`, `doors_caller.rs` | 318 | 0 | DROP: a replay is the Gate's by the act's id; the same ask under another act answers the seat or the arm already made; who may call is the Grant |

3,539 new lines of code stand for 4,496 old lines (the claim's 1,356 and the dropped 318 apart). The brief's estimate
of "under 3,000 of code" is passed already, with the claim still to come: the stored and read forms (309) and the
names (190) are larger than the estimate allowed for.

## What the old doors' rules became (read line by line against `gpu_line/doors.rs` and `experiment_arm/admit.rs`)

The brief says the two old folders hold no test module. The old tree's cases ARE written down, as integration tests
beside the crate (`crates/oneiron/tests/gpu_line_doors.rs`, `gpu_line_mint.rs`, `gpu_line_draw_order.rs`,
`experiment_arm_admit.rs`, `experiment_arm_forecast.rs`): the doors here were read against their names. Each old
case of a door has its door here (the period minted once with its digest; the late seat that takes a reserved floor
or waits; the seat past the cap and the interest seat that need the Owner; the lead's new idea and the full period;
the policy edit that does not reach a begun period; the two-rule mint that commits its seed and hides it; the first
allowance held, refused when none fits, lapsed when dormant; the second arm on a contract by supersedes; one
forecast for a rung, declared by the proved runner), except: the intent key's replay (the Gate's, by the act's
id), "one vault holds one line" and "the schedule is fixed once a period is minted" (the brief drops the first and
changes the second), the cases of who may call (Grants: the Gate's), and every case of a claim (G57). The cases of
the mint and of the draw order are unit tests of the ported modules; they were compared by their names, and two of the
old mint's cases were added with the old numbers (`old_mint_cases` in `src/tests.rs`): the first lane's designed
pools, which the ported division gives to the second but for the pinned third (below), and the pinned mode that
decides who shares the market pool, which had no test. Three cases of the old draw order that the ported room had no
test for were added too (`old_draw_order_cases`: an interest arm draws the market only after the pinned pool,
exclusive mode keeps it out of the market, a new idea draws its slot at rung 1 and nothing later), and "every pool
conserves its seconds" as a property: no sequence of asks overdraws a pool. The other old cases were matched by
name only, not number by number.
- THE PINNED THIRD: the old lane pinned 1 part of 3 (115,200 of 345,600 seconds). The key `lane.pinned` is per mille
  (the brief, section 2), so 333 pins 115,084 seconds: 116 seconds of a fortnight stand on the unpinned side. If the
  third must be exact the key needs parts (1 of 3). One line for the lead.

Kept: every write of the lane mints the current period first. A seat's key is its family: the same ask answers the
seat already made, another track is refused. A lead's cap by track under the minted period's policy (the pinned
track `lane.pinned_seat_cap`, demand `lane.seat_cap`, none on an interest track the lane does not pin, no cap for a
new idea); past it the seat is the Owner's own act. A seat asked after its period began counts from the next mint and
takes a floor at once from its side's reserve while one is left; a new idea takes a free slot or is refused; a seat
that replaces one which held a floor this period gets no second floor. The policy in force must fund the new seat.
An arm's logical key (an open arm of the family that pins the contract): the same ask answers it under any act,
another ask is a conflict; the live seat; the supersedes rules; a first allowance planned in the draw order of the
seat's track, and `lane.no_room` with the short pool and the largest amount that fits when none fits. A rung's
forecast is declared by the arm's own runner, read from proof (the act's proved actor is the runner kept from the
admit; the old relay let a lead write it, the second reading's line and #10437 do not): the ask names no author. A two-rule period draws its seed at the mint, stores its commit, and hides
the seed from this pack's reads until the period has ended; a new arm's cohort stays empty, as in the old tree at
this commit (its assignment was a later row there, and `cohort::cohort_rule` is ported for it).

NOT kept, each with its reason:
- "The family is a project and a child of the lane's project" (`NoProject`, `NotChild`) and "a family seated on
  another lane is refused" (`seated_elsewhere`): a body cannot read a project's card, and a row of another lane lies
  outside the place the act was judged at. A family is an id here. Need LANE-N3.
- The contract note's check (`experiment_arm/admit.rs` 366 to 385: the note is sealed and its text hashes to the
  pin): the note is a row of another pack; this build pins the hash the caller states. One line for the lead.
- "The schedule is fixed once a period is minted" (the old `set` door): the brief has a change of `lane.period`
  apply from the next mint. Periods are counted from the epoch of the recording clock, so no machine's first write
  sets the count; after a change of the length the count goes on from the newest minted period and a period never
  starts before the one before it ended.
- `period_not_begun`: a lane has no start before which it admits nothing; the first write mints the period that holds it.

## Choices to confirm
- `// CHOICE[LANE-Q1]` (the Owner's, open): READING A is built. A lane refuses only inside a lane he set up (a
  project where `lane.allowance` and `lane.period` are set); an offer no lane names meets no rule of this pack. Under
  reading B the hook `lane.managed_offer`, the refusal `lane.no_room` and the first allowance's room go (they are
  marked), and the division stays.
- `// CHOICE[lane-family-place]`: every verb acts at the LANE's project and a family is an id in the input. The
  design acts on an arm "at the family" (a child project); a place does not nest projects, and the lane's keys are
  read at the lane.
- A lane's verbs are called at the project's OWN place (the whole project): a call at the vault's level or at a part
  of the project is refused `lane.no_lane`, so one project is one lane with one set of rows.
- `// CHOICE[lane-admit-undo]`: the undo of `lane.arm.admit` is declared as `lane.arm.invalid` (reason: withdrawn),
  not `lane.arm.kill` as the brief has it: a kill scores a loss in the family's next division.
- `// CHOICE[lane-overdue-machine]`: the job `lane.review.overdue` fires on the machine of the promote, not "on the
  home machine": a job for the home machine that is armed on another machine never fires.
- The undo of `lane.family.seat` is `lane.family.unseat`: the seat ends from the next mint, and the floor it took in
  the standing period stays the family's (a seat again in that period restores its terms as they were). It is an undo
  from the next period on, not inside the standing one.
- `lane.offers` names a machine by its full id as text (`Id::to_hex`, 66 characters; `offer_of_machine`): `gpu.offer` is keyed by
  the machine's id.
- `// CHOICE[lane-plain-tables]`, AS MENDED by the second reading's ruling (what a person or an agent wrote about a
  lane is Memory's, with the project as its source): the seven kinds stay tables of the pack's own, but EVERY row is
  written through Memory's `put_table_row` naming the lane's project (an Entity of Memory's) as its source, so the
  Owner's erase of the lane's project takes them all with the body switched off (proved by a scan of every stored
  row). NOT DONE: the brief's shapes (`lane.period`, `lane.arm`, `lane.claim` Entities; `lane.seat`, `lane.review`,
  `lane.notice` Records), so the core's search does not find an arm by its title. The FAMILY's erase reaches its
  seat by the seat's key (`KindDecl::goes_with` of `project.project`) and its arms by their lineage from the seat
  (`put_table_row_in_batch` takes a standing row of the pack's own table as a source); `bind_goes_with` binds only an
  Entity or a Record that stands, so it waits for those shapes. TRIED in the run after landing 88: an Entity of the
  arm's contract written from the family's seat through `put_entity` (it lands through the real Gate), beside the
  arm's row; reverted, because the arm's title then stood in two rows and the erase of the arm's row alone left it
  in the Entity (`put_entity` and `bind_goes_with` take only rows that stand: LANE-N9). The next run's shape: the
  arm's words in ONE row, a Record `put_record_in_batch` writes from the arm's row in the admit's batch, the row
  keeping ids and state; it changes `ArmRow` and the output of `lane.arm.list` (a new NAMES line).
- An arm's id is its logical key (the lane, the family, the contract it pins, the arm it supersedes): the admit's own
  rules leave one arm for each, so the same admit on two machines is one row. An arm's key is that id alone, so its
  reviews and notices go with its erase; the price is that a read of a lane's arms scans the arms' table and keeps
  the rows at the call's place (no prefix names the lane).
- AFTER AN ERASE OF AN ARM its key stays closed (the core's rule): the same admit again (the same family, contract
  and superseded arm) is refused `memory.row_erased` and writes nothing; proved in the erase's door. That contract
  cannot be an arm of that family again. If it should be, the arm's id must name something more than its logical
  key: one line for the lead.
- One review for each rung and reviewer (key `<arm>/r<rung><reviewer>`): a reviewer's later review replaces their own.
- The moment a promote's review counts as overdue is written on the rung at the promote (`RungRow::review_due`,
  from `lane.review.overdue_after` in force at the lane then); the job reads the row, so a later change of the key
  moves no standing promote.
- A review names the verdict it read by `verdict_revision`, a number kept inside the arm's row (the verdicts the
  rung has taken); a review of another number, or of a rung that does not await its review, is refused.
- `// CHOICE[lane-notice]`, `// CHOICE[lane-10653]`, `// CHOICE[lane-10524]`, `// CHOICE[lane-4]`: as the brief has them.

## The hook's reach (what the test of sentence 3 does NOT prove)
- The hook reads the vault's one list `lane.managed_offers` (set at the vault only), the same at every place: an
  order placed at the vault, the root or a project with no lane is judged as one placed at a lane.
- It reads only the machines an order's limits BIND it to (`limits.machines`); a wish binds nothing and is not read.
  `gpu` chooses the machine after the hook and names no read of where an order may land: so the hook FAILS CLOSED.
  With a managed offer in the vault, an order whose limits do not bind it away from every managed offer is skipped,
  even when no machine it could really land on is managed (NAMES-GAP[gpu-jobs], a line for the lead).
- With no claim built, a managed offer takes no order at all; the Owner takes it back by one Setting.
- The door places with `gpu.order.place`. `gpu.order.place_open` (a send, for a workload that opens a network) runs
  the same code of the hook and is not tried through a door.

## What stays after an erase, and why
- The Owner's erase of the LANE'S PROJECT takes every row the lane wrote (period, seat, proposal, arm, review,
  notice) and their lineage: each names the project as its source. Proved by a scan of every stored row, body off.
- The Owner's erase of an arm's row takes the row (its title, contract path, runner model, ledger ids, card digest,
  each rung's verdict with its text, numbers, result and evidence digests) and, by `erased_with`, its reviews, its
  notices and (when built) its claims: all are keyed `<arm>/<part>`. Proved by a scan for the title, body off.
- The erase of a FAMILY's project takes its seat on every lane (the seat's kind goes with `project.project`, keyed
  `<family>/<lane>`) and, by their lineage from the seat, the family's arms with their reviews, notices and claims.
  It does not reach the period rows, which keep the ids of the seated families until the lane's project is erased.
  The arm's and the seat's rows keep the ids of the actors who admitted, judged, reviewed and seated (the old code
  scrubbed them on a person's erase: NOT DONE, need LANE-N8).
- What stays while the lane stands: `lane.period` (the policy, ids of families and seats, seconds, a two-rule
  period's seed of random bytes, stored in clear until its end: need LANE-N6), `lane.seat` (ids, a track, the actor
  who seated, the seats it replaced in the period), `lane.proposal` (ids and seconds).
- A write answers ids and states only.

## NOT done, each with its reason
- The claim, its cancel, its settle on the heard end of the order, its sweep and the job `lane.claim.sweep`; the
  kinds `lane.refusal`; the keys `lane.machines`, `lane.custody.sweep`, `lane.unknown.write_off_after`; hearing
  `gpu.order_state` and `gpu.attempt`; the checks `lane.running_per_family` and `lane.forecast.required` and the seconds
  of `lane.review.seconds` (all three judged at a claim; the keys are declared and copied into a period's policy): G57. `ClaimRow` with the binding's field (#10653) is in `forms.rs`; the refusal word
  `lane.result_binding_unreadable` is the claim's.
- An arm's place in a two-rule period's blocks (`cohort::cohort_rule`, ported and not called): the old tree at this
  commit assigned none either. The seed is hidden by this pack's reads; a reader of the stored row itself (the
  Owner's export) sees it. Two machines that mint the same two-rule period before they meet draw two seeds and one
  row stands: no arm leans on the seed yet.
- #10515, for the rows this build has, is PROVED: `a_restored_copy_holds_the_lanes_rows_as_they_stood_and_reopens_no_job`
  (the archive carries the period, the seat and the arm; on the restored copy the waiting review goes overdue and no
  notice is written, while the first machine's job fires). The claim's part of it (no order placed) waits for the claim.
- A new-idea family's move to demand or interest on a confirmed promote (#10457, second clause): the old tree has
  the field (`graduated`) and no door that writes it, and the brief does not say who names the new track.
- The brief's SHAPES (Entities and Records of Memory's): the kinds stay tables written with the lane's project as
  source (an Entity beside the arm's row was tried and reverted: see the choice on plain tables, need LANE-N9). The
  FAMILY's erase is served by the seat's key and the arm's lineage from the seat. The ids of actors an erase of a person should scrub (the old
  tree did): a row keyed by the person with `goes_with(people.person)` is the route; not built.
- A contract's digest bound to a sealed note (the old admit refused an unsealed note or a digest that disagrees with
  its sealed text): needs the owning pack's read of the note by its names.
- The one who reserved a claim is refused as a reviewer where claims exist (G57).
- The notices of an ended order, an unknown end and a returned machine (they hear `gpu`), and "no lead stands" (a
  Grant a body cannot read): only the overdue review's notice is written.
- `lane.unknown.write_off_after` and the Owner's write-off: Line's (G57).
- Two machines (need LANE-N4, MET by the core's landing 94): a lane the Owner starts on the first machine is known on
  a paired machine with a full copy. Its revisions and its card arrive, the second machine folds the state in force
  (`project.in_force`) for itself, and a lane verb at the lane's place is done there as on the first machine (a
  member's read). Door:
  `a_lane_started_on_the_first_machine_is_known_on_a_paired_machine_with_a_full_copy_and_its_verbs_are_done_there`
  (it was the pin `today_a_lane_is_unknown_on_a_paired_machine_because_the_projects_state_in_force_is_not_there`).
  The door walks no move by one seated through a parent's board (the history left after landing 94, c-gate-24), so
  nothing of it is pinned. The second thing seen with LANE-N4, `grant.grant` holding 5 rows on the first machine and 4
  on the second, no longer stands after landing 94: the door finds the same count on both machines. NOT DONE: a write on the
  second machine. The Owner's seat there (`Vault::owner` on the paired machine) ends `grant.missing_power`: the
  call's actor is that machine, which holds no Grant there; whose that is (the set-up's or the core's) is not proved,
  and nothing is filed. That two machines
  mint the same period from the same rows is proved for the pure division only (the property of the seats in any
  order); the period's key is the lane and the index, and its division reads rows and Settings alone. Sentence 4
  stays NOT PASSED on G57 (the claim).
- A scarce thing counted by this pack's rows on one machine: the last reserved floor (a seat's late floor) and the
  room of a first allowance are read from the rows the act sees. Two machines may each give the last one before
  they meet; the fold then counts both. The one count across machines is the Line's issuer (G57, sentence 4).

## Needs of the core
In `CORE-CHANGE-REQUESTS.md`: LANE-N1, LANE-N2 (served for the plain tables), LANE-N3 (narrowed), LANE-N4 (filed by the first build, MET by landing 94); LANE-N5, LANE-N6 (filed by the mend run); LANE-N9 (filed by the run after landing 88); NAMES-GAP[gpu-jobs] (a read of where an order may land); G57, G56, G76, G193 (the brief's,
not filed again). Built since the brief and used here: a job armed for one row (`When::PerArming`), a hook that
reads its own pack's Settings and asks `run_before`, the receipt's word, an erase that reaches a row of a pack's
own table, the Owners told to a body.

## The files
`PACK.md`, `skills/lane-lead/SKILL.md` (text for models) and `presets/fortnight-of-96-hours.json`: the values of the
first lane the old engine ran, read from the old tests' own preset (`crates/oneiron/tests/gpu_line_mint.rs`). It is a
file of values: no code applies it, and an Owner who accepts it sets each key. A third pinned is 333 per mille.

## The names others lean on
None: no pack leans on `lane`. It leans on `gpu` by two names of verbs its hook stands before
(`gpu.order.place`, `gpu.order.place_open`) and by the input form of that verb, read in `body/mod.rs`
(`// NAMES[gpu-jobs]`) and compared byte for byte with that pack's own form in `src/tests.rs`.

## Five-Loss Guard List (break-to-prove)

One line per guarantee: the loss it stands against (strictly one of five: secret leaves, read/write beyond grant, cash leaves, sole-copy data lost, owner locked out), the guarantee, its guard test, and the smallest break of the product that undoes it (white space folded). To prove a guard, make its break, run its test (in this crate, or in the crate the line names), see it red, undo the break, see it green. Each break below was made on 2026-12-23 in the test build and turned its guard red; without it the guard was green.

- **cash leaves**: A claim's draws never take more seconds from a pool than that pool has room left in the period. Guard: `room::tests::a_demand_claim_draws_its_hold_then_its_floor_then_the_market`. Break: in `src/room.rs`, `plan_draws`, `let take = left.min(remaining);` becomes `let take = remaining;`.
- **cash leaves**: draws from a period pool never add up to more seconds than that pool holds. Guard: `room::tests::a_demand_claim_draws_its_hold_then_its_floor_then_the_market`. Break: in `src/room.rs`, `left`, `self.capacity(pool).saturating_sub(self.used(pool))` becomes `self.capacity(pool)`.
