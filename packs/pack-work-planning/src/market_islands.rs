// PORTED FROM crates/oneiron/src/team/market.rs @ fc850abbb26
//! The island market (the old third mode, M3), as far as values go: the islands assigned in turn at the start
//! (old `open_market`), and the peek (old `peek_island`, lines 273 to 343): a member pays the peek price from its
//! share to read another island's submissions; that island's active members split the price, and what no member
//! takes (the remainder of the split, or the whole price when the island has no active member) goes to the bounty.
//! The pack keeps no ledger: the body reads the members and submissions from its rows and writes what this answers.
//! An island market closes as `close_market` under `MarketMode::Best` (the old close treated every mode but the
//! bounty as the best score's).

use std::collections::BTreeSet;

use crate::market::{MarketRefusal, Member, ShareSpent, Submission, spend_share};

/// The terms of an island market: how many islands, and what one peek costs in the line's unit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IslandTerms {
    pub islands: u32,
    pub peek_price: u64,
}

/// One member of an island market and the island it was put on at the start.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct IslandMember {
    pub member: Member,
    pub island: u32,
}

/// What a peek moves, for the body to write: the peeker's charge and what is left of its share, each island
/// member's earning (in the members' name order), the part that goes to the bounty, and the island's submissions
/// (in the order they were handed in).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Peek {
    pub charged: u64,
    pub left: u64,
    pub earned: Vec<(String, u64)>,
    pub to_bounty: u64,
    pub submissions: Vec<String>,
}

/// Why a peek is refused; the old file's words. Nothing moves for a refused peek.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PeekRefusal {
    /// "only an island market sells peeks"
    NotAnIslandMarket,
    /// "no such island"
    NoSuchIsland,
    /// The market's own refusals of a member: closed, not in the market, left it.
    Market(MarketRefusal),
    /// "an agent reads its own island free"
    OwnIsland,
    /// "a peek is paid from the agent's share"
    ShareSpent(ShareSpent),
}

/// The island of each member, in the order the start names them: the first on island 0, the next on island 1,
/// round again after the last. `None`: no island ("an island market has an island").
#[must_use]
pub fn islands_in_turn(members: usize, islands: u32) -> Option<Vec<u32>> {
    (islands > 0).then(|| (0..islands).cycle().take(members).collect())
}

