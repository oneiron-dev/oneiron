//! Card T2: an end reaches every act it had not seen. Each test proves the promise it is named for.

use super::*;
use crate::ends::{ActAt, EndCause, Ends, ProvedEnd, ends_of};
use crate::role_table::powers;

const USE: Name = Name::new("memory.write");

impl Log {
    /// An act of another notion: it is only placed in the log, never folded by Grant.
    pub(super) fn act_of_another_notion(&mut self, by: &str, parents: Vec<ActId>) -> SignedAct {
        let act = self.sign(by, USE, vec![1], parents);
        self.ancestry.add(&act);
        act
    }
    fn sign_at(&mut self, by: &str, kind: Name, payload: Vec<u8>, parents: Vec<ActId>, at: Moment) -> SignedAct {
        self.seq += 1;
        let h = self.keys[by].1;
        let body = ActBody { vault: None, kind, payload, signer: self.ks.public(&h).expect("a test key"), seq: self.seq, parents, at, actor: None };
        SignedAct::sign(body, &self.ks, &h).expect("a test key signs")
    }
    fn judge_act(&self, who: &Holder, power: &Name, act: &SignedAct, ends: &[ProvedEnd]) -> Verdict {
        let t = self.table();
        let at = ActAt { act: act.id(), parents: &act.body.parents, ancestry: &self.ancestry, ends };
        judge_act(who, power, &Reach::Vault, &self.part, t.as_ref(), &self.people, &no_chain(), Moment(50), &at)
    }
}

fn proved(act: &SignedAct) -> ProvedEnd {
    ProvedEnd { act: act.id(), ends: ends_of(&act.body.kind, &act.body.payload).expect("an end") }
}

#[test]
fn t2_a_take_back_and_a_use_of_one_moment_the_use_counts_for_nothing_in_both_orders() {
    for take_back_first in [true, false] {
        let mut v = Log::new(&["alice", "bob"]);
        let bob = v.holder("bob");
        let give = v.give("alice", bob, Some(roles::ADMIN), &[], vec![v.root]);
        let gid = grant_of(&give);
        // Two branches after the give: alice takes it back; bob, not knowing, uses it.
        let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: gid }), vec![give.id()]);
        let use_ = v.act_of_another_notion("bob", vec![give.id()]);
        v.ancestry.add(&take);
        let ends = [proved(&take)];
        if take_back_first {
            v.fold(&take).unwrap();
        }
        // The end is proved on its own branch and held: whichever the fold met first, the use
        // counts for nothing.
        assert_eq!(word_of(v.judge_act(&bob, &powers::INVITE, &use_, &ends)), words::MISSING_POWER, "take-back first: {take_back_first}");
        if !take_back_first {
            v.fold(&take).unwrap();
            assert_eq!(word_of(v.judge_act(&bob, &powers::INVITE, &use_, &ends)), words::MISSING_POWER);
        }
    }
}

#[test]
fn t2_an_end_does_not_reach_an_act_it_had_seen() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let give = v.give("alice", bob, Some(roles::ADMIN), &[], vec![v.root]);
    let gid = grant_of(&give);
    let seen = v.act_of_another_notion("bob", vec![give.id()]);
    let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: gid }), vec![seen.id()]);
    v.fold(&take).unwrap();
    let ends = [proved(&take)];
    assert!(v.judge_act(&bob, &powers::INVITE, &seen, &ends).is_yes(), "the take-back came after the use, knowing of it");
    let after = v.act_of_another_notion("bob", vec![take.id()]);
    assert_eq!(word_of(v.judge_act(&bob, &powers::INVITE, &after, &ends)), words::MISSING_POWER);
}

#[test]
fn t2_only_a_new_give_that_has_the_end_among_its_ancestors_starts_the_power_again() {
    for take_back_first in [true, false] {
        let mut v = Log::new(&["alice", "bob"]);
        let bob = v.holder("bob");
        let give = v.give("alice", bob, None, &[powers::INVITE], vec![v.root]);
        let gid = grant_of(&give);
        let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: gid }), vec![give.id()]);
        let again = Give { holder: bob, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        let blind = v.sign("alice", act_kinds::GIVE, payload(&again), vec![give.id()]);
        // In both orders the give folds into an entry the take-back ends (lead's word b11-3-2).
        if take_back_first {
            v.fold(&take).unwrap();
            v.fold(&blind).unwrap();
        } else {
            v.fold(&blind).unwrap();
            v.fold(&take).unwrap();
        }
        assert_eq!(v.part.end_of(&grant_of(&blind)).map(|e| (e.by, e.cause)), Some((Some(take.id()), EndCause::ReachedByEnd)));
        let ends = [proved(&take)];
        let both = v.act_of_another_notion("bob", vec![take.id(), blind.id()]);
        assert_eq!(word_of(v.judge_act(&bob, &powers::INVITE, &both, &ends)), words::MISSING_POWER, "take-back first: {take_back_first}");
        let fresh = v.sign("alice", act_kinds::GIVE, payload(&again), vec![take.id(), blind.id()]);
        v.fold(&fresh).unwrap();
        let later = v.act_of_another_notion("bob", vec![fresh.id()]);
        assert!(v.judge_act(&bob, &powers::INVITE, &later, &ends).is_yes(), "a give that saw the end starts the power again");
    }
}

