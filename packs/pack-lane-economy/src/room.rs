// PORTED FROM crates/oneiron/src/gpu_line/fold.rs @ fc850abbb26 (the fold of a period's spend and `plan_draws`)
//! The room of a period's pools. No balance is stored: a pool's room is a fold over the period's spend, the
//! first-allowance holds of admitted arms and the pool draws of claims, each claim charged as its hold stands (held,
//! settled or void). [`plan_draws`] walks a track's draw order over that room. Pure and integer.

use std::collections::BTreeMap;

use core_pack_api::base::fingerprint::{Fingerprinter, Id, Purpose};
use serde::{Deserialize, Serialize};

use crate::division::{PeriodDivision, SeatTerms};
use crate::policy::{DrawStep, RuleRef, Side, Track, draw_steps};

/// The purpose of the pick of a market rule for an arm that has drawn none (the pack declares it).
pub const PURPOSE_MARKET_RULE: Purpose = Purpose::new("lane.market_rule");

/// Which pool a draw takes from, relative to its arm and family.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum DrawSource {
    /// The arm's own first-allowance hold (rung 1 only).
    FirstAllowance,
    /// The family's floor this period (a new idea's slot included).
    Floor,
    /// The pinned pool.
    Pinned,
    /// The family's market ceiling under one rule.
    Market { rule: RuleRef },
}

/// Seconds taken from one pool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draw {
    pub source: DrawSource,
    pub secs: u64,
}

/// The first allowance an arm holds from its admission: one rung-1 cap, in the period it was admitted. It lapses
/// at that period's end.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AllowanceHold {
    pub period: u32,
    pub secs: u64,
    /// Where the hold sits, in draw order (never `FirstAllowance`).
    pub draws: Vec<Draw>,
}

/// How much of a claim's draws count now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClaimCharge {
    /// The hold stands (held, started or unknown): every draw holds its full seconds.
    Held,
    /// The hold settled this many seconds: the draws are charged in draw order until it is covered; the rest is free.
    Settled(u64),
    /// Nothing is charged: a released, cancelled, swept or never placed claim, or one written off at zero.
    Void,
}

/// One row the fold reads; the caller builds it from the arm and claim rows, each claim with its hold's state.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SpendRow {
    /// An arm's first-allowance hold. While the arm is open it holds its full seconds; once the arm closes it keeps
    /// only what the arm's claims took from it.
    Hold { arm: Id, family: Id, hold: AllowanceHold, arm_open: bool },
    /// One claim's draws.
    Claim { arm: Id, family: Id, period: u32, draws: Vec<Draw>, charge: ClaimCharge },
}

/// A pool of one period, named absolutely (for refusals and views).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Pool {
    FirstAllowance { arm: Id },
    Floor { family: Id },
    Pinned,
    Market { family: Id, rule: RuleRef },
}

impl Pool {
    fn of(source: DrawSource, arm: Id, family: Id) -> Pool {
        match source {
            DrawSource::FirstAllowance => Pool::FirstAllowance { arm },
            DrawSource::Floor => Pool::Floor { family },
            DrawSource::Pinned => Pool::Pinned,
            DrawSource::Market { rule } => Pool::Market { family, rule },
        }
    }

    fn source(self) -> DrawSource {
        match self {
            Pool::FirstAllowance { .. } => DrawSource::FirstAllowance,
            Pool::Floor { .. } => DrawSource::Floor,
            Pool::Pinned => DrawSource::Pinned,
            Pool::Market { rule, .. } => DrawSource::Market { rule },
        }
    }
}

/// The seconds of `draws` charged when `charged` of them count, in draw order.
pub fn charged_in_order(draws: &[Draw], mut charged: u64) -> Vec<(DrawSource, u64)> {
    draws
        .iter()
        .map(|draw| {
            let take = draw.secs.min(charged);
            charged -= take;
            (draw.source, take)
        })
        .collect()
}

