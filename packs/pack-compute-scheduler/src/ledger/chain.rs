//! Tranches the provider itself draws down one after the other. What a draw reaches is found by drawing everything
//! owed before it, and then the draw, from ONE vector of what the provider says each has: no order of ours, and no
//! tranche passed over because it suits us.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use std::iter::Sum;

/// One tranche, at the moment up to which the reading is final.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tranche {
    pub bucket: Id,
    pub period: Id,
    pub order: u16,
    /// What the provider says it has; 0 for one that is not open.
    pub has: u64,
    /// It is not drawn below this.
    pub floor: u64,
    pub ends_at: Moment,
    pub margin_ms: u64,
    pub sku: Name,
}

/// What a new draw asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Draw<'a> {
    pub amount: u64,
    /// What it may cost beside its own hold, while nobody looks.
    pub beside: u64,
    pub class: &'a str,
    /// Until when what it makes may stand.
    pub until: Moment,
}

/// What a draw that is allowed reaches.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reached {
    /// The first tranche the draw itself takes from, by its place in the chain.
    pub marginal: usize,
    /// The end of that tranche.
    pub burn_by: Moment,
    /// What stays above the floor of the whole balance.
    pub left_above_floor: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Short {
    /// The places are not 1, 2, 3 and so on.
    Order,
    /// The balance stands at or below the floor that stops new draws.
    Floor,
    /// More than is there above the floor.
    Funds,
    /// A tranche on the way would be drawn below its own floor.
    TrancheFloor,
    /// A tranche on the way ends before what is made surely has.
    Ends,
    /// A tranche on the way pays for no such class.
    Sku,
}

fn wide<'a>(of: impl Iterator<Item = &'a u64>) -> u128 {
    u128::sum(of.map(|n| u128::from(*n)))
}

/// What each tranche gives when `amount` is drawn in order, and what none of them has.
pub fn drain(has: &[u64], amount: u128) -> (Vec<u64>, u128) {
    let mut due = amount;
    let given = has.iter().map(|has| {
        let part = due.min(u128::from(*has));
        due -= part;
        part as u64
    });
    (given.collect(), due)
}

/// What the whole chain has, less what is owed.
pub fn headroom(chain: &[Tranche], owed: u64) -> i128 {
    let has: Vec<u64> = chain.iter().map(|t| t.has).collect();
    wide(has.iter()) as i128 - i128::from(owed)
}

/// Whether the class is one the tranche pays for: every class, or those whose name begins with the last part of its
/// own (`..n2` pays for `n2` and `n2-standard-4`, and not for `n20`).
pub fn pays_for(sku: &Name, class: &str) -> bool {
    if *sku == crate::forms::stored::ANY_SKU {
        return true;
    }
    let part = sku.as_str().rsplit('.').next().unwrap_or_default();
    let rest = class.strip_prefix(part);
    !part.is_empty()
        && rest.is_some_and(|rest| rest.is_empty() || rest.starts_with(['-', '.', ':']))
}

/// Whether the draw is covered, and by what. `stop_new` is the floor of the whole balance.
pub fn draw(
    chain: &[Tranche],
    owed: u64,
    stop_new: u64,
    draw: &Draw<'_>,
) -> Result<Reached, Short> {
    let ordered = chain
        .iter()
        .zip(1u16..)
        .all(|(tranche, place)| tranche.order == place);
    if !ordered || chain.is_empty() {
        return Err(Short::Order);
    }
    let room = headroom(chain, owed) - i128::from(stop_new);
    if room <= 0 {
        return Err(Short::Floor);
    }
    let all_in = i128::from(draw.amount) + i128::from(draw.beside);
    if all_in > room {
        return Err(Short::Funds);
    }
    let has: Vec<u64> = chain.iter().map(|t| t.has).collect();
    let (before, _) = drain(&has, u128::from(owed));
    let (after, missing) = drain(&has, u128::from(owed) + all_in as u128);
    if missing > 0 {
        return Err(Short::Funds);
    }
    for (tranche, given) in chain.iter().zip(&after).filter(|(_, given)| **given > 0) {
        if tranche.has - given < tranche.floor {
            return Err(Short::TrancheFloor);
        }
        let ends = tranche.ends_at.0.checked_sub(tranche.margin_ms);
        if ends.is_none_or(|ends| draw.until.0 > ends) {
            return Err(Short::Ends);
        }
        if !pays_for(&tranche.sku, draw.class) {
            return Err(Short::Sku);
        }
    }
    let mut reached = before.iter().zip(&after).enumerate();
    let marginal = reached.find(|(_, (before, after))| after > before);
    let (marginal, _) = marginal.ok_or(Short::Funds)?;
    Ok(Reached {
        marginal,
        burn_by: chain[marginal].ends_at,
        left_above_floor: u64::try_from(room - all_in).unwrap_or(u64::MAX),
    })
}

/// The cost of one thing that runs while nobody looks, above what its own hold covers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Tail {
    pub peak_per_hour: u64,
    /// How long it may still run.
    pub exposed_ms: u64,
    /// What its own hold covers of it.
    pub covered: u64,
}

/// What everything that runs may cost from the reading until it could surely be ended, above its holds. `None`: more
/// than a number holds.
pub fn margin(tails: &[Tail], unseen_ms: u64) -> Option<u64> {
    tails.iter().try_fold(0u64, |sum, tail| {
        let ms = unseen_ms.min(tail.exposed_ms);
        let cost = crate::forms::kit::money::mul_div_up(tail.peak_per_hour, ms, 3_600_000)?;
        sum.checked_add(cost.saturating_sub(tail.covered))
    })
}
