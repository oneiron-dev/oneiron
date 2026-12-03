// PORTED FROM crates/oneiron/src/team/market.rs @ fc850abbb26
//! A market inside one hold, as far as values go: the equal shares of a pool beside its bounty, and a charge to
//! one member's share. Ported from the old team folder's `market.rs` (`open_market`: the granted part, the share
//! and the bounty that keeps the remainder; `spend_share`: the share is the limit). The pack keeps no ledger: a
//! member's spend is the sum of the referee's verdicts charged to it, read from the rows.
//!
//! Also ported, as folds over values that no verb calls yet: the halving round (`halving_round`: the better half
//! stays, with at least one wildcard) and how a market closes (`close_market`: a bounty pays the first submission
//! the referee passed, every other mode the best refereed one). NOT ported: the islands and the peek price.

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

/// One member still in a market, for a halving round: its best refereed score and whether it is protected
/// exploration.
#[derive(Clone, Debug, PartialEq)]
pub struct Standing {
    pub member: String,
    pub best_score: Option<f64>,
    pub protected: bool,
}

/// The members a halving round keeps, sorted: the better half by best refereed score (a member with no score
/// ranks last; of equal scores the name that sorts first), and of the rest `wildcard_slots` more, at least one:
/// protected exploration first, then the untried, then the next best. Everyone else is retired.
pub fn kept_after_halving(active: &[Standing], wildcard_slots: u32) -> Vec<String> {
    let mut ranked: Vec<&Standing> = active.iter().collect();
    ranked.sort_by(|a, b| b.best_score.unwrap_or(f64::NEG_INFINITY).total_cmp(&a.best_score.unwrap_or(f64::NEG_INFINITY)).then_with(|| a.member.cmp(&b.member)));
    let keep_top = ranked.len().div_ceil(2);
    let mut rest: Vec<&Standing> = ranked.split_off(keep_top);
    // A stable sort: within one group the order by score stays.
    rest.sort_by_key(|standing| (!standing.protected, standing.best_score.is_some()));
    let wildcards = usize::try_from(wildcard_slots).unwrap_or(usize::MAX).max(1);
    let mut kept: Vec<String> = ranked.into_iter().chain(rest.into_iter().take(wildcards)).map(|standing| standing.member.clone()).collect();
    kept.sort();
    kept
}

/// What a retired member's share gives back to the bounty: what it was granted and earned, less what it spent.
pub fn returned_by_a_retired_share(share: u64, earned: u64, spent: u64) -> u64 {
    share.saturating_add(earned).saturating_sub(spent)
}

/// One submission as a market closes over it, in the order the submissions were made.
#[derive(Clone, Debug, PartialEq)]
pub struct Scored {
    pub member: String,
    /// When it was submitted.
    pub at: u64,
    pub score: Option<f64>,
    pub passed: Option<bool>,
}

/// The submission a closing market pays, by its place in `submissions`. A bounty pays the first submission the
/// referee passed (the earliest time; of equal times the one made first). Every other mode pays the best refereed
/// submission (of equal scores the earlier one). `None`: no submission passed, or none was scored, and the bounty
/// stays unpaid.
pub fn winner_at_the_close(bounty: bool, submissions: &[Scored]) -> Option<usize> {
    if bounty {
        return submissions.iter().enumerate().filter(|(_, s)| s.passed == Some(true)).min_by(|(ia, a), (ib, b)| a.at.cmp(&b.at).then_with(|| ia.cmp(ib))).map(|(place, _)| place);
    }
    submissions
        .iter()
        .enumerate()
        .filter(|(_, s)| s.score.is_some())
        .max_by(|(_, a), (_, b)| a.score.unwrap_or(f64::NEG_INFINITY).total_cmp(&b.score.unwrap_or(f64::NEG_INFINITY)).then_with(|| b.at.cmp(&a.at)))
        .map(|(place, _)| place)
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

    fn standing(member: &str, best_score: Option<f64>, protected: bool) -> Standing {
        Standing { member: member.into(), best_score, protected }
    }

    #[test]
    fn a_halving_keeps_the_better_half_and_one_wildcard_protected_first_then_the_untried_then_the_next_best() {
        let field = [standing("a", Some(0.9), false), standing("b", Some(0.8), false), standing("c", Some(0.4), false), standing("d", None, false), standing("e", Some(0.1), true), standing("f", Some(0.5), false)];
        // The better half: a, b, f. Of c, e, d the protected e is the wildcard; with two slots the untried d follows.
        assert_eq!(kept_after_halving(&field, 1), ["a", "b", "e", "f"]);
        assert_eq!(kept_after_halving(&field, 2), ["a", "b", "d", "e", "f"]);
        assert_eq!(kept_after_halving(&field, 0), ["a", "b", "e", "f"], "a round keeps at least one wildcard");
        // With no protected and no untried member the next best is the wildcard; equal scores go by name.
        let plain = [standing("d", Some(0.5), false), standing("c", Some(0.5), false), standing("b", Some(0.7), false), standing("a", Some(0.2), false)];
        assert_eq!(kept_after_halving(&plain, 1), ["b", "c", "d"]);
        assert_eq!(kept_after_halving(&[standing("solo", None, false)], 3), ["solo"]);
        assert_eq!((returned_by_a_retired_share(400, 50, 120), returned_by_a_retired_share(400, 0, 900)), (330, 0));
    }

    #[test]
    fn a_bounty_pays_the_first_passed_submission_and_every_other_mode_the_best_scored_one_ties_to_the_earlier() {
        let scored = |member: &str, at: u64, score: Option<f64>, passed: Option<bool>| Scored { member: member.into(), at, score, passed };
        let submissions = [scored("a", 30, Some(0.9), Some(true)), scored("b", 10, Some(0.4), Some(false)), scored("c", 20, Some(0.9), Some(true)), scored("d", 20, None, Some(true))];
        assert_eq!(winner_at_the_close(true, &submissions), Some(2), "the earliest passed; of equal times the one made first");
        assert_eq!(winner_at_the_close(false, &submissions), Some(2), "the best score; of equal scores the earlier submission");
        let none = [scored("a", 1, None, Some(false)), scored("b", 2, None, None)];
        assert_eq!((winner_at_the_close(true, &none), winner_at_the_close(false, &none)), (None, None), "no winner: the bounty stays unpaid");
    }

    proptest! {
        /// A halving keeps the better half and at least one more while anyone is left, and nobody it was not handed.
        #[test]
        fn a_halving_keeps_the_top_half_and_its_wildcards_and_no_stranger(scores in proptest::collection::vec((proptest::option::of(0u32..100), proptest::bool::ANY), 1..14), slots in 0u32..4) {
            let field: Vec<Standing> = scores.iter().enumerate().map(|(i, (score, protected))| standing(&format!("m{i:02}"), score.map(f64::from), *protected)).collect();
            let kept = kept_after_halving(&field, slots);
            let half = field.len().div_ceil(2);
            let wildcards = (slots.max(1) as usize).min(field.len() - half);
            prop_assert_eq!(kept.len(), half + wildcards);
            prop_assert!(kept.iter().all(|member| field.iter().any(|standing| &standing.member == member)));
            // The best score of the field is always kept.
            let best = field.iter().max_by(|a, b| a.best_score.unwrap_or(f64::NEG_INFINITY).total_cmp(&b.best_score.unwrap_or(f64::NEG_INFINITY)).then_with(|| b.member.cmp(&a.member))).expect("one member");
            prop_assert!(kept.contains(&best.member));
        }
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
