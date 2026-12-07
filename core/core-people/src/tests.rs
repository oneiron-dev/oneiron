//! Tests of People: one per invariant that can be shown inside this crate, the three starts, and
//! the way back in. The second pass's tests are in [`second`].

mod second;
mod settled;
mod sign_in;
mod vouch_subject;
mod hold_binding;
mod owner_put_out;
mod proved_end;
mod way_back;
mod person_let_back_in;
mod last_owner_guard;

use crate::acts::*;
use crate::invitation::{self, InvitationId, accept, invite, read_invitation, run_out, withdraw};
use crate::keys::*;
use crate::person::*;
use crate::proof::*;
use crate::start::*;
use crate::*;
use core_base::fingerprint::{Id, Purpose, check_purposes_distinct};
use core_base::register::{Refusal, RegisterBuilder, WORD_NO_SUCH_MOVE};
use core_rows::scope::{Moment, Place};
use core_secret::{KeyHandle, Keystore, PublicKey, Signature};
use core_rows::store::{Batch, Change, Stamp, words as store_words};
use core_store::{Store, WriteHandle};
use core_vault::{SignedAct, VaultId};

const P: Purpose = Purpose::new("test.people");

fn place() -> Place {
    Place::whole_world(Id::of(P, &[b"world"]))
}
fn machine(name: &str) -> Id {
    Id::of(P, &[name.as_bytes()])
}
fn stamp() -> Stamp {
    let x = Id::of(P, &[b"x"]);
    Stamp { who: x, when: Moment(1), basis: x, machine: x }
}
fn apply(w: &mut WriteHandle, b: Batch) -> Result<(), Refusal> {
    w.apply(Change::from_batch(b, &stamp())).map(|_| ())
}
fn challenge(n: u8) -> Challenge {
    Challenge { vault: None, machine: machine("here"), nonce: [n; 32], at: Moment(5) }
}
fn word<T: std::fmt::Debug>(r: Result<T, Refusal>) -> core_base::register::Name {
    r.unwrap_err().word
}

/// Keys, signing and the vault's id for one test.
struct World {
    ks: Keystore,
    vault: VaultId,
    seq: u64,
    nonce: u8,
    /// The kit's second key of each recovery root, by the root's authority key.
    kits: std::collections::BTreeMap<PublicKey, KeyHandle>,
    /// The parents that [`World::sign`] gives every act: none, or the end of a landing whose
    /// enrolment and removals are signed next.
    after: Vec<core_vault::ActId>,
    /// The actor that [`World::sign`] names in every act's frame: none, or the person a machine
    /// that signs people in signs for.
    actor: Option<PersonId>,
}

impl World {
    fn new() -> World {
        World { ks: Keystore::in_memory(), vault: VaultId::of(&[b"vault"]), seq: 0, nonce: 0, kits: Default::default(), after: vec![], actor: None }
    }
    fn key(&mut self) -> (KeyHandle, PublicKey) {
        let h = self.ks.generate();
        let k = self.ks.public(&h).unwrap();
        (h, k)
    }
    fn sign(&mut self, h: &KeyHandle, draft: ActDraft, at: u64) -> SignedAct {
        self.sign_after(h, draft, self.after.clone(), at)
    }
    fn sign_after(&mut self, h: &KeyHandle, draft: ActDraft, parents: Vec<core_vault::ActId>, at: u64) -> SignedAct {
        self.seq += 1;
        let signer = self.ks.public(h).unwrap();
        let body = match self.actor {
            Some(actor) => draft.body_for(actor, Some(self.vault), signer, self.seq, parents, Moment(at)),
            None => draft.body(Some(self.vault), signer, self.seq, parents, Moment(at)),
        };
        SignedAct::sign(body, &self.ks, h).unwrap()
    }
    /// Signs as the printed kit: the recovery root's authority key `h`, with the seed's second
    /// signature after the payload.
    fn sign_kit_on(&mut self, h: &KeyHandle, draft: ActDraft, parents: Vec<core_vault::ActId>, at: u64) -> SignedAct {
        self.seq += 1;
        let signer = self.ks.public(h).unwrap();
        let mut body = draft.body(Some(self.vault), signer, self.seq, parents, Moment(at));
        let second = self.ks.sign(&self.kits[&signer], PURPOSE_KIT_SECOND, &kit_message(&body, &body.payload)).unwrap();
        kit_add_second(&mut body, &second);
        SignedAct::sign(body, &self.ks, h).unwrap()
    }
    /// The kit's second key of the recovery root `root`: made here, held by this world.
    fn kit(&mut self, root: PublicKey) -> PublicKey {
        let (ah, ak) = self.key();
        self.kits.insert(root, ah);
        ak
    }
    fn possession(&self, h: &KeyHandle, person: PersonId, class: KeyClass) -> Signature {
        let key = self.ks.public(h).unwrap();
        self.ks.sign(h, PURPOSE_KEY_POSSESSION, &possession_message(Some(self.vault), person, key, class)).unwrap()
    }
    fn key_proof(&self, h: &KeyHandle, ch: &Challenge) -> Presented {
        Presented::Key { key: self.ks.public(h).unwrap(), signature: self.ks.sign(h, PURPOSE_CALLER_PROOF, &ch.message()).unwrap() }
    }
    fn sign_in(&self, host: &KeyHandle, person: PersonId, ch: &Challenge) -> Presented {
        Presented::SignIn { person, vouch: self.ks.sign(host, PURPOSE_SIGN_IN_VOUCH, &ch.sign_in_message(person)).unwrap() }
    }
    /// Our host's vouch that `person` signed in to the account `subject` (join line D16).
    fn sign_in_to(&self, host: &KeyHandle, person: PersonId, subject: Id, ch: &Challenge) -> Presented {
        Presented::Account { person, subject, vouch: self.ks.sign(host, PURPOSE_SIGN_IN_VOUCH, &ch.account_sign_in_message(person, &subject)).unwrap() }
    }
    fn next_nonce(&mut self) -> [u8; 32] {
        self.nonce += 1;
        [self.nonce; 32]
    }
}

