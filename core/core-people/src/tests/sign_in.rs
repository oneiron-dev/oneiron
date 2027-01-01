//! T23 distinguishes a proved account from the stronger authority of an owner key.

use super::*;
use crate::invitee::*;
use core_base::register::Name;
use core_vault::Ancestry;

pub(super) const SECRET: [u8; 32] = [42; 32];

pub(super) fn subject(name: &str) -> Id {
    Id::of(P, &[b"account", name.as_bytes()])
}

/// A hosted vault with an invitation by link that asks for the invitee's account. Its first Owner
/// holds no key, so our host co-signs the terms for them.
pub(super) fn hosted_with_account_invitation() -> (Vault, KeyHandle, InvitationId) {
    let (mut v, hh) = start_b();
    let id = v.invite_link(&hh, ProofAsked::Account, None);
    (v, hh, id)
}

pub(super) fn hosted_member() -> (Vault, KeyHandle, PersonId, SignedAct) {
    let (mut v, host, id) = hosted_with_account_invitation();
    let (draft, proved) = account_accept(&v, id);
    let act = v.land_account(&host, draft, &proved);
    (v, host, proved.person, act)
}

/// The Gate's challenge on the machine `here`, for this vault.
pub(super) fn challenge_here(v: &Vault) -> Challenge {
    Challenge { vault: Some(v.w.vault), machine: machine("here"), nonce: [9; 32], at: Moment(20) }
}

/// What the invitee's side presents: the invitation, the link's secret and the account.
pub(super) fn presented(id: InvitationId, account: &str) -> PresentedAccount {
    PresentedAccount { invitation: id, secret: SECRET, subject: subject(account) }
}

/// The invitee's side of an accept by account at the machine `here`: proved by the secret and the
/// account, and the draft that machine signs.
pub(super) fn account_accept(v: &Vault, id: InvitationId) -> (ActDraft, ProvedAccountInvitee) {
    let proved = prove_invitee_by_account(&v.store.snapshot(), &presented(id, "member"), &challenge_here(v)).unwrap();
    (account_accept_draft(&v.store.snapshot(), &proved, SECRET).unwrap(), proved)
}

impl Vault {
    fn link(&mut self, kind: PersonKind, invitee_key: Option<PublicKey>) -> LinkInvite {
        LinkInvite {
            inviter: self.first, kind, label: "someone".into(), machine: machine("here"),
            now: Moment(10), lasts: 1_000, nonce: self.w.next_nonce(), secret: SECRET,
            invitee_key, vault: Some(self.w.vault),
        }
    }

    pub(super) fn invite_link(&mut self, cosigner: &KeyHandle, proof: ProofAsked, agent_key: Option<PublicKey>) -> InvitationId {
        let kind = if agent_key.is_some() { PersonKind::Agent } else { PersonKind::Human };
        let args = self.link(kind, agent_key);
        let draft = invite_by_link(&self.part, args).unwrap();
        let (draft, purpose) = match proof {
            ProofAsked::Account => (draft.asking_account().unwrap(), PURPOSE_INVITER_ADMISSION_BY_ACCOUNT),
            ProofAsked::Key => (draft, PURPOSE_INVITER_ADMISSION),
        };
        let id = draft.invitation.id;
        let message = draft.terms.as_ref().unwrap().message();
        let signed = (self.w.ks.public(cosigner).unwrap(), self.w.ks.sign(cosigner, purpose, &message).unwrap());
        let batch = draft.batch(&self.part, &self.rooting, Some(signed), place()).unwrap();
        apply(&mut self.wh, batch).unwrap();
        id
    }

    /// What the Gate hands when the machine `here`, which holds the power to sign people in, signed.
    pub(super) fn signed_in_here(&self) -> Handed {
        Handed { signs_people_in: Some(machine("here")), ..self.with_power() }
    }
    /// An act of `machine`'s key made for `actor`, written after `parents`.
    pub(super) fn act_for(&mut self, machine: &KeyHandle, actor: PersonId, parents: Vec<core_vault::ActId>) -> SignedAct {
        self.w.actor = Some(actor);
        let act = self.w.sign_after(machine, ActDraft::of(Name::new("grant.give"), &1u8), parents, 30);
        self.w.actor = None;
        act
    }
    pub(super) fn sign_accept(&mut self, by: &KeyHandle, draft: ActDraft, actor: PersonId) -> SignedAct {
        self.w.actor = Some(actor);
        let act = self.w.sign(by, draft, 20);
        self.w.actor = None;
        act
    }

    pub(super) fn land_account(&mut self, by: &KeyHandle, draft: ActDraft, proved: &ProvedAccountInvitee) -> SignedAct {
        let act = self.sign_accept(by, draft, proved.person);
        let rows = accept_by_account(&self.store.snapshot(), proved, Some(act.clone()), machine("here"), Moment(20), place()).unwrap();
        let here = self.signed_in_here();
        fold_act(&mut self.part, &act, &here).unwrap();
        apply(&mut self.wh, rows.batch).unwrap();
        act
    }
}

