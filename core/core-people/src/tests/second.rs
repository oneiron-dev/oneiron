//! Invitation proofs and the signer rules for each kind of act.

use super::*;
use crate::invitee::*;
use crate::signer::{Signer, signer_for, signer_of};
use core_base::register::Name;

use super::sign_in::{SECRET, challenge_here};

impl Vault {
    fn present(&self, h: &KeyHandle, id: InvitationId, ch: &Challenge) -> PresentedInvitee {
        let signature = self.w.ks.sign(h, PURPOSE_INVITEE_PROOF, &invitee_message(ch, &id)).unwrap();
        PresentedInvitee { invitation: id, secret: SECRET, key: self.w.ks.public(h).unwrap(), signature }
    }

    fn invitation_draft(&self, invitee: &KeyHandle, id: InvitationId) -> (ActDraft, ProvedInvitee) {
        let ch = challenge_here(self);
        let view = self.store.snapshot();
        let proved = prove_invitee(&view, &self.present(invitee, id, &ch), &ch).unwrap();
        let draft = invitee_accept_draft(&view, &proved, SECRET, KeyClass::Device).unwrap();
        (draft, proved)
    }

    fn accept_as_invitee(&mut self, invitee: &KeyHandle, id: InvitationId) -> (PersonId, SignedAct) {
        let (draft, proved) = self.invitation_draft(invitee, id);
        let act = self.w.sign(invitee, draft, 20);
        let acc = accept_by_invitee(&self.store.snapshot(), &proved, Some(act), machine("here"), Moment(20), place()).unwrap();
        let admission = acc.admission.unwrap();
        let h = self.with_power();
        fold_act(&mut self.part, &admission, &h).unwrap();
        apply(&mut self.wh, acc.batch).unwrap();
        (acc.person, admission)
    }
}

#[test]
fn an_invitee_with_the_links_secret_and_a_new_key_is_in_after_one_act() {
    let (mut v, oh, _) = start_a();
    let id = v.invite_link(&oh, ProofAsked::Key, None);
    let (row, _) = read_invitation(&v.store.snapshot(), &id).unwrap();
    let proof = row.proof.unwrap();
    assert_eq!(proof.secret, secret_commitment(&id, &SECRET), "the row keeps a commitment, never the secret");
    assert!(proof.admission.as_ref().unwrap().verifies());
    let (nh, nk) = v.w.key();
    let before = v.part.clone();
    let (person, act) = v.accept_as_invitee(&nh, id);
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
    let id = v.invite_link(&oh, ProofAsked::Key, None);
    let (nh, _) = v.w.key();
    let (draft, proved) = v.invitation_draft(&nh, id);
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
    let id = v.invite_link(&oh, ProofAsked::Key, Some(ak));
    let (other, _) = v.w.key();
    let ch = challenge_here(&v);
    assert_eq!(word(prove_invitee(&v.store.snapshot(), &v.present(&other, id, &ch), &ch)), words::NOT_THE_INVITEE);
    let (agent, _) = v.accept_as_invitee(&ah, id);
    assert_eq!((v.part.kind(&agent), v.part.person_of_key(&ak)), (Some(PersonKind::Agent), Some(agent)));
}

/// On a start-B vault: a member whose first key our host enrolled and the key bound itself.
fn hosted_member_with_key(v: &mut Vault, hh: &KeyHandle) -> (PersonId, KeyHandle) {
    let h = v.handed();
    let (m, mh, mk) = v.member_with_device(hh, &h);
    v.fold(&mh, bind_own_key(&v.part, m, mk).unwrap(), &h).unwrap();
    (m, mh)
}

#[derive(Default)]
struct Signatures(std::collections::BTreeSet<(Name, Signer)>);