/// One vault under test: a store, People's part and the first person.
struct Vault {
    w: World,
    store: Store,
    wh: WriteHandle,
    part: PeoplePart,
    rooting: Rooting,
    first: PersonId,
}

impl Vault {
    /// The first commit, the same in all three starts.
    fn first_commit() -> Vault {
        let (store, mut wh) = Store::open_in_memory();
        let first = PersonId::of(&[b"first"]);
        apply(&mut wh, first_person(first, PersonKind::Human, "the owner", place())).unwrap();
        let part = part_from_rows(&store.snapshot());
        Vault { w: World::new(), store, wh, part, rooting: Rooting::None, first }
    }
    /// The strictest values, with the machine `here` at the vault's root.
    fn handed(&self) -> Handed {
        Handed { root_machine: Some(machine("here")), ..Handed::new(self.rooting, Moment(0)) }
    }
    fn as_owner(&self) -> Handed {
        Handed { person_is_owner: true, ..self.handed() }
    }
    fn with_power(&self) -> Handed {
        Handed { power: Power::Holds, ..self.handed() }
    }
    fn fold(&mut self, signer: &KeyHandle, draft: ActDraft, h: &Handed) -> Result<SignedAct, Refusal> {
        let act = self.w.sign(signer, draft, h.now.0);
        fold_act(&mut self.part, &act, h)?;
        Ok(act)
    }
    /// The settling machine `here` signs, with `by`, every act of the hold's end at `at`, and
    /// they are folded in order: the values the Gate hands are `h` with that machine as signer.
    fn settle(&mut self, by: &KeyHandle, hold: core_vault::ActId, at: u64, h: &Handed) -> Result<usize, Refusal> {
        let h = Handed { signer_machine: Some(machine("here")), ..*h };
        let acts = settle_hold(&self.part, hold, Moment(at))?;
        // The end first; each act of its landing names the end among its parents.
        let mut end = None;
        for d in &acts {
            let act = self.w.sign_after(by, d.clone(), end.into_iter().collect(), at);
            fold_act(&mut self.part, &act, &h)?;
            end = end.or(Some(act.id()));
        }
        Ok(acts.len())
    }
    /// Folds an act of the printed kit whose authority key is `root`.
    fn fold_kit(&mut self, root: &KeyHandle, draft: ActDraft, h: &Handed) -> Result<SignedAct, Refusal> {
        let act = self.w.sign_kit_on(root, draft, vec![], h.now.0);
        fold_act(&mut self.part, &act, h)?;
        Ok(act)
    }
    /// Invites a person on `machine("here")`, signs the admission with `inviter_key`, accepts.
    fn invite_and_accept(&mut self, inviter_key: &KeyHandle, inviter: PersonId, kind: PersonKind) -> PersonId {
        let nonce = self.w.next_nonce();
        let rooted = self.rooting != Rooting::None;
        let d = invite(&self.part, inviter, kind, "someone", machine("here"), Moment(10), 1_000, nonce, rooted).unwrap();
        let id = d.invitation.id;
        let signed = d.admission.clone().map(|a| self.w.sign(inviter_key, a, 10));
        apply(&mut self.wh, d.batch(signed, place()).unwrap()).unwrap();
        let acc = accept(&self.store.snapshot(), &id, machine("here"), Moment(20), place()).unwrap();
        apply(&mut self.wh, acc.batch).unwrap();
        if let Some(adm) = acc.admission {
            let h = self.with_power();
            fold_act(&mut self.part, &adm, &h).unwrap();
        } else {
            self.part = part_from_rows(&self.store.snapshot());
        }
        acc.person
    }
}

/// Start A: the owner's key roots the vault; returns the owner's device key and recovery root.
fn start_a() -> (Vault, KeyHandle, KeyHandle) {
    let mut v = Vault::first_commit();
    let (oh, ok) = v.w.key();
    let (rh, rk) = v.w.key();
    v.rooting = Rooting::SelfHosted { root: ok };
    let poss = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let h = v.as_owner();
    let rows = std::mem::take(&mut v.part);
    for d in root_self_hosted_with_kit(&rows, ok, rk, v.w.kit(rk), poss).unwrap() {
        v.fold(&oh, d, &h).unwrap();
    }
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
    (v, oh, rh)
}

