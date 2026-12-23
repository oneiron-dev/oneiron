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

// Guards a removed power still being judged held for an act the narrowing had not seen.
#[test]
fn t2_a_folded_narrowing_reaches_only_acts_it_had_not_seen() {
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
    v.fold(&narrow).unwrap();
    assert_eq!(word_of(v.judge_act(&bob, &powers::WORK, &blind, &ends)), words::MISSING_POWER);
    assert!(v.judge_act(&bob, &powers::WORK, &seen, &ends).is_yes());
}