impl Signatures {
    // Each signature is judged against the same standing, including the rejected plain key.
    fn check(&mut self, draft: ActDraft, h: Handed, keys: &[(Signer, &KeyHandle)], v: &mut Vault) {
        let wanted = signer_of(&draft.kind).unwrap();
        for &(signer, key) in keys {
            let act = if signer == Signer::Kit {
                v.w.sign_kit_on(key, draft.clone(), vec![], h.now.0)
            } else {
                v.w.sign(key, draft.clone(), h.now.0)
            };
            let mut part = v.part.clone();
            let result = fold_act(&mut part, &act, &h);
            let kind = &draft.kind;
            let denies_plain_key = [
                KIND_PERSON_LET_BACK_IN, KIND_WAY_BACK_HELD, KIND_WAY_BACK_ENDED,
                KIND_SIGN_IN_SWITCH, KIND_INVITEE_ACCEPTED, KIND_INVITEE_ACCEPTED_BY_ACCOUNT,
                KIND_SUDO_MARK,
            ];
            let denied = (signer == Signer::ActingKey && denies_plain_key.contains(kind))
                || (*kind == KIND_HUMAN_BINDING && signer != Signer::NamedKey);
            assert_eq!(wanted.admits(signer), !denied, "{kind} by {signer:?}");
            if !denied {
                result.unwrap_or_else(|err| panic!("{kind} by {signer:?}: {err:?}"));
            } else {
                assert!(result.is_err(), "{kind} should refuse {signer:?}");
                assert_eq!(part, v.part);
            }
            self.0.insert((kind.clone(), signer));
        }
    }