/// Start B: our host's key roots the vault; returns our host's key.
fn start_b() -> (Vault, KeyHandle) {
    let mut v = Vault::first_commit();
    let (hh, hk) = v.w.key();
    v.rooting = Rooting::Hosted { host: hk };
    let h = v.as_owner();
    let rows = std::mem::take(&mut v.part);
    for d in root_hosted(&rows).unwrap() {
        v.fold(&hh, d, &h).unwrap();
    }
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
    (v, hh)
}

/// On a start-B vault, the owner's first key: our host enrols, the key binds itself and sets the
/// recovery root, in one commit. Returns the device key and the recovery root.
fn first_owner_key_on_host(v: &mut Vault, host: &KeyHandle) -> (KeyHandle, KeyHandle) {
    let (dh, dk) = v.w.key();
    let (rh, rk) = v.w.key();
    let poss = v.w.possession(&dh, v.first, KeyClass::Device);
    let rposs = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let f = first_owner_key_hosted_with_kit(&v.part, v.first, dk, poss, (rk, v.w.kit(rk)), rposs).unwrap();
    let h = v.as_owner();
    v.fold(host, f.enrol, &h).unwrap();
    v.fold(&dh, f.bind, &h).unwrap();
    v.fold(&dh, f.recovery_root, &h).unwrap();
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
    (dh, rh)
}

impl Vault {
    /// A key for `person`, vouched for by `voucher` (a key of the person or a holder of the power).
    fn enrol(&mut self, voucher: &KeyHandle, person: PersonId, class: KeyClass, h: &Handed) -> Result<(KeyHandle, PublicKey), Refusal> {
        let (nh, nk) = self.w.key();
        let poss = self.w.possession(&nh, person, class);
        let d = enrol_key(&self.part, person, nk, class, Some(poss))?;
        self.fold(voucher, d, h)?;
        Ok((nh, nk))
    }
}

// ---------------------------------------------------------------------------------------------

#[test]
fn the_tables_have_no_faults() {
    assert!(PERSON_LIFE.faults(INVARIANTS).is_empty(), "{:?}", PERSON_LIFE.faults(INVARIANTS));
    assert!(OWNER_KEY_LIFE.faults(INVARIANTS).is_empty(), "{:?}", OWNER_KEY_LIFE.faults(INVARIANTS));
    assert!(WAY_BACK_LIFE.faults(INVARIANTS).is_empty(), "{:?}", WAY_BACK_LIFE.faults(INVARIANTS));
}

#[test]
fn kinds_words_act_kinds_and_purposes_are_declared_once() {
    let owner = core_base::register::Name::new("people");
    let mut names = RegisterBuilder::new("name");
    for n in words().into_iter().chain(ACT_KINDS.iter().cloned()) {
        assert!(n.is_under(&owner), "{n} is under People's prefix");
        names.declare(&owner, n, ()).unwrap();
    }
    let mut kinds_list = RegisterBuilder::new("kind");
    for k in kinds() {
        kinds_list.declare(&owner, k.name.clone(), ()).unwrap();
        assert!(k.travels());
    }
    check_purposes_distinct(&purposes()).unwrap();
    let ids: Vec<&str> = INVARIANTS.iter().map(|i| i.id).collect();
    for (i, id) in ids.iter().enumerate() {
        assert!(!ids[..i].contains(id), "{id} is listed twice");
    }
}

#[test]
fn pe_1_one_roster_for_humans_and_agents_one_record_per_person() {
    let (mut v, oh, _) = start_a();
    let human = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let agent = v.invite_and_accept(&oh, v.first, PersonKind::Agent);
    assert_eq!(v.part.everyone_in().len(), 3);
    assert_eq!(v.part.kind(&human), Some(PersonKind::Human));
    assert_eq!(v.part.kind(&agent), Some(PersonKind::Agent));
    assert_eq!(read_person(&v.store.snapshot(), &agent).unwrap().kind, PersonKind::Agent);
    // The same person admitted again is refused: one record per person.
    let again = ActDraft::of(KIND_PERSON_ADMITTED, &Admitted { person: agent, kind: PersonKind::Agent, invitation: None, rooting: false, first: false });
    let h = v.with_power();
    assert_eq!(word(v.fold(&oh, again, &h)), words::ALREADY_ON_ROSTER);
}

#[test]
fn pe_2_leaving_ends_access_and_keeps_the_record() {
    let (mut v, oh, _) = start_a();
    let agent = v.invite_and_accept(&oh, v.first, PersonKind::Agent);
    let h = v.with_power();
    let (ah, _) = v.enrol(&oh, agent, KeyClass::Device, &h).unwrap();
    let ch = challenge(1);
    assert_eq!(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&ah, &ch)).unwrap().person, agent);

    let mv = put_out(&v.store.snapshot(), &v.part, agent, PutOutHow::Leave, place(), true).unwrap();
    apply(&mut v.wh, mv.batch).unwrap();
    v.fold(&ah, mv.act.unwrap(), &v.handed()).unwrap();

    assert!(!v.part.is_in(&agent));
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&ah, &ch))), words::KEY_NOT_BOUND);
    let row = read_person(&v.store.snapshot(), &agent).expect("the record stays");
    assert_eq!(row.standing, Standing::Out);
    // The table has no row out of "out" (TRIAL[people-5]).
    let err = put_out(&v.store.snapshot(), &v.part, agent, PutOutHow::Leave, place(), true).unwrap_err();
    assert_eq!(err.word, WORD_NO_SUCH_MOVE);
}

