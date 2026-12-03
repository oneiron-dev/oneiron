// PORTED FROM crates/oneiron/src/gpu_line/fold.rs @ fc850abbb26 (with gpu_line/defaults.rs and the line checks and `pools` of gpu_line/mint.rs)
//! A lane's policy as plain values: the Settings of the lane's project as they stood at a period's mint, copied
//! whole into that period so that a replay needs no history. The tracks, the two sides, the sharing rules, the draw
//! order of each track, the period clock, the bounds every key's value keeps, and the pools a policy gives a period.
//! Pure integer arithmetic: the same values give the same answer.

use core_pack_api::rows::scope::Moment;
use serde::{Deserialize, Serialize};

/// The kind of a family's seat.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Track {
    /// Work a client or the lane's goal asks for now.
    Demand,
    /// Work the owner funds for its own sake.
    Interest,
    /// A new idea: one slot of the period's new-idea pool, at rung 1 only, until it graduates or lapses.
    NewIdea,
}

/// The two sides of a period's allowance: the pinned share and the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Side {
    /// Only the pinned track's seats are paid from it.
    Pinned,
    /// The other track's seats, the new-idea pool and the market pool.
    Unpinned,
}

/// What the pinned share lets the pinned track draw. No key of the lane names it; the default is the old default.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum PinnedMode {
    /// The pinned track's families also get market ceilings and draw on them once the pinned pool is spent.
    #[default]
    FloorPlusMarket,
    /// The market pool is divided over the other track's families only.
    Exclusive,
}

/// Whether the seconds of a rung closed invalid count in a rule's cost. No key names it; the default is the old one.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum InvalidCost {
    /// Invalid time is cost in `payoff`'s divisor only; a family's losses never move for it.
    #[default]
    CountsAsCost,
    /// Invalid time counts in no input.
    CountsNowhere,
}

/// A rule that shares the market pool (the key `lane.rule` names one or two).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum ShareRule {
    /// Confirmed promotions per second, smoothed toward the lane's base rate (the starter).
    Payoff,
    /// One discrete Beta sample per family per slot.
    Posterior,
    /// The pool divided evenly over the families.
    Even,
    /// The ceilings the planner or an Owner proposed for the period, when they check (#10524).
    Proposed,
}

impl ShareRule {
    /// The rule's name in the key `lane.rule`.
    pub fn name(self) -> &'static str {
        match self {
            Self::Payoff => "payoff",
            Self::Posterior => "posterior",
            Self::Even => "even",
            Self::Proposed => "proposed",
        }
    }

    /// The rule a name of the key `lane.rule` stands for.
    pub fn of_name(name: &str) -> Option<ShareRule> {
        [Self::Payoff, Self::Posterior, Self::Even, Self::Proposed].into_iter().find(|rule| rule.name() == name)
    }
}

/// One version of one rule, such as `payoff@1`: a period names the arithmetic it was divided by.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct RuleRef {
    pub rule: ShareRule,
    pub version: u16,
}

/// The rules this build divides by. A period that names another is refused, never divided by a guess.
pub const BUILT_RULES: [RuleRef; 4] = [
    RuleRef { rule: ShareRule::Payoff, version: 1 },
    RuleRef { rule: ShareRule::Even, version: 1 },
    RuleRef { rule: ShareRule::Posterior, version: 1 },
    RuleRef { rule: ShareRule::Proposed, version: 1 },
];

impl RuleRef {
    /// The built version of `rule`.
    pub fn current(rule: ShareRule) -> RuleRef {
        RuleRef { rule, version: 1 }
    }
}

/// One pool in a track's draw order, relative to the arm and its family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DrawStep {
    /// The arm's first-allowance hold; only at the head of a rung-1 order.
    FirstAllowance,
    /// The family's floor this period: from the mint, from its side's reserve, or a new idea's slot.
    Floor,
    /// The pinned pool.
    Pinned,
    /// The family's market ceiling under the arm's rule.
    Market,
}

