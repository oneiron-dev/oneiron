// PORTED FROM crates/oneiron/src/gpu_line/mint.rs @ fc850abbb26 (with the seat and period-record rules of gpu_line/fold.rs)
//! The division of one period: the seats it funds, their floors, the reserve, the new-idea pool, the pinned and
//! market pools, and one table of market ceilings for each rule in force, each rule taking an equal part of the
//! market pool. A pure function of the lane's policy, its seats and each family's settled history in the window,
//! all integer, so a replay gives the same period. The draw streams are this pack's own, named by their purposes
//! (`lane.posterior_draw`, and `lane.cohort_block` in `cohort`): they are NOT the old tree's, so a period the old
//! tree minted does not replay here; a later change of a stream takes a new purpose.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};
use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

use crate::policy::{BUILT_RULES, InvalidCost, LanePolicy, PinnedMode, RuleRef, SeatCounts, ShareRule, Side, Track};

/// The purpose of the posterior rule's draws (the pack declares it).
pub const PURPOSE_POSTERIOR_DRAW: Purpose = Purpose::new("lane.posterior_draw");

/// The payoff rule's weight is `(wins + 1) * 2^PAYOFF_WEIGHT_SHIFT / (cost + prior)`: the scale keeps every positive
/// weight above zero.
pub const PAYOFF_WEIGHT_SHIFT: u32 = 60;

/// The most seats one division reads: a ceiling that keeps the process alive, no policy.
pub const SEATS_CEILING: usize = 10_000;

/// The terms of one family's seat the division reads (the row `lane.seat` carries them).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatTerms {
    /// The seat's own id.
    pub seat: Id,
    /// The family: a child project of the lane.
    pub family: Id,
    pub track: Track,
    /// The kind the seat was asked as, when it graduated from a new idea.
    pub graduated_from: Option<Track>,
    /// The first period the seat is no longer funded, when one ended it.
    pub lapsed_from_period: Option<u32>,
    /// The first period whose division lists the seat.
    pub effective_from_period: u32,
    /// (period, seconds): the floor the seat took in the period it was asked, from that period's reserve or
    /// new-idea pool.
    pub late_floor: Option<(u32, u64)>,
    /// A new idea's lapse as the policy in force at its seat gave it (old `gpu_line/store.rs` persisted each lapse):
    /// a later `lane.new_idea.periods` does not revive or shorten it. A seat stored before reads it empty and lapses
    /// by the policy of the period that reads it.
    #[serde(default)]
    pub new_idea_lapse: Option<u32>,
}

impl SeatTerms {
    /// The kind the seat was asked as: its graduation's `from`, else its track. A late floor comes from its pool.
    pub fn asked_track(&self) -> Track {
        self.graduated_from.unwrap_or(self.track)
    }

    /// The first period the seat holds a floor in.
    pub fn first_funded_period(&self) -> u32 {
        self.late_floor.map_or(self.effective_from_period, |(period, _)| period)
    }

    /// The period a new idea that has not graduated lapses from; `None` for every other seat.
    pub fn lapses_from(&self, new_idea_periods: u32) -> Option<u32> {
        (self.track == Track::NewIdea).then(|| self.new_idea_lapse.unwrap_or_else(|| self.first_funded_period().saturating_add(new_idea_periods)))
    }

    /// Whether the division of period `index` lists the seat.
    pub fn funded_in(&self, index: u32, new_idea_periods: u32) -> bool {
        self.effective_from_period <= index
            && self.lapses_from(new_idea_periods).is_none_or(|lapse| index < lapse)
            && self.lapsed_from_period.is_none_or(|lapse| index < lapse)
    }

    /// The late floor the seat took in period `index`, if any.
    pub fn late_floor_in(&self, index: u32) -> Option<u64> {
        self.late_floor.and_then(|(period, secs)| (period == index).then_some(secs))
    }
}

/// The seats the division of period `index` funds a floor for on each side, and the new ideas it funds.
pub fn seat_counts(policy: &LanePolicy, seats: &[SeatTerms], index: u32) -> SeatCounts {
    let mut counts = SeatCounts::default();
    for seat in seats.iter().filter(|seat| seat.funded_in(index, policy.new_idea_periods)) {
        match (seat.track, policy.side_of(seat.track)) {
            (Track::NewIdea, _) => counts.new_ideas += 1,
            (_, Side::Pinned) => counts.pinned += 1,
            (_, Side::Unpinned) => counts.unpinned += 1,
        }
    }
    counts
}