#[test]
fn pe_3_a_new_key_is_an_owners_only_when_something_already_theirs_vouches() {
    let (mut v, oh, _) = start_a();
    // A second Owner: their first key is vouched for by an owner key of the one who added them.
    let second = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let owner_with_power = Handed { power: Power::Holds, ..v.as_owner() };
    let (sh, sk) = v.enrol(&oh, second, KeyClass::Device, &owner_with_power).unwrap();
    assert!(v.part.key_record(&sk).unwrap().owner_grade);
    // Once they hold a key, nobody else adds one for them, power or not.
    assert_eq!(word(v.enrol(&oh, second, KeyClass::Device, &owner_with_power)), words::NO_VOUCHER);
    // A key of their own vouches.
    let (_, own) = v.enrol(&sh, second, KeyClass::Device, &v.as_owner()).unwrap();
    assert!(v.part.key_record(&own).unwrap().owner_grade);
    // A key that is on nobody's roster vouches for nothing.
    let (stranger, _) = v.w.key();
    assert_eq!(word(v.enrol(&stranger, second, KeyClass::Device, &v.as_owner())), words::NO_VOUCHER);
    // A member's key does not become an owner's when Grant later makes them an Owner.
    let member = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (mh, mk) = v.enrol(&oh, member, KeyClass::Device, &v.with_power()).unwrap();
    assert!(!v.part.key_record(&mk).unwrap().owner_grade);
    let ch = challenge(2);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&mh, &ch)).unwrap();
    assert_eq!(proved.owner_grade().unwrap_err().word, words::NOT_OWNER_GRADE);
}

#[test]
fn pe_4_an_invitation_is_accepted_at_most_once_and_never_after_withdraw_or_end() {
    let (mut v, oh, _) = start_a();
    let mk = |v: &mut Vault, oh: &KeyHandle| -> InvitationId {
        let nonce = v.w.next_nonce();
        let d = invite(&v.part, v.first, PersonKind::Human, "x", machine("here"), Moment(10), 100, nonce, true).unwrap();
        let id = d.invitation.id;
        let signed = v.w.sign(oh, d.admission.clone().unwrap(), 10);
        apply(&mut v.wh, d.batch(Some(signed), place()).unwrap()).unwrap();
        id
    };
    // Accepted once; the second accept is refused, and a second accept made from the same view is stale.
    let one = mk(&mut v, &oh);
    let view = v.store.snapshot();
    let a1 = accept(&view, &one, machine("here"), Moment(20), place()).unwrap();
    let a2 = accept(&view, &one, machine("here"), Moment(20), place()).unwrap();
    apply(&mut v.wh, a1.batch).unwrap();
    assert_eq!(apply(&mut v.wh, a2.batch).unwrap_err().word, store_words::STALE);
    assert_eq!(word(accept(&v.store.snapshot(), &one, machine("here"), Moment(21), place())), words::INVITATION_CLOSED);
    // Withdrawn: never accepted after.
    let two = mk(&mut v, &oh);
    apply(&mut v.wh, withdraw(&v.store.snapshot(), &two, place()).unwrap()).unwrap();
    assert_eq!(word(accept(&v.store.snapshot(), &two, machine("here"), Moment(20), place())), words::INVITATION_CLOSED);
    // Past its end: refused even before the run-out has fired; the run-out waits for the end.
    let three = mk(&mut v, &oh);
    assert_eq!(word(accept(&v.store.snapshot(), &three, machine("here"), Moment(110), place())), words::INVITATION_RAN_OUT);
    assert_eq!(word(run_out(&v.store.snapshot(), &three, Moment(50), place())), words::INVITATION_NOT_OVER);
    apply(&mut v.wh, run_out(&v.store.snapshot(), &three, Moment(110), place()).unwrap()).unwrap();
    let (inv, _) = read_invitation(&v.store.snapshot(), &three).unwrap();
    assert_eq!(inv.state, invitation::InvitationState::RanOut);
    // A signed admission that is not the invitation's is not carried.
    let nonce = v.w.next_nonce();
    let d = invite(&v.part, v.first, PersonKind::Human, "y", machine("here"), Moment(10), 100, nonce, true).unwrap();
    let wrong = ActDraft::of(KIND_PERSON_ADMITTED, &Admitted { person: v.first, kind: PersonKind::Human, invitation: None, rooting: false, first: false });
    let wrong = v.w.sign(&oh, wrong, 10);
    assert_eq!(word(d.batch(Some(wrong), place())), words::ADMISSION_MISMATCH);
}

