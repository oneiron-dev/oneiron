//! Card T23 as the owner ruled it on 1 Dec 2026: a member proved by a sign-in alone acts for
//! everything their Grant covers, an Admin too, and for nothing beyond it. Grant keeps no rule
//! about keys or sign-in: an act counts for the actor People names, under the actor's own Grants.

use super::*;
use crate::role_table::powers;
use core_people::HowProved;

/// People's answer for an act a machine that signs people in made for `actor`.
fn by_sign_in(actor: PersonId) -> SignerProves {
    SignerProves::Person { actor, by: HowProved::MachineWord }
}

fn give_of(to: Holder, role: Option<Name>, powers: &[Name]) -> Vec<u8> {
    payload(&Give { holder: to, role, powers: set(powers), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None })
}

/// Folds `act` into `part` with People's answer for its signer, on the act's own history.
fn fold_proved(v: &Log, part: &mut GrantPart, act: &SignedAct, proves: &SignerProves) -> Result<(), Name> {
    let (history, chain) = (v.ancestry.ancestors(&act.id()), no_chain());
    let handed = Handed { people: &v.people, role_table: &v.table, chain: &chain, history: &history, rooting: Rooting::None };
    fold_act_proved(part, act, proves, &handed).map_err(|r| r.word)
}

/// The log's last name, `host`, stands for the machine that signs people in: its key signs, and
/// People's answer says for whom.
fn log() -> Log {
    Log::new(&["alice", "bob", "carol", "host"])
}

#[test]
fn t23_a_member_by_sign_in_acts_within_their_grant_and_is_refused_beyond_it() {
    let mut v = log();
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let held = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![v.root]);
    let within = v.sign("host", act_kinds::GIVE, give_of(carol, None, &[powers::INVITE]), vec![held.id()]);
    let beyond = v.sign("host", act_kinds::GIVE, give_of(carol, None, &[powers::REMOVE]), vec![held.id()]);
    v.ancestry.add(&within);
    v.ancestry.add(&beyond);
    let bobs = by_sign_in(v.person("bob"));
    let mut part = v.part.clone();
    // Beyond what Bob holds, the machine's word gives nothing.
    assert_eq!(fold_proved(&v, &mut part, &beyond, &bobs), Err(words::GIVER_LACKS_POWER));
    assert_eq!(part, v.part, "a refused act changes nothing");
    // Vouched for by a machine without the power to sign people in, the same act is nobody's.
    let nobody = SignerProves::of(None, || Refusal::new(words::SIGNER_UNKNOWN, "the signer proves nobody"));
    assert_eq!(fold_proved(&v, &mut part, &within, &nobody), Err(words::SIGNER_UNKNOWN));
    assert_eq!(part, v.part);
    // Within it, the act is Bob's own: Carol's Grant is given by Bob, under his Grant.
    assert_eq!(fold_proved(&v, &mut part, &within, &bobs), Ok(()));
    assert_eq!(part.grant(&grant_of(&within)).map(|(g, _)| g.giver), Some(Giver::Person(v.person("bob"))));
    v.part = part;
    assert!(v.judge_now(&carol, &powers::INVITE).is_yes());
    assert!(!v.judge_now(&carol, &powers::REMOVE).is_yes());
}

#[test]
fn t23_an_admin_by_sign_in_gives_what_an_admin_may_and_makes_no_owner() {
    let mut v = log();
    let (bob, carol) = (v.holder("bob"), v.holder("carol"));
    let admin = v.give("alice", bob, Some(roles::ADMIN), &[], vec![v.root]);
    let member = v.sign("host", act_kinds::GIVE, give_of(carol, Some(roles::MEMBER), &[]), vec![admin.id()]);
    let owner = v.sign("host", act_kinds::GIVE, give_of(carol, Some(roles::OWNER), &[]), vec![admin.id()]);
    v.ancestry.add(&member);
    v.ancestry.add(&owner);
    let bobs = by_sign_in(v.person("bob"));
    let mut part = v.part.clone();
    assert!(fold_proved(&v, &mut part, &owner, &bobs).is_err(), "an Admin makes no Owner, signed in or not");
    assert_eq!(part, v.part);
    assert_eq!(fold_proved(&v, &mut part, &member, &bobs), Ok(()));
    assert_eq!(part.grant(&grant_of(&member)).map(|(g, s)| (g.giver, s)), Some((Giver::Person(v.person("bob")), GrantState::Standing)));
}

#[test]
fn t23_two_machines_fold_a_sign_in_act_and_a_take_back_of_one_moment_to_one_state() {
    // Bob, signed in, gives `invite` to Carol while Alice, not knowing, takes Bob's Grant back.
    // Which act's id sorts first is varied by acts placed before them, until both are met.
    let (mut give_sorts_first, mut take_sorts_first) = (false, false);
    for before in 0..8u8 {
        let mut v = log();
        let (bob, carol) = (v.holder("bob"), v.holder("carol"));
        let mut at = v.root;
        for _ in 0..before {
            at = v.act_of_another_notion("alice", vec![at]).id();
        }
        let held = v.give("alice", bob, None, &[powers::GIVE, powers::INVITE], vec![at]);
        let give = v.sign("host", act_kinds::GIVE, give_of(carol, None, &[powers::INVITE]), vec![held.id()]);
        let take = v.sign("alice", act_kinds::TAKE_BACK, payload(&TakeBack { grant: grant_of(&held) }), vec![held.id()]);
        v.ancestry.add(&give);
        v.ancestry.add(&take);
        if give.id() < take.id() { give_sorts_first = true } else { take_sorts_first = true }
        let (bobs, alices) = (by_sign_in(v.person("bob")), SignerProves::Person { actor: v.person("alice"), by: HowProved::OwnKey });
        let fold_in = |order: [(&SignedAct, &SignerProves); 2]| {
            let mut part = v.part.clone();
            let said: Vec<_> = order.iter().map(|(act, proves)| (act.id(), fold_proved(&v, &mut part, act, proves))).collect();
            (said.into_iter().collect::<BTreeMap<_, _>>(), part)
        };
        let (give_first, take_first) = (fold_in([(&give, &bobs), (&take, &alices)]), fold_in([(&take, &alices), (&give, &bobs)]));
        assert_eq!(give_first, take_first, "one answer for each act and one state, in both orders (before {before})");
        assert!(give_first.1.standing_of(&carol).is_empty(), "the take-back reaches the give it had not seen");
    }
    assert!(give_sorts_first && take_sorts_first, "both orders of the two ids were met");
}
