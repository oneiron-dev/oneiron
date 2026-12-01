//! Card T23 as the owner ruled it on 1 Dec 2026: a member proved by a sign-in alone acts for
//! everything their Grant covers, an Admin too, and for nothing beyond it. Grant keeps no rule
//! about keys or sign-in: an act counts for the actor People names, under the actor's own Grants.

use super::*;
use crate::role_table::powers;
use core_people::HowProved;

/// People's answer for an act a machine that signs people in made for `actor`.
fn by_sign_in(actor: PersonId) -> SignerProves {
    SignerProves::Person { actor, by: HowProved::MachineWord, owner_grade: false }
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
    // The keys are drawn at random, so the test runs until both orders were met; the bound is one
    // that chance does not reach (one order 4,096 times in a row).
    for round in 0..4096u32 {
        if give_sorts_first && take_sorts_first {
            break;
        }
        let before = round % 8;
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
        let (bobs, alices) = (by_sign_in(v.person("bob")), SignerProves::Person { actor: v.person("alice"), by: HowProved::OwnKey, owner_grade: true });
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

impl HostedVault {
    /// An act our host's key signs for `actor`, who is named in its frame.
    fn sign_for(&mut self, actor: PersonId, d: ActDraft) -> SignedAct {
        self.seq += 1;
        let body = d.body_for(actor, Some(VaultId::of(&[VAULT])), self.host_key, self.seq, self.tip.clone(), Moment(10));
        let act = SignedAct::sign(body, &self.ks, &self.host).expect("our host's key signs");
        self.ancestry.add(&act);
        self.tip = vec![act.id()];
        act
    }
}

/// A hosted vault whose first Owner holds no key, with a member let in by an accept by account at
/// the root machine: the vault, the member, and that machine's id.
fn hosted_with_a_member_by_account() -> (HostedVault, PersonId, Id) {
    use core_people::invitee::{InvitationTerms, InviteeAcceptedByAccount, InviterAdmission, ProofAsked, secret_commitment};
    use core_people::InvitationId;
    let mut v = HostedVault::new();
    let (host, here, vault) = (v.host, id("the root machine"), Some(VaultId::of(&[VAULT])));
    let (invitation, member, secret) = (InvitationId::of(&[b"invitation"]), PersonId::of(&[b"member"]), [5u8; 32]);
    // The first Owner, who holds no key, invites by a link that asks for an account; our host co-signs.
    let terms = InvitationTerms { vault, invitation, person: member, kind: PersonKind::Human, inviter: v.first, machine: here, ends_at: Moment(1_000), secret: secret_commitment(&invitation, &secret), invitee_key: None };
    let signature = v.ks.sign(&host, ProofAsked::Account.purpose(), &terms.message()).expect("our host signs the terms");
    let accepted = InviteeAcceptedByAccount { admission: InviterAdmission { terms, key: v.host_key, signature }, secret, subject: id("her account") };
    let accept = v.sign_for(member, ActDraft::of(core_people::acts::KIND_INVITEE_ACCEPTED_BY_ACCOUNT, &accepted));
    let handed = core_people::Handed { power: core_people::Power::Holds, signs_people_in: Some(here), ..core_people::Handed::new(v.rooting, Moment(0)) };
    core_people::fold_act(&mut v.people, &accept, &handed).expect("the accept by account folds");
    (v, member, here)
}

/// People's answer, handed to Grant as it is: a member let in by an accept by account, for whom our
/// host signs a give. With the power to sign people in, the give is hers, under her own Grant; from
/// a machine without it, the same act is nobody's.
#[test]
fn t23_peoples_answer_for_a_signed_in_member_is_the_actor_grant_judges() {
    use core_people::{SignerSeen, whom_signer_proves};
    let (mut v, member, here) = hosted_with_a_member_by_account();
    let host = v.host;
    // The Owner gives her a Grant, and our host signs a give of hers to a machine.
    let hold = Name::new("machine.hold");
    let held = v.give_act(&host, Holder::person(member), &[powers::GIVE, hold.clone()]);
    v.fold_handed(&held).expect("the Owner's give folds");
    let give = Give { holder: Holder::machine(id("machine b")), role: None, powers: set(&[hold]), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: BTreeMap::new(), widens: None };
    let hers = v.sign_for(member, ActDraft::of(act_kinds::GIVE, &give));
    let answer = |signs_in: Option<Id>| {
        let no_ends = BTreeMap::new();
        let seen = SignerSeen::of(&v.people, &hers.body, &v.ancestry).signing_people_in(signs_in, hers.id(), &no_ends);
        SignerProves::of(whom_signer_proves(&v.people, &v.rooting, &seen), || Refusal::new(words::SIGNER_UNKNOWN, "the signer proves nobody"))
    };
    assert_eq!(answer(Some(here)), SignerProves::Person { actor: member, by: HowProved::MachineWord, owner_grade: false });
    let (history, chain) = (v.ancestry.ancestors(&hers.id()), no_chain());
    for without_the_power in [None, Some(id("a rented node"))] {
        let mut part = v.part.clone();
        let refused = fold_act_proved(&mut part, &hers, &answer(without_the_power), &v.handed(&history, &chain));
        assert_eq!((refused.map_err(|r| r.word), &part), (Err(words::SIGNER_UNKNOWN), &v.part));
    }
    let mut part = v.part.clone();
    fold_act_proved(&mut part, &hers, &answer(Some(here)), &v.handed(&history, &chain)).expect("her give folds");
    assert_eq!(part.grant(&grant_of(&hers)).map(|(g, _)| g.giver), Some(Giver::Person(member)));
}

#[path = "tests_owning.rs"]
mod owning;