/// What each draw of a claim charges under `charge`.
pub fn claim_charged(draws: &[Draw], charge: ClaimCharge) -> Vec<(DrawSource, u64)> {
    match charge {
        ClaimCharge::Held => draws.iter().map(|draw| (draw.source, draw.secs)).collect(),
        ClaimCharge::Settled(secs) => charged_in_order(draws, secs),
        ClaimCharge::Void => draws.iter().map(|draw| (draw.source, 0)).collect(),
    }
}

/// Spend charged against each pool of one period, the floors seats took after the division, and the rule each
/// arm's market draws fixed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PeriodRoom<'a> {
    period: &'a PeriodDivision,
    used: BTreeMap<Pool, u64>,
    /// What each open arm's hold still has.
    hold_left: BTreeMap<Id, u64>,
    arm_rule: BTreeMap<Id, RuleRef>,
    /// Floors taken in this period after the division, by family.
    late_floors: BTreeMap<Id, u64>,
    /// Of those, the floors each side's reserve gave.
    reserve_taken: BTreeMap<Side, u64>,
    /// Seats asked as new ideas that took a slot in this period after the division.
    late_new_ideas: usize,
}

impl<'a> PeriodRoom<'a> {
    /// Folds `rows` over `period`, with the late floors `seats` took in it. Rows of other periods are skipped, so
    /// unused room never crosses a period's end.
    pub fn fold(period: &'a PeriodDivision, seats: &[SeatTerms], rows: &[SpendRow]) -> PeriodRoom<'a> {
        let mut late_floors: BTreeMap<Id, u64> = BTreeMap::new();
        let mut reserve_taken: BTreeMap<Side, u64> = BTreeMap::new();
        let mut late_new_ideas = 0;
        for seat in seats {
            let Some(secs) = seat.late_floor_in(period.index) else { continue };
            let floor = late_floors.entry(seat.family).or_default();
            *floor = floor.saturating_add(secs);
            match seat.asked_track() {
                Track::NewIdea => late_new_ideas += 1,
                track => {
                    let taken = reserve_taken.entry(period.policy.side_of(track)).or_default();
                    *taken = taken.saturating_add(secs);
                }
            }
        }
        let in_period = |row: &&SpendRow| match row {
            SpendRow::Hold { hold, .. } => hold.period == period.index,
            SpendRow::Claim { period: index, .. } => *index == period.index,
        };
        // An arm's first market draw fixes its rule: its hold comes before its claims.
        let mut arm_rule: BTreeMap<Id, RuleRef> = BTreeMap::new();
        let holds = rows.iter().filter(in_period).filter(|row| matches!(row, SpendRow::Hold { .. }));
        let claims = rows.iter().filter(in_period).filter(|row| matches!(row, SpendRow::Claim { .. }));
        for row in holds.chain(claims) {
            let (arm, draws) = match row {
                SpendRow::Hold { arm, hold, .. } => (arm, &hold.draws),
                SpendRow::Claim { arm, draws, .. } => (arm, draws),
            };
            let rule = draws.iter().find_map(|draw| match draw.source {
                DrawSource::Market { rule } => Some(rule),
                _ => None,
            });
            if let Some(rule) = rule {
                arm_rule.entry(*arm).or_insert(rule);
            }
        }
        let mut used: BTreeMap<Pool, u64> = BTreeMap::new();
        let mut taken_from_hold: BTreeMap<Id, u64> = BTreeMap::new();
        for row in rows.iter().filter(in_period) {
            let SpendRow::Claim { arm, family, draws, charge, .. } = row else { continue };
            for (source, secs) in claim_charged(draws, *charge) {
                let slot = match source {
                    DrawSource::FirstAllowance => taken_from_hold.entry(*arm).or_default(),
                    _ => used.entry(Pool::of(source, *arm, *family)).or_default(),
                };
                *slot = slot.saturating_add(secs);
            }
        }
        let mut hold_left = BTreeMap::new();
        for row in rows.iter().filter(in_period) {
            let SpendRow::Hold { arm, family, hold, arm_open } = row else { continue };
            let taken = taken_from_hold.get(arm).copied().unwrap_or(0);
            let charged = if *arm_open {
                hold_left.insert(*arm, hold.secs.saturating_sub(taken));
                hold.secs
            } else {
                hold.secs.min(taken)
            };
            for (source, secs) in charged_in_order(&hold.draws, charged) {
                let slot = used.entry(Pool::of(source, *arm, *family)).or_default();
                *slot = slot.saturating_add(secs);
            }
        }
        PeriodRoom { period, used, hold_left, arm_rule, late_floors, reserve_taken, late_new_ideas }
    }

    /// The period this room was folded over.
    pub fn period(&self) -> &PeriodDivision {
        self.period
    }

    /// What `pool` holds this period before any spend. A first-allowance hold has no room of its own beyond what
    /// is left of it: its seconds sit in the pools it names.
    pub fn capacity(&self, pool: Pool) -> u64 {
        match pool {
            Pool::FirstAllowance { arm } => self.hold_left.get(&arm).copied().unwrap_or(0),
            Pool::Floor { family } => {
                self.period.floor_of(&family).saturating_add(self.late_floors.get(&family).copied().unwrap_or(0))
            }
            Pool::Pinned => self.period.pinned_pool,
            Pool::Market { family, rule } => self.period.ceiling_of(&family, rule),
        }
    }

    /// What the period's holds and claims charge `pool` now.
    pub fn used(&self, pool: Pool) -> u64 {
        match pool {
            Pool::FirstAllowance { .. } => 0,
            pool => self.used.get(&pool).copied().unwrap_or(0),
        }
    }

    /// Room left in `pool`.
    pub fn left(&self, pool: Pool) -> u64 {
        self.capacity(pool).saturating_sub(self.used(pool))
    }

    /// The reserve `side` still holds for late seats.
    pub fn reserve_left(&self, side: Side) -> u64 {
        self.period.reserve_of(side).saturating_sub(self.reserve_taken.get(&side).copied().unwrap_or(0))
    }

    /// New-idea slots this period has given: every seat that held one at any time in it, so a lapsed or graduated
    /// seat's slot is never given twice.
    pub fn new_idea_slots_taken(&self) -> usize {
        self.period.new_idea_seats_at_mint() + self.late_new_ideas
    }

    /// Whether `family` holds a floor this period, from the division or taken after it.
    pub fn holds_floor(&self, family: &Id) -> bool {
        self.capacity(Pool::Floor { family: *family }) > 0
    }

    /// The rule `arm`'s market draws fixed this period, if it drew one.
    pub fn arm_rule(&self, arm: &Id) -> Option<RuleRef> {
        self.arm_rule.get(arm).copied()
    }

    /// The rule a new market draw of `arm` takes: the rule the arm already drew this period; else the only rule in
    /// force; else the rule at the low bits of the fingerprint of (lane, period, arm) modulo the rules in force. The
    /// pick never looks at room. `None` when no rule is in force.
    pub fn market_rule(&self, arm: &Id) -> Option<RuleRef> {
        if let Some(rule) = self.arm_rule(arm) {
            return Some(rule);
        }
        let tables = &self.period.tables;
        match tables.len() {
            0 => None,
            1 => Some(tables[0].rule),
            count => {
                let id = Fingerprinter::new(PURPOSE_MARKET_RULE)
                    .part(self.period.lane.as_bytes())
                    .u64(u64::from(self.period.index))
                    .part(arm.as_bytes())
                    .finish();
                let mut low = [0u8; 8];
                low.copy_from_slice(&id.as_bytes()[..8]);
                Some(tables[(u64::from_le_bytes(low) % count as u64) as usize].rule)
            }
        }
    }
}

/// What a draw is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DrawPurpose {
    /// The first allowance an arm holds from its admission.
    FirstAllowanceHold,
    /// A claim at rung `rung` (1 is the first rung).
    Claim { rung: u8 },
}

