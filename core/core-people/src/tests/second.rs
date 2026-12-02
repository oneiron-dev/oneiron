//! Tests of the second pass: the invitee's proof and accept in one act; who must sign each kind;
//! each key's start and end on two branches; the first person as an agent; the owner key that
//! is the root; a second person with no root.

use super::*;
use crate::invitee::*;
use crate::signer::{Signer, signer_for, signer_of};
use core_base::register::Name;
use core_vault::{ActId, Ancestry};
use std::collections::BTreeMap;

const SECRET: [u8; 32] = [42; 32];

fn ch_at(vault: VaultId, at: u64, on: &str) -> Challenge {
    Challenge { vault: Some(vault), machine: machine(on), nonce: [9; 32], at: Moment(at) }
}

fn link(v: &Vault, inviter: PersonId, kind: PersonKind, invitee_key: Option<PublicKey>, nonce: [u8; 32]) -> LinkInvite {
    LinkInvite {
        inviter,
        kind,
        label: "someone".into(),
        machine: machine("here"),
        now: Moment(10),
        lasts: 1_000,
        nonce,
        secret: SECRET,
        invitee_key,
        vault: (v.rooting != Rooting::None).then_some(v.w.vault),
    }
}

impl Vault {
    /// Invites by a link on `machine("here")` at 10, for 1,000; `cosigner` signs the terms in a
    /// rooted vault.
    fn invite_by_link(&mut self, cosigner: &KeyHandle, inviter: PersonId, kind: PersonKind, invitee_key: Option<PublicKey>) -> InvitationId {
        let nonce = self.w.next_nonce();
        let d = invite_by_link(&self.part, link(self, inviter, kind, invitee_key, nonce)).unwrap();
        let id = d.invitation.id;
        let cosign = d.terms.as_ref().map(|t| {
            (self.w.ks.public(cosigner).unwrap(), self.w.ks.sign(cosigner, PURPOSE_INVITER_ADMISSION, &t.message()).unwrap())
        });
        apply(&mut self.wh, d.batch(&self.part, &self.rooting, cosign, place()).unwrap()).unwrap();
        id
    }
    fn present(&self, h: &KeyHandle, id: InvitationId, secret: [u8; 32], ch: &Challenge) -> PresentedInvitee {
        let signature = self.w.ks.sign(h, PURPOSE_INVITEE_PROOF, &invitee_message(ch, &id)).unwrap();
        PresentedInvitee { invitation: id, secret, key: self.w.ks.public(h).unwrap(), signature }
    }
    /// The invitee's side (prove, sign the accept with the new key) and the Gate's (fold ahead
    /// with `h`, then apply), at 20 on `machine("here")`.
    fn accept_as_invitee(&mut self, invitee: &KeyHandle, id: InvitationId, h: &Handed) -> Result<(PersonId, Option<SignedAct>), Refusal> {
        let ch = Challenge { vault: Some(self.w.vault), machine: machine("here"), nonce: self.w.next_nonce(), at: Moment(20) };
        let proved = prove_invitee(&self.store.snapshot(), &self.present(invitee, id, SECRET, &ch), &ch)?;
        let act = match self.rooting {
            Rooting::None => None,
            _ => {
                let d = invitee_accept_draft(&self.store.snapshot(), &proved, SECRET, KeyClass::Device)?;
                Some(self.w.sign(invitee, d, 20))
            }
        };
        let acc = accept_by_invitee(&self.store.snapshot(), &proved, act.clone(), machine("here"), Moment(20), place())?;
        let mut part = self.part.clone();
        if let Some(a) = &acc.admission {
            fold_act(&mut part, a, h)?;
        }
        apply(&mut self.wh, acc.batch)?;
        self.part = if self.rooting == Rooting::None { part_from_rows(&self.store.snapshot()) } else { part };
        Ok((acc.person, act))
    }
}

// ---------------------------------------------------------------------------------------------
// 1. The proof of an invitee, and the accept in one act
// ---------------------------------------------------------------------------------------------

#[test]
fn an_invitee_with_the_links_secret_and_a_new_key_is_in_after_one_act() {
    let (mut v, oh, _) = start_a();
    let id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
    let (row, _) = read_invitation(&v.store.snapshot(), &id).unwrap();
    let proof = row.proof.clone().unwrap();
    assert_eq!(proof.secret, secret_commitment(&id, &SECRET), "the row keeps a commitment, never the secret");
    assert!(proof.admission.as_ref().unwrap().verifies());
    let (nh, nk) = v.w.key();
    let before = v.part.clone();
    let h = v.with_power();
    let (person, act) = v.accept_as_invitee(&nh, id, &h).unwrap();
    let act = act.unwrap();
    assert_eq!((act.body.kind.clone(), act.body.signer), (KIND_INVITEE_ACCEPTED, nk), "one act, signed by the invitee's new key");
    assert!(!before.is_in(&person) && v.part.is_in(&person));
    assert_eq!(v.part.person_of_key(&nk), Some(person), "admitted and bound in the same act");
    let ch = challenge(30);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&nh, &ch)).unwrap();
    assert_eq!((proved.person, proved.strength, proved.owner_grade), (person, Strength::Key, false));
    assert_eq!(read_person(&v.store.snapshot(), &person).unwrap().standing, Standing::In);
    assert_eq!(read_invitation(&v.store.snapshot(), &id).unwrap().0.state, invitation::InvitationState::Accepted);
    assert!(v.part.invitation_spent(&id));
    assert_eq!(v.part.key_standing_acts(&nk), (Some(act.id()), None));
    // What the Gate asks Grant about: the invitee is the person; the power is the inviter's.
    assert_eq!(person_about(&before, &act), Some(person));
    assert_eq!(power_judged_for(&before, &act), Some(v.first));
}