/// What one family's settled claims and closed rungs in the window say (#10457: the cost is the charges of settled
/// claims whose end is in the window, whatever the rung's state).
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SettledTally {
    /// Rungs confirmed a win.
    pub wins: u64,
    /// Rungs closed a loss.
    pub losses: u64,
    /// Seconds charged to the family's claims, rungs closed invalid left out.
    pub cost_secs: u64,
    /// Seconds charged to its rungs closed invalid.
    pub invalid_secs: u64,
}

/// What every rule of a period read for one family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyInputs {
    pub family: Id,
    pub tally: SettledTally,
}

/// One seat a period funds, as the division listed it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct SeatAtMint {
    pub seat: Id,
    pub family: Id,
    pub track: Track,
}

/// One family's floor in a period.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FamilyFloor {
    pub family: Id,
    pub track: Track,
    pub secs: u64,
}

/// Why a proposal of ceilings was not taken (#10524); the table fell back to the payoff rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProposalRefused {
    /// No proposal stands for the period.
    None,
    /// It names a family twice, or one the rule does not divide over.
    Family,
    /// Its ceilings sum past the rule's pool.
    OverPool,
}

/// The market ceilings one rule gave. `sum(ceilings) + unallocated` is `pool_secs`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ShareTable {
    pub rule: RuleRef,
    /// This rule's part of the market pool.
    pub pool_secs: u64,
    /// One ceiling for each family the rule divided over, in family order.
    pub ceilings: Vec<(Id, u64)>,
    /// What the rule gave nobody; it stays unspent.
    pub unallocated: u64,
    /// The proposed rule only: why the proposal was not taken.
    // Always written: the table is part of a read's positional answer.
    #[serde(default)]
    pub proposal_refused: Option<ProposalRefused>,
}

/// The division of one period. `allowance = sum(floors) + reserve.0 + reserve.1 + new_idea_pool + pinned_pool +
/// sum over tables (sum(ceilings) + unallocated) + split_remainder`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PeriodDivision {
    pub lane: Id,
    pub index: u32,
    /// The policy in force this period.
    pub policy: LanePolicy,
    /// The seats it funds, in family order.
    pub seats: Vec<SeatAtMint>,
    pub pinned_secs: u64,
    pub unpinned_secs: u64,
    /// The floors of the demand and interest seats it lists.
    pub floors: Vec<FamilyFloor>,
    /// One floor for each new-idea slot, from the unpinned side.
    pub new_idea_pool: u64,
    /// (pinned side, unpinned side): floors held back for late seats.
    pub reserve: (u64, u64),
    pub pinned_pool: u64,
    pub market_pool: u64,
    /// Each funded family's inputs, in family order.
    pub inputs: Vec<FamilyInputs>,
    /// One for each rule in force, in the policy's order.
    pub tables: Vec<ShareTable>,
    /// The odd seconds when the market pool is shared by two rules.
    pub split_remainder: u64,
}

impl PeriodDivision {
    /// One floor this period.
    pub fn floor_secs(&self) -> u64 {
        u64::try_from(self.policy.floor_secs()).unwrap_or(u64::MAX)
    }

    /// The reserve of `side`.
    pub fn reserve_of(&self, side: Side) -> u64 {
        match side {
            Side::Pinned => self.reserve.0,
            Side::Unpinned => self.reserve.1,
        }
    }

    /// The seat of `family` the division listed, if any.
    pub fn seat_at_mint(&self, family: &Id) -> Option<&SeatAtMint> {
        self.seats.binary_search_by(|seat| seat.family.cmp(family)).ok().map(|at| &self.seats[at])
    }

    /// The floor `family` got: its floor, or a new idea's slot; zero for a family not listed.
    pub fn floor_of(&self, family: &Id) -> u64 {
        if let Ok(at) = self.floors.binary_search_by(|floor| floor.family.cmp(family)) {
            return self.floors[at].secs;
        }
        match self.seat_at_mint(family) {
            Some(seat) if seat.track == Track::NewIdea => self.floor_secs(),
            _ => 0,
        }
    }

    /// The market ceiling of `family` under `rule`; zero when the rule is not in force or did not divide over it.
    pub fn ceiling_of(&self, family: &Id, rule: RuleRef) -> u64 {
        self.tables
            .iter()
            .find(|table| table.rule == rule)
            .and_then(|table| table.ceilings.binary_search_by(|(id, _)| id.cmp(family)).ok().map(|at| table.ceilings[at].1))
            .unwrap_or(0)
    }