    fn self_hosted(&mut self) {
        use Signer::*;
        let mut v = Vault::first_commit();
        let (root, public) = v.w.key();
        v.rooting = Rooting::SelfHosted { root: public };
        let rows = std::mem::take(&mut v.part);
        let admission = rooting_admissions(&rows).remove(0);
        self.check(admission.clone(), v.as_owner(), &[(VaultRoot, &root)], &mut v);
        v.fold(&root, admission, &v.as_owner()).unwrap();
        let enrol = enrol_key(&rows, v.first, public, KeyClass::Device, None).unwrap();
        self.check(enrol, v.as_owner(), &[(VaultRoot, &root)], &mut v);

        let (mut v, owner, recovery) = start_a();
        let (power, h) = (v.with_power(), v.as_owner());
        let admission = Admitted {
            person: PersonId::of(&[b"new"]), kind: PersonKind::Human,
            invitation: None, rooting: false, first: false,
        };
        self.check(ActDraft::of(KIND_PERSON_ADMITTED, &admission), power, &[(ActingKey, &owner)], &mut v);
        let (device, public) = v.w.key();
        let proof = v.w.possession(&device, v.first, KeyClass::Device);
        let enrol = enrol_key(&v.part, v.first, public, KeyClass::Device, Some(proof)).unwrap();
        let authorized = [(ActingKey, &owner), (Kit, &recovery)];
        self.check(enrol.clone(), h, &authorized, &mut v);
        v.fold(&owner, enrol, &h).unwrap();
        let remove = remove_key(&v.part, v.first, public).unwrap();
        self.check(remove, h, &[(OwnerGradeKey, &owner), (Kit, &recovery)], &mut v);
        let (root, public) = v.w.key();
        let proof = v.w.possession(&root, v.first, KeyClass::RecoveryRoot);
        let change = set_recovery_root_keys(&v.part, v.first, public, Some(v.w.kit(public)), Some(proof)).unwrap();
        self.check(change, h, &authorized, &mut v);

        let (m, key, public) = v.member_with_device(&owner, &power);
        let remove = remove_key(&v.part, m, public).unwrap();
        self.check(remove, v.handed(), &[(ActingKey, &key)], &mut v);
        let leave = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Leave, place(), true).unwrap();
        self.check(leave.act.unwrap(), v.handed(), &[(ActingKey, &key)], &mut v);
        let out = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Remove, place(), true).unwrap();
        apply(&mut v.wh, out.batch).unwrap();
        v.fold(&owner, out.act.unwrap(), &power).unwrap();
        let passkey = v.enrol(&owner, v.first, KeyClass::Passkey, &h).unwrap().0;
        let back = let_back_in(&v.store.snapshot(), &v.part, m, place(), true).unwrap();
        let keys = [(OwnerGradeKey, &owner), (Kit, &recovery), (ActingKey, &passkey)];
        self.check(back.act.unwrap(), power, &keys, &mut v);

        let id = v.invite_link(&owner, ProofAsked::Key, None);
        let (new, _) = v.w.key();
        let (accept, _) = v.invitation_draft(&new, id);
        self.check(accept, power, &[(NewKey, &new), (ActingKey, &owner)], &mut v);
    }

    fn hosted(&mut self) {
        use Signer::*;
        let (mut v, host) = start_b();
        let h = v.handed();
        let m = v.invite_and_accept(&host, PersonKind::Human);
        let leave = put_out(&v.store.snapshot(), &v.part, m, PutOutHow::Leave, place(), true).unwrap();
        self.check(leave.act.unwrap(), h, &[(OurHost, &host)], &mut v);
        let (device, public) = v.enrol(&host, m, KeyClass::Device, &h).unwrap();
        self.check(remove_key(&v.part, m, public).unwrap(), h, &[(OurHost, &host)], &mut v);
        v.fold(&device, bind_own_key(&v.part, m, public).unwrap(), &h).unwrap();
        let (_, second) = v.enrol(&host, m, KeyClass::Device, &h).unwrap();
        let bind = bind_own_key(&v.part, m, second).unwrap();
        self.check(bind, h, &[(ActingKey, &device), (OurHost, &host)], &mut v);

        let mark = SudoMark { person: v.first, opened_by_key: false, opened_at: Moment(0), last_use: Moment(0) };
        let draft = ActDraft::of(KIND_SUDO_MARK, &mark);
        self.check(draft.clone(), h, &[(OurHost, &host), (ActingKey, &device)], &mut v);
        v.w.actor = Some(v.first);
        let machine_signs = Handed { signs_people_in: Some(machine("here")), ..h };
        self.check(draft, machine_signs, &[(Machine, &host)], &mut v);
        v.w.actor = None;

        let (owner, _, [enrol, bind, root]) = first_owner_key_acts(&mut v);
        let h = v.as_owner();
        self.check(enrol.clone(), h, &[(OurHost, &host)], &mut v);
        v.fold(&host, enrol, &h).unwrap();
        self.check(bind.clone(), h, &[(NamedKey, &owner)], &mut v);
        v.fold(&owner, bind, &h).unwrap();
        v.fold(&owner, root, &h).unwrap();
        self.check(switch_back(&v.part), h, &[(OwnerGradeKey, &owner), (ActingKey, &device)], &mut v);

        let (mut v, host, invitation) = super::sign_in::hosted_with_account_invitation();
        let (draft, proved) = super::sign_in::account_accept(&v, invitation);
        let (_, member) = hosted_member_with_key(&mut v, &host);
        v.w.actor = Some(proved.person);
        let h = v.signed_in_here();
        self.check(draft, h, &[(Machine, &host), (ActingKey, &member)], &mut v);
    }

    fn way_back(&mut self) {
        use Signer::*;
        let (mut v, device, recovery) = hosted_with_kit();
        let lost = v.w.ks.public(&device).unwrap();
        let ask = way_back_ask(&mut v, vec![lost]);
        let start = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap().act;
        let h = Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() };
        self.check(start.clone(), h, &[(Box, &recovery), (ActingKey, &device)], &mut v);
        let hold = v.fold(&recovery, start, &h).unwrap().id();
        let cancel = cancel_way_back(&v.part, hold).unwrap();
        let during = Handed { now: Moment(200), ..v.as_owner() };
        self.check(cancel, during, &[(ActingKey, &device), (Kit, &recovery)], &mut v);
        let late = Handed { now: Moment(1_100), ..v.as_owner() };
        let land = land_way_back(&v.part, hold, late.now).unwrap();
        self.check(land.clone(), late, &[(ActingKey, &device)], &mut v);
        let (settler, _) = v.w.key();
        let h = Handed { signer_machine: Some(machine("here")), ..late };
        let mut acts = settle_hold(&v.part, hold, h.now).unwrap().into_iter();
        assert_eq!(acts.next(), Some(land.clone()));
        self.check(land.clone(), h, &[(Machine, &settler)], &mut v);
        v.w.after = vec![v.fold(&settler, land, &h).unwrap().id()];
        for act in acts {
            self.check(act, h, &[(Machine, &settler)], &mut v);
        }
    }

    fn companions(&mut self) {
        use Signer::*;
        let (v, owner, _) = start_a();
        let (hosted, host) = start_b();
        let (mut signed_in, signer) = start_b();
        signed_in.w.actor = Some(signed_in.first);
        for (mut v, key, signer) in [(v, owner, ActingKey), (hosted, host, OurHost), (signed_in, signer, Machine)] {
            let agent = PersonId::of(&[b"companion"]);
            v.part.admit(agent, PersonKind::Agent);
            let h = v.with_power();
            let bind = ActDraft::of(KIND_COMPANION_BOUND, &BindCompanionArgs { agent, behind: v.first });
            self.check(bind.clone(), h, &[(signer, &key)], &mut v);
            v.fold(&key, bind, &h).unwrap();
            let unbind = ActDraft::of(KIND_COMPANION_UNBOUND, &UnbindCompanionArgs { agent });
            self.check(unbind, h, &[(signer, &key)], &mut v);
        }
    }
}