#[test]
fn an_invitees_accept_is_refused_with_its_word() {
    let (mut v, oh, _) = start_a();
    let id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
    let (nh, _) = v.w.key();
    let view = v.store.snapshot();
    let here = ch_at(v.w.vault, 20, "here");
    assert_eq!(word(prove_invitee(&view, &v.present(&nh, id, [1; 32], &here), &here)), words::INVITATION_SECRET_WRONG);
    let elsewhere = ch_at(v.w.vault, 20, "elsewhere");
    assert_eq!(word(prove_invitee(&view, &v.present(&nh, id, SECRET, &elsewhere), &elsewhere)), words::WRONG_MACHINE);
    let late = ch_at(v.w.vault, 1_010, "here");
    assert_eq!(word(prove_invitee(&view, &v.present(&nh, id, SECRET, &late), &late)), words::INVITATION_RAN_OUT);
    let other = ch_at(v.w.vault, 21, "here");
    assert_eq!(word(prove_invitee(&view, &v.present(&nh, id, SECRET, &other), &here)), words::BAD_PROOF);
    // An invitation of the first pass carries no link: no invitee can prove it.
    let nonce = v.w.next_nonce();
    let old = invite(&v.part, v.first, PersonKind::Human, "x", machine("here"), Moment(10), 1_000, nonce, true).unwrap();
    let old_id = old.invitation.id;
    let signed = v.w.sign(&oh, old.admission.clone().unwrap(), 10);
    apply(&mut v.wh, old.batch(Some(signed), place()).unwrap()).unwrap();
    let view = v.store.snapshot();
    assert_eq!(word(prove_invitee(&view, &v.present(&nh, old_id, SECRET, &here), &here)), words::NO_INVITEE_PROOF);
    // A second accept: closed at the move; and in the fold, spent, even with the secret the first
    // act showed and a key of the copier's own.
    let h = v.with_power();
    let (_, first) = v.accept_as_invitee(&nh, id, &h).unwrap();
    let (sh, sk) = v.w.key();
    let again = ch_at(v.w.vault, 25, "here");
    assert_eq!(word(prove_invitee(&v.store.snapshot(), &v.present(&sh, id, SECRET, &again), &again)), words::INVITATION_CLOSED);
    let copied = InviteeAccepted { key: sk, ..first.unwrap().read::<InviteeAccepted>().unwrap() };
    let replay = v.w.sign(&sh, ActDraft::of(KIND_INVITEE_ACCEPTED, &copied), 25);
    assert_eq!(word(fold_act(&mut v.part.clone(), &replay, &h)), words::INVITATION_CLOSED);
}

#[test]
fn the_fold_judges_an_invitees_accept_from_the_log_alone() {
    let (mut v, oh, rh) = start_a();
    let id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
    let (nh, nk) = v.w.key();
    let ch = ch_at(v.w.vault, 20, "here");
    let proved = prove_invitee(&v.store.snapshot(), &v.present(&nh, id, SECRET, &ch), &ch).unwrap();
    let d = invitee_accept_draft(&v.store.snapshot(), &proved, SECRET, KeyClass::Device).unwrap();
    let power = v.with_power();
    let judge = |part: &PeoplePart, act: &SignedAct, h: &Handed| fold_act(&mut part.clone(), act, h);
    let good = v.w.sign(&nh, d.clone(), 20);
    assert_eq!(word(judge(&v.part, &good, &v.handed())), words::SIGNER_LACKS_POWER, "the inviter's power, at the accept's parents");
    let after_end = v.w.sign(&nh, d.clone(), 1_010);
    assert_eq!(word(judge(&v.part, &after_end, &power)), words::INVITATION_RAN_OUT);
    let by_inviter = v.w.sign(&oh, d.clone(), 20);
    assert_eq!(word(judge(&v.part, &by_inviter, &power)), words::BINDING_NOT_SELF);
    let mut wrong = d.clone();
    let mut payload: InviteeAccepted = postcard::from_bytes(&wrong.payload).unwrap();
    payload.secret = [1; 32];
    wrong.payload = postcard::to_allocvec(&payload).unwrap();
    let wrong = v.w.sign(&nh, wrong, 20);
    assert_eq!(word(judge(&v.part, &wrong, &power)), words::INVITATION_SECRET_WRONG);
    let other_vault = SignedAct::sign(d.clone().body(Some(VaultId::of(&[b"other"])), nk, 1, vec![], Moment(20)), &v.w.ks, &nh).unwrap();
    assert_eq!(word(judge(&v.part, &other_vault, &power)), words::ADMISSION_MISMATCH);
    // Invited as an Owner, by an owner key: the first key is an owner's (PE-3).
    let as_owner = Handed { power: Power::Holds, ..v.as_owner() };
    let mut owner_part = v.part.clone();
    fold_act(&mut owner_part, &good, &as_owner).unwrap();
    assert!(owner_part.key_record(&nk).unwrap().owner_grade);
    // The inviter's key removed before the accept: its yes no longer stands.
    let ok = v.w.ks.public(&oh).unwrap();
    let removal = remove_key(&v.part, v.first, ok).unwrap();
    let h = v.as_owner();
    v.fold_kit(&rh, removal, &h).unwrap();
    assert_eq!(word(judge(&v.part, &good, &power)), words::NO_VOUCHER);
}

