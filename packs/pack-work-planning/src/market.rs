// PORTED FROM crates/oneiron/src/team/market.rs @ fc850abbb26
//! A market inside one hold, as far as values go: the equal shares of a pool beside its bounty, and a charge to
//! one member's share. Ported from the old team folder's `market.rs` (`open_market`: the granted part, the share
//! and the bounty that keeps the remainder; `spend_share`: the share is the limit). The pack keeps no ledger: a
//! member's spend is the sum of the referee's verdicts charged to it, read from the rows.
//!
//! NOT ported here (the old modes beside "the best refereed submission wins"): the bounty mode (the first
//! submission the referee passed), the halving round with its wildcard, the islands and the peek price.

/// The shares of a market's pool: what each member may be charged, and the bounty that is granted to no share.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Shares {
    pub each: u64,
    pub bounty: u64,
}

/// A member's share cannot pay a charge.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShareSpent {
    pub left: u64,
    pub asked: u64,
}

/// The pool cut into equal shares beside the bounty: the granted part is the pool less the bounty share, rounded
/// down; each of `members` gets an equal share of it, rounded down; the bounty is everything no share was
/// granted (so the remainders stay with it). `None`: no member, or a bounty share outside `0..=999` per mille
/// (the old rule: a bounty share lies in [0, 1)).
pub fn shares_of(pool: u64, bounty_share_per_mille: i64, members: usize) -> Option<Shares> {
    let members = u64::try_from(members).ok().filter(|members| *members > 0)?;
    let kept = u128::try_from(bounty_share_per_mille).ok().filter(|share| *share < 1_000)?;
    // floor(pool * (1 - share)) in whole numbers: the pool less the bounty's part rounded UP.
    let granted = u64::try_from(u128::from(pool) * (1_000 - kept) / 1_000).ok()?;
    let each = granted / members;
    Some(Shares { each, bounty: pool - each * members })
}

/// What is left of a share after a charge of `units`: the share and what the member earned, less what it spent,
/// is the limit; a charge past it is refused and changes nothing.
pub fn charge_share(share: u64, earned: u64, spent: u64, units: u64) -> Result<u64, ShareSpent> {
    let left = share.saturating_add(earned).saturating_sub(spent);
    if units > left { Err(ShareSpent { left, asked: units }) } else { Ok(left - units) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_bounty_keeps_its_share_and_every_remainder_and_a_share_outside_its_range_opens_no_market() {
        assert_eq!(shares_of(1_000, 200, 2), Some(Shares { each: 400, bounty: 200 }));
        assert_eq!(shares_of(1_000, 200, 3), Some(Shares { each: 266, bounty: 202 }), "800 in three shares of 266: two more stay with the bounty");
        assert_eq!(shares_of(7, 0, 2), Some(Shares { each: 3, bounty: 1 }));
        assert_eq!((shares_of(1_000, 1_000, 2), shares_of(1_000, -1, 2), shares_of(1_000, 200, 0)), (None, None, None));
    }

    #[test]
    fn a_charge_up_to_what_is_left_goes_and_one_past_it_is_refused() {
        assert_eq!(charge_share(400, 0, 100, 300), Ok(0));
        assert_eq!(charge_share(400, 0, 100, 301), Err(ShareSpent { left: 300, asked: 301 }));
        assert_eq!(charge_share(400, 200, 500, 100), Ok(0), "what a member earned is spendable");
        assert_eq!(charge_share(400, 0, 900, 1), Err(ShareSpent { left: 0, asked: 1 }), "an overspent share has nothing left, never a negative");
    }

    proptest! {
        /// The shares and the bounty add up to the pool, and no share is larger than an equal part of the pool.
        #[test]
        fn shares_and_bounty_add_up_to_the_pool(pool in 0u64..u64::MAX / 2, share in 0i64..1_000, members in 1usize..500) {
            let cut = shares_of(pool, share, members).expect("in range");
            prop_assert_eq!(u128::from(cut.each) * members as u128 + u128::from(cut.bounty), u128::from(pool));
            prop_assert!(cut.each <= pool / members as u64);
        }
    }
}
