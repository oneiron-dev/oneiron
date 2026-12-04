// PORTED FROM crates/oneiron/src/entity_doc/forks.rs @ fc850abbb26
//! Merge, switch and reject over plain values: what settling one fork does to its entity's head, and
//! that the forks of one proposal settle together, once, in order, each on the head the one before it
//! left. The operations, versions and the head pointer are the core's; who may settle is judged before a
//! body runs.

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

/// One fork of an accept, as the plan reads it: its verdict, whether it is still pending, and the head as the
/// fork recorded it at its opening.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ForkToSettle<F, D, V> {
    pub fork: F,
    pub settlement: Settlement,
    pub is_pending: bool,
    pub base: HeadAt<D, V>,
}

/// One step of an accept: what it does to the head and, for a merge and a switch, the head's version before
/// and after THIS step (`None` for a reject, which keeps the head).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AcceptStep<F, V> {
    pub fork: F,
    pub change: HeadChange,
    pub moved: Option<(V, V)>,
}

/// Plans an accept of the pending forks of one proposal together (old lines 438 to 474), IN ORDER against
/// the head as the accept itself moves it: each fork is planned on the head the step before it left
/// (`bring_in` answers the head's version once the fork is in), so a switch of a later fork meets a moved
/// head and a merge merges onto it; each head move names the true version before and after its step, and
/// the last one's `after` is the head after the accept. The first refusal, a fork's or `bring_in`'s, refuses
/// the whole set: nothing after it is planned and the caller writes nothing of it (a stale member rolls the
/// set back). No count bounds a proposal (FIX 8822): the forks are the rows the caller has already read.
pub fn plan_accept<F, D: PartialEq, V: PartialEq + Clone, R: From<SettleRefusal>>(
    head_document: &D,
    head: V,
    forks: impl IntoIterator<Item = ForkToSettle<F, D, V>>,
    mut bring_in: impl FnMut(&F, &V) -> Result<V, R>,
) -> Result<Vec<AcceptStep<F, V>>, R> {
    let mut head = head;
    let mut steps = Vec::new();
    for ForkToSettle { fork, settlement, is_pending, base } in forks {
        let base = HeadAt { document: &base.document, version: &base.version };
        let change = plan_fork_settlement(settlement, is_pending, base, HeadAt { document: head_document, version: &head })?;
        let moved = match change {
            HeadChange::Kept => None,
            HeadChange::ForkMergedIn | HeadChange::SwitchedToFork => {
                let after = bring_in(&fork, &head)?;
                Some((std::mem::replace(&mut head, after.clone()), after))
            }
        };
        steps.push(AcceptStep { fork, change, moved });
    }
    Ok(steps)
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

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

    fn fork(n: u32, settlement: Settlement, base: u32) -> ForkToSettle<u32, u8, u32> {
        ForkToSettle { fork: n, settlement, is_pending: true, base: HeadAt { document: 1, version: base } }
    }

    /// A stand-in for the core's import on values: the head after a fork came in is a version nobody has seen.
    fn next(counter: &mut u32) -> impl FnMut(&u32, &u32) -> Result<u32, SettleRefusal> + '_ {
        move |_, _| {
            *counter += 1;
            Ok(*counter)
        }
    }

    #[test]
    fn a_second_switch_of_one_accept_meets_the_head_the_first_moved_and_the_whole_set_is_refused() {
        let mut made = 100;
        let both = plan_accept(&1, 10, [fork(1, Settlement::Switch, 10), fork(2, Settlement::Switch, 10)], next(&mut made));
        assert_eq!(both, Err(SettleRefusal::BaseMoved), "the second fork's base is no longer the head");
        assert_eq!(made, 101, "nothing after the stale fork is brought in");
        let mut made = 100;
        let merged = plan_accept(&1, 10, [fork(1, Settlement::Switch, 10), fork(2, Settlement::Merge, 10), fork(3, Settlement::Reject, 10)], next(&mut made)).unwrap();
        assert_eq!(merged.iter().map(|s| (s.change, s.moved)).collect::<Vec<_>>(), vec![(HeadChange::SwitchedToFork, Some((10, 101))), (HeadChange::ForkMergedIn, Some((101, 102))), (HeadChange::Kept, None)]);
    }

    #[test]
    fn one_stale_fork_or_one_refused_import_refuses_the_whole_set_and_nothing_after_it_is_planned() {
        let mut seen = Vec::new();
        let stale = plan_accept(&1, 10, [fork(1, Settlement::Merge, 10), ForkToSettle { is_pending: false, ..fork(2, Settlement::Merge, 10) }, fork(3, Settlement::Merge, 10)], |f: &u32, head: &u32| {
            seen.push(*f);
            Ok::<_, SettleRefusal>(head + 1)
        });
        assert_eq!(stale, Err(SettleRefusal::AlreadySettled));
        assert_eq!(seen, vec![1], "nothing after the stale fork is settled");
        let refused = plan_accept(&1, 10, [fork(1, Settlement::Merge, 10), fork(2, Settlement::Merge, 10)], |f: &u32, head: &u32| if *f == 2 { Err(SettleRefusal::BaseMoved) } else { Ok(head + 1) });
        assert_eq!(refused, Err(SettleRefusal::BaseMoved), "a refusal of the import is the accept's");
    }

    #[test]
    fn fix_8822_no_count_bounds_a_proposal() {
        let mut made = 0;
        let many = plan_accept(&1, 0, (0..10_000u32).map(|n| fork(n, Settlement::Merge, 0)), next(&mut made)).unwrap();
        assert_eq!((many.len(), many.last().unwrap().moved), (10_000, Some((9_999, 10_000))));
    }

    fn any_fork() -> impl Strategy<Value = (Settlement, bool, bool)> {
        (prop_oneof![Just(Settlement::Merge), Just(Settlement::Switch), Just(Settlement::Reject)], any::<bool>(), prop::bool::weighted(0.9))
    }

    proptest! {
        /// Any number of forks, any mix of merge, switch and reject, each opened at the head the accept starts
        /// on or at an older version: the head moves form ONE chain from the head the accept read to the head
        /// it leaves; a switch is let through only where its fork's base is the head at ITS step; and a refusal
        /// refuses the whole set, with no fork after the refused one brought in.
        #[test]
        fn an_accept_walks_its_forks_in_order_on_the_head_it_moves(forks in proptest::collection::vec(any_fork(), 0..12)) {
            const HEAD: u32 = 10;
            let set: Vec<_> = forks.iter().enumerate().map(|(n, (settlement, at_head, pending))| ForkToSettle { is_pending: *pending, ..fork(n as u32, *settlement, if *at_head { HEAD } else { 9 }) }).collect();
            let (mut made, mut brought) = (100, Vec::new());
            let planned = plan_accept(&1, HEAD, set.clone(), |f: &u32, head: &u32| {
                brought.push((*f, *head));
                made += 1;
                Ok::<_, SettleRefusal>(made)
            });
            // The same walk told by its rule alone: where the first fork that cannot settle stands, if any.
            let mut head_moved = false;
            let first_refused = set.iter().position(|f| {
                let refused = !f.is_pending || (f.settlement == Settlement::Switch && (head_moved || f.base.version != HEAD));
                head_moved |= f.settlement != Settlement::Reject;
                refused
            });
            match (planned, first_refused) {
                (Ok(steps), None) => {
                    prop_assert_eq!(steps.iter().map(|s| s.fork).collect::<Vec<_>>(), (0..set.len() as u32).collect::<Vec<_>>(), "every fork, in order");
                    let moves: Vec<(u32, u32)> = steps.iter().filter_map(|s| s.moved).collect();
                    prop_assert_eq!(moves.len(), set.iter().filter(|f| f.settlement != Settlement::Reject).count(), "one head move for each merge and switch, none for a reject");
                    prop_assert!(steps.iter().zip(&set).all(|(s, f)| s.moved.is_some() == (f.settlement != Settlement::Reject)));
                    let mut head = HEAD;
                    for (before, after) in &moves {
                        prop_assert_eq!(*before, head, "a step starts on the head the step before it left");
                        prop_assert_ne!(after, before);
                        head = *after;
                    }
                    prop_assert_eq!(head, if moves.is_empty() { HEAD } else { made }, "the last move's after is the head after the accept");
                    prop_assert_eq!(brought.iter().map(|(_, head)| *head).collect::<Vec<_>>(), moves.iter().map(|(before, _)| *before).collect::<Vec<_>>(), "each fork is brought into the head as it then stands");
                    prop_assert!(steps.iter().zip(&set).all(|(s, f)| s.change != HeadChange::SwitchedToFork || Some(f.base.version) == s.moved.map(|(before, _)| before)), "a switch only on its fork's base");
                }
                (Err(why), Some(at)) => {
                    prop_assert_eq!(why, if set[at].is_pending { SettleRefusal::BaseMoved } else { SettleRefusal::AlreadySettled });
                    prop_assert!(brought.iter().all(|(f, _)| (*f as usize) < at), "no fork after the refused one is brought in");
                }
                (planned, expected) => prop_assert!(false, "planned {:?}, the rule says the first refused fork is {:?}", planned.map(|s| s.len()), expected),
            }
        }
    }
}