    /// The new-idea slots the division gave: one for each new-idea seat it listed.
    pub fn new_idea_seats_at_mint(&self) -> usize {
        self.seats.iter().filter(|seat| seat.track == Track::NewIdea).count()
    }

    /// Whether the pools sum to the allowance.
    pub fn balances(&self) -> bool {
        let floors: u128 = self.floors.iter().map(|floor| u128::from(floor.secs)).sum();
        let tables: u128 = self
            .tables
            .iter()
            .map(|table| table.ceilings.iter().map(|(_, secs)| u128::from(*secs)).sum::<u128>() + u128::from(table.unallocated))
            .sum();
        let pools = floors
            + u128::from(self.reserve.0)
            + u128::from(self.reserve.1)
            + u128::from(self.new_idea_pool)
            + u128::from(self.pinned_pool)
            + tables
            + u128::from(self.split_remainder);
        pools == u128::from(self.policy.allowance_secs)
    }
}

/// Why no period was divided.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DivisionRefused {
    /// The seats' floors do not fit this side (`mint_blocked`): the lane admits nothing until the policy changes;
    /// the shortfall is never taken from the other side.
    Blocked(Side),
    /// A rule in force is not built.
    RuleNotBuilt(RuleRef),
    /// The pools do not sum to the allowance; inside the policy's bounds this cannot happen.
    Unbalanced,
    /// More seats than [`SEATS_CEILING`] were handed in.
    SeatsCeiling,
}

/// Divides period `index` of `lane` under `policy`: `seats` are every seat of the lane, `tallies` what each
/// family's rows in the window say (a family it does not name has none), `proposal` the standing proposal of
/// ceilings for this period, if any (read only by the proposed rule).
///
/// # Errors
/// [`DivisionRefused`].
pub fn divide_period(
    lane: Id,
    index: u32,
    policy: &LanePolicy,
    seats: &[SeatTerms],
    tallies: &BTreeMap<Id, SettledTally>,
    proposal: Option<&[(Id, u64)]>,
) -> Result<PeriodDivision, DivisionRefused> {
    if seats.len() > SEATS_CEILING {
        return Err(DivisionRefused::SeatsCeiling);
    }
    let mut funded: Vec<&SeatTerms> = seats.iter().filter(|seat| seat.funded_in(index, policy.new_idea_periods)).collect();
    funded.sort_by_key(|seat| seat.family);
    let pools = policy.pools(seat_counts(policy, seats, index)).map_err(DivisionRefused::Blocked)?;
    let seats_at_mint: Vec<SeatAtMint> =
        funded.iter().map(|seat| SeatAtMint { seat: seat.seat, family: seat.family, track: seat.track }).collect();
    let floors: Vec<FamilyFloor> = funded
        .iter()
        .filter(|seat| seat.track != Track::NewIdea)
        .map(|seat| FamilyFloor { family: seat.family, track: seat.track, secs: pools.floor_secs })
        .collect();
    let inputs: Vec<FamilyInputs> = funded
        .iter()
        .map(|seat| FamilyInputs { family: seat.family, tally: tallies.get(&seat.family).copied().unwrap_or_default() })
        .collect();
    // Under floor-plus-market every demand and interest seat shares the market pool; under exclusive only the
    // unpinned side's. A new idea never does.
    let market_inputs: Vec<&FamilyInputs> = funded
        .iter()
        .zip(&inputs)
        .filter(|(seat, _)| {
            seat.track != Track::NewIdea
                && (policy.pinned_mode == PinnedMode::FloorPlusMarket || policy.side_of(seat.track) == Side::Unpinned)
        })
        .map(|(_, input)| input)
        .collect();
    let rules = policy.rules.len().max(1) as u64;
    let share = pools.market_pool / rules;
    let split_remainder = pools.market_pool % rules;
    let mut tables = Vec::with_capacity(policy.rules.len());
    for rule in &policy.rules {
        if !BUILT_RULES.contains(rule) {
            return Err(DivisionRefused::RuleNotBuilt(*rule));
        }
        let payoff = || payoff_share(share, &market_inputs, policy.first_rung_secs(), policy.invalid_cost);
        let (ceilings, unallocated, proposal_refused) = match rule.rule {
            ShareRule::Payoff => with_none(payoff()),
            ShareRule::Even => with_none(even_split(share, &market_inputs)),
            ShareRule::Posterior => with_none(posterior_sampling(share, &market_inputs, policy, &lane, index, *rule)),
            // CHOICE[lane-10524]: a proposal that does not check falls back to the payoff rule, and says why.
            ShareRule::Proposed => match proposed_ceilings(share, &market_inputs, proposal) {
                Ok((ceilings, unallocated)) => (ceilings, unallocated, None),
                Err(why) => {
                    let (ceilings, unallocated) = payoff();
                    (ceilings, unallocated, Some(why))
                }
            },
        };
        tables.push(ShareTable { rule: *rule, pool_secs: share, ceilings, unallocated, proposal_refused });
    }
    let division = PeriodDivision {
        lane,
        index,
        policy: policy.clone(),
        seats: seats_at_mint,
        pinned_secs: pools.pinned_secs,
        unpinned_secs: pools.unpinned_secs,
        floors,
        new_idea_pool: pools.new_idea_pool,
        reserve: (pools.reserve_side, pools.reserve_side),
        pinned_pool: pools.pinned_pool,
        market_pool: pools.market_pool,
        inputs,
        tables,
        split_remainder,
    };
    if !division.balances() {
        return Err(DivisionRefused::Unbalanced);
    }
    Ok(division)
}

