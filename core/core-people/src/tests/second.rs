//! Tests of the second pass: the invitee's proof and accept in one act; who must sign each kind;
//! each key's start and end on two branches; the first person as an agent; the owner key that
//! is the root; a second person with no root.

use super::*;
use crate::invitee::*;
use crate::signer::{Signer, signer_for, signer_of};
use core_base::register::Name;
use core_vault::{ActId};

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
    assert!(v.part.accepted.contains(&id));
    assert_eq!(v.part.key_standing_acts(&nk), (Some(act.id()), None));
    // What the Gate asks Grant about: the invitee is the person; the power is the inviter's.
    assert_eq!(person_about(&before, &act), Some(person));
    assert_eq!(power_judged_for(&before, &act), Some(v.first));
}

// Guards a late-signed accept admitting a person after the invitation ended.
#[test]
fn pe_4_an_accept_signed_at_or_after_the_invitation_ends_counts_for_nothing() {
    let (mut v, oh, _) = start_a();
    let id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
    let (nh, _) = v.w.key();
    let ch = Challenge { vault: Some(v.w.vault), machine: machine("here"), nonce: [9; 32], at: Moment(20) };
    let proved = prove_invitee(&v.store.snapshot(), &v.present(&nh, id, SECRET, &ch), &ch).unwrap();
    let draft = invitee_accept_draft(&v.store.snapshot(), &proved, SECRET, KeyClass::Device).unwrap();
    // The invitation was made at 10 for 1,000, so it ends at 1,010: an accept in time counts.
    let on_time = v.w.sign(&nh, draft.clone(), 1_009);
    let mut in_time = v.part.clone();
    fold_act(&mut in_time, &on_time, &v.with_power()).unwrap();
    assert!(in_time.is_in(&proved.person));
    // The same accept signed at the end counts for nothing in the fold, whatever its door proved.
    let late = v.w.sign(&nh, draft, 1_010);
    let mut part = v.part.clone();
    let h = Handed { now: Moment(1_010), ..v.with_power() };
    assert_eq!(word(fold_act(&mut part, &late, &h)), words::INVITATION_RAN_OUT);
    assert!(!part.is_in(&proved.person));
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
        let draft = switch_back(&v.part);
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
    if k == KIND_COMPANION_BOUND || k == KIND_COMPANION_UNBOUND {
        // By a holder of the power: on their own key, on our host's word, or as the actor a machine names.
        let (mut v, by) = match s {
            ActingKey => {
                let (v, oh, _) = start_a();
                (v, oh)
            }
            OurHost | Machine => start_b(),
            _ => panic!("no case for {k} by {s:?}"),
        };
        if s == Machine {
            v.w.actor = Some(v.first);
        }
        let agent = PersonId::of(&[b"companion"]);
        v.part.admit(agent, PersonKind::Agent);
        let h = v.with_power();
        let behind = v.first;
        let bind = ActDraft::of(KIND_COMPANION_BOUND, &BindCompanionArgs { agent, behind });
        if k == KIND_COMPANION_BOUND {
            return Case { v, by, draft: bind, h };
        }
        v.fold(&by, bind, &h).unwrap();
        let draft = ActDraft::of(KIND_COMPANION_UNBOUND, &UnbindCompanionArgs { agent });
        return Case { v, by, draft, h };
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

// ---------------------------------------------------------------------------------------------
// 5. The first person as an agent; the owner key that is the root
// ---------------------------------------------------------------------------------------------

// ---------------------------------------------------------------------------------------------
// 6. Card T23: an accept is the invitee's own, by a key, once, on the machine the invitation names
// ---------------------------------------------------------------------------------------------

#[test]
fn plain_and_sealed_proofs_never_cross_channels_or_bindings() {
    let (mut v, oh, _) = start_a();
    let inv_id = v.invite_by_link(&oh, v.first, PersonKind::Human, None);
    let (ih, ik) = v.w.key();
    let ch = ch_at(v.w.vault, 20, "here");
    let b1 = [0x11u8; 32];
    let b2 = [0x22u8; 32];

    // Standing caller: plain vs sealed and binding b1 vs b2.
    let ok = v.w.ks.public(&oh).unwrap();
    let plain_sig = v
        .w
        .ks
        .sign(&oh, proof::PURPOSE_CALLER_PROOF, &ch.message())
        .unwrap();
    let sealed_sig = v
        .w
        .ks
        .sign(&oh, proof::PURPOSE_SEALED_CALLER_PROOF, &ch.sealed_message(&b1))
        .unwrap();
    let plain_p = Presented::Key { key: ok, signature: plain_sig.clone() };
    let sealed_b1 = Presented::SealedKey {
        key: ok,
        signature: sealed_sig.clone(),
        channel_binding: b1,
    };
    let plain_as_sealed = Presented::SealedKey {
        key: ok,
        signature: plain_sig,
        channel_binding: b1,
    };
    let sealed_as_plain = Presented::Key { key: ok, signature: sealed_sig.clone() };
    let sealed_b2 = Presented::SealedKey {
        key: ok,
        signature: sealed_sig,
        channel_binding: b2,
    };
    assert!(prove(&v.part, &v.rooting, &ch, &plain_p).is_ok());
    assert!(prove(&v.part, &v.rooting, &ch, &sealed_b1).is_ok());
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &plain_as_sealed)), words::BAD_PROOF);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &sealed_as_plain)), words::BAD_PROOF);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &sealed_b2)), words::BAD_PROOF);

    // Invitee: plain vs sealed and binding b1 vs b2.
    let snap = v.store.snapshot();
    let plain_inv = v.present(&ih, inv_id, SECRET, &ch);
    let sealed_inv_msg = sealed_invitee_message(&ch, &inv_id, &b1);
    let sealed_inv_sig = v
        .w
        .ks
        .sign(&ih, PURPOSE_SEALED_INVITEE_PROOF, &sealed_inv_msg)
        .unwrap();
    let sealed_inv = PresentedInvitee {
        invitation: inv_id,
        secret: SECRET,
        key: ik,
        signature: sealed_inv_sig,
    };
    assert!(prove_invitee(&snap, &plain_inv, &ch).is_ok());
    assert!(prove_invitee_sealed(&snap, &sealed_inv, &ch, &b1).is_ok());
    assert_eq!(word(prove_invitee_sealed(&snap, &plain_inv, &ch, &b1)), words::BAD_PROOF);
    assert_eq!(word(prove_invitee(&snap, &sealed_inv, &ch)), words::BAD_PROOF);
    assert_eq!(word(prove_invitee_sealed(&snap, &sealed_inv, &ch, &b2)), words::BAD_PROOF);
}
