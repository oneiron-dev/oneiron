//! A market inside one hold: the halving round and the award, read from values. SIGNATURES ONLY in this commit:
//! the rules are ported by the builder who takes this file, with the old file open (the old team folder's
//! `market.rs`: the bounty share, `spend_share`, `referee_scores`, `halving_round`, `close_market`).

/// One member of a market, as the ballots and the referee's verdicts give it.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketMember {
    pub member: String,
    /// Still in the market (not retired by a halving).
    pub active: bool,
    /// Kept through a halving as protected exploration.
    pub protected: bool,
    /// The member's share of the pool, what it earned and what its submissions were charged, in the line's unit.
    pub share: u64,
    pub earned: u64,
    pub spent: u64,
    /// The best score the referee gave one of its submissions, and when that submission was made.
    pub best_score: Option<f64>,
    pub submitted_at: Option<u64>,
}

/// How a market pays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MarketMode {
    /// The first submission the referee passed takes the bounty.
    Bounty,
    /// The best refereed submission is paid.
    Best,
    /// Rounds halve the field and keep `wildcard_slots` of the lower half.
    HalvingWildcard { wildcard_slots: u32 },
}

/// A member's share cannot pay a verdict's charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareSpent {
    pub left: u64,
    pub asked: u64,
}

/// How a market closed.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketClose {
    pub winner: Option<String>,
    /// The bounty paid to the winner (0 with no winner: it stays unpaid).
    pub paid: u64,
}

/// What is left of a member's share after a charge of `units`, or the refusal `plan.market_share_spent`.
pub fn charge_share(member: &MarketMember, units: u64) -> Result<u64, ShareSpent> {
    let left = member.share.saturating_add(member.earned).saturating_sub(member.spent);
    if units > left { Err(ShareSpent { left, asked: units }) } else { Ok(left - units) }
}

/// The part of a pool kept for the bounty, from the key `plan.market.bounty_share` (per mille).
pub fn bounty_of(pool: u64, bounty_share_per_mille: i64) -> u64 {
    let share = bounty_share_per_mille.clamp(0, 1_000) as u128;
    (pool as u128 * share / 1_000) as u64
}