/// The pools a track draws, in order: one order for rung 1 and one for every later rung. What the three tracks
/// mean, not a lane's number: the track the lane PINS (`lane.pinned.track`, interest or demand) takes the hold, the
/// floor, the pinned pool, the market, and the pinned pool then the market at later rungs; the other of the two
/// takes the hold, the floor, the market; a new idea the hold and its slot, at rung 1 only (old `gpu_line/fold.rs`:
/// the pinned step pays only the policy's pinned track).
pub fn draw_steps(track: Track, pinned_track: Track, first_rung: bool) -> &'static [DrawStep] {
    use DrawStep::{FirstAllowance, Floor, Market, Pinned};
    match (track, track == pinned_track, first_rung) {
        (Track::NewIdea, _, true) => &[FirstAllowance, Floor],
        (Track::NewIdea, _, false) => &[],
        (_, true, true) => &[FirstAllowance, Floor, Pinned, Market],
        (_, true, false) => &[Pinned, Market],
        (_, false, true) => &[FirstAllowance, Floor, Market],
        (_, false, false) => &[Market],
    }
}

/// The bounds each key's value keeps. Inside them no step of the division overflows a `u128` and no positive
/// weight truncates to zero.
pub mod bounds {
    use std::ops::RangeInclusive;
    /// `lane.period`, seconds.
    pub const PERIOD_SECS: RangeInclusive<u64> = 3_600..=31_536_000;
    /// `lane.allowance`, seconds.
    pub const ALLOWANCE_SECS: RangeInclusive<u64> = 1..=(1 << 40);
    /// `lane.pinned`: per mille, below the whole.
    pub const PINNED_PER_MILLE_BELOW: u32 = 1_000;
    /// `lane.rungs`: how many rungs.
    pub const RUNG_COUNT: RangeInclusive<usize> = 1..=8;
    /// `lane.floor.arms`.
    pub const MAX_FLOOR_ARMS: u32 = 64;
    /// `lane.new_idea.slots`.
    pub const MAX_NEW_IDEA_SLOTS: u32 = 64;
    /// `lane.new_idea.periods`.
    pub const NEW_IDEA_PERIODS: RangeInclusive<u32> = 1..=26;
    /// `lane.rule`: the starter and one rival for the comparison.
    pub const RULE_COUNT: RangeInclusive<usize> = 1..=2;
    /// `lane.window_periods`.
    pub const WINDOW_PERIODS: RangeInclusive<u32> = 1..=26;
    /// `lane.posterior.slots`.
    pub const POSTERIOR_SLOTS: RangeInclusive<u32> = 1..=4_096;
    /// `lane.posterior.evidence`.
    pub const POSTERIOR_EVIDENCE: RangeInclusive<u32> = 1..=1_023;
}

/// The values of a lane's keys a period runs under, copied whole at its mint; each field names its key.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LanePolicy {
    /// `lane.period`.
    pub period_secs: u64,
    /// `lane.allowance`: seconds a period.
    pub allowance_secs: u64,
    /// `lane.rungs`: the cap of each rung in seconds; `[0]` is rung 1.
    pub rung_caps_secs: Vec<u64>,
    /// `lane.pinned`: per mille of the allowance kept for the pinned track.
    pub pinned_per_mille: u32,
    /// `lane.pinned.track`.
    pub pinned_track: Track,
    /// `lane.seat_cap`: demand seats a lead may fill.
    pub seat_cap: u32,
    /// `lane.pinned_seat_cap`: seats on the pinned track a lead may fill.
    pub pinned_seat_cap: u32,
    /// `lane.floor.arms`: rung-1 allowances one floor holds.
    pub floor_arms: u32,
    /// `lane.reserve`: floors held back on each side for seats asked after the mint.
    pub reserve_floors: u32,
    /// `lane.new_idea.slots`: new-idea seats a period funds, one floor each.
    pub new_idea_slots: u32,
    /// `lane.new_idea.periods`: periods a new idea is funded, counting the one it was seated in.
    pub new_idea_periods: u32,
    /// `lane.rule`: the rules in force, in order; a second halves the market pool.
    pub rules: Vec<RuleRef>,
    /// `lane.window_periods`: outcomes older than this many periods leave the division's inputs.
    pub window_periods: u32,
    /// `lane.posterior.slots`: the posterior rule's most slots in a pool.
    pub posterior_slots: u32,
    /// `lane.posterior.evidence`: the posterior rule's most wins plus losses a family; more are scaled down together.
    pub posterior_evidence: u32,
    /// `lane.running_per_family`: arms of one family that may run at once; 0 is any number.
    pub running_per_family: u32,
    /// `lane.review.seconds`: seconds a reviewer may book for a rung under review.
    pub review_secs: u64,
    /// `lane.forecast.required`.
    pub forecast_required: bool,
    /// `lane.forecast.score_after`.
    pub forecast_score_after: u32,
    /// `lane.hold_ttl`: a first allowance no claim drew lapses after this long.
    pub hold_ttl_secs: u64,
    /// No key names it (section 2); the old default. Always written: a read's answer is positional, and a field
    /// left out of it would shift every field after the policy.
    #[serde(default)]
    pub pinned_mode: PinnedMode,
    /// No key names it (section 2); the old default. Always written, as `pinned_mode`.
    #[serde(default)]
    pub invalid_cost: InvalidCost,
}

