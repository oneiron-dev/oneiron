// PORTED FROM crates/oneiron/src/entity_doc/forks.rs @ fc850abbb26
//! Merge, switch and reject over plain values: what settling one fork does to its entity's head, and
//! that the forks of one proposal settle together, once. The operations, versions and the head pointer
//! are the core's; who may settle is judged before a body runs.

/// The three settlements of a fork.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Settlement {
    /// The fork's operations are imported into the head; no edit made on the head after the fork is
    /// lost (DOCED-I2).
    Merge,
    /// The head becomes the fork, only while the head is still the fork's base (DOCED-I3).
    Switch,
    /// The head is kept as it is (DOCED-I5).
    Reject,
}

/// What a settlement does to the head of the fork's entity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HeadChange {
    /// The head stays where it is: its version after is its version before (old line 707).
    Kept,
    /// The fork's operations are imported into the head (old lines 709 to 718).
    ForkMergedIn,
    /// The head now points at the fork's document (old lines 719 to 754).
    SwitchedToFork,
}

/// Why a settlement is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettleRefusal {
    /// The fork, or its whole proposal, is settled already: one settlement each (old lines 457 to 461 and
    /// 682 to 686; CK-1).
    AlreadySettled,
    /// A switch on a head that is no longer the fork's base, by its document or its version (old lines 720
    /// to 725): `documents.base_moved`.
    BaseMoved,
}

/// The head of a fork's entity as it stands, or as the fork recorded it at its opening: the document the
/// head points at and that document's version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HeadAt<D, V> {
    pub document: D,
    pub version: V,
}

/// Plans settling one fork (old lines 680 to 791), in the old order: a fork that is not pending is
/// settled already; a reject keeps the head; a merge imports the fork; a switch compares the head's
/// document and its version with the fork's base, both exactly, before it moves anything.
pub fn plan_fork_settlement<D: PartialEq, V: PartialEq>(
    settlement: Settlement,
    fork_is_pending: bool,
    fork_base: HeadAt<&D, &V>,
    head_now: HeadAt<&D, &V>,
) -> Result<HeadChange, SettleRefusal> {
    if !fork_is_pending {
        return Err(SettleRefusal::AlreadySettled);
    }
    match settlement {
        Settlement::Reject => Ok(HeadChange::Kept),
        Settlement::Merge => Ok(HeadChange::ForkMergedIn),
        Settlement::Switch if head_now == fork_base => Ok(HeadChange::SwitchedToFork),
        Settlement::Switch => Err(SettleRefusal::BaseMoved),
    }
}

/// Settles the pending forks of one proposal together (old lines 438 to 474): a proposal settled already
/// is refused whole; each pending fork is settled in order with `settle_one`; the first refusal refuses
/// the whole set, so the caller writes nothing of it (a stale member rolls the set back). No count bounds
/// a proposal (FIX 8822): the forks are the rows the caller has already read.
pub fn settle_proposal<F, T>(
    proposal_is_settled: bool,
    pending_forks: impl IntoIterator<Item = F>,
    settle_one: impl FnMut(F) -> Result<T, SettleRefusal>,
) -> Result<Vec<T>, SettleRefusal> {
    if proposal_is_settled {
        return Err(SettleRefusal::AlreadySettled);
    }
    pending_forks.into_iter().map(settle_one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: HeadAt<&u8, &u32> = HeadAt { document: &1, version: &10 };

    #[test]
    fn a_switch_moves_the_head_only_while_the_head_is_the_forks_base() {
        assert_eq!(plan_fork_settlement(Settlement::Switch, true, BASE, BASE), Ok(HeadChange::SwitchedToFork));
        let moved = HeadAt { document: &1, version: &11 };
        assert_eq!(plan_fork_settlement(Settlement::Switch, true, BASE, moved), Err(SettleRefusal::BaseMoved));
        let other_document = HeadAt { document: &2, version: &10 };
        assert_eq!(plan_fork_settlement(Settlement::Switch, true, BASE, other_document), Err(SettleRefusal::BaseMoved));
    }

    #[test]
    fn a_merge_on_a_moved_head_imports_the_fork_and_a_reject_keeps_the_head() {
        let moved = HeadAt { document: &1, version: &11 };
        assert_eq!(plan_fork_settlement(Settlement::Merge, true, BASE, moved), Ok(HeadChange::ForkMergedIn));
        assert_eq!(plan_fork_settlement(Settlement::Reject, true, BASE, moved), Ok(HeadChange::Kept));
    }

    #[test]
    fn a_fork_that_is_not_pending_settles_no_more() {
        for settlement in [Settlement::Merge, Settlement::Switch, Settlement::Reject] {
            assert_eq!(plan_fork_settlement(settlement, false, BASE, BASE), Err(SettleRefusal::AlreadySettled));
        }
    }

    #[test]
    fn a_proposal_settles_once_and_one_stale_fork_refuses_the_whole_set() {
        assert_eq!(settle_proposal(true, [1, 2], Ok), Err(SettleRefusal::AlreadySettled));
        assert_eq!(settle_proposal(false, [1, 2], Ok), Ok(vec![1, 2]));
        let mut settled = Vec::new();
        let stale = settle_proposal(false, [1, 2, 3], |fork| {
            settled.push(fork);
            if fork == 2 { Err(SettleRefusal::BaseMoved) } else { Ok(fork) }
        });
        assert_eq!(stale, Err(SettleRefusal::BaseMoved));
        assert_eq!(settled, vec![1, 2], "nothing after the stale fork is settled");
    }

    #[test]
    fn fix_8822_no_count_bounds_a_proposal() {
        let many = settle_proposal(false, 0..10_000u32, Ok).unwrap();
        assert_eq!(many.len(), 10_000);
    }
}
