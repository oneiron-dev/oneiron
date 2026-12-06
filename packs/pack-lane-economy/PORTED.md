# What was ported ahead of the declaration (the pure modules of `lane-economy`)

Ported at old commit fc850abbb26, from the two PORT rows of the pack's brief, section 3. Old paths are relative to the
old repository; `G/` is `crates/oneiron/src/gpu_line/`, `X/` is `crates/oneiron/src/experiment_arm/`. Every module
takes plain values and gives plain values: no row is read or written, no clock, no random number; a moment
(`Moment`, milliseconds) and a seed are arguments, a bound is a field of `LanePolicy` (each field names its key).
Ids are `core_pack_api::base::fingerprint::Id`. Hashes are the core's fingerprint (`Fingerprinter`, `Id::of_secret`)
under four purposes the declaration must list: `lane.posterior_draw`, `lane.market_rule`, `lane.cohort_seed_commit`,
`lane.cohort_block`.

## Modules

- `policy` | G/fold.rs 1-370 (tracks, sides, modes, rules, draw steps, the policy), G/fold.rs 480-552, less the role lookups 553-590 (the period
  clock), G/defaults.rs 1-85, G/mint.rs 51-345 (the line's checks, `pools`, `window_of`) |
  `LanePolicy { period_secs, allowance_secs, rung_caps_secs, pinned_per_mille, pinned_track, seat_cap, pinned_seat_cap,
  floor_arms, reserve_floors, new_idea_slots, new_idea_periods, rules, window_periods, posterior_slots,
  posterior_evidence, running_per_family, review_secs, forecast_required, forecast_score_after, hold_ttl_secs,
  pinned_mode, invalid_cost }`;
  `LanePolicy::check(&self, anchor: Moment, next_seats: SeatCounts) -> Result<(), PolicyRefused>` (every bound in the old
  order; `PolicyRefused::key()` names the key that would let it through);
  `LanePolicy::pools(&self, seats: SeatCounts) -> Result<Pools, Side>`; `first_rung_secs() -> u64`,
  `floor_secs() -> u128`, `pinned_secs() -> u64`, `side_of(Track) -> Side`;
  `draw_steps(track: Track, first_rung: bool) -> &'static [DrawStep]`; `offers_valid(&[String]) -> bool`;
  `ShareRule::{name, of_name}`, `RuleRef::current(ShareRule)`, `BUILT_RULES`;
  `PeriodClock { anchor: Moment, period_secs }` with `index_at(Moment) -> Result<u32, PeriodClockRefused>`,
  `bounds(u32) -> Option<(Moment, Moment)>`, `window_of(index, window_periods) -> Option<(Moment, Moment)>`;
  `bounds::*` (the range of each key's value, as section 2 states them).
  NOT KEPT: (1) the draw orders as a policy field with their check (`draw_orders`, `draw_orders_valid`, G/mint.rs
  212-228): section 2 names no key for them, so they are the constants of `draw_steps`, the old defaults, and nothing
  outside can set a bad one. (2) The pinned share as any fraction p/q with q <= 1000: the key `lane.pinned` is per
  mille, so q is 1000; the bound p < q is kept. (3) The line's unit, wallet, machines and role lists and their checks
  (G/mint.rs 275-280, 333-342): the core's Line, the key `lane.machines` and Grants carry them. `pinned_mode` and
  `invalid_cost` have no key in section 2; they are kept as fields with the old defaults, outside the stored form
  while default.
- `division` | G/mint.rs 1-50, 425-805 (the tally, the balance, `mint_period`, the three rules), G/fold.rs 372-470 (the
  seat's funding rules), G/fold.rs 590-740 (the period's record and its lookups) |
  `SeatTerms { seat, family, track, graduated_from, lapsed_from_period, effective_from_period, late_floor }` with
  `asked_track`, `first_funded_period`, `lapses_from(new_idea_periods)`, `funded_in(index, new_idea_periods)`,
  `late_floor_in(index)`;
  `seat_counts(policy: &LanePolicy, seats: &[SeatTerms], index: u32) -> SeatCounts`;
  `divide_period(lane: Id, index: u32, policy: &LanePolicy, seats: &[SeatTerms], tallies: &BTreeMap<Id, SettledTally>,
  proposal: Option<&[(Id, u64)]>) -> Result<PeriodDivision, DivisionRefused>`;
  `PeriodDivision` with `floor_secs`, `reserve_of(Side)`, `seat_at_mint(&Id)`, `floor_of(&Id)`, `ceiling_of(&Id,
  RuleRef)`, `new_idea_seats_at_mint`, `balances`;
  `payoff_share(pool, families: &[&FamilyInputs], first_rung_secs, invalid_cost) -> (Vec<(Id, u64)>, u64)`;
  `even_split(pool, families) -> (Vec<(Id, u64)>, u64)`;
  `posterior_sampling(pool, families, policy: &LanePolicy, lane: &Id, period: u32, rule: RuleRef) -> (Vec<(Id, u64)>, u64)`;
  `proposed_ceilings(pool, families, proposal: Option<&[(Id, u64)]>) -> Result<(Vec<(Id, u64)>, u64), ProposalRefused>`
  (#10524, no old code: `// CHOICE[lane-10524]`, a proposal that does not check falls back to payoff and the table
  says why);
  `window_tallies(window: (Moment, Moment), claims: &[SettledClaim], rungs: &[ScoredRung]) -> BTreeMap<Id, SettledTally>`
  (#10457, no old code: the old mint took the tally as an argument).
  NOT KEPT: (1) the start, end, `line_revision`, `allocation`, `cohort_seed`, `cohort_seed_commit`, `economic_digest` and
  `minted_at_ms` of the period's record (G/fold.rs 655-695, G/mint.rs 364-423): the row `lane.period` is the spine's;
  its digest is `Id::of_record` over the row's fields but the seed, its commit and the moment of the mint. (2)
  `MintError::BehindMintedPeriod` (a minted lane never reopens an earlier period): it reads the rows. (3) The posterior
  draws and the market pick use the core's fingerprint, not a BLAKE3 XOF and keyed hash of their own: the same rule,
  other numbers than the old engine (no old period is replayed in the new tree). The fingerprint gives 4 values of 64
  bits per hash, so a family's `w + l + 1` draws take up to 256 hashes per slot. NEW CEILING: `SEATS_CEILING` (10,000
  seats handed to one division), named in `DivisionRefused::SeatsCeiling`.
- `room` | G/fold.rs 740-1215 |
  `PeriodRoom::fold(period: &PeriodDivision, seats: &[SeatTerms], rows: &[SpendRow]) -> PeriodRoom<'_>` with
  `capacity(Pool)`, `used(Pool)`, `left(Pool)`, `reserve_left(Side)`, `new_idea_slots_taken`, `holds_floor(&Id)`,
  `arm_rule(&Id)`, `market_rule(&Id) -> Option<RuleRef>`;
  `draw_order(room, ask: &DrawAsk) -> Vec<Pool>`; `plan_draws(room, ask: &DrawAsk) -> Result<Vec<Draw>, NoRoom>`;
  `charged_in_order(draws: &[Draw], charged: u64) -> Vec<(DrawSource, u64)>`;
  `claim_charged(draws: &[Draw], charge: ClaimCharge) -> Vec<(DrawSource, u64)>`.
  `SpendRow::{Hold { arm, family, hold: AllowanceHold, arm_open }, Claim { arm, family, period, draws, charge }}`.
  RENAMED, RULE KEPT: a unit is a claim; `UnitCharge::Live` is `ClaimCharge::Held` (held, started or unknown: unknown is
  not zero, LANE-I4); `Settled(secs)` charges the draws in draw order (the hold's settle, the smaller of billed and
  held, is the core Line's number); `BudgetDenied` is `NoRoom` (`lane.no_room`: the short pool and the largest amount
  that fits, the row `lane.refusal`).
- `arm` | X/mod.rs 1-409 (the rung's and the arm's states, the verdict, the review, the hold's end), X/admit.rs 36-170,
  225-365, 445-450 (the shape and the rules of an admit), X/forecast.rs 1-212 (the forecast's rules) |
  `check_admit_shape(ask: &AdmitAsk<'_>) -> Result<(), ArmRefused>`;
  `admit_plan(ask: &AdmitAsk<'_>, family_arms: &[FamilyArm<'_>], seat_in_force: bool, target: Option<&FamilyArm<'_>>,
  same_ask: impl Fn(&Id) -> bool) -> Result<AdmitPlan, ArmRefused>` (the old order: the logical key, the seat, the
  supersedes target, a contract a closed arm pins; a re-run gets no first allowance and keeps its cohort);
  `check_forecast(ask: &ForecastAsk<'_>, facts: &ForecastFacts<'_>) -> Result<bool, ArmRefused>` (`true`: write it;
  `false`: the same forecast stands, answer it; `ForecastLate` when a claim was ever made at the rung, #10437);
  `check_verdict_shape(decision: &Decision, numbers: usize, text: &str, names_result: bool) -> Result<(), ArmRefused>`;
  `verdict_move(arm_open, rung, state: &RungState, holds, decision: &Decision) -> Result<RungMove, ArmRefused>`;
  `review_move(arm_open, rung, last_rung, state: &RungState, holds, verdict: &ReviewVerdict) -> Result<RungMove, ArmRefused>`
  (the design's state table of an arm, #10446: kill scores at once, hold once, invalid unscored, promote waits;
  confirm opens the next rung or succeeds the arm, changed kills or invalidates, unresolved waits);
  `hold_ended_at(has_hold, written: Option<HoldEnd>, admitted_at: Moment, period_end: Moment, hold_ttl_secs, claimed,
  now: Moment) -> Option<HoldEnd>`; `hold_end_by_write(has_hold, written, at, cause) -> Option<HoldEnd>`;
  `is_sha256_hex(&str) -> bool`; the bounds `TITLE_MAX_BYTES` 200, `TEXT_MAX_BYTES` 512, `LEDGER_ROWS_MAX` 32,
  `CARD_DIGEST_MAX_BYTES` 128, `VERDICT_NUMBERS_MAX` 32, `VERDICT_TEXT_MAX_BYTES` 2,000, `PASS_PER_MILLE_MAX` 1,000,
  `HOLDS_PER_RUNG` 1 (a form's own bounds, kept as constants as section 9 says).
  NOT KEPT: (1) the type's check (`type_ref.validate()`, X/admit.rs 114-116): no kind of section 2 carries a task type.
  (2) The words of the refusals: the declaration's; each variant of `ArmRefused` keeps the old text in its comment.
  (3) The verdict and review writes were not in the old tree at this commit (a later row); their table is the design's.
- `forecast_score` | X/score.rs 1-171 |
  `forecast_scores(forecasts: impl IntoIterator<Item = ForecastSeen<'a>>, score_after: u32) -> Vec<ForecastScoreRow>`;
  `resolution_of(outcome: Option<bool>, rung_closed_invalid: bool, arm_open: bool) -> Resolution`; `CALIBRATION_BINS`.
  NOT KEPT: the filter by line: the caller hands one lane's forecasts.
- `cohort` | G/cohort.rs 1-59 |
  `cohort_rule(rules: &[RuleRef], seed: Option<&[u8; 32]>, track: Track, position: u32) -> Option<RuleRef>`;
  `cohort_seed_commit(seed: &[u8; 32]) -> Id`; `BLOCK_ARMS`.
  NOT KEPT: the sha256 commit and the keyed hash: the core's fingerprint under two purposes.

## Left for the spine

- The seed of a two-rule period: a pack draws no random number; where it comes from (an argument the act carries,
  or a value derived from a secret of the vault) is the spine's, and may be a need of the core.
- The seed is hidden until the period ends: no read shows it before `end` (a view rule of the row); `cohort_rule` takes
  the rules of the period's tables in order, and `None` as the seed for a preview.
- `MintError::PeriodOutOfRange`: the spine calls `PeriodClock::bounds(index)` before `divide_period` and refuses when it
  is `None` (the old mint's first step).
- The period's row, its digest, "a period is made once at its first write and keeps the policy it ran under", "a read
  makes none" (`lane.preview` calls `divide_period` and writes nothing), and the refusal of a period before the newest
  minted one: all read or write rows.
- Building `SpendRow`s from the arm and claim rows with each claim's hold state (X/admit.rs 393-438), the seats from
  `lane.seat`, the tallies from settled claims (`window_tallies`), and `claimed_at_rung` for the forecast: row reads.
- Who may: the lead role, the five actors who may not confirm a promote (G76), the planner, the reviewer: Grants.
- The contract NOTE's check (X/admit.rs 366-385): it reads a sealed note.
- An arm's erase of an actor and its row reads (X/mod.rs 410-492): the core's erase.
- `X/read.rs` (146) and `X/wire.rs`: the reader's view is the Gate's; the views are the spine's forms.
- The REWRITE rows (the claim as a hold, the doors, the declaration) and the DROP row are not this run's.

## Changed by the first build (the declaration and the body)

- `LanePolicy::pinned_mode`, `LanePolicy::invalid_cost` and `ShareTable::proposal_refused` are ALWAYS written now: a
  period's row is also part of a read's positional answer, and a field left out of it shifted every field after it.
- `cohort::cohort_rule` and `cohort_seed_commit` are not called yet: the seed of a two-rule period is not built
  (`NOTES.md`, "NOT done").
- `room::plan_draws` is called by the admit for the arm's first allowance; `SpendRow::Claim` is built by no caller
  until the claim is.
