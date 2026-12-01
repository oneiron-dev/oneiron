//! Tests of card T23 as the owner ruled it on 1 Dec 2026: a member proved by a sign-in alone on a
//! vault whose root machine signs people in, and how an actor was proved, for a rule that asks
//! for more than a sign-in. Each proves a promise of PE-12 or PE-13, or a door.

use super::*;
use crate::invitee::*;
use core_base::register::Name;
use core_vault::Ancestry;

const SECRET: [u8; 32] = [42; 32];

fn subject(name: &str) -> Id {
    Id::of(P, &[b"account", name.as_bytes()])
}

/// A hosted vault with an invitation by link that asks for the invitee's account. Its first Owner
/// holds no key, so our host co-signs the terms for them.
pub(super) fn hosted_with_account_invitation() -> (Vault, KeyHandle, InvitationId) {
    let (mut v, hh) = start_b();
    let id = v.invite_asking_account(&hh, ProofAsked::Account);
    (v, hh, id)
}

/// The invitee's side of an accept by account at the machine `here`: proved by the secret and the
/// account, and the draft that machine signs.
pub(super) fn account_accept(v: &Vault, id: InvitationId) -> (ActDraft, ProvedAccountInvitee) {
    let ch = Challenge { vault: Some(v.w.vault), machine: machine("here"), nonce: [9; 32], at: Moment(20) };
    let presented = PresentedAccount { invitation: id, secret: SECRET, subject: subject("member") };
    let proved = prove_invitee_by_account(&v.store.snapshot(), &presented, &ch).unwrap();
    (account_accept_draft(&v.store.snapshot(), &proved, SECRET).unwrap(), proved)
}

impl Vault {
    /// Invites by a link that asks for an account, on `machine("here")` at 10, for 1,000. The
    /// co-signer signs the terms for the proof `signed_for`.
    fn invite_asking_account(&mut self, cosigner: &KeyHandle, signed_for: ProofAsked) -> InvitationId {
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
    fn signed_in_here(&self) -> Handed {
        Handed { signs_people_in: Some(machine("here")), ..self.with_power() }
    }
    /// An act of `machine`'s key made for `actor`, written after `parents`.
    fn act_for(&mut self, machine: &KeyHandle, actor: PersonId, parents: Vec<core_vault::ActId>) -> SignedAct {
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
    fn accept_with_account(&mut self, by: &KeyHandle, id: InvitationId, h: &Handed) -> Result<(PersonId, SignedAct), Refusal> {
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
    whom_signer_proves(&v.part, &v.rooting, &SignerSeen::of(&v.part, &act.body, ancestry).signing_people_in(signs_in))
}

#[test]
fn t23_a_member_with_an_account_and_no_key_is_proved_by_the_machines_word() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    // The accept let the person in, bound the account and no key (PE-13), and spent the invitation.
    assert!(v.part.is_in(&member) && v.part.keys_of(&member).is_empty() && v.part.invitation_spent(&id));
    assert_eq!(v.part.account_of(&member), Some(&AccountBound { machine: machine("here"), subject: subject("member"), by: Some(accept.id()) }));
    assert_eq!(read_invitation(&v.store.snapshot(), &id).unwrap().0.state, InvitationState::Accepted);
    // An act the machine signs for the member, written after the accept, is the member's.
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let ancestry = Ancestry::of([&accept, &hers]);
    let proved = proves(&v, &hers, &ancestry, Some(machine("here"))).expect("the machine's word proves her");
    assert_eq!((proved.person, proved.by, proved.how(), proved.owner_grade()), (member, ProvedBy::HostedSignIn, HowProved::MachineWord, false));
    // The receipt says a sign-in and never a key.
    assert_eq!(proved.how().says(), "proved by the machine's word");
    assert!(!proved.how().says().contains("key"));
    // As a caller she signs in on our host, for use.
    let ch = challenge(40);
    let caller = prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, member, &ch)).unwrap();
    assert_eq!((caller.person, caller.kind, caller.how(), caller.owner_grade), (member, ProofKind::SignIn, HowProved::MachineWord, false));
    // Put out, the machine's word proves her no longer.
    let power = v.with_power();
    v.fold(&hh, ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: member, how: PutOutHow::Remove }), &power).unwrap();
    assert_eq!(proves(&v, &hers, &ancestry, Some(machine("here"))), None);
}