#[test]
fn the_inviter_signing_other_acts_between_invite_and_accept_changes_nothing() {
    let (mut f, oh, _) = Framed::start_a();
    let first = f.v.first;
    // The first pass: the admission signed at the invite takes the inviter's next number.
    let nonce = f.v.w.next_nonce();
    let old = invite(&f.v.part, first, PersonKind::Human, "old", machine("here"), Moment(10), 1_000, nonce, true).unwrap();
    let held_admission = f.sign(&oh, old.admission.clone().unwrap());
    // The second pass: the inviter's key signs the terms, which is no act.
    let id = f.v.invite_by_link(&oh, first, PersonKind::Human, None);
    let h = f.v.as_owner();
    for _ in 0..2 {
        let (nh, nk) = f.v.w.key();
        let poss = f.v.w.possession(&nh, first, KeyClass::Device);
        let d = enrol_key(&f.v.part, first, nk, KeyClass::Device, Some(poss)).unwrap();
        f.act(&oh, d, &h).unwrap();
    }
    let power = f.v.with_power();
    assert_eq!(word(f.land(&held_admission, &power)), core_vault::words::SEQUENCE_REUSED, "gate-j1-4, kept as it was");
    // The invitee's accept frames as its new key's first act, and counts.
    let (ih, ik) = f.v.w.key();
    let ch = ch_at(f.v.w.vault, 20, "here");
    let proved = prove_invitee(&f.v.store.snapshot(), &f.v.present(&ih, id, SECRET, &ch), &ch).unwrap();
    let act = f.sign(&ih, invitee_accept_draft(&f.v.store.snapshot(), &proved, SECRET, KeyClass::Device).unwrap());
    assert_eq!(act.body.seq, 1);
    let acc = accept_by_invitee(&f.v.store.snapshot(), &proved, Some(act.clone()), machine("here"), Moment(20), place()).unwrap();
    f.land(&act, &power).unwrap();
    apply(&mut f.v.wh, acc.batch).unwrap();
    assert_eq!(f.v.part.person_of_key(&ik), Some(acc.person));
}

/// Vault's frame over the vault's store: each act signed with its signer's next number over the
/// log's heads, framed and appended, then folded.
struct Framed {
    v: Vault,
    seqs: BTreeMap<PublicKey, u64>,
}

impl Framed {
    fn start_a() -> (Framed, KeyHandle, KeyHandle) {
        let mut v = Vault::first_commit();
        let (oh, ok) = v.w.key();
        let (rh, rk) = v.w.key();
        let chain = core_vault::start::start_a(&v.w.ks, &oh, [7; 32], Moment(1)).unwrap();
        v.w.vault = chain.vault();
        apply(&mut v.wh, core_vault::append(&v.store.snapshot(), chain.first()).unwrap().batch).unwrap();
        v.rooting = Rooting::SelfHosted { root: ok };
        let mut f = Framed { v, seqs: BTreeMap::from([(ok, 1)]) };
        let poss = f.v.w.possession(&rh, f.v.first, KeyClass::RecoveryRoot);
        let rows = std::mem::take(&mut f.v.part);
        let h = f.v.as_owner();
        for d in root_self_hosted_with_kit(&rows, ok, rk, f.v.w.kit(rk), poss).unwrap() {
            f.act(&oh, d, &h).unwrap();
        }
        (f, oh, rh)
    }
    fn sign(&mut self, h: &KeyHandle, d: ActDraft) -> SignedAct {
        let signer = self.v.w.ks.public(h).unwrap();
        let seq = self.seqs.get(&signer).copied().unwrap_or(0) + 1;
        let mut parents = core_vault::log::heads(&self.v.store.snapshot());
        parents.sort();
        SignedAct::sign(d.body(Some(self.v.w.vault), signer, seq, parents, Moment(20)), &self.v.w.ks, h).unwrap()
    }
    fn land(&mut self, act: &SignedAct, h: &Handed) -> Result<(), Refusal> {
        let appended = core_vault::append(&self.v.store.snapshot(), act)?;
        let mut part = self.v.part.clone();
        fold_act(&mut part, act, h)?;
        apply(&mut self.v.wh, appended.batch)?;
        self.v.part = part;
        self.seqs.insert(act.body.signer, act.body.seq);
        Ok(())
    }
    fn act(&mut self, h: &KeyHandle, d: ActDraft, handed: &Handed) -> Result<SignedAct, Refusal> {
        let act = self.sign(h, d);
        self.land(&act, handed)?;
        Ok(act)
    }
}

#[test]
fn on_our_host_a_signed_in_inviter_is_co_signed_by_our_host() {
    let (mut v, hh) = start_b();
    let id = v.invite_by_link(&hh, v.first, PersonKind::Human, None);
    let (nh, nk) = v.w.key();
    let as_owner = Handed { power: Power::Holds, ..v.as_owner() };
    assert_eq!(word(v.accept_as_invitee(&nh, id, &as_owner)), words::NOT_AN_OWNER_KEY, "our host's word makes no owner key");
    let h = v.with_power();
    let (person, _) = v.accept_as_invitee(&nh, id, &h).unwrap();
    assert_eq!(v.part.person_of_key(&nk), Some(person), "bound by its own signature: no second step on our host");
    // Once the inviter holds a key, our host co-signs for them no more.
    let (dh, _) = first_owner_key_on_host(&mut v, &hh);
    let nonce = v.w.next_nonce();
    let d = invite_by_link(&v.part, link(&v, v.first, PersonKind::Human, None, nonce)).unwrap();
    let msg = d.terms.as_ref().unwrap().message();
    let by_host = (v.w.ks.public(&hh).unwrap(), v.w.ks.sign(&hh, PURPOSE_INVITER_ADMISSION, &msg).unwrap());
    assert_eq!(word(d.clone().batch(&v.part, &v.rooting, Some(by_host), place())), words::NO_VOUCHER);
    let by_key = (v.w.ks.public(&dh).unwrap(), v.w.ks.sign(&dh, PURPOSE_INVITER_ADMISSION, &msg).unwrap());
    assert!(d.clone().batch(&v.part, &v.rooting, Some(by_key), place()).is_ok());
    assert_eq!(word(d.batch(&v.part, &v.rooting, None, place())), words::ADMISSION_MISMATCH);
}