/// Why a policy cannot run a period: the key whose value is out of its bounds, or the side its seats overrun.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolicyRefused {
    /// `lane.period` is outside 3,600 to 31,536,000 seconds, or period 0 does not fit the clock.
    Period,
    /// `lane.allowance` is outside 1 to 2 to the 40th.
    Allowance,
    /// `lane.pinned` is 1,000 per mille or more.
    Pinned,
    /// `lane.pinned.track` names the new-idea track.
    PinnedTrack,
    /// `lane.rungs`: 1 to 8 caps, each at least 1 second and at least the one before, the last at most the allowance.
    Rungs,
    /// `lane.floor.arms` is over 64.
    FloorArms,
    /// `lane.new_idea.slots` is over 64, or below the new ideas seated for the next period.
    NewIdeaSlots,
    /// `lane.new_idea.periods` is outside 1 to 26.
    NewIdeaPeriods,
    /// `lane.rule` names 1 or 2 distinct rules.
    Rules,
    /// `lane.rule` names a rule this build does not divide by.
    RuleNotBuilt(RuleRef),
    /// `lane.window_periods` is outside 1 to 26.
    Window,
    /// `lane.posterior.slots` is outside 1 to 4,096.
    PosteriorSlots,
    /// `lane.posterior.evidence` is outside 1 to 1,023.
    PosteriorEvidence,
    /// The seats' floors and the reserve do not fit this side (`policy_unfunded`).
    Unfunded(Side),
}

impl PolicyRefused {
    /// The key whose value would let the policy through.
    pub fn key(self) -> &'static str {
        match self {
            Self::Period => "lane.period",
            Self::Allowance => "lane.allowance",
            Self::Pinned => "lane.pinned",
            Self::PinnedTrack => "lane.pinned.track",
            Self::Rungs => "lane.rungs",
            Self::FloorArms => "lane.floor.arms",
            Self::NewIdeaSlots => "lane.new_idea.slots",
            Self::NewIdeaPeriods => "lane.new_idea.periods",
            Self::Rules | Self::RuleNotBuilt(_) => "lane.rule",
            Self::Window => "lane.window_periods",
            Self::PosteriorSlots => "lane.posterior.slots",
            Self::PosteriorEvidence => "lane.posterior.evidence",
            Self::Unfunded(_) => "lane.allowance",
        }
    }
}

/// How many seats a period funds: floors on each side, and new ideas paid from their own pool.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct SeatCounts {
    pub pinned: u64,
    pub unpinned: u64,
    pub new_ideas: u64,
}

/// A period's pools before any rule divides the market pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pools {
    pub pinned_secs: u64,
    pub unpinned_secs: u64,
    pub floor_secs: u64,
    /// Held back on each side.
    pub reserve_side: u64,
    pub new_idea_pool: u64,
    pub pinned_pool: u64,
    pub market_pool: u64,
}

impl LanePolicy {
    /// The rung-1 cap: one first allowance and one floor arm.
    pub fn first_rung_secs(&self) -> u64 {
        self.rung_caps_secs.first().copied().unwrap_or(0)
    }

    /// One floor: `floor_arms` rung-1 allowances.
    pub fn floor_secs(&self) -> u128 {
        u128::from(self.floor_arms) * u128::from(self.first_rung_secs())
    }

    /// The pinned share of the allowance, rounded down.
    pub fn pinned_secs(&self) -> u64 {
        let secs = u128::from(self.allowance_secs) * u128::from(self.pinned_per_mille) / 1_000;
        u64::try_from(secs).unwrap_or(u64::MAX)
    }