#[test]
fn t2_a_narrowing_reaches_the_acts_it_had_not_seen_and_not_those_it_had() {
    let mut v = Log::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let give = v.give("alice", bob, Some(roles::MEMBER), &[], vec![v.root]);
    let gid = grant_of(&give);
    let seen = v.act_of_another_notion("bob", vec![give.id()]);
    let blind = v.act_of_another_notion("bob", vec![give.id()]);
    let n = Narrow { grant: gid, at: Reach::Vault, removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    let narrow = v.sign("alice", act_kinds::NARROW, payload(&n), vec![seen.id()]);
    v.ancestry.add(&narrow);
    let ends = [proved(&narrow)];
    // Not folded yet, only proved: it already reaches the act it had not seen.
    assert_eq!(word_of(v.judge_act(&bob, &powers::WORK, &blind, &ends)), words::MISSING_POWER);
    assert!(v.judge_act(&bob, &powers::WORK, &seen, &ends).is_yes());
    v.fold(&narrow).unwrap();
    assert_eq!(word_of(v.judge_act(&bob, &powers::WORK, &blind, &ends)), words::MISSING_POWER);
    assert!(v.judge_act(&bob, &powers::WORK, &seen, &ends).is_yes(), "the narrowing came after it, knowing of it");
    assert!(v.judge_act(&bob, &powers::READ, &blind, &ends).is_yes(), "what it did not remove stands");
}

/// GR25 (old-fix property of brief 11): a ruling keeps the act that started and the act that ended the Grant it stood on, after the standing changed.
#[test]
fn the_end_of_a_grant_says_how_it_ended() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let taken = v.give("alice", bob, None, &[powers::INVITE], vec![v.root]);
    let given_up = v.give("alice", carol, None, &[powers::INVITE], vec![v.root]);
    let t = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&taken) }), vec![taken.id()]);
    v.fold(&t).unwrap();
    let u = v.sign("carol", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&given_up) }), vec![given_up.id()]);
    v.fold(&u).unwrap();
    assert_eq!(v.part.end_of(&grant_of(&taken)).map(|e| (e.by, e.cause)), Some((Some(t.id()), EndCause::TakenBack)));
    assert_eq!(v.part.end_of(&grant_of(&given_up)).map(|e| e.cause), Some(EndCause::GivenUp));
    // A Delegate's Grant runs out by time: its lapse is an end, and says so.
    let d = Give { holder: bob, role: None, powers: set(&[powers::READ]), reach: Reach::Vault, kind: GrantKind::Delegate { ends: Moment(20) }, line_maxima: BTreeMap::new(), widens: None };
    let dg = v.sign("alice", act_kinds::GIVE, payload(&d), vec![u.id()]);
    v.fold(&dg).unwrap();
    assert_eq!(v.part.end_of(&grant_of(&dg)), None, "a standing Grant has no end");
    let lapse = v.sign_at("alice", act_kinds::LAPSE, payload(&Lapse { grant: grant_of(&dg) }), vec![dg.id()], Moment(30));
    v.fold(&lapse).unwrap();
    assert_eq!(v.part.end_of(&grant_of(&dg)).map(|e| e.cause), Some(EndCause::RanOut));
    assert_eq!(ends_of(&lapse.body.kind, &lapse.body.payload), Some(Ends::Grant(grant_of(&dg))));
    assert_eq!(ends_of(&dg.body.kind, &dg.body.payload), None, "a give ends nothing");
}

#[test]
fn a_delegate_whose_parent_grant_ended_has_no_standing_in_the_stored_state() {
    let mut v = Log::new(&["alice", "bob", "carol"]);
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let admin = v.give("alice", bob, Some(roles::ADMIN), &[], vec![v.root]);
    let d = Give { holder: carol, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Delegate { ends: Moment(1_000) }, line_maxima: BTreeMap::new(), widens: None };
    let dg = v.sign("bob", act_kinds::GIVE, payload(&d), vec![admin.id()]);
    v.fold(&dg).unwrap();
    assert_eq!(v.part.standing_of(&carol).len(), 1);
    let t = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&admin) }), vec![dg.id()]);
    v.fold(&t).unwrap();
    assert!(v.part.standing_of(&carol).is_empty(), "the judgement on use and the stored state give one answer");
    assert_eq!(word_of(v.judge_now(&carol, &powers::INVITE)), words::MISSING_POWER);
}

#[test]
fn t2_a_grant_given_under_a_give_the_take_back_voids_counts_for_nothing_in_both_orders() {
    for take_back_first in [true, false] {
        let mut v = Log::new(&["alice", "bob", "carol"]);
        let (bob, carol) = (v.holder("bob"), v.holder("carol"));
        let first = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![v.root]);
        let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&first) }), vec![first.id()]);
        // The other branch: alice gives bob the same powers again, not knowing; bob passes one on.
        let again = Give { holder: bob, role: None, powers: set(&[powers::GIVE, powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        let blind = v.sign("alice", act_kinds::GIVE, payload(&again), vec![first.id()]);
        let to_carol = Give { holder: carol, role: None, powers: set(&[powers::INVITE]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
        let under = v.sign("bob", act_kinds::GIVE, payload(&to_carol), vec![blind.id()]);
        // Neither give starts a power: in both orders each folds into an entry the take-back ends
        // (lead's word b11-3-2).
        if take_back_first {
            v.fold(&take).unwrap();
            v.fold(&blind).unwrap();
            v.fold(&under).unwrap();
        } else {
            v.fold(&blind).unwrap();
            v.fold(&under).unwrap();
            v.fold(&take).unwrap();
        }
        for give in [&blind, &under] {
            assert_eq!(v.part.end_of(&grant_of(give)).map(|e| (e.by, e.cause)), Some((Some(take.id()), EndCause::ReachedByEnd)));
        }
        let ends = [proved(&take)];
        let use_ = v.act_of_another_notion("carol", vec![take.id(), under.id()]);
        assert_eq!(word_of(v.judge_act(&carol, &powers::INVITE, &use_, &ends)), words::MISSING_POWER, "take-back first: {take_back_first}");
        assert!(v.part.standing_of(&carol).is_empty());
    }
}
