use super::*;
use crate::ends::{ActAt, ProvedEnd, ends_of};
use crate::role_table::powers;

const USE: Name = Name::new("memory.write");

impl Vault {
    pub(super) fn use_by_bob(&mut self, parent: ActId) -> SignedAct {
        self.sign_after("bob", USE, vec![1], parent)
    }
    fn judge_act(&self, who: &Holder, power: &Name, act: &SignedAct, ends: &[ProvedEnd]) -> Verdict {
        let t = RoleTable::read(&self.table);
        let at = ActAt { act: act.id(), parents: &act.body.parents, ancestry: &self.ancestry, ends };
        judge_act(who, power, &Reach::Vault, &self.part, t.as_ref(), &self.people, &no_chain(), Moment(50), &at)
    }
}

pub(super) fn proved(act: &SignedAct) -> ProvedEnd {
    ProvedEnd { act: act.id(), ends: ends_of(&act.body.kind, &act.body.payload).expect("an end") }
}

#[test]
fn t2_an_end_does_not_reach_an_act_it_had_seen() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let give = v.give_after("alice", bob, Some(roles::ADMIN), &[], v.first.id());
    let gid = grant_of(&give);
    let seen = v.use_by_bob(give.id());
    let take = v.submit_after("alice", act_kinds::TAKE_BACK, &TakeBack { grant: gid }, seen.id()).unwrap();
    let ends = [proved(&take)];
    assert!(v.judge_act(&bob, &powers::INVITE, &seen, &ends).is_yes(), "the take-back came after the use, knowing of it");
    let after = v.use_by_bob(take.id());
    assert_eq!(word_of(v.judge_act(&bob, &powers::INVITE, &after, &ends)), words::MISSING_POWER);
}

// Guards a removed power still being judged held for an act the narrowing had not seen.
#[test]
fn t2_a_folded_narrowing_reaches_only_acts_it_had_not_seen() {
    let mut v = Vault::new(&["alice", "bob"]);
    let bob = v.holder("bob");
    let give = v.give_after("alice", bob, Some(roles::MEMBER), &[], v.first.id());
    let gid = grant_of(&give);
    let seen = v.use_by_bob(give.id());
    let blind = v.use_by_bob(give.id());
    let n = Narrow { grant: gid, at: Reach::Vault, removes: set(&[powers::WORK]), lower_maxima: BTreeMap::new() };
    let narrow = v.submit_after("alice", act_kinds::NARROW, &n, seen.id()).unwrap();
    let ends = [proved(&narrow)];
    assert_eq!(word_of(v.judge_act(&bob, &powers::WORK, &blind, &ends)), words::MISSING_POWER);
    assert!(v.judge_act(&bob, &powers::WORK, &seen, &ends).is_yes());
}