#[test]
fn an_agent_invitee_whose_key_its_machine_made_is_named_at_the_invite() {
    let (mut v, oh, _) = start_a();
    let (ah, ak) = v.w.key();
    let id = v.invite_by_link(&oh, v.first, PersonKind::Agent, Some(ak));
    let (other, _) = v.w.key();
    let ch = ch_at(v.w.vault, 20, "here");
    assert_eq!(word(prove_invitee(&v.store.snapshot(), &v.present(&other, id, SECRET, &ch), &ch)), words::NOT_THE_INVITEE);
    let h = v.with_power();
    let (agent, _) = v.accept_as_invitee(&ah, id, &h).unwrap();
    assert_eq!((v.part.kind(&agent), v.part.person_of_key(&ak)), (Some(PersonKind::Agent), Some(agent)));
}

// ---------------------------------------------------------------------------------------------
// 2. A second person on a vault with no root
// ---------------------------------------------------------------------------------------------

#[test]
fn in_start_c_an_invitee_is_proved_by_the_invitation_and_let_in_by_rows() {
    let mut v = Vault::first_commit();
    let (unused, _) = v.w.key();
    let id = v.invite_by_link(&unused, v.first, PersonKind::Human, None);
    let (nh, _) = v.w.key();
    let (person, act) = v.accept_as_invitee(&nh, id, &v.handed()).unwrap();
    assert!(act.is_none(), "with no root the accept is rows only");
    assert!(v.part.is_in(&person));
    let ch = challenge(31);
    assert_eq!(prove(&v.part, &Rooting::None, &ch, &Presented::OneMachine).unwrap().person, v.first, "the one owner only");
}

/// Card T23, "Before a root": a vault with no root is one machine, not one person. The accept
/// writes the binding as a row of that machine, and the caller is proved from it.
#[test]
fn in_start_c_the_invitees_key_speaks_for_them() {
    let mut v = Vault::first_commit();
    let (unused, _) = v.w.key();
    let id = v.invite_by_link(&unused, v.first, PersonKind::Human, None);
    let (nh, _) = v.w.key();
    let (person, _) = v.accept_as_invitee(&nh, id, &v.handed()).unwrap();
    let ch = challenge(32);
    assert_eq!(prove(&v.part, &Rooting::None, &ch, &v.w.key_proof(&nh, &ch)).unwrap().person, person);
}

// ---------------------------------------------------------------------------------------------
// 3. Who must sign each kind
// ---------------------------------------------------------------------------------------------

/// One act of a kind, on a vault set up for it, with the key it is signed by.
struct Case {
    v: Vault,
    by: KeyHandle,
    draft: ActDraft,
    h: Handed,
}

/// A member of `v`, invited and accepted (the first pass's admission, signed by `inviter`).
fn member(v: &mut Vault, inviter: &KeyHandle) -> PersonId {
    v.invite_and_accept(inviter, v.first, PersonKind::Human)
}

/// On a start-B vault: a member whose first key our host enrolled and the key bound itself.
fn hosted_member_with_key(v: &mut Vault, hh: &KeyHandle) -> (PersonId, KeyHandle) {
    let m = member(v, hh);
    let h = v.handed();
    let (mh, mk) = v.enrol(hh, m, KeyClass::Device, &h).unwrap();
    v.fold(&mh, bind_own_key(&v.part, m, mk).unwrap(), &h).unwrap();
    (m, mh)
}

/// Start B with the owner's first key, and a wait of the way back in held by the recovery root.
fn held_way_back() -> (Vault, KeyHandle, KeyHandle, ActId) {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss, remove: vec![] };
    let start = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap();
    let h = Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() };
    let hold = v.fold(&rh, start.act, &h).unwrap().id();
    (v, dh, rh, hold)
}

/// A hold that landed: the settling machine's key, and the enrolment and the removal it still
/// has to write as acts of their own.
fn landed_hold() -> (Vault, KeyHandle, ActDraft, ActDraft) {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss, remove: vec![v.w.ks.public(&dh).unwrap()] };
    let start = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap();
    let h = Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() };
    let hold = v.fold(&rh, start.act, &h).unwrap().id();
    let mut acts = settle_hold(&v.part, hold, Moment(1_100)).unwrap();
    let (mh, _) = v.w.key();
    let here = Handed { now: Moment(1_100), signer_machine: Some(machine("here")), ..v.as_owner() };
    let end = v.fold(&mh, acts.remove(0), &here).unwrap().id();
    // The enrolment and the removal name their own end among their parents.
    v.w.after = vec![end];
    let removal = acts.remove(1);
    (v, mh, acts.remove(0), removal)
}

fn settling(v: &Vault) -> Handed {
    Handed { now: Moment(1_100), signer_machine: Some(machine("here")), ..v.as_owner() }
}