#[test]
fn t23_a_machine_without_the_power_to_sign_people_in_proves_nobody() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    // Signed by a machine that does not hold the power, or by a machine other than the one the
    // invitation names, the accept counts for nothing.
    let no_power = Handed { signs_people_in: None, ..v.with_power() };
    assert_eq!(word(v.account_accept_verdict(&hh, id, &no_power)), words::NOT_SIGNED_IN_HERE);
    let elsewhere = Handed { signs_people_in: Some(machine("rented")), ..v.with_power() };
    assert_eq!(word(v.account_accept_verdict(&hh, id, &elsewhere)), words::NOT_SIGNED_IN_HERE);
    let here = v.signed_in_here();
    let (member, accept) = v.accept_with_account(&hh, id, &here).unwrap();
    let hers = v.act_for(&hh, member, vec![accept.id()]);
    let ancestry = Ancestry::of([&accept, &hers]);
    // The same act, from a machine that holds no power to sign people in, or that holds it and is
    // not the machine her record binds the account at.
    assert_eq!(proves(&v, &hers, &ancestry, None), None);
    assert_eq!(proves(&v, &hers, &ancestry, Some(machine("rented"))), None);
    // An act that had not seen the accept is not hers; nor is one that names nobody, or the
    // machine's act for a person whose record binds no account.
    let unseen = v.act_for(&hh, member, vec![]);
    assert_eq!(proves(&v, &unseen, &ancestry, Some(machine("here"))), None);
    let keyed = v.invite_and_accept(&hh, v.first, PersonKind::Human);
    let for_keyed = v.act_for(&hh, keyed, vec![accept.id()]);
    assert_eq!(proves(&v, &for_keyed, &ancestry, Some(machine("here"))), None);
    let ch = challenge(41);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, keyed, &ch))), words::NOT_SIGNED_IN_HERE);
    // A key proves its own person and no other: a member's key that names another actor proves nobody.
    let h = v.handed();
    let (kh, _) = v.enrol(&hh, keyed, KeyClass::Device, &h).unwrap();
    v.fold(&kh, bind_own_key(&v.part, keyed, v.w.ks.public(&kh).unwrap()).unwrap(), &h).unwrap();
    let as_another = v.act_for(&kh, member, vec![]);
    let now = SignerSeen { at: At::Now, ..SignerSeen::of(&v.part, &as_another.body, &ancestry) };
    assert_eq!(whom_signer_proves(&v.part, &v.rooting, &now), None);
}