/// One ask for room.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DrawAsk {
    pub arm: Id,
    pub family: Id,
    /// The family's seat track now.
    pub track: Track,
    pub purpose: DrawPurpose,
    pub secs: u64,
}

/// The draw order did not cover an ask (`lane.no_room`); nothing may be written. The row `lane.refusal` keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NoRoom {
    /// The last pool of the order: the one that ran out. `None` when the ask may draw no pool at all.
    pub short: Option<Pool>,
    /// Each pool of the order with its room before the ask.
    pub room: Vec<(Pool, u64)>,
    /// The largest ask that fits now: the order's room summed.
    pub fits: u64,
}

/// The pools an ask may draw, in order: the track's draw order at rung 1 or at a later rung. A first-allowance hold
/// takes the rung-1 order after its own step. Whatever the order names, the pinned pool pays only the policy's
/// pinned track, and a new idea draws at rung 1 only. The rung cap binds before this and the line after it; neither
/// is checked here.
pub fn draw_order(room: &PeriodRoom<'_>, ask: &DrawAsk) -> Vec<Pool> {
    let policy = &room.period().policy;
    let first_rung = matches!(ask.purpose, DrawPurpose::Claim { rung: 1 } | DrawPurpose::FirstAllowanceHold);
    draw_steps(ask.track, policy.pinned_track, first_rung)
        .iter()
        .filter_map(|step| match step {
            DrawStep::FirstAllowance => {
                (ask.purpose != DrawPurpose::FirstAllowanceHold).then_some(Pool::FirstAllowance { arm: ask.arm })
            }
            DrawStep::Floor => Some(Pool::Floor { family: ask.family }),
            DrawStep::Pinned => (ask.track == policy.pinned_track).then_some(Pool::Pinned),
            DrawStep::Market => room.market_rule(&ask.arm).map(|rule| Pool::Market { family: ask.family, rule }),
        })
        .collect()
}