fn case(kind: &Name, s: Signer) -> Case {
    use Signer::*;
    let k = kind.clone();
    if k == KIND_PERSON_ADMITTED {
        return match s {
            ActingKey => {
                let (v, oh, _) = start_a();
                let a = Admitted { person: PersonId::of(&[b"new"]), kind: PersonKind::Human, invitation: None, rooting: false, first: false };
                Case { h: v.with_power(), v, by: oh, draft: ActDraft::of(KIND_PERSON_ADMITTED, &a) }
            }
            VaultRoot => {
                let mut v = Vault::first_commit();
                let (oh, ok) = v.w.key();
                v.rooting = Rooting::SelfHosted { root: ok };
                let draft = rooting_admissions(&std::mem::take(&mut v.part)).remove(0);
                Case { h: v.as_owner(), v, by: oh, draft }
            }
            _ => panic!("no case for {k} by {s:?}"),
        };
    }
    if k == KIND_PERSON_PUT_OUT {
        let (mut v, by, m) = match s {
            ActingKey => {
                let (mut v, oh, _) = start_a();
                let m = member(&mut v, &oh);
                let h = v.with_power();
                let (mh, _) = v.enrol(&oh, m, KeyClass::Device, &h).unwrap();
                (v, mh, m)
            }
            OurHost => {
                let (mut v, hh) = start_b();
                let m = member(&mut v, &hh);
                (v, hh, m)
            }
            _ => panic!("no case for {k} by {s:?}"),
        };
        let mv = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Leave, place(), true).unwrap();
        apply(&mut v.wh, mv.batch).unwrap();
        return Case { h: v.handed(), v, by, draft: mv.act.unwrap() };
    }
    if k == KIND_PERSON_LET_BACK_IN {
        // A member put out; an Owner's owner key or kit lets them back in, a member's key does not.
        let (mut v, oh, rh) = start_a();
        let m = member(&mut v, &oh);
        let h = v.with_power();
        v.enrol(&oh, m, KeyClass::Device, &h).unwrap();
        let mv = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Remove, place(), true).unwrap();
        apply(&mut v.wh, mv.batch).unwrap();
        v.fold(&oh, mv.act.unwrap(), &h).unwrap();
        let by = match s {
            OwnerGradeKey => oh,
            Kit => rh,
            ActingKey => v.enrol(&oh, v.first, KeyClass::Passkey, &v.as_owner()).unwrap().0,
            _ => panic!("no case for {k} by {s:?}"),
        };
        let draft = let_back_in(&v.store.snapshot(), &v.part, m, place(), true).unwrap().act.unwrap();
        return Case { h: Handed { power: Power::Holds, ..v.handed() }, v, by, draft };
    }
    if k == KIND_KEY_ENROLLED && s == Machine {
        let (v, mh, enrol, _) = landed_hold();
        return Case { h: settling(&v), v, by: mh, draft: enrol };
    }
    if k == KIND_KEY_REMOVED && s == Machine {
        let (v, mh, _, removal) = landed_hold();
        return Case { h: settling(&v), v, by: mh, draft: removal };
    }
    if k == KIND_KEY_ENROLLED {
        let (mut v, by) = match s {
            ActingKey => {
                let (v, oh, _) = start_a();
                (v, oh)
            }
            Kit => {
                let (v, _, rh) = start_a();
                (v, rh)
            }
            OurHost => start_b(),
            VaultRoot => {
                let mut v = Vault::first_commit();
                let (oh, ok) = v.w.key();
                v.rooting = Rooting::SelfHosted { root: ok };
                let rows = std::mem::take(&mut v.part);
                let h = v.as_owner();
                for d in rooting_admissions(&rows) {
                    v.fold(&oh, d, &h).unwrap();
                }
                let draft = enrol_key(&rows, v.first, ok, KeyClass::Device, None).unwrap();
                return Case { v, by: oh, draft, h };
            }
            _ => panic!("no case for {k} by {s:?}"),
        };
        let h = v.as_owner();
        let (nh, nk) = v.w.key();
        let poss = v.w.possession(&nh, v.first, KeyClass::Device);
        let draft = enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(poss)).unwrap();
        return Case { v, by, draft, h };
    }
    if k == KIND_KEY_REMOVED {
        return match s {
            ActingKey => {
                let (mut v, oh, _) = start_a();
                let m = member(&mut v, &oh);
                let h = v.with_power();
                let (mh, mk) = v.enrol(&oh, m, KeyClass::Device, &h).unwrap();
                let draft = remove_key(&v.part, m, mk).unwrap();
                Case { h: v.handed(), v, by: mh, draft }
            }
            OwnerGradeKey | Kit => {
                let (mut v, oh, rh) = start_a();
                let h = v.as_owner();
                let (_, sk) = v.enrol(&oh, v.first, KeyClass::Device, &h).unwrap();
                let draft = remove_key(&v.part, v.first, sk).unwrap();
                Case { v, by: if s == Kit { rh } else { oh }, draft, h }
            }
            OurHost => {
                let (mut v, hh) = start_b();
                let m = member(&mut v, &hh);
                let h = v.handed();
                let (_, mk) = v.enrol(&hh, m, KeyClass::Device, &h).unwrap();
                let draft = remove_key(&v.part, m, mk).unwrap();
                Case { v, by: hh, draft, h }
            }
            _ => panic!("no case for {k} by {s:?}"),
        };
    }
    if k == KIND_HUMAN_BINDING {
        let (mut v, hh) = start_b();
        return match s {
            NamedKey => {
                let h = v.as_owner();
                let (dh, dk) = v.enrol(&hh, v.first, KeyClass::Device, &h).unwrap();
                let draft = bind_own_key(&v.part, v.first, dk).unwrap();
                Case { v, by: dh, draft, h }
            }
            ActingKey => {
                let (m, mh) = hosted_member_with_key(&mut v, &hh);
                let h = v.handed();
                let (_, nk) = v.enrol(&hh, m, KeyClass::Device, &h).unwrap();
                let draft = bind_own_key(&v.part, m, nk).unwrap();
                Case { v, by: mh, draft, h }
            }
            _ => panic!("no case for {k} by {s:?}"),
        };
    }
    if k == KIND_RECOVERY_ROOT_SET {
        let (mut v, oh, rh) = start_a();
        let (nrh, nrk) = v.w.key();
        let poss = v.w.possession(&nrh, v.first, KeyClass::RecoveryRoot);
        let draft = set_recovery_root_keys(&v.part, v.first, nrk, Some(v.w.kit(nrk)), Some(poss)).unwrap();
        let by = match s {
            ActingKey => oh,
            Kit => rh,
            _ => panic!("no case for {k} by {s:?}"),
        };
        return Case { h: v.as_owner(), v, by, draft };
    }
    if k == KIND_WAY_BACK_HELD {
        let (mut v, hh) = start_b();
        let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
        let (nh, nk) = v.w.key();
        let poss = v.w.possession(&nh, v.first, KeyClass::Device);
        let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss, remove: vec![] };
        let draft = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap().act;
        let by = match s {
            Box => rh,
            ActingKey => dh,
            _ => panic!("no case for {k} by {s:?}"),
        };
        return Case { h: Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() }, v, by, draft };
    }
    if k == KIND_WAY_BACK_CANCEL_REQUESTED {
        let (v, dh, rh, hold) = held_way_back();
        let draft = cancel_way_back(&v.part, hold).unwrap();
        let by = match s {
            ActingKey => dh,
            Kit => rh,
            _ => panic!("no case for {k} by {s:?}"),
        };
        return Case { h: Handed { now: Moment(200), ..v.as_owner() }, v, by, draft };
    }
    if k == KIND_WAY_BACK_ENDED {
        let (mut v, dh, _, hold) = held_way_back();
        let draft = land_way_back(&v.part, hold, Moment(1_100)).unwrap();
        let late = Handed { now: Moment(1_100), ..v.as_owner() };
        return match s {
            Machine => {
                let (mh, _) = v.w.key();
                Case { v, by: mh, draft, h: Handed { signer_machine: Some(machine("here")), ..late } }
            }
            ActingKey => Case { v, by: dh, draft, h: late },
            _ => panic!("no case for {k} by {s:?}"),
        };
    }
    if k == KIND_SIGN_IN_SWITCH {
        let (mut v, hh) = start_b();
        let (dh, _) = first_owner_key_on_host(&mut v, &hh);
        let by = match s {
            OwnerGradeKey => dh,
            ActingKey => hosted_member_with_key(&mut v, &hh).1,
            _ => panic!("no case for {k} by {s:?}"),
        };
        let draft = switch_back_to_sign_in(&v.part);
        return Case { h: v.as_owner(), v, by, draft };
    }
    if k == KIND_INVITEE_ACCEPTED {
        let (mut v, oh, _) = start_a();
        let id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
        let (nh, _) = v.w.key();
        let ch = ch_at(v.w.vault, 20, "here");
        let proved = prove_invitee(&v.store.snapshot(), &v.present(&nh, id, SECRET, &ch), &ch).unwrap();
        let draft = invitee_accept_draft(&v.store.snapshot(), &proved, SECRET, KeyClass::Device).unwrap();
        let by = match s {
            NewKey => nh,
            ActingKey => oh,
            _ => panic!("no case for {k} by {s:?}"),
        };
        return Case { h: v.with_power(), v, by, draft };
    }
    if k == KIND_INVITEE_ACCEPTED_BY_ACCOUNT {
        // The machine that signs people in signs it, for the invitee as its actor; a key of a person does not.
        let (mut v, hh, invitation) = super::sign_in::hosted_with_account_invitation();
        let (draft, proved) = super::sign_in::account_accept(&v, invitation);
        let by = match s {
            Machine => hh,
            ActingKey => hosted_member_with_key(&mut v, &hh).1,
            _ => panic!("no case for {k} by {s:?}"),
        };
        v.w.actor = Some(proved.person);
        return Case { h: Handed { signs_people_in: Some(machine("here")), ..v.with_power() }, v, by, draft };
    }
    if k == KIND_SUDO_MARK {
        // Our host signs it for the first Owner, naming no actor; a machine that signs people in names its actor.
        let (mut v, hh) = start_b();
        let mark = SudoMark { person: v.first, opened_by_key: false, opened_at: Moment(0), last_use: Moment(0) };
        let draft = ActDraft::of(KIND_SUDO_MARK, &mark);
        return match s {
            OurHost => Case { h: v.handed(), v, by: hh, draft },
            Machine => {
                v.w.actor = Some(mark.person);
                Case { h: Handed { signs_people_in: Some(machine("here")), ..v.handed() }, v, by: hh, draft }
            }
            ActingKey => {
                let by = hosted_member_with_key(&mut v, &hh).1;
                Case { h: v.handed(), v, by, draft }
            }
            _ => panic!("no case for {k} by {s:?}"),
        };
    }
    panic!("no case for {k}");
}