#[test]
fn pe_5_an_invitation_is_admitted_only_on_the_machine_it_names() {
    let (mut v, oh, _) = start_a();
    let nonce = v.w.next_nonce();
    let d = invite(&v.part, v.first, PersonKind::Agent, "x", machine("here"), Moment(10), 100, nonce, true).unwrap();
    let id = d.invitation.id;
    let signed = v.w.sign(&oh, d.admission.clone().unwrap(), 10);
    apply(&mut v.wh, d.batch(Some(signed), place()).unwrap()).unwrap();
    assert_eq!(word(accept(&v.store.snapshot(), &id, machine("elsewhere"), Moment(20), place())), words::WRONG_MACHINE);
    assert!(accept(&v.store.snapshot(), &id, machine("here"), Moment(20), place()).is_ok());
}

#[test]
fn pe_6_a_hosted_fold_refuses_a_human_binding_the_host_signs_alone() {
    let (mut v, hh) = start_b();
    let (dh, dk) = v.w.key();
    let poss = v.w.possession(&dh, v.first, KeyClass::Device);
    let h = v.as_owner();
    v.fold(&hh, enrol_key(&v.part, v.first, dk, KeyClass::Device, Some(poss)).unwrap(), &h).unwrap();
    assert_eq!(v.part.key_record(&dk).unwrap().state, KeyState::Enrolled);
    assert_eq!(v.part.person_of_key(&dk), None, "enrolled on our host's word, it speaks for nobody yet");
    let bind = bind_own_key(&v.part, v.first, dk).unwrap();
    assert_eq!(word(v.fold(&hh, bind.clone(), &h)), words::BINDING_NOT_SELF);
    v.fold(&dh, bind, &h).unwrap();
    assert_eq!(v.part.person_of_key(&dk), Some(v.first));
}

#[test]
fn pe_7_once_an_owner_key_was_held_a_sign_in_alone_no_longer_vouches() {
    let (mut v, hh) = start_b();
    let ch = challenge(3);
    assert!(prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap().owner_grade);
    let (dh, _) = first_owner_key_on_host(&mut v, &hh);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap();
    assert_eq!(proved.owner_grade().unwrap_err().word, words::NOT_OWNER_GRADE, "it still proves for use");
    let h = v.as_owner();
    assert_eq!(word(v.enrol(&hh, v.first, KeyClass::Device, &h)), words::HOST_ALONE);
    // The switch back is made with an owner key, never by our host.
    let switch = switch_back_to_sign_in(&v.part);
    assert_eq!(word(v.fold(&hh, switch.clone(), &h)), words::NOT_AN_OWNER_KEY);
    v.fold(&dh, switch, &h).unwrap();
    assert!(prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap().owner_grade);
    // A key enrolled later, which the switch did not see, arms the vault again.
    let (nh, nk) = v.enrol(&hh, v.first, KeyClass::Device, &h).unwrap();
    v.fold(&nh, bind_own_key(&v.part, v.first, nk).unwrap(), &h).unwrap();
    assert!(!prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap().owner_grade);
}

#[test]
fn pe_8_the_first_owner_key_makes_the_recovery_root_in_the_same_commit() {
    let (mut v, hh) = start_b();
    let (dh, dk) = v.w.key();
    let (rh, rk) = v.w.key();
    let poss = v.w.possession(&dh, v.first, KeyClass::Device);
    let rposs = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let f = first_owner_key_hosted_with_kit(&v.part, v.first, dk, poss, (rk, v.w.kit(rk)), rposs).unwrap();
    let h = v.as_owner();
    v.fold(&hh, f.enrol, &h).unwrap();
    v.fold(&dh, f.bind, &h).unwrap();
    assert_eq!(word(check_commit(&v.part, &v.rooting, &[v.first])), words::RECOVERY_ROOT_MISSING);
    v.fold(&dh, f.recovery_root, &h).unwrap();
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
    assert_eq!(v.part.recovery_root_of(&v.first), Some(rk));
}

#[test]
fn pe_9_a_removed_key_never_comes_back() {
    let (mut v, oh, _) = start_a();
    let h = v.as_owner();
    let (sh, sk) = v.enrol(&oh, v.first, KeyClass::Device, &h).unwrap();
    v.fold(&oh, remove_key(&v.part, v.first, sk).unwrap(), &h).unwrap();
    assert_eq!(v.part.key_record(&sk).unwrap().state, KeyState::Without);
    let ch = challenge(4);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&sh, &ch))), words::KEY_NOT_BOUND);
    let poss = v.w.possession(&sh, v.first, KeyClass::Device);
    let again = ActDraft::of(KIND_KEY_ENROLLED, &KeyEnrolment { person: v.first, key: sk, class: KeyClass::Device, possession: Some(poss) });
    assert_eq!(word(v.fold(&oh, again, &h)), words::KEY_NOT_FRESH);
    assert_eq!(word(enrol_key(&v.part, v.first, sk, KeyClass::Device, None)), words::KEY_NOT_FRESH);
}