    /// The side `track`'s seats are paid from.
    pub fn side_of(&self, track: Track) -> Side {
        if track == self.pinned_track { Side::Pinned } else { Side::Unpinned }
    }

    /// The pools of a period with `seats` to fund.
    ///
    /// # Errors
    /// The side whose floors and reserve (and, on the unpinned side, the new-idea pool) do not fit. The shortfall
    /// is never taken from the other side.
    pub fn pools(&self, seats: SeatCounts) -> Result<Pools, Side> {
        let pinned_secs = self.pinned_secs();
        let unpinned_secs = self.allowance_secs.saturating_sub(pinned_secs);
        let floor = self.floor_secs();
        let reserve_side = u128::from(self.reserve_floors) * floor;
        let new_idea_pool = u128::from(self.new_idea_slots) * floor;
        let pinned_pool = u128::from(pinned_secs)
            .checked_sub(floor * u128::from(seats.pinned) + reserve_side)
            .ok_or(Side::Pinned)?;
        let market_pool = u128::from(unpinned_secs)
            .checked_sub(floor * u128::from(seats.unpinned) + reserve_side + new_idea_pool)
            .ok_or(Side::Unpinned)?;
        // Each is at most the allowance, which is a u64.
        let fit = |secs: u128| u64::try_from(secs).unwrap_or(u64::MAX);
        Ok(Pools {
            pinned_secs,
            unpinned_secs,
            floor_secs: fit(floor),
            reserve_side: fit(reserve_side),
            new_idea_pool: fit(new_idea_pool),
            pinned_pool: fit(pinned_pool),
            market_pool: fit(market_pool),
        })
    }

    /// Checks every bound before the policy runs a period, in the old order, and that the period counted from
    /// `anchor` and the mint with `next_seats` (the seats the first period under it funds) fit.
    ///
    /// # Errors
    /// The first bound it breaks.
    pub fn check(&self, anchor: Moment, next_seats: SeatCounts) -> Result<(), PolicyRefused> {
        let clock = PeriodClock { anchor, period_secs: self.period_secs };
        if !bounds::PERIOD_SECS.contains(&self.period_secs) || clock.bounds(0).is_none() {
            return Err(PolicyRefused::Period);
        }
        if !bounds::ALLOWANCE_SECS.contains(&self.allowance_secs) {
            return Err(PolicyRefused::Allowance);
        }
        if self.pinned_per_mille >= bounds::PINNED_PER_MILLE_BELOW {
            return Err(PolicyRefused::Pinned);
        }
        if self.pinned_track == Track::NewIdea {
            return Err(PolicyRefused::PinnedTrack);
        }
        let caps = &self.rung_caps_secs;
        if !bounds::RUNG_COUNT.contains(&caps.len())
            || caps.first().is_none_or(|first| *first == 0)
            || caps.windows(2).any(|pair| pair[1] < pair[0])
            || caps.last().is_none_or(|last| *last > self.allowance_secs)
        {
            return Err(PolicyRefused::Rungs);
        }
        if self.floor_arms > bounds::MAX_FLOOR_ARMS {
            return Err(PolicyRefused::FloorArms);
        }
        if self.new_idea_slots > bounds::MAX_NEW_IDEA_SLOTS || next_seats.new_ideas > u64::from(self.new_idea_slots) {
            return Err(PolicyRefused::NewIdeaSlots);
        }
        if !bounds::NEW_IDEA_PERIODS.contains(&self.new_idea_periods) {
            return Err(PolicyRefused::NewIdeaPeriods);
        }
        if !bounds::RULE_COUNT.contains(&self.rules.len()) || (self.rules.len() == 2 && self.rules[0] == self.rules[1]) {
            return Err(PolicyRefused::Rules);
        }
        if let Some(rule) = self.rules.iter().find(|rule| !BUILT_RULES.contains(rule)) {
            return Err(PolicyRefused::RuleNotBuilt(*rule));
        }
        if !bounds::WINDOW_PERIODS.contains(&self.window_periods) {
            return Err(PolicyRefused::Window);
        }
        if !bounds::POSTERIOR_SLOTS.contains(&self.posterior_slots) {
            return Err(PolicyRefused::PosteriorSlots);
        }
        if !bounds::POSTERIOR_EVIDENCE.contains(&self.posterior_evidence) {
            return Err(PolicyRefused::PosteriorEvidence);
        }
        self.pools(next_seats).map_err(PolicyRefused::Unfunded)?;
        Ok(())
    }
}