fn with_none((ceilings, unallocated): (Vec<(Id, u64)>, u64)) -> (Vec<(Id, u64)>, u64, Option<ProposalRefused>) {
    (ceilings, unallocated, None)
}

/// One family's cost under `invalid_cost`.
fn family_cost(tally: &SettledTally, invalid_cost: InvalidCost) -> u128 {
    let invalid = match invalid_cost {
        InvalidCost::CountsAsCost => tally.invalid_secs,
        InvalidCost::CountsNowhere => 0,
    };
    u128::from(tally.cost_secs) + u128::from(invalid)
}

/// The fewest low bits every weight drops so that `pool` times the highest one, and the sum of all of them, fit a
/// `u128`. All weights drop the same bits, so their ratios hold. Inside the policy's bounds it is zero.
fn weight_shift(pool: u64, weights: &[u128]) -> u32 {
    let top = weights.iter().copied().max().unwrap_or(0);
    (0..u128::BITS)
        .find(|shift| {
            u128::from(pool).checked_mul(top >> shift).is_some()
                && weights.iter().try_fold(0u128, |sum, weight| sum.checked_add(weight >> shift)).is_some()
        })
        .unwrap_or(u128::BITS - 1)
}

/// `payoff@1`: confirmed promotions per second, smoothed toward the base rate of the table's own families. Returns
/// the ceilings in family order and what nobody got.
///
/// `prior = max(first_rung_secs, C / max(W, 1), 1)` over the families; each family's weight is
/// `(wins + 1) * 2^60 / (cost + prior)`. The pool is divided by weight, rounding down; the seconds left go one each
/// to the largest remainders, ties to the lowest family id. A family with no history scores the base rate. With no
/// family the whole pool is unallocated.
pub fn payoff_share(
    pool: u64,
    families: &[&FamilyInputs],
    first_rung_secs: u64,
    invalid_cost: InvalidCost,
) -> (Vec<(Id, u64)>, u64) {
    if families.is_empty() {
        return (Vec::new(), pool);
    }
    let total_cost: u128 = families.iter().map(|input| family_cost(&input.tally, invalid_cost)).sum();
    let total_wins: u128 = families.iter().map(|input| u128::from(input.tally.wins)).sum();
    let prior = u128::from(first_rung_secs).max(total_cost / total_wins.max(1)).max(1);
    let weights: Vec<u128> = families
        .iter()
        .map(|input| {
            let wins = u128::from(input.tally.wins) + 1;
            let scaled = wins
                .checked_shl(PAYOFF_WEIGHT_SHIFT)
                .filter(|scaled| scaled >> PAYOFF_WEIGHT_SHIFT == wins)
                .unwrap_or(u128::MAX);
            scaled / (family_cost(&input.tally, invalid_cost) + prior)
        })
        .collect();
    let shift = weight_shift(pool, &weights);
    let weights: Vec<u128> = weights.iter().map(|weight| weight >> shift).collect();
    let sum: u128 = weights.iter().sum();
    if sum == 0 {
        return (families.iter().map(|input| (input.family, 0)).collect(), pool);
    }
    let mut shares: Vec<(Id, u64, u128)> = families
        .iter()
        .zip(&weights)
        .map(|(input, weight)| {
            let scaled = u128::from(pool) * weight;
            (input.family, u64::try_from(scaled / sum).unwrap_or(pool), scaled % sum)
        })
        .collect();
    let given: u64 = shares.iter().map(|(_, secs, _)| *secs).sum();
    let mut leftover = pool.saturating_sub(given);
    shares.sort_by(|left, right| right.2.cmp(&left.2).then(left.0.cmp(&right.0)));
    for share in &mut shares {
        if leftover == 0 {
            break;
        }
        share.1 += 1;
        leftover -= 1;
    }
    let mut ceilings: Vec<(Id, u64)> = shares.into_iter().map(|(family, secs, _)| (family, secs)).collect();
    ceilings.sort_by_key(|(family, _)| *family);
    (ceilings, leftover)
}