#[test]
fn pe_10_a_passkey_is_limited() {
    let (mut v, oh, _) = start_a();
    let h = v.as_owner();
    let (ph, pk) = v.enrol(&oh, v.first, KeyClass::Passkey, &h).unwrap();
    assert!(v.part.key_record(&pk).unwrap().limited);
    // The passkey vouches for the next device, which is then limited too.
    let (lh, lk) = v.enrol(&ph, v.first, KeyClass::Device, &h).unwrap();
    assert!(v.part.key_record(&lk).unwrap().limited);
    assert_eq!(word(v.enrol(&lh, v.first, KeyClass::Device, &h)), words::LIMITED_KEY);
    let owner_key = v.part.keys_of(&v.first).into_iter().find(|k| *k != pk && *k != lk && v.part.key_record(k).unwrap().class == KeyClass::Device).unwrap();
    assert_eq!(word(v.fold(&ph, remove_key(&v.part, v.first, owner_key).unwrap(), &h)), words::LIMITED_KEY);
    let (rh, rk) = v.w.key();
    let rposs = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let rkit = v.w.kit(rk);
    assert_eq!(word(v.fold(&ph, set_recovery_root_keys(&v.part, v.first, rk, Some(rkit), Some(rposs)).unwrap(), &h)), words::LIMITED_KEY);
    let ch = challenge(5);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&ph, &ch)).unwrap();
    assert_eq!(proved.strength, Strength::LimitedKey);
    assert_eq!(proved.at_least(Strength::Key).unwrap_err().word, words::PROOF_TOO_WEAK);
    // A passkey removes itself.
    v.fold(&ph, remove_key(&v.part, v.first, pk).unwrap(), &h).unwrap();
}

#[test]
fn pe_11_only_an_owner_key_removes_an_owner_key() {
    let (mut v, oh, _) = start_a();
    let member = v.invite_and_accept(&oh, v.first, PersonKind::Human);
    let (mh, _) = v.enrol(&oh, member, KeyClass::Device, &v.with_power()).unwrap();
    let owner_key = v.part.keys_of(&v.first).into_iter().find(|k| v.part.key_record(k).unwrap().class == KeyClass::Device).unwrap();
    let with_power = v.with_power();
    assert_eq!(word(v.fold(&mh, remove_key(&v.part, v.first, owner_key).unwrap(), &with_power)), words::NOT_AN_OWNER_KEY);
    // On our host, the host never removes an owner key once it was held.
    let (mut b, hh) = start_b();
    let (_, _) = first_owner_key_on_host(&mut b, &hh);
    let dk = b.part.keys_of(&b.first).into_iter().find(|k| b.part.key_record(k).unwrap().class == KeyClass::Device).unwrap();
    let h = b.as_owner();
    assert_eq!(word(b.fold(&hh, remove_key(&b.part, b.first, dk).unwrap(), &h)), words::HOST_ALONE);
}

#[test]
fn va_4_the_way_back_in_never_falls_silently_to_a_weaker_proof() {
    // With no recovery root there is no way back by sign-in; nothing weaker stands in for it.
    let (mut v, hh) = start_b();
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = |possession: Signature| WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession, remove: vec![] };
    assert_eq!(word(open_hold(&v.part, ask(poss), Moment(0), 10, machine("here"))), words::NO_RECOVERY_ROOT);
    // A sign-in is never taken where a key is asked for.
    let ch = challenge(6);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap();
    assert_eq!(proved.at_least(Strength::Key).unwrap_err().word, words::PROOF_TOO_WEAK);
    // Once the vault has an owner key, the way back by sign-in only holds; it never enrols at once.
    let (_, rh) = first_owner_key_on_host(&mut v, &hh);
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss, remove: vec![] };
    let start = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap();
    let h = Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() };
    v.fold(&rh, start.act, &h).unwrap();
    assert_eq!(v.part.person_of_key(&nk), None, "the owner-grade change waits");
}

#[test]
fn va_5_a_cancel_of_the_wait_is_final() {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss, remove: vec![] };
    let start = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap();
    assert_eq!(start.due, Moment(1_100));
    assert_eq!(start.ask, vec![v.w.ks.public(&dh).unwrap()], "the other keys of the owner are asked");
    let h = Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() };
    let hold = v.fold(&rh, start.act, &h).unwrap().id();
    // A request to cancel is a key of the person's; it changes no standing by itself.
    let (stranger, _) = v.w.key();
    assert_eq!(word(v.fold(&stranger, cancel_way_back(&v.part, hold).unwrap(), &h)), words::NO_VOUCHER);
    let before = v.part.clone();
    v.fold(&dh, cancel_way_back(&v.part, hold).unwrap(), &h).unwrap();
    assert_eq!(v.part.hold(&hold).unwrap().state, WayBackState::Waiting);
    assert_eq!(v.part.ended_since(&before), vec![]);
    // The settling machine answers it with the hold's one end: cancelled, before the wait is over.
    let (mh, _) = v.w.key();
    assert_eq!(v.settle(&mh, hold, 200, &h).unwrap(), 1);
    assert_eq!(v.part.hold(&hold).unwrap().state, WayBackState::Cancelled);
    // Final: no second end, no landing after it, at any time; a later request is too late.
    assert_eq!(word(v.settle(&mh, hold, 2_000, &h)), words::HOLD_NOT_WAITING);
    let landing = ActDraft::of(KIND_WAY_BACK_ENDED, &WayBackEnd { hold, how: HowEnded::Landed });
    let late = Handed { now: Moment(2_000), signer_machine: Some(machine("here")), ..v.as_owner() };
    assert_eq!(word(v.fold(&mh, landing, &late)), words::HOLD_NOT_WAITING);
    assert_eq!(word(cancel_way_back(&v.part, hold)), words::CANCEL_TOO_LATE);
    assert_eq!(v.part.person_of_key(&nk), None);
}

