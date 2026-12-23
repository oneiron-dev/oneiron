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
        let seen = SignerSeen::of(&v.people, &hers, &v.ancestry).signing_people_in(signs_in, &no_ends);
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

// Guards against a sign-in by an Owner making new Owners.
#[test]
fn a_sign_in_by_an_owner_makes_no_new_owner() {
    let mut v = log();
    let (bob, carol) = (v.person("bob"), v.holder("carol"));
    let made = v.give("alice", v.holder("bob"), Some(roles::OWNER), &[], vec![v.root]);
    let act = v.sign("host", act_kinds::GIVE, give_of(carol, Some(roles::OWNER), &[]), vec![made.id()]);
    v.ancestry.add(&act);
    let mut part = v.part.clone();
    assert_eq!(fold_proved(&v, &mut part, &act, &by_sign_in(bob)), Err(words::OWNER_KEY_REQUIRED));
    assert_eq!(part, v.part);
}

// Guards against a sign-in giving away the power to sign people in.
#[test]
fn giving_the_power_to_sign_people_in_is_an_owning_act() {
    let mut v = log();
    let bob = v.person("bob");
    let made = v.give("alice", v.holder("bob"), Some(roles::OWNER), &[], vec![v.root]);
    let act = v.sign("host", act_kinds::GIVE, give_of(Holder::machine(id("machine a")), None, &[powers::SIGN_PEOPLE_IN]), vec![made.id()]);
    v.ancestry.add(&act);
    let mut part = v.part.clone();
    assert_eq!(fold_proved(&v, &mut part, &act, &by_sign_in(bob)), Err(words::OWNER_KEY_REQUIRED));
    assert_eq!(part, v.part);
}

#[path = "tests_owning.rs"]
mod owning;