/// `even@1`: each family gets `pool / n`; the remainder, fewer seconds than families, is unallocated. It reads no
/// input. With no family the whole pool is unallocated.
pub fn even_split(pool: u64, families: &[&FamilyInputs]) -> (Vec<(Id, u64)>, u64) {
    if families.is_empty() {
        return (Vec::new(), pool);
    }
    let count = families.len() as u64;
    let per = pool / count;
    let mut ceilings: Vec<(Id, u64)> = families.iter().map(|input| (input.family, per)).collect();
    ceilings.sort_by_key(|(family, _)| *family);
    (ceilings, pool - count * per)
}

/// `posterior@1`: it gives uncertain families more tries. The pool is cut into
/// `min(pool / first_rung_secs, lane.posterior.slots)` slots of `pool / slots` seconds; each slot goes to one family.
/// For each slot and family it draws `w + l + 1` values of 64 bits from the fingerprint of (lane, period, rule,
/// slot, family, block) and takes the `(w + 1)`-th smallest as the family's score, a discrete stand-in for a
/// Beta(w + 1, l + 1) sample. The slot goes to the largest score, ties to the lowest family id. Wins and losses past
/// `lane.posterior.evidence` are scaled down together. It reads wins and losses only, never cost. With no family,
/// or no slot, the whole pool is unallocated.
pub fn posterior_sampling(
    pool: u64,
    families: &[&FamilyInputs],
    policy: &LanePolicy,
    lane: &Id,
    period: u32,
    rule: RuleRef,
) -> (Vec<(Id, u64)>, u64) {
    if families.is_empty() {
        return (Vec::new(), pool);
    }
    let cap = u128::from(policy.posterior_evidence);
    let mut ordered: Vec<(Id, u64, u64)> = families
        .iter()
        .map(|input| {
            let (wins, losses) = (u128::from(input.tally.wins), u128::from(input.tally.losses));
            let total = wins + losses;
            let (wins, losses) = if total > cap { (wins * cap / total, losses * cap / total) } else { (wins, losses) };
            // Both are at most the cap, which is a u32.
            (input.family, wins as u64, losses as u64)
        })
        .collect();
    ordered.sort_by_key(|(family, _, _)| *family);
    let first = policy.first_rung_secs();
    let slots = pool.checked_div(first).map_or(0, |slots| slots.min(u64::from(policy.posterior_slots)));
    if slots == 0 {
        return (ordered.iter().map(|(family, _, _)| (*family, 0)).collect(), pool);
    }
    let slot_secs = pool / slots;
    let mut won = vec![0u64; ordered.len()];
    let mut draws: Vec<u64> = Vec::with_capacity(cap as usize + 1);
    for slot in 0..slots {
        let mut best = 0usize;
        let mut best_theta = 0u64;
        for (at, (family, wins, losses)) in ordered.iter().enumerate() {
            let count = (*wins + *losses + 1) as usize;
            draws.clear();
            for block in 0u64.. {
                if draws.len() >= count {
                    break;
                }
                let id = Fingerprinter::new(PURPOSE_POSTERIOR_DRAW)
                    .part(lane.as_bytes())
                    .u64(u64::from(period))
                    .part(rule.rule.name().as_bytes())
                    .u64(u64::from(rule.version))
                    .u64(slot)
                    .part(family.as_bytes())
                    .u64(block)
                    .finish();
                for word in id.as_bytes().chunks_exact(8) {
                    if draws.len() < count {
                        let mut bytes = [0u8; 8];
                        bytes.copy_from_slice(word);
                        draws.push(u64::from_le_bytes(bytes));
                    }
                }
            }
            let theta = *draws.select_nth_unstable(*wins as usize).1;
            if at == 0 || theta > best_theta {
                best = at;
                best_theta = theta;
            }
        }
        won[best] += 1;
    }
    let ceilings = ordered.iter().zip(&won).map(|((family, _, _), count)| (*family, count * slot_secs)).collect();
    (ceilings, pool - slots * slot_secs)
}