/// People's answer for `act`, when the Gate says its signer is the key of `signs_in`, a machine
/// that holds the power to sign people in (or of no such machine).
fn proves(v: &Vault, act: &SignedAct, ancestry: &Ancestry, signs_in: Option<Id>) -> Option<SignerProves> {
    whom_signer_proves(&v.part, &v.rooting, &SignerSeen::of(&v.part, &act, ancestry).signing_people_in(signs_in, &BTreeMap::new()))
}

#[test]
fn t23_an_owner_is_not_made_by_an_account_and_an_owner_by_sign_in_alone_is_asked_for_a_key() {
    // An invitation to be an Owner asks for a key: the accept by account that the same commit
    // would make an Owner counts for nothing.
    let (mut v, hh, id) = hosted_with_account_invitation();
    let as_owner = Handed { person_is_owner: true, ..v.signed_in_here() };
    let (draft, proof) = account_accept(&v, id);
    let act = v.sign_accept(&hh, draft, proof.person);
    assert_eq!(word(fold_act(&mut v.part.clone(), &act, &as_owner)), words::NOT_AN_OWNER_KEY);
    // The first Owner by sign-in alone: proved by the machine's word. A rule that asks for more
    // than a sign-in refuses it on a hosted vault, with the word that names the Owner's key.
    let host = v.w.ks.public(&hh).unwrap();
    let by_sign_in = whom_signer_proves(&v.part, &v.rooting, &SignerSeen::key_now(host)).unwrap();
    assert_eq!((by_sign_in.person, by_sign_in.how(), by_sign_in.how().says()), (v.first, HowProved::MachineWord, "proved by the machine's word"));
    assert_eq!(word(asks_more_than_a_sign_in(&v.rooting, by_sign_in.how())), words::OWNER_KEY_ASKED);
    let ch = challenge(42);
    let caller = prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap();
    assert_eq!(word(asks_more_than_a_sign_in(&v.rooting, caller.how())), words::OWNER_KEY_ASKED);
    // With the Owner's key on a device, or their kit, the same rule lets the act through.
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    let by_key = whom_signer_proves(&v.part, &v.rooting, &SignerSeen::key_now(v.w.ks.public(&dh).unwrap())).unwrap();
    assert_eq!(by_key.how(), HowProved::OwnKey);
    asks_more_than_a_sign_in(&v.rooting, by_key.how()).unwrap();
    asks_more_than_a_sign_in(&v.rooting, HowProved::Kit).unwrap();
    // What the recovery box releases after a sign-in is no key of the person's own.
    let boxed = prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&rh, &ch)).unwrap();
    assert_eq!(boxed.how(), HowProved::MachineWord);
    // After the first owner key the sign-in still proves the Owner for use, never for owning.
    let caller = prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap();
    assert_eq!((caller.how(), caller.owner_grade), (HowProved::MachineWord, false));
    // Nothing changes on a person's own machines: with no root, or the Owner's own root, the
    // machine's word is asked for nothing more.
    asks_more_than_a_sign_in(&Rooting::None, HowProved::MachineWord).unwrap();
    asks_more_than_a_sign_in(&Rooting::SelfHosted { root: host }, HowProved::MachineWord).unwrap();
}

// Guards against a machine without the power to sign people in, or a different machine, admitting an invitee by account.
#[test]
fn an_accept_by_account_counts_only_from_the_named_signing_machine() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let (draft, proof) = account_accept(&v, id);
    let act = v.sign_accept(&hh, draft, proof.person);
    for signs_people_in in [None, Some(machine("rented"))] {
        let h = Handed { signs_people_in, ..v.with_power() };
        let before = v.part.clone();
        assert_eq!(word(fold_act(&mut v.part, &act, &h)), words::NOT_SIGNED_IN_HERE);
        assert_eq!(v.part, before);
    }
    let here = v.signed_in_here();
    fold_act(&mut v.part, &act, &here).unwrap();
}

// Guards against the host's word for one person counting for an act about another, putting the victim out.
#[test]
fn our_hosts_word_for_one_person_vouches_for_no_act_about_another() {
    let (mut v, hh, member, _) = hosted_member();
    let other = v.invite_and_accept(&hh, PersonKind::Human);
    let h = v.handed();
    let leave = || ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: member, how: PutOutHow::Leave });
    v.w.actor = Some(other);
    assert_eq!(word(v.fold(&hh, leave(), &h)), words::SIGNER_LACKS_POWER);
    v.w.actor = Some(member);
    v.fold(&hh, leave(), &h).unwrap();
    assert!(!v.part.is_in(&member));
}

// Guards against a named-key invitation being admitted by an account sign-in instead.
#[test]
fn an_invitation_that_names_its_invitees_key_cannot_be_switched_to_asking_for_an_account() {
    let (mut v, _hh) = start_b();
    let (_, named) = v.w.key();
    let args = v.link(PersonKind::Human, Some(named));
    let named_invite = invite_by_link(&v.part, args.clone()).unwrap();
    assert_eq!(named_invite.terms.as_ref().unwrap().invitee_key, Some(named));
    assert_eq!(word(named_invite.asking_account()), words::OTHER_PROOF_ASKED);
    // The same invitation asking for no named key can be switched to an account.
    let unnamed = invite_by_link(&v.part, LinkInvite { invitee_key: None, ..args }).unwrap();
    assert!(unnamed.asking_account().is_ok());
}

#[path = "sign_in_mend.rs"]
mod mend;