#[test]
fn every_kind_counts_when_signed_as_signer_of_says_and_not_by_the_plain_acting_key_elsewhere() {
    let mut checked = Signatures::default();
    checked.self_hosted();
    checked.hosted();
    checked.way_back();
    checked.companions();
    for kind in ACT_KINDS {
        let wanted = signer_of(kind).unwrap();
        assert_eq!(wanted.counted.first(), Some(&wanted.ordinary), "{kind}");
        for signer in wanted.counted.iter().chain([&Signer::ActingKey]) {
            assert!(checked.0.contains(&(kind.clone(), *signer)), "missing {kind} by {signer:?}");
        }
        assert_eq!(wanted.signs_before_standing(), *kind == KIND_INVITEE_ACCEPTED, "{kind}");
    }
    assert_eq!(signer_of(&Name::new("grant.give")), None);
}

#[test]
fn the_draft_says_its_signer_where_the_kind_alone_does_not() {
    // An owner key's removal wants an owner key: an Admin's plain key with the power is refused (PE-11).
    let (mut v, oh, _) = start_a();
    let power = v.with_power();
    let (_, ah, _) = v.member_with_device(&oh, &power);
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

#[test]
fn plain_and_sealed_proofs_never_cross_channels_or_bindings() {
    let (mut v, oh, _) = start_a();
    let inv_id = v.invite_link(&oh, ProofAsked::Key, None);
    let (ih, ik) = v.w.key();
    let ch = challenge_here(&v);
    let b1 = [0x11u8; 32];
    let b2 = [0x22u8; 32];

    let key = v.w.ks.public(&oh).unwrap();
    let plain = v.w.ks.sign(&oh, PURPOSE_CALLER_PROOF, &ch.message()).unwrap();
    let sealed = v.w.ks.sign(&oh, PURPOSE_SEALED_CALLER_PROOF, &ch.sealed_message(&b1)).unwrap();
    let bound = |signature, channel_binding| Presented::SealedKey { key, signature, channel_binding };
    let check = |p| prove(&v.part, &v.rooting, &ch, &p);
    assert!(check(Presented::Key { key, signature: plain.clone() }).is_ok());
    assert!(check(bound(sealed.clone(), b1)).is_ok());
    for invalid in [bound(plain, b1), Presented::Key { key, signature: sealed.clone() }, bound(sealed, b2)] {
        assert_eq!(word(check(invalid)), words::BAD_PROOF);
    }

    let snap = v.store.snapshot();
    let plain_inv = v.present(&ih, inv_id, &ch);
    let msg = sealed_invitee_message(&ch, &inv_id, &b1);
    let signature = v.w.ks.sign(&ih, PURPOSE_SEALED_INVITEE_PROOF, &msg).unwrap();
    let sealed_inv = PresentedInvitee { invitation: inv_id, secret: SECRET, key: ik, signature };
    assert!(prove_invitee(&snap, &plain_inv, &ch).is_ok());
    assert!(prove_invitee_sealed(&snap, &sealed_inv, &ch, &b1).is_ok());
    assert_eq!(word(prove_invitee_sealed(&snap, &plain_inv, &ch, &b1)), words::BAD_PROOF);
    assert_eq!(word(prove_invitee(&snap, &sealed_inv, &ch)), words::BAD_PROOF);
    assert_eq!(word(prove_invitee_sealed(&snap, &sealed_inv, &ch, &b2)), words::BAD_PROOF);
}