/// `proposed@1` (#10524): the standing proposal's ceilings, when they check: each family named once and one the
/// rule divides over, their sum at most the pool. A family it does not name gets zero; the rest is unallocated.
///
/// # Errors
/// [`ProposalRefused`]; the caller falls back.
pub fn proposed_ceilings(
    pool: u64,
    families: &[&FamilyInputs],
    proposal: Option<&[(Id, u64)]>,
) -> Result<(Vec<(Id, u64)>, u64), ProposalRefused> {
    let proposal = proposal.ok_or(ProposalRefused::None)?;
    let mut named: BTreeMap<Id, u64> = BTreeMap::new();
    for (family, secs) in proposal {
        if named.insert(*family, *secs).is_some() {
            return Err(ProposalRefused::Family);
        }
    }
    let dividing: BTreeMap<Id, ()> = families.iter().map(|input| (input.family, ())).collect();
    if named.keys().any(|family| !dividing.contains_key(family)) {
        return Err(ProposalRefused::Family);
    }
    let sum = named.values().try_fold(0u64, |sum, secs| sum.checked_add(*secs)).filter(|sum| *sum <= pool);
    let sum = sum.ok_or(ProposalRefused::OverPool)?;
    let ceilings = dividing.keys().map(|family| (*family, named.get(family).copied().unwrap_or(0))).collect();
    Ok((ceilings, pool - sum))
}

/// One settled claim as the window reads it: its family, the seconds its hold was charged, when its order ended, and
/// whether its rung closed invalid.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SettledClaim {
    pub family: Id,
    pub charged_secs: u64,
    pub ended_at: Moment,
    pub rung_closed_invalid: bool,
}

/// One scored rung as the window reads it: its family, whether it was a win, and when its outcome was written.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ScoredRung {
    pub family: Id,
    pub won: bool,
    pub at: Moment,
}