#[test]
fn t23_an_invitation_asks_for_one_proof_and_the_inviters_yes_is_for_that_proof() {
    // A yes the inviter signed for a key admits no account: the row is refused at the invite.
    let (mut v, hh) = start_b();
    let nonce = v.w.next_nonce();
    let args = LinkInvite { inviter: v.first, kind: PersonKind::Human, label: "someone".into(), machine: machine("here"), now: Moment(10), lasts: 1_000, nonce, secret: SECRET, invitee_key: None, vault: Some(v.w.vault) };
    let d = invite_by_link(&v.part, args.clone()).unwrap().asking_account().unwrap();
    let for_a_key = (v.w.ks.public(&hh).unwrap(), v.w.ks.sign(&hh, PURPOSE_INVITER_ADMISSION, &d.terms.clone().unwrap().message()).unwrap());
    assert_eq!(word(d.batch(&v.part, &v.rooting, Some(for_a_key), place())), words::BAD_PROOF);
    // An invitation that names its invitee's key asks for that key.
    let (_, named) = v.w.key();
    assert_eq!(word(invite_by_link(&v.part, LinkInvite { invitee_key: Some(named), ..args }).unwrap().asking_account()), words::OTHER_PROOF_ASKED);
    // An invitation that asks for an account takes no key, and one that asks for a key no account.
    let (mut v, _, id) = hosted_with_account_invitation();
    let ch = Challenge { vault: Some(v.w.vault), machine: machine("here"), nonce: [9; 32], at: Moment(20) };
    let (kh, key) = v.w.key();
    let signature = v.w.ks.sign(&kh, PURPOSE_INVITEE_PROOF, &invitee_message(&ch, &id)).unwrap();
    let with_key = PresentedInvitee { invitation: id, secret: SECRET, key, signature };
    assert_eq!(word(prove_invitee(&v.store.snapshot(), &with_key, &ch)), words::OTHER_PROOF_ASKED);
    let wrong_secret = PresentedAccount { invitation: id, secret: [7; 32], subject: subject("member") };
    assert_eq!(word(prove_invitee_by_account(&v.store.snapshot(), &wrong_secret, &ch)), words::INVITATION_SECRET_WRONG);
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

#[test]
fn t23_in_start_c_an_invitee_with_an_account_is_proved_from_the_rows() {
    // Before a root the accept is rows: the person's row keeps the account, and the part made
    // from the rows binds it at this machine.
    let mut v = Vault::first_commit();
    let nonce = v.w.next_nonce();
    let args = LinkInvite { inviter: v.first, kind: PersonKind::Human, label: "someone".into(), machine: machine("here"), now: Moment(10), lasts: 1_000, nonce, secret: SECRET, invitee_key: None, vault: None };
    let d = invite_by_link(&v.part, args).unwrap().asking_account().unwrap();
    let id = d.invitation.id;
    apply(&mut v.wh, d.batch(&v.part, &v.rooting, None, place()).unwrap()).unwrap();
    let ch = Challenge { vault: None, machine: machine("here"), nonce: [9; 32], at: Moment(20) };
    let proved = prove_invitee_by_account(&v.store.snapshot(), &PresentedAccount { invitation: id, secret: SECRET, subject: subject("member") }, &ch).unwrap();
    let accepted = accept_by_account(&v.store.snapshot(), &proved, None, machine("here"), Moment(20), place()).unwrap();
    apply(&mut v.wh, accepted.batch).unwrap();
    let part = part_from_rows(&v.store.snapshot());
    assert!(part.is_in(&proved.person));
    assert_eq!(part.account_of(&proved.person), Some(&AccountBound { machine: machine("here"), subject: subject("member"), by: None }));
}

#[test]
fn t23_our_hosts_word_for_one_person_vouches_for_no_act_about_another() {
    let (mut v, hh, id) = hosted_with_account_invitation();
    let here = v.signed_in_here();
    let (member, _) = v.accept_with_account(&hh, id, &here).unwrap();
    let other = v.invite_and_accept(&hh, v.first, PersonKind::Human);
    let h = v.handed();
    // A key the roster holds for a person is never a machine's word, whatever the Gate hands in:
    // signed by another member's key, an act made for the member with the account is nobody's.
    let (kh, _) = v.enrol(&hh, other, KeyClass::Device, &h).unwrap();
    let by_a_persons_key = v.act_for(&kh, member, vec![]);
    let by_the_machine = v.act_for(&hh, member, vec![]);
    let ancestry = Ancestry::new();
    let handed = |act: &SignedAct| {
        let seen = SignerSeen { at: At::Now, ..SignerSeen::of(&v.part, &act.body, &ancestry) }.signing_people_in(Some(machine("here")));
        whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| p.person)
    };
    assert_eq!((handed(&by_a_persons_key), handed(&by_the_machine)), (None, Some(member)));
    // Our host signs a Leave for a member who signed in. Named for another actor, the same Leave
    // counts for nothing: the frame says for whom the machine spoke.
    let leave = || ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: member, how: PutOutHow::Leave });
    v.w.actor = Some(other);
    assert_eq!(word(v.fold(&hh, leave(), &h)), words::SIGNER_LACKS_POWER);
    v.w.actor = Some(member);
    v.fold(&hh, leave(), &h).unwrap();
    assert!(!v.part.is_in(&member));
}