#[test]
fn every_kind_counts_when_signed_as_signer_of_says_and_not_by_the_plain_acting_key_elsewhere() {
    for kind in ACT_KINDS {
        let wanted = signer_of(kind).unwrap_or_else(|| panic!("{kind} has a signer"));
        assert_eq!(wanted.counted.first(), Some(&wanted.ordinary), "{kind}: the ordinary signer comes first");
        for s in wanted.counted {
            let Case { mut v, by, draft, h } = case(kind, *s);
            let folded = if *s == Signer::Kit { v.fold_kit(&by, draft, &h) } else { v.fold(&by, draft, &h) };
            if let Err(e) = folded {
                panic!("{kind} signed by {s:?} should count: {e:?}");
            }
        }
        if !wanted.admits(Signer::ActingKey) {
            let Case { mut v, by, draft, h } = case(kind, Signer::ActingKey);
            assert!(v.fold(&by, draft, &h).is_err(), "{kind} signed by the plain acting key is refused");
        }
        assert_eq!(wanted.signs_before_standing(), *kind == KIND_INVITEE_ACCEPTED, "{kind}");
    }
    assert_eq!(signer_of(&Name::new("grant.give")), None);
}

#[test]
fn the_draft_says_its_signer_where_the_kind_alone_does_not() {
    // An owner key's removal wants an owner key: an Admin's plain key with the power is refused (PE-11).
    let (mut v, oh, _) = start_a();
    let admin = member(&mut v, &oh);
    let power = v.with_power();
    let (ah, _) = v.enrol(&oh, admin, KeyClass::Device, &power).unwrap();
    let owner_key = v.w.ks.public(&oh).unwrap();
    let removal = remove_key(&v.part, v.first, owner_key).unwrap();
    assert_eq!(signer_for(&v.part, &removal), Some(Signer::OwnerGradeKey));
    assert_eq!(word(v.fold(&ah, removal, &power)), words::NOT_AN_OWNER_KEY);
    // The rooting's admissions are the root's.
    let rooting = rooting_admissions(&v.part).remove(0);
    assert_eq!(signer_for(&v.part, &rooting), Some(Signer::VaultRoot));
    // The way back in by sign-in is opened by what the recovery box releases, whatever key the caller proved with.
    assert_eq!(signer_of(&KIND_WAY_BACK_HELD).map(|w| w.ordinary), Some(Signer::Box));
    let other = ActDraft::of(core_base::register::Name::new("grant.give"), &());
    assert_eq!(signer_for(&v.part, &other), None);
}