/// Each family's tally over the window `[from, to)` (#10457): the cost is the charges of settled claims whose end is
/// in the window, whatever the rung's state (a rung closed invalid counts its charges as invalid seconds); wins and
/// losses are the outcomes written in the window.
pub fn window_tallies(window: (Moment, Moment), claims: &[SettledClaim], rungs: &[ScoredRung]) -> BTreeMap<Id, SettledTally> {
    let inside = |at: Moment| window.0 <= at && at < window.1;
    let mut tallies: BTreeMap<Id, SettledTally> = BTreeMap::new();
    for claim in claims.iter().filter(|claim| inside(claim.ended_at)) {
        let tally = tallies.entry(claim.family).or_default();
        let secs = if claim.rung_closed_invalid { &mut tally.invalid_secs } else { &mut tally.cost_secs };
        *secs = secs.saturating_add(claim.charged_secs);
    }
    for rung in rungs.iter().filter(|rung| inside(rung.at)) {
        let tally = tallies.entry(rung.family).or_default();
        let count = if rung.won { &mut tally.wins } else { &mut tally.losses };
        *count = count.saturating_add(1);
    }
    tallies
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::policy::tests::policy;

    pub(crate) fn id(n: u8) -> Id {
        Id::of(Purpose::new("lane.test"), &[&[n]])
    }

    pub(crate) fn seat(n: u8, track: Track) -> SeatTerms {
        SeatTerms {
            seat: id(100 + n),
            family: id(n),
            track,
            graduated_from: None,
            lapsed_from_period: None,
            effective_from_period: 0,
            late_floor: None,
            new_idea_lapse: None,
        }
    }

    fn inputs(n: u8, wins: u64, losses: u64, cost_secs: u64) -> FamilyInputs {
        FamilyInputs { family: id(n), tally: SettledTally { wins, losses, cost_secs, invalid_secs: 0 } }
    }

    #[test]
    fn a_division_balances_and_lists_seats_in_family_order() {
        let seats = [seat(1, Track::Demand), seat(2, Track::Interest), seat(3, Track::NewIdea)];
        let division = divide_period(id(9), 0, &policy(), &seats, &BTreeMap::new(), None).unwrap();
        assert!(division.balances());
        assert!(division.seats.windows(2).all(|pair| pair[0].family < pair[1].family));
        assert_eq!(division.floors.len(), 2);
        assert_eq!(division.floor_of(&id(3)), division.floor_secs(), "a new idea's slot is one floor");
        assert_eq!(division.new_idea_seats_at_mint(), 1);
        // Floor plus market: the interest family shares the market too; the new idea never does.
        assert_eq!(division.tables[0].ceilings.len(), 2);
        assert_eq!(division.ceiling_of(&id(3), division.tables[0].rule), 0);
    }

    #[test]
    fn two_rules_halve_the_market_pool_and_keep_the_odd_second() {
        let mut two = policy();
        two.rules = vec![RuleRef::current(ShareRule::Payoff), RuleRef::current(ShareRule::Even)];
        two.allowance_secs = 100_001;
        let division = divide_period(id(9), 0, &two, &[seat(1, Track::Demand)], &BTreeMap::new(), None).unwrap();
        assert_eq!(division.tables[0].pool_secs * 2 + division.split_remainder, division.market_pool);
        assert!(division.balances());
    }

    #[test]
    fn a_blocked_side_refuses_the_division() {
        let mut short = policy();
        short.floor_arms = 64;
        let refused = divide_period(id(9), 0, &short, &[seat(2, Track::Interest)], &BTreeMap::new(), None);
        assert_eq!(refused, Err(DivisionRefused::Blocked(Side::Pinned)));
    }

    #[test]
    fn a_seat_is_funded_from_its_period_and_a_new_idea_lapses() {
        let mut late = seat(1, Track::NewIdea);
        late.effective_from_period = 3;
        late.late_floor = Some((2, 500));
        assert!(!late.funded_in(2, 2) && late.funded_in(3, 2) && !late.funded_in(4, 2));
        assert_eq!(late.lapses_from(2), Some(4));
        assert_eq!(late.late_floor_in(2), Some(500));
        late.graduated_from = Some(Track::NewIdea);
        late.track = Track::Demand;
        assert_eq!((late.asked_track(), late.lapses_from(2)), (Track::NewIdea, None));
        late.lapsed_from_period = Some(5);
        assert!(late.funded_in(4, 2) && !late.funded_in(5, 2));
    }

    #[test]
    fn payoff_pays_wins_per_second_and_gives_the_leftover_to_the_largest_remainders() {
        let (a, b) = (inputs(1, 3, 0, 1_000), inputs(2, 0, 3, 1_000));
        let (ceilings, unallocated) = payoff_share(10_001, &[&b, &a], 1_000, InvalidCost::CountsAsCost);
        assert_eq!(unallocated, 0);
        assert_eq!(ceilings.iter().map(|(_, secs)| secs).sum::<u64>(), 10_001);
        assert!(ceilings[0].1 > ceilings[1].1, "the family with wins gets more");
        let (none, all) = payoff_share(7, &[], 1_000, InvalidCost::CountsAsCost);
        assert_eq!((none.len(), all), (0, 7));
        let fresh = [inputs(1, 0, 0, 0), inputs(2, 0, 0, 0)];
        let (even, _) = payoff_share(10, &[&fresh[0], &fresh[1]], 1_000, InvalidCost::CountsAsCost);
        assert_eq!(even, vec![(id(1), 5), (id(2), 5)], "no history scores the base rate");
    }

    #[test]
    fn invalid_time_is_cost_only_when_the_policy_says_so() {
        let mut costly = inputs(1, 0, 0, 0);
        costly.tally.invalid_secs = 1_000_000;
        let plain = inputs(2, 0, 0, 0);
        let (counted, _) = payoff_share(1_000, &[&costly, &plain], 1, InvalidCost::CountsAsCost);
        let (ignored, _) = payoff_share(1_000, &[&costly, &plain], 1, InvalidCost::CountsNowhere);
        assert!(counted[0].1 < counted[1].1);
        assert_eq!(ignored[0].1, ignored[1].1);
    }

    #[test]
    fn even_split_leaves_the_remainder_unallocated() {
        let (a, b, c) = (inputs(1, 0, 0, 0), inputs(2, 0, 0, 0), inputs(3, 0, 0, 0));
        let (ceilings, unallocated) = even_split(10, &[&c, &a, &b]);
        let mut expected = vec![(id(1), 3), (id(2), 3), (id(3), 3)];
        expected.sort();
        assert_eq!(ceilings, expected, "in family order");
        assert_eq!(unallocated, 1);
    }

    #[test]
    fn posterior_is_replayable_bounded_by_its_slots_and_scales_evidence() {
        let mut lane_policy = policy();
        lane_policy.posterior_slots = 4;
        lane_policy.posterior_evidence = 10;
        let (a, b) = (inputs(1, 1_000, 0, 0), inputs(2, 0, 1_000, 0));
        let run = || posterior_sampling(10_000, &[&a, &b], &lane_policy, &id(9), 0, RuleRef::current(ShareRule::Posterior));
        let (ceilings, unallocated) = run();
        assert_eq!(run(), (ceilings.clone(), unallocated), "the same inputs give the same ceilings");
        assert_eq!(ceilings.iter().map(|(_, secs)| secs).sum::<u64>() + unallocated, 10_000);
        assert_eq!(ceilings.iter().map(|(_, secs)| secs / 2_500).sum::<u64>(), 4, "four slots of 2,500");
        let (none, all) = posterior_sampling(999, &[&a], &lane_policy, &id(9), 0, RuleRef::current(ShareRule::Posterior));
        assert_eq!((none, all), (vec![(id(1), 0)], 999), "no slot when the pool is below one rung-1 cap");
    }

    #[test]
    fn a_proposal_is_taken_when_it_checks_and_else_falls_back() {
        let (a, b) = (inputs(1, 0, 0, 0), inputs(2, 0, 0, 0));
        let families = [&a, &b];
        assert_eq!(proposed_ceilings(100, &families, Some(&[(id(2), 60)])), Ok((vec![(id(1), 0), (id(2), 60)], 40)));
        assert_eq!(proposed_ceilings(100, &families, Some(&[(id(2), 101)])), Err(ProposalRefused::OverPool));
        assert_eq!(proposed_ceilings(100, &families, Some(&[(id(3), 1)])), Err(ProposalRefused::Family));
        assert_eq!(proposed_ceilings(100, &families, Some(&[(id(1), 1), (id(1), 1)])), Err(ProposalRefused::Family));
        let mut proposed = policy();
        proposed.rules = vec![RuleRef::current(ShareRule::Proposed)];
        let division = divide_period(id(9), 0, &proposed, &[seat(1, Track::Demand)], &BTreeMap::new(), None).unwrap();
        assert_eq!(division.tables[0].proposal_refused, Some(ProposalRefused::None));
        assert!(division.balances());
    }

    #[test]
    fn the_window_counts_settled_charges_and_outcomes_inside_it_only() {
        let claim = |at, invalid| SettledClaim { family: id(1), charged_secs: 100, ended_at: Moment(at), rung_closed_invalid: invalid };
        let claims = [claim(10, false), claim(20, true), claim(30, false)];
        let rungs = [ScoredRung { family: id(1), won: true, at: Moment(15) }, ScoredRung { family: id(1), won: false, at: Moment(5) }];
        let tallies = window_tallies((Moment(10), Moment(30)), &claims, &rungs);
        assert_eq!(tallies[&id(1)], SettledTally { wins: 1, losses: 0, cost_secs: 100, invalid_secs: 100 });
    }

    /// The old mint's claim "inside the bounds of a valid line this cannot happen": every policy that passes its check
    /// divides, and its pools sum to its allowance, at the edges of each bound.
    #[test]
    fn every_policy_inside_the_bounds_divides_and_balances() {
        let rules = [
            vec![RuleRef::current(ShareRule::Payoff)],
            vec![RuleRef::current(ShareRule::Posterior), RuleRef::current(ShareRule::Even)],
            vec![RuleRef::current(ShareRule::Proposed), RuleRef::current(ShareRule::Payoff)],
        ];
        let seats = [seat(1, Track::Demand), seat(2, Track::Interest), seat(3, Track::NewIdea)];
        let mut tallies = BTreeMap::new();
        tallies.insert(id(1), SettledTally { wins: u64::MAX, losses: u64::MAX, cost_secs: u64::MAX, invalid_secs: u64::MAX });
        let mut divided = 0;
        for allowance_secs in [1, 999, 100_000, 1 << 40] {
            for pinned_per_mille in [0, 1, 500, 999] {
                for floor_arms in [0, 1, 64] {
                    for rule_set in &rules {
                        let mut edge = policy();
                        edge.allowance_secs = allowance_secs;
                        edge.rung_caps_secs = vec![1, allowance_secs];
                        edge.pinned_per_mille = pinned_per_mille;
                        edge.floor_arms = floor_arms;
                        edge.posterior_evidence = 3;
                        edge.rules = rule_set.clone();
                        let counts = seat_counts(&edge, &seats, 0);
                        if edge.check(Moment(0), counts).is_err() {
                            continue;
                        }
                        let division = divide_period(id(9), 0, &edge, &seats, &tallies, Some(&[(id(2), 1)])).unwrap();
                        assert!(division.balances());
                        divided += 1;
                    }
                }
            }
        }
        assert!(divided > 50, "the grid reached the division {divided} times");
    }
}