/// Whether a list of names (the key `lane.offers`) names each once and none blank.
pub fn offers_valid(offers: &[String]) -> bool {
    let mut sorted: Vec<&str> = offers.iter().map(String::as_str).collect();
    sorted.sort_unstable();
    sorted.windows(2).all(|pair| pair[0] != pair[1]) && offers.iter().all(|offer| !offer.trim().is_empty())
}

/// Why a moment has no period on a lane.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PeriodClockRefused {
    /// The moment is before period 0 (`period_not_begun`).
    NotBegun,
    /// The moment is past the last period a `u32` names (`period_out_of_range`).
    OutOfRange,
}

/// A lane's schedule: period 0 starts at `anchor`, every period lasts `period_secs`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PeriodClock {
    pub anchor: Moment,
    pub period_secs: u64,
}

impl PeriodClock {
    /// One period in milliseconds; `None` when it is zero or does not fit a `u64`.
    pub fn period_ms(&self) -> Option<u64> {
        self.period_secs.checked_mul(1_000).filter(|ms| *ms > 0)
    }

    /// The period that holds `now`.
    ///
    /// # Errors
    /// `now` is before the anchor, or past the last period a `u32` names.
    pub fn index_at(&self, now: Moment) -> Result<u32, PeriodClockRefused> {
        let period_ms = self.period_ms().ok_or(PeriodClockRefused::OutOfRange)?;
        let since = now.0.checked_sub(self.anchor.0).ok_or(PeriodClockRefused::NotBegun)?;
        u32::try_from(since / period_ms).map_err(|_| PeriodClockRefused::OutOfRange)
    }

    /// The start and the (exclusive) end of period `index`; `None` when they do not fit a `u64`.
    pub fn bounds(&self, index: u32) -> Option<(Moment, Moment)> {
        let period_ms = self.period_ms()?;
        let start = period_ms.checked_mul(u64::from(index)).and_then(|offset| self.anchor.0.checked_add(offset))?;
        Some((Moment(start), Moment(start.checked_add(period_ms)?)))
    }