// ---------------------------------------------------------------------------------------------
// 4. Each key's start and end
// ---------------------------------------------------------------------------------------------

fn sign_on(w: &mut World, h: &KeyHandle, d: ActDraft, parents: Vec<ActId>) -> SignedAct {
    w.seq += 1;
    let signer = w.ks.public(h).unwrap();
    SignedAct::sign(d.body(Some(w.vault), signer, w.seq, parents, Moment(0)), &w.ks, h).unwrap()
}

#[test]
fn each_keys_start_and_end_are_the_parts_own_on_two_branches() {
    let (mut v, oh, rh) = start_a();
    let h = v.as_owner();
    let (ok, rk) = (v.w.ks.public(&oh).unwrap(), v.w.ks.public(&rh).unwrap());
    assert!(v.part.key_standing_acts(&ok).0.is_some() && v.part.key_standing_acts(&rk).0.is_some(), "the rooting started both");
    // The base: key K enrolled.
    let (kh, k) = v.w.key();
    let poss = v.w.possession(&kh, v.first, KeyClass::Device);
    let e = sign_on(&mut v.w, &oh, enrol_key(&v.part, v.first, k, KeyClass::Device, Some(poss)).unwrap(), vec![]);
    fold_act(&mut v.part, &e, &h).unwrap();
    assert_eq!(v.part.key_standing_acts(&k), (Some(e.id()), None));
    // Branch X removes K; branch Y is an act signed by K (it vouches for another key). Concurrent.
    let x = sign_on(&mut v.w, &oh, remove_key(&v.part, v.first, k).unwrap(), vec![e.id()]);
    let (yh, yk) = v.w.key();
    let yposs = v.w.possession(&yh, v.first, KeyClass::Device);
    let y = sign_on(&mut v.w, &kh, enrol_key(&v.part, v.first, yk, KeyClass::Device, Some(yposs)).unwrap(), vec![e.id()]);
    let anc = Ancestry::of([&e, &x, &y]);
    assert!(anc.concurrent(&x.id(), &y.id()));
    assert!(v.part.stood_at(&k, &y.body.parents, &anc), "before the removal is held, K stood for Y");
    assert!(!v.part.stood_at(&k, &[], &anc), "an act that did not see the enrolment");
    // X folded first: K's end is held, Y is refused.
    let mut x_first = v.part.clone();
    fold_act(&mut x_first, &x, &h).unwrap();
    assert_eq!(x_first.key_standing_acts(&k), (Some(e.id()), Some(x.id())));
    assert!(!x_first.stood_at(&k, &y.body.parents, &anc));
    assert!(!x_first.stood_at(&k, &[x.id()], &anc));
    assert!(fold_act(&mut x_first, &y, &h).is_err());
    // Y folded first: it counts, then X ends K. The two orders differ (gate-g4-13, TRIAL[people-24]).
    let mut y_first = v.part.clone();
    fold_act(&mut y_first, &y, &h).unwrap();
    fold_act(&mut y_first, &x, &h).unwrap();
    assert_eq!(y_first.key_standing_acts(&yk).0, Some(y.id()));
    assert_eq!(x_first.key_standing_acts(&yk), (None, None));
    // Put out ends the standing of the person's keys.
    let m = member(&mut v, &oh);
    let power = v.with_power();
    let (mh, mk) = v.enrol(&oh, m, KeyClass::Device, &power).unwrap();
    let mv = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Leave, place(), true).unwrap();
    let out = v.fold(&mh, mv.act.unwrap(), &v.handed()).unwrap();
    assert_eq!(v.part.key_standing_acts(&mk).1, Some(out.id()));
}

// ---------------------------------------------------------------------------------------------
// 5. The first person as an agent; the owner key that is the root
// ---------------------------------------------------------------------------------------------

#[test]
fn the_first_person_may_be_an_agent() {
    let (store, mut wh) = Store::open_in_memory();
    let agent = PersonId::of(&[b"agent"]);
    apply(&mut wh, first_person(agent, PersonKind::Agent, "the first agent", place())).unwrap();
    let rows = part_from_rows(&store.snapshot());
    assert_eq!(rows.kind(&agent), Some(PersonKind::Agent));
    let mut w = World::new();
    let (ah, ak) = w.key();
    let (rh, rk) = w.key();
    let rooting = Rooting::SelfHosted { root: ak };
    let poss = w.possession(&rh, agent, KeyClass::RecoveryRoot);
    let h = Handed { person_is_owner: true, ..Handed::new(rooting, Moment(0)) };
    let mut part = PeoplePart::default();
    for d in root_self_hosted_with_kit(&rows, ak, rk, w.kit(rk), poss).unwrap() {
        fold_act(&mut part, &w.sign(&ah, d, 0), &h).unwrap();
    }
    check_commit(&part, &rooting, &[agent]).unwrap();
    let ch = challenge(40);
    let proved = prove(&part, &rooting, &ch, &w.key_proof(&ah, &ch)).unwrap();
    assert_eq!((proved.person, proved.owner_grade, part.kind(&agent)), (agent, true, Some(PersonKind::Agent)));
}