#[test]
fn va_7_no_staff_override() {
    let (mut v, hh) = start_b();
    first_owner_key_on_host(&mut v, &hh);
    let h = Handed { now: Moment(100), ..v.as_owner() };
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    // Our host cannot start the way back in, enrol an owner key, set a recovery root, or admit by the rooting.
    let held = ActDraft::of(KIND_WAY_BACK_HELD, &WayBackHeld { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss.clone(), remove: vec![], ends_at: Moment(100), settles: machine("here") });
    assert_eq!(word(v.fold(&hh, held, &h)), words::NO_RECOVERY_ROOT);
    assert_eq!(word(v.fold(&hh, enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(poss)).unwrap(), &h)), words::HOST_ALONE);
    let (rh, rk) = v.w.key();
    let rposs = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let rkit = v.w.kit(rk);
    assert_eq!(word(v.fold(&hh, set_recovery_root_keys(&v.part, v.first, rk, Some(rkit), Some(rposs)).unwrap(), &h)), words::NO_VOUCHER);
    let someone = PersonId::of(&[b"someone"]);
    let admit = ActDraft::of(KIND_PERSON_ADMITTED, &Admitted { person: someone, kind: PersonKind::Human, invitation: None, rooting: true, first: false });
    assert_eq!(word(v.fold(&hh, admit, &h)), words::NOT_THE_ROOTING);
}

#[test]
fn the_way_back_by_sign_in_lands_after_the_wait() {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    let lost = v.w.ks.public(&dh).unwrap();
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let ask = WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession: poss, remove: vec![lost] };
    let start = open_hold(&v.part, ask, Moment(100), 1_000, machine("here")).unwrap();
    let h = Handed { now: Moment(100), recovery_wait: Some(1_000), ..v.as_owner() };
    let hold = v.fold(&rh, start.act, &h).unwrap().id();
    assert_eq!(word(settle_hold(&v.part, hold, Moment(500))), words::WAIT_NOT_OVER);
    let (mh, _) = v.w.key();
    let landed = || ActDraft::of(KIND_WAY_BACK_ENDED, &WayBackEnd { hold, how: HowEnded::Landed });
    // The end is judged by ITS stamp against the end the hold names. The reader's clock is not
    // asked: the same signed bytes get the same verdict whatever `now` the reading machine has.
    let early = v.w.sign(&mh, landed(), 500);
    let on_time = v.w.sign(&mh, landed(), 1_100);
    for reader_now in [0, 500, 1_100, 9_000_000] {
        let here = Handed { now: Moment(reader_now), signer_machine: Some(machine("here")), ..v.as_owner() };
        let mut p = v.part.clone();
        assert_eq!(fold_act(&mut p, &early, &here).unwrap_err().word, words::WAIT_NOT_OVER);
        fold_act(&mut p, &on_time, &here).unwrap();
        assert_eq!(p.hold(&hold).unwrap().state, WayBackState::Landed);
    }
    // Not the settling machine: refused. A machine of the vault that the hold does not name too.
    let elsewhere = Handed { signer_is_machine: true, signer_machine: Some(machine("there")), ..v.as_owner() };
    assert_eq!(fold_act(&mut v.part.clone(), &on_time, &elsewhere).unwrap_err().word, words::NO_VOUCHER);
    assert_eq!(fold_act(&mut v.part.clone(), &on_time, &v.as_owner()).unwrap_err().word, words::NO_VOUCHER);
    // The landing: the end, the enrolment and the removal, each an act of its own.
    assert_eq!(v.settle(&mh, hold, 1_100, &v.as_owner()).unwrap(), 3);
    assert_eq!(v.part.person_of_key(&nk), Some(v.first));
    assert_eq!(v.part.person_of_key(&lost), None);
    assert!(v.part.key_record(&nk).unwrap().owner_grade);
    check_commit(&v.part, &v.rooting, &[v.first]).unwrap();
}

#[test]
fn start_a_binds_the_first_person_to_the_owner_key_with_a_recovery_root() {
    let (v, oh, rh) = start_a();
    let ok = v.w.ks.public(&oh).unwrap();
    assert_eq!(v.part.person_of_key(&ok), Some(v.first));
    assert_eq!(v.part.recovery_root_of(&v.first), Some(v.w.ks.public(&rh).unwrap()));
    assert!(v.part.owner_key_required());
    let ch = challenge(7);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.key_proof(&oh, &ch)).unwrap();
    assert_eq!((proved.person, proved.strength, proved.owner_grade), (v.first, Strength::Key, true));
    assert_eq!(word(prove(&v.part, &v.rooting, &challenge(8), &v.w.key_proof(&oh, &ch))), words::BAD_PROOF);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &Presented::OneMachine)), words::ROOTED);
}

