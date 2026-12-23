//! Tests of card T23 as the owner ruled it on 1 Dec 2026: a member proved by a sign-in alone on a
//! vault whose root machine signs people in, and how an actor was proved, for a rule that asks
//! for more than a sign-in. Each proves a promise of PE-12 or PE-13, or a door.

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
    let id = v.invite_asking_account(&hh, ProofAsked::Account);
    (v, hh, id)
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
    /// Invites by a link that asks for an account, on `machine("here")` at 10, for 1,000. The
    /// co-signer signs the terms for the proof `signed_for`.
    pub(super) fn invite_asking_account(&mut self, cosigner: &KeyHandle, signed_for: ProofAsked) -> InvitationId {
        let nonce = self.w.next_nonce();
        let args = LinkInvite {
            inviter: self.first,
            kind: PersonKind::Human,
            label: "someone".into(),
            machine: machine("here"),
            now: Moment(10),
            lasts: 1_000,
            nonce,
            secret: SECRET,
            invitee_key: None,
            vault: Some(self.w.vault),
        };
        let d = invite_by_link(&self.part, args).unwrap().asking_account().unwrap();
        let (id, terms) = (d.invitation.id, d.terms.clone().unwrap());
        let cosign = (self.w.ks.public(cosigner).unwrap(), self.w.ks.sign(cosigner, signed_for.purpose(), &terms.message()).unwrap());
        apply(&mut self.wh, d.batch(&self.part, &self.rooting, Some(cosign), place()).unwrap()).unwrap();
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
    /// The verdict alone on the accept by account signed by `by` for the invitee: folded with `h`
    /// into a copy of the part.
    fn account_accept_verdict(&mut self, by: &KeyHandle, id: InvitationId, h: &Handed) -> Result<(), Refusal> {
        let (draft, proved) = account_accept(self, id);
        self.w.actor = Some(proved.person);
        let act = self.w.sign(by, draft, 20);
        self.w.actor = None;
        fold_act(&mut self.part.clone(), &act, h)
    }
    /// The accept by account, signed by `by` for the invitee and folded with `h`; then its rows.
    pub(super) fn accept_with_account(&mut self, by: &KeyHandle, id: InvitationId, h: &Handed) -> Result<(PersonId, SignedAct), Refusal> {
        let (draft, proved) = account_accept(self, id);
        self.w.actor = Some(proved.person);
        let act = self.w.sign(by, draft, 20);
        self.w.actor = None;
        let accepted = accept_by_account(&self.store.snapshot(), &proved, Some(act.clone()), machine("here"), Moment(20), place())?;
        fold_act(&mut self.part, &act, h)?;
        apply(&mut self.wh, accepted.batch)?;
        Ok((proved.person, act))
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
    assert_eq!(word(v.account_accept_verdict(&hh, id, &as_owner)), words::NOT_AN_OWNER_KEY);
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
    assert!(v.account_accept_verdict(&hh, id, &v.signed_in_here()).is_ok());
    let no_power = Handed { signs_people_in: None, ..v.with_power() };
    assert_eq!(word(v.account_accept_verdict(&hh, id, &no_power)), words::NOT_SIGNED_IN_HERE);
    let elsewhere = Handed { signs_people_in: Some(machine("rented")), ..v.with_power() };
    assert_eq!(word(v.account_accept_verdict(&hh, id, &elsewhere)), words::NOT_SIGNED_IN_HERE);
}

// Guards against the host's word for one person counting for an act about another, putting the victim out.
#[test]
fn our_hosts_word_for_one_person_vouches_for_no_act_about_another() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    let other = v.invite_and_accept(&hh, v.first, PersonKind::Human);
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
    let args = LinkInvite {
        inviter: v.first,
        kind: PersonKind::Human,
        label: "someone".into(),
        machine: machine("here"),
        now: Moment(10),
        lasts: 1_000,
        nonce: v.w.next_nonce(),
        secret: SECRET,
        invitee_key: Some(named),
        vault: Some(v.w.vault),
    };
    let named_invite = invite_by_link(&v.part, args.clone()).unwrap();
    assert_eq!(named_invite.terms.as_ref().unwrap().invitee_key, Some(named));
    assert_eq!(word(named_invite.asking_account()), words::OTHER_PROOF_ASKED);
    // The same invitation asking for no named key can be switched to an account.
    let unnamed = invite_by_link(&v.part, LinkInvite { invitee_key: None, ..args }).unwrap();
    assert!(unnamed.asking_account().is_ok());
}

#[path = "sign_in_mend.rs"]
mod mend;

#[path = "sign_in_whole.rs"]
mod whole;
