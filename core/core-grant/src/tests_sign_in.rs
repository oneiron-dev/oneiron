use super::*;
use crate::role_table::powers;
use core_people::HowProved;

fn give_of(to: Holder, role: Option<Name>, powers: &[Name]) -> Vec<u8> {
    payload(&Give::new(to, role, set(powers), Reach::Vault, GrantKind::Ordinary))
}

impl HostedVault {
    fn sign_for(&mut self, actor: PersonId, d: ActDraft) -> SignedAct {
        self.seq += 1;
        let body = d.body_for(actor, Some(VaultId::of(&[VAULT])), self.host_key, self.seq, self.tip.clone(), Moment(10));
        let act = SignedAct::sign(body, &self.ks, &self.host).expect("our host's key signs");
        self.ancestry.add(&act);
        self.tip = vec![act.id()];
        act
    }
}

fn hosted_with_a_member_by_account() -> (HostedVault, PersonId, Id) {
    use core_people::invitee::{InvitationTerms, InviteeAcceptedByAccount, InviterAdmission, ProofAsked, secret_commitment};
    use core_people::InvitationId;
    let mut v = HostedVault::new();
    let (host, here, vault) = (v.host, id("the root machine"), Some(VaultId::of(&[VAULT])));
    let (invitation, member, secret) = (InvitationId::of(&[b"invitation"]), PersonId::of(&[b"member"]), [5u8; 32]);
    let terms = InvitationTerms { vault, invitation, person: member, kind: PersonKind::Human, inviter: v.first, machine: here, ends_at: Moment(1_000), secret: secret_commitment(&invitation, &secret), invitee_key: None };
    let signature = v.ks.sign(&host, ProofAsked::Account.purpose(), &terms.message()).expect("our host signs the terms");
    let accepted = InviteeAcceptedByAccount { admission: InviterAdmission { terms, key: v.host_key, signature }, secret, subject: id("her account") };
    let accept = v.sign_for(member, ActDraft::of(core_people::acts::KIND_INVITEE_ACCEPTED_BY_ACCOUNT, &accepted));
    let handed = core_people::Handed { power: core_people::Power::Holds, signs_people_in: Some(here), ..core_people::Handed::new(v.rooting, Moment(0)) };
    core_people::fold_act(&mut v.people, &accept, &handed).expect("the accept by account folds");
    (v, member, here)
}

#[test]
fn t23_peoples_answer_for_a_signed_in_member_is_the_actor_grant_judges() {
    use core_people::{SignerSeen, whom_signer_proves};
    let (mut v, member, here) = hosted_with_a_member_by_account();
    let host = v.host;
    let hold = Name::new("machine.hold");
    let held = v.give_act(&host, Holder::person(member), &[powers::GIVE, hold.clone()]);
    v.fold_handed(&held).expect("the Owner's give folds");
    let give = Give::new(Holder::machine(id("machine b")), None, set(&[hold]), Reach::Vault, GrantKind::Ordinary);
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

fn requires_owner_key(give: impl FnOnce(&Vault) -> Vec<u8>) {
    let mut v = Vault::new(&["alice", "bob", "carol", "host"]);
    let made = v.give_after("alice", v.holder("bob"), Some(roles::OWNER), &[], v.first.id());
    let act = v.sign_after("host", act_kinds::GIVE, give(&v), made.id());
    let proves = SignerProves::Person { actor: v.person("bob"), by: HowProved::MachineWord, owner_grade: false };
    let handed = Handed {
        people: &v.people,
        role_table: &v.table,
        chain: &no_chain(),
        history: &v.ancestry.ancestors(&act.id()),
        rooting: Rooting::None,
    };
    let mut part = v.part.clone();
    let denial = fold_act_proved(&mut part, &act, &proves, &handed).unwrap_err();
    assert_eq!(denial.word, words::OWNER_KEY_REQUIRED);
    assert_eq!(part, v.part);
}

#[test]
fn a_sign_in_by_an_owner_makes_no_new_owner() {
    requires_owner_key(|v| give_of(v.holder("carol"), Some(roles::OWNER), &[]));
}

#[test]
fn giving_the_power_to_sign_people_in_is_an_owning_act() {
    requires_owner_key(|_| give_of(Holder::machine(id("machine a")), None, &[powers::SIGN_PEOPLE_IN]));
}

#[path = "tests_owning.rs"]
mod owning;