#[test]
fn start_b_first_person_holds_no_key_and_proves_by_sign_in() {
    let (v, hh) = start_b();
    assert!(v.part.keys_of(&v.first).is_empty());
    assert!(!v.part.owner_key_required());
    let ch = challenge(9);
    let proved = prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&hh, v.first, &ch)).unwrap();
    assert_eq!((proved.person, proved.kind, proved.strength), (v.first, ProofKind::SignIn, Strength::HostWord));
    let mut w2 = World::new();
    let (fake, _) = w2.key();
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &w2.sign_in(&fake, v.first, &ch))), words::BAD_PROOF);
}

#[test]
fn start_c_one_machine_owner_proves_from_rows_and_the_rooting_signs_the_rows() {
    let mut v = Vault::first_commit();
    let (oh, ok) = v.w.key();
    let agent = v.invite_and_accept(&oh, v.first, PersonKind::Agent);
    assert_eq!(v.part.everyone_in().len(), 2, "with no root the part is made from rows");
    let ch = challenge(10);
    let proved = prove(&v.part, &Rooting::None, &ch, &Presented::OneMachine).unwrap();
    assert_eq!((proved.person, proved.owner_grade), (v.first, true));
    assert_eq!(word(prove(&v.part, &Rooting::None, &ch, &v.w.key_proof(&oh, &ch))), words::KEY_NOT_BOUND);
    check_commit(&v.part, &Rooting::None, &[v.first]).unwrap();
    let no_root = Handed::new(Rooting::None, Moment(0));
    let draft = enrol_key(&v.part, v.first, ok, KeyClass::Device, None).unwrap();
    assert_eq!(word(v.fold(&oh, draft, &no_root)), words::NO_ROOT);
    // Rooting it later: the owner's key signs one admission per row, then binds itself.
    let (rh, rk) = v.w.key();
    v.rooting = Rooting::SelfHosted { root: ok };
    let poss = v.w.possession(&rh, v.first, KeyClass::RecoveryRoot);
    let rows = Vault::first_commit_part(&v);
    v.part = PeoplePart::default();
    let h = v.as_owner();
    for d in root_self_hosted_with_kit(&rows, ok, rk, v.w.kit(rk), poss).unwrap() {
        let act = v.w.sign(&oh, d, 0);
        fold_act(&mut v.part, &act, &h).unwrap();
    }
    assert!(v.part.is_in(&agent));
    assert_eq!(v.part.person_of_key(&ok), Some(v.first));
}

impl Vault {
    /// The part as the rows give it, for the rooting of a vault that had none.
    fn first_commit_part(v: &Vault) -> PeoplePart {
        part_from_rows(&v.store.snapshot())
    }
}

#[test]
fn the_last_owner_is_not_put_out_on_grants_answer() {
    let (mut v, oh, _) = start_a();
    let mv = put_out(&v.store.snapshot(), &v.part, v.first, PutOutHow::Leave, place(), true).unwrap();
    let h = Handed { person_is_last_owner: true, ..v.as_owner() };
    assert_eq!(word(v.fold(&oh, mv.act.unwrap(), &h)), words::LAST_OWNER);
    assert!(v.part.is_in(&v.first));
}

#[test]
fn a_refused_act_leaves_the_part_unchanged() {
    let (mut v, oh, _) = start_a();
    let before = v.part.clone();
    let (stranger, _) = v.w.key();
    assert!(v.enrol(&stranger, v.first, KeyClass::Device, &v.as_owner()).is_err());
    assert_eq!(v.part, before);
    let not_ours = ActDraft { kind: core_base::register::Name::new("grant.give"), payload: vec![] };
    assert_eq!(word(v.fold(&oh, not_ours, &v.handed())), words::NOT_PEOPLES_KIND);
    let garbled = ActDraft { kind: KIND_KEY_REMOVED, payload: vec![0xff] };
    assert_eq!(word(v.fold(&oh, garbled, &v.handed())), words::BAD_PAYLOAD);
    assert_eq!(v.part, before);
}

#[test]
fn the_check_refuses_a_change_that_leaves_no_way_to_own() {
    let (mut v, oh, rh) = start_a();
    let h = v.as_owner();
    let rk = v.w.ks.public(&rh).unwrap();
    let ok = v.w.ks.public(&oh).unwrap();
    v.fold(&oh, remove_key(&v.part, v.first, rk).unwrap(), &h).unwrap();
    v.fold(&oh, remove_key(&v.part, v.first, ok).unwrap(), &h).unwrap();
    assert_eq!(word(check_commit(&v.part, &v.rooting, &[v.first])), words::NO_WAY_TO_OWN);
    assert_eq!(word(check_commit(&v.part, &v.rooting, &[])), words::NO_OWNER_IN);
}

mod team_rotation;