/// A peek of `peeker` at `island` (old `peek_island`). The old order of the checks is kept: the mode, the island,
/// the member (closed, not in, left), its own island, the share. `terms` is `None` outside an island market.
///
/// # Errors
///
/// The first check that fails, as [`PeekRefusal`].
pub fn peek_island(
    terms: Option<IslandTerms>,
    closed: bool,
    members: &[IslandMember],
    submissions: &[Submission],
    peeker: &str,
    island: u32,
) -> Result<Peek, PeekRefusal> {
    let terms = terms.ok_or(PeekRefusal::NotAnIslandMarket)?;
    if island >= terms.islands {
        return Err(PeekRefusal::NoSuchIsland);
    }
    let seat = members.iter().find(|seat| seat.member.member == peeker);
    // A charge of nothing is never refused for the share: it answers the member's checks and what is left.
    let left = spend_share(closed, seat.map(|seat| &seat.member), 0).map_err(PeekRefusal::Market)?;
    if seat.is_some_and(|seat| seat.island == island) {
        return Err(PeekRefusal::OwnIsland);
    }
    let price = terms.peek_price;
    if left < price {
        return Err(PeekRefusal::ShareSpent(ShareSpent { left, asked: price }));
    }
    let earners: BTreeSet<&str> = members
        .iter()
        .filter(|seat| seat.member.active && seat.island == island)
        .map(|seat| seat.member.member.as_str())
        .collect();
    let (earned, to_bounty) = match u64::try_from(earners.len()) {
        Ok(count) if count > 0 => {
            let each = price / count;
            (earners.iter().map(|name| ((*name).to_owned(), each)).collect(), price - each * count)
        }
        _ => (Vec::new(), price),
    };
    let submissions = submissions
        .iter()
        .filter(|submission| earners.contains(submission.member.as_str()))
        .map(|submission| submission.submission.clone())
        .collect();
    Ok(Peek { charged: price, left: left - price, earned, to_bounty, submissions })
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn seat(name: &str, island: u32, share: u64) -> IslandMember {
        let member = Member { member: name.to_owned(), active: true, protected: false, share, earned: 0, spent: 0 };
        IslandMember { member, island }
    }

    fn handed_in(member: &str, submission: &str, at: u64) -> Submission {
        Submission { member: member.to_owned(), submission: submission.to_owned(), at, score: None, passed: None }
    }

    const TERMS: Option<IslandTerms> = Some(IslandTerms { islands: 2, peek_price: 10 });

    #[test]
    fn islands_are_assigned_in_turn_and_a_market_with_no_island_is_refused() {
        assert_eq!(islands_in_turn(5, 2), Some(vec![0, 1, 0, 1, 0]));
        assert_eq!(islands_in_turn(2, 3), Some(vec![0, 1]));
        assert_eq!(islands_in_turn(3, 0), None);
    }

    #[test]
    fn a_peek_pays_the_other_islands_active_members_and_reads_their_submissions_in_order() {
        let mut retired = seat("d", 1, 50);
        retired.member.active = false;
        let members = [seat("a", 0, 50), seat("c", 1, 50), seat("b", 1, 50), retired];
        let submissions = [handed_in("c", "c-1", 1), handed_in("a", "a-1", 2), handed_in("d", "d-1", 3), handed_in("b", "b-1", 4)];
        let peek = peek_island(Some(IslandTerms { islands: 2, peek_price: 11 }), false, &members, &submissions, "a", 1).unwrap();
        assert_eq!(peek.charged, 11);
        assert_eq!(peek.left, 39);
        assert_eq!(peek.earned, vec![("b".to_owned(), 5), ("c".to_owned(), 5)]);
        assert_eq!(peek.to_bounty, 1);
        assert_eq!(peek.submissions, vec!["c-1".to_owned(), "b-1".to_owned()]);
    }

    #[test]
    fn a_peek_at_an_island_with_no_active_member_pays_the_whole_price_to_the_bounty() {
        let members = [seat("a", 0, 50)];
        let peek = peek_island(TERMS, false, &members, &[], "a", 1).unwrap();
        assert_eq!((peek.earned.len(), peek.to_bounty, peek.left), (0, 10, 40));
    }

    #[test]
    fn the_checks_of_a_peek_are_refused_in_the_old_order() {
        let members = [seat("a", 0, 5), seat("b", 1, 50)];
        assert_eq!(peek_island(None, true, &members, &[], "x", 9), Err(PeekRefusal::NotAnIslandMarket));
        assert_eq!(peek_island(TERMS, true, &members, &[], "x", 2), Err(PeekRefusal::NoSuchIsland));
        assert_eq!(peek_island(TERMS, true, &members, &[], "a", 0), Err(PeekRefusal::Market(MarketRefusal::Closed)));
        assert_eq!(peek_island(TERMS, false, &members, &[], "x", 1), Err(PeekRefusal::Market(MarketRefusal::NotInTheMarket)));
        let mut left = members.clone();
        left[0].member.active = false;
        assert_eq!(peek_island(TERMS, false, &left, &[], "a", 1), Err(PeekRefusal::Market(MarketRefusal::LeftTheMarket)));
        // Its own island is refused before the share is looked at.
        assert_eq!(peek_island(TERMS, false, &members, &[], "a", 0), Err(PeekRefusal::OwnIsland));
        assert_eq!(peek_island(TERMS, false, &members, &[], "a", 1), Err(PeekRefusal::ShareSpent(ShareSpent { left: 5, asked: 10 })));
    }

    #[test]
    fn what_a_member_earned_from_a_peek_pays_for_its_own_peek() {
        let mut members = [seat("a", 0, 4), seat("b", 1, 50)];
        members[0].member.earned = 8;
        members[0].member.spent = 2;
        assert_eq!(peek_island(TERMS, false, &members, &[], "a", 1).map(|peek| peek.left), Ok(0));
    }

    proptest! {
        /// The price is moved whole: the peeker pays it, the island's members earn equal parts, the bounty keeps
        /// the rest, and the rest is less than one part per member.
        #[test]
        fn a_peeks_price_is_split_whole_between_the_islands_members_and_the_bounty(
            price in 0u64..u64::MAX / 2, others in 0usize..40, share in 0u64..u64::MAX / 2,
        ) {
            let mut members = vec![seat("peeker", 0, share)];
            members.extend((0..others).map(|i| seat(&format!("m{i:02}"), 1, 0)));
            let terms = Some(IslandTerms { islands: 2, peek_price: price });
            match peek_island(terms, false, &members, &[], "peeker", 1) {
                Ok(peek) => {
                    let paid: u64 = peek.earned.iter().map(|(_, units)| units).sum();
                    prop_assert_eq!(paid + peek.to_bounty, price);
                    prop_assert_eq!(peek.left, share - price);
                    prop_assert_eq!(peek.earned.len(), others);
                    if others > 0 {
                        prop_assert!(peek.to_bounty < others as u64);
                        prop_assert!(peek.earned.iter().all(|(_, units)| *units == price / others as u64));
                    }
                }
                Err(refusal) => {
                    prop_assert!(share < price);
                    prop_assert_eq!(refusal, PeekRefusal::ShareSpent(ShareSpent { left: share, asked: price }));
                }
            }
        }
    }
}