    /// The window period `index` reads: results whose end falls in `[from, to)` are its inputs.
    pub fn window_of(&self, index: u32, window_periods: u32) -> Option<(Moment, Moment)> {
        let (start, _) = self.bounds(index)?;
        let span = self.period_ms()?.checked_mul(u64::from(window_periods))?;
        Some((Moment(start.0.saturating_sub(span)), start))
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A policy inside every bound: 100,000 seconds, a third pinned for interest, floors of 2 arms of 1,000.
    pub(crate) fn policy() -> LanePolicy {
        LanePolicy {
            period_secs: 86_400,
            allowance_secs: 100_000,
            rung_caps_secs: vec![1_000, 4_000, 16_000],
            pinned_per_mille: 333,
            pinned_track: Track::Interest,
            seat_cap: 0,
            pinned_seat_cap: 0,
            floor_arms: 2,
            reserve_floors: 1,
            new_idea_slots: 1,
            new_idea_periods: 2,
            rules: vec![RuleRef::current(ShareRule::Payoff)],
            window_periods: 1,
            posterior_slots: 4_096,
            posterior_evidence: 1_023,
            running_per_family: 0,
            review_secs: 0,
            forecast_required: false,
            forecast_score_after: 20,
            hold_ttl_secs: 259_200,
            pinned_mode: PinnedMode::default(),
            invalid_cost: InvalidCost::default(),
        }
    }

    #[test]
    fn pools_cut_the_pinned_share_then_floors_reserve_and_new_ideas() {
        let pools = policy().pools(SeatCounts { pinned: 1, unpinned: 2, new_ideas: 0 }).unwrap();
        assert_eq!((pools.pinned_secs, pools.unpinned_secs), (33_300, 66_700));
        assert_eq!(pools.floor_secs, 2_000);
        assert_eq!(pools.pinned_pool, 33_300 - 2_000 - 2_000);
        assert_eq!(pools.market_pool, 66_700 - 4_000 - 2_000 - 2_000);
    }

    #[test]
    fn a_side_that_cannot_fund_its_floors_is_refused_and_never_borrows() {
        let mut short = policy();
        short.floor_arms = 64;
        assert_eq!(short.pools(SeatCounts { pinned: 1, unpinned: 0, new_ideas: 0 }), Err(Side::Pinned));
        assert_eq!(short.check(Moment(0), SeatCounts::default()), Err(PolicyRefused::Unfunded(Side::Pinned)));
    }

    type Breaks = fn(&mut LanePolicy);

    #[test]
    fn every_bound_refuses_by_its_key() {
        let cases: [(Breaks, &str); 11] = [
            (|p| p.period_secs = 3_599, "lane.period"),
            (|p| p.allowance_secs = (1 << 40) + 1, "lane.allowance"),
            (|p| p.pinned_per_mille = 1_000, "lane.pinned"),
            (|p| p.pinned_track = Track::NewIdea, "lane.pinned.track"),
            (|p| p.rung_caps_secs = vec![2_000, 1_000], "lane.rungs"),
            (|p| p.rung_caps_secs = vec![0], "lane.rungs"),
            (|p| p.floor_arms = 65, "lane.floor.arms"),
            (|p| p.new_idea_periods = 27, "lane.new_idea.periods"),
            (|p| p.rules = vec![RuleRef::current(ShareRule::Even); 2], "lane.rule"),
            (|p| p.window_periods = 0, "lane.window_periods"),
            (|p| p.posterior_evidence = 1_024, "lane.posterior.evidence"),
        ];
        for (break_it, key) in cases {
            let mut bad = policy();
            break_it(&mut bad);
            assert_eq!(bad.check(Moment(0), SeatCounts::default()).map_err(PolicyRefused::key), Err(key));
        }
        let mut unbuilt = policy();
        unbuilt.rules = vec![RuleRef { rule: ShareRule::Payoff, version: 2 }];
        assert!(matches!(unbuilt.check(Moment(0), SeatCounts::default()), Err(PolicyRefused::RuleNotBuilt(_))));
        let seats = SeatCounts { new_ideas: 2, ..SeatCounts::default() };
        assert_eq!(policy().check(Moment(0), seats), Err(PolicyRefused::NewIdeaSlots));
        assert_eq!(policy().check(Moment(u64::MAX - 1_000), SeatCounts::default()), Err(PolicyRefused::Period));
        assert_eq!(policy().check(Moment(0), SeatCounts::default()), Ok(()));
    }

    #[test]
    fn the_clock_names_periods_and_windows() {
        let clock = PeriodClock { anchor: Moment(10_000), period_secs: 3_600 };
        assert_eq!(clock.index_at(Moment(9_999)), Err(PeriodClockRefused::NotBegun));
        assert_eq!(clock.index_at(Moment(10_000 + 3_600_000)), Ok(1));
        assert_eq!(clock.bounds(1), Some((Moment(3_610_000), Moment(7_210_000))));
        assert_eq!(clock.window_of(1, 2), Some((Moment(0), Moment(3_610_000))));
        assert_eq!(PeriodClock { anchor: Moment(0), period_secs: 0 }.index_at(Moment(5)), Err(PeriodClockRefused::OutOfRange));
    }

    #[test]
    fn the_draw_steps_keep_the_meaning_of_each_track() {
        assert_eq!(draw_steps(Track::NewIdea, Track::Interest, false), &[] as &[DrawStep]);
        assert_eq!(draw_steps(Track::Interest, Track::Interest, true)[0], DrawStep::FirstAllowance);
        assert!(!draw_steps(Track::Demand, Track::Interest, true).contains(&DrawStep::Pinned));
        // A lane that pins demand: demand draws the pinned pool at every rung, interest never does.
        assert_eq!(draw_steps(Track::Demand, Track::Demand, false), &[DrawStep::Pinned, DrawStep::Market]);
        assert!(draw_steps(Track::Demand, Track::Demand, true).contains(&DrawStep::Pinned));
        assert!(!draw_steps(Track::Interest, Track::Demand, true).contains(&DrawStep::Pinned));
        assert_eq!(ShareRule::of_name("posterior"), Some(ShareRule::Posterior));
        assert!(offers_valid(&["a".into(), "b".into()]) && !offers_valid(&["a".into(), "a".into()]));
        assert!(!offers_valid(&[" ".into()]));
    }
}