/// The draws that cover `ask.secs` in the order of [`draw_order`], each pool taken as far as its room goes. Draws of
/// zero seconds are left out.
///
/// # Errors
/// [`NoRoom`] when the order's room does not cover the ask.
pub fn plan_draws(room: &PeriodRoom<'_>, ask: &DrawAsk) -> Result<Vec<Draw>, NoRoom> {
    let order = draw_order(room, ask);
    let mut remaining = ask.secs;
    let mut draws = Vec::new();
    let mut rooms = Vec::with_capacity(order.len());
    for pool in &order {
        let left = room.left(*pool);
        rooms.push((*pool, left));
        let take = left.min(remaining);
        if take > 0 {
            draws.push(Draw { source: pool.source(), secs: take });
            remaining -= take;
        }
    }
    if remaining == 0 {
        return Ok(draws);
    }
    let fits = rooms.iter().fold(0u64, |sum, (_, left)| sum.saturating_add(*left));
    Err(NoRoom { short: order.last().copied(), room: rooms, fits })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::division::divide_period;
    use crate::division::tests::{id, seat};
    use crate::policy::tests::policy;
    use crate::policy::{ShareRule, Track};

    fn period() -> PeriodDivision {
        let seats = [seat(1, Track::Demand), seat(2, Track::Interest), seat(3, Track::NewIdea)];
        divide_period(id(9), 0, &policy(), &seats, &Default::default(), None).unwrap()
    }

    fn ask(family: u8, track: Track, purpose: DrawPurpose, secs: u64) -> DrawAsk {
        DrawAsk { arm: id(50 + family), family: id(family), track, purpose, secs }
    }

    #[test]
    fn a_demand_claim_draws_its_hold_then_its_floor_then_the_market() {
        let period = period();
        assert!(period.balances());
        assert!(period.seats.windows(2).all(|pair| pair[0].family < pair[1].family));
        assert_eq!(period.floors.len(), 2);
        assert_eq!(period.new_idea_seats_at_mint(), 1);
        assert_eq!(period.floor_of(&id(3)), period.floor_secs());
        // Demand and interest share the market. The new idea gets only a floor.
        let rule = RuleRef::current(ShareRule::Payoff);
        assert_eq!(period.tables[0].rule, rule);
        assert_eq!(period.tables[0].ceilings.len(), 2);
        assert_eq!(period.ceiling_of(&id(3), rule), 0);

        let hold = AllowanceHold { period: 0, secs: 1_000, draws: vec![Draw { source: DrawSource::Floor, secs: 1_000 }] };
        let rows = [SpendRow::Hold { arm: id(51), family: id(1), hold, arm_open: true }];
        let room = PeriodRoom::fold(&period, &[], &rows);
        let plan = |secs| plan_draws(&room, &ask(1, Track::Demand, DrawPurpose::Claim { rung: 1 }, secs));
        assert_eq!(
            plan(3_000).unwrap(),
            vec![
                Draw { source: DrawSource::FirstAllowance, secs: 1_000 },
                Draw { source: DrawSource::Floor, secs: 1_000 },
                Draw { source: DrawSource::Market { rule }, secs: 1_000 },
            ]
        );
        let limit = 2_000 + period.ceiling_of(&id(1), rule);
        assert_eq!(plan(limit).unwrap().iter().map(|d| d.secs).sum::<u64>(), limit);
        let short = plan(limit + 1).unwrap_err();
        assert_eq!(short.fits, limit);
        assert_eq!(short.short, Some(Pool::Market { family: id(1), rule }));
    }

    #[test]
    fn a_settled_claim_charges_in_draw_order_and_frees_the_rest() {
        let period = period();
        let rule = RuleRef::current(ShareRule::Payoff);
        let draws = vec![Draw { source: DrawSource::Floor, secs: 2_000 }, Draw { source: DrawSource::Market { rule }, secs: 500 }];
        let spent = |period_id, charge| {
            let row = SpendRow::Claim { arm: id(51), family: id(1), period: period_id, draws: draws.clone(), charge };
            let room = PeriodRoom::fold(&period, &[], &[row]);
            (room.used(Pool::Floor { family: id(1) }), room.used(Pool::Market { family: id(1), rule }))
        };
        assert_eq!(spent(0, ClaimCharge::Held), (2_000, 500));
        assert_eq!(spent(0, ClaimCharge::Settled(2_100)), (2_000, 100));
        assert_eq!(spent(0, ClaimCharge::Void), (0, 0));
        assert_eq!(spent(1, ClaimCharge::Held), (0, 0));
    }

    proptest::proptest! {
        #[test]
        fn settlement_fills_every_prefix_in_draw_order(secs: [u64; 3], charged: u64) {
            let sources = [DrawSource::FirstAllowance, DrawSource::Floor, DrawSource::Pinned];
            let draws = sources.into_iter().zip(secs).map(|(source, secs)| Draw { source, secs });
            let paid = claim_charged(&draws.collect::<Vec<_>>(), ClaimCharge::Settled(charged));
            assert_eq!(paid.len(), 3);
            let (mut limit, mut total) = (0_u128, 0_u128);
            for (i, (source, take)) in paid.into_iter().enumerate() {
                assert_eq!(source, sources[i]);
                limit += u128::from(secs[i]);
                total += u128::from(take);
                assert_eq!(total, limit.min(u128::from(charged)));
            }
        }
    }

    #[test]
    fn late_floors_come_from_the_reserve_or_the_new_idea_pool() {
        let period = period();
        let mut late = seat(4, Track::Demand);
        late.effective_from_period = 1;
        late.late_floor = Some((0, 2_000));
        let mut idea = seat(5, Track::NewIdea);
        idea.late_floor = Some((0, 2_000));
        let room = PeriodRoom::fold(&period, &[late, idea], &[]);
        assert_eq!(room.reserve_left(Side::Unpinned), period.reserve.1 - 2_000);
        assert_eq!(room.reserve_left(Side::Pinned), period.reserve.0);
        assert_eq!(room.new_idea_slots_taken(), 2);
        assert!(room.holds_floor(&id(4)));
    }
}