#[test]
fn removing_the_owner_key_that_roots_the_vault_ends_only_its_binding() {
    let (mut v, oh, rh) = start_a();
    let ok = v.w.ks.public(&oh).unwrap();
    assert_eq!(v.rooting.root_key(), Some(ok));
    let h = v.as_owner();
    let removal = remove_key(&v.part, v.first, ok).unwrap();
    let removal = v.fold_kit(&rh, removal, &h).unwrap();
    assert_eq!(v.part.person_of_key(&ok), None);
    assert_eq!(v.part.key_standing_acts(&ok).1, Some(removal.id()));
    // ARCH-0043 #owner-enrol: "only that person's binding on the root ends, the root stays the
    // vault's custody root". Vault's root is not People's to end; a way to own remains by the kit.
    assert_eq!(v.rooting.root_key(), Some(ok));
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
    let ch = challenge(41);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&oh, &ch))), words::KEY_NOT_BOUND);
    // It still signs as the root for Vault's kinds, but admits nobody by the rooting's form.
    let a = Admitted { person: PersonId::of(&[b"late"]), kind: PersonKind::Human, invitation: None, rooting: true, first: false };
    assert_eq!(word(v.fold(&oh, ActDraft::of(KIND_PERSON_ADMITTED, &a), &h)), words::NOT_THE_ROOTING);
}

// ---------------------------------------------------------------------------------------------
// 6. Card T23: an accept is the invitee's own, by a key, once, on the machine the invitation names
// ---------------------------------------------------------------------------------------------

#[test]
fn t23_an_accept_replayed_on_another_machine_admits_nobody() {
    let (mut v, oh, _) = start_a();
    let id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
    let (inv, _) = read_invitation(&v.store.snapshot(), &id).unwrap();
    assert_eq!(inv.proof.as_ref().map(|p| p.asks), Some(ProofAsked::Key), "the invitation records the proof it asks for");
    let (nh, nk) = v.w.key();
    // What the invitee presented here, shown again to another machine: that machine admits
    // nobody for this invitation (PE-5), whatever is presented.
    let here = ch_at(v.w.vault, 20, "here");
    let presented = v.present(&nh, id, SECRET, &here);
    let there = ch_at(v.w.vault, 20, "there");
    assert_eq!(word(prove_invitee(&v.store.snapshot(), &presented, &there)), words::WRONG_MACHINE);
    // The signed accept, carried to another machine's door.
    let proved = prove_invitee(&v.store.snapshot(), &presented, &here).unwrap();
    let draft = invitee_accept_draft(&v.store.snapshot(), &proved, SECRET, KeyClass::Device).unwrap();
    let accept = v.w.sign(&nh, draft, 20);
    let replayed = accept_by_invitee(&v.store.snapshot(), &proved, Some(accept.clone()), machine("there"), Moment(20), place());
    assert_eq!(word(replayed), words::WRONG_MACHINE);
    // On the machine it names it counts once; the same act arriving again changes nothing.
    let power = v.with_power();
    let acc = accept_by_invitee(&v.store.snapshot(), &proved, Some(accept.clone()), machine("here"), Moment(20), place()).unwrap();
    fold_act(&mut v.part, &accept, &power).unwrap();
    apply(&mut v.wh, acc.batch).unwrap();
    assert_eq!(v.part.person_of_key(&nk), Some(acc.person));
    assert_eq!(word(fold_act(&mut v.part, &accept, &power)), words::INVITATION_CLOSED);
    assert_eq!(word(accept_by_invitee(&v.store.snapshot(), &proved, Some(accept), machine("here"), Moment(21), place())), words::INVITATION_CLOSED);
    assert_eq!(v.part.everyone_in().len(), 2, "one record for the invitee");
}

#[test]
fn t2_a_removal_reaches_every_act_of_the_key_that_it_had_not_seen() {
    let (mut v, oh, _) = start_a();
    let h = v.as_owner();
    let (kh, k) = v.w.key();
    let poss = v.w.possession(&kh, v.first, KeyClass::Device);
    let e = sign_on(&mut v.w, &oh, enrol_key(&v.part, v.first, k, KeyClass::Device, Some(poss)).unwrap(), vec![]);
    fold_act(&mut v.part, &e, &h).unwrap();
    let note = |n: u8| ActDraft::of(Name::new("memory.note"), &n);
    // K writes; the removal is made having seen that; K writes again at the same moment as the
    // removal, and once more after it.
    let seen = sign_on(&mut v.w, &kh, note(1), vec![e.id()]);
    let removal = sign_on(&mut v.w, &oh, remove_key(&v.part, v.first, k).unwrap(), vec![seen.id()]);
    let same_moment = sign_on(&mut v.w, &kh, note(2), vec![seen.id()]);
    let after = sign_on(&mut v.w, &kh, note(3), vec![removal.id()]);
    let anc = Ancestry::of([&e, &seen, &removal, &same_moment, &after]);
    let stood = |p: &PeoplePart, a: &SignedAct| p.stood_for(&k, &a.id(), &a.body.parents, &anc);
    assert!(stood(&v.part, &seen) && stood(&v.part, &same_moment), "no end is held yet");
    fold_act(&mut v.part, &removal, &h).unwrap();
    // The verdict reads no act id, so it is the same whichever of the two sorts first.
    assert!(stood(&v.part, &seen), "what the removal had seen stays counted");
    assert!(!stood(&v.part, &same_moment), "the removal reaches the act of the same moment");
    assert!(!stood(&v.part, &after));
    assert!(!v.part.stood_for(&k, &e.id(), &[], &anc), "an act that did not see the key's start");
}
