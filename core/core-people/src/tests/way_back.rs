//! Tests of the design mend of 1 Dec 2026: the recovery wait kept by the vault (card T24) and the
//! one answer "whom does this signer prove" (card T23). Each proves a promise of VA-5 or a door.

use super::*;
use crate::whom::{ProvedBy, SignerSeen, whom_signer_proves};
use core_vault::{ActId};

/// Start B with the owner's first key and kit. Returns the host's key, the owner's device key and
/// the recovery root's authority key.
fn hosted_with_kit() -> (Vault, KeyHandle, KeyHandle, KeyHandle) {
    let (mut v, hh) = start_b();
    let (dh, rh) = first_owner_key_on_host(&mut v, &hh);
    (v, hh, dh, rh)
}

/// What the opener of a hold asks: a new key, and `lost` to remove.
fn ask(v: &mut Vault, lost: Vec<PublicKey>) -> (WayBackAsk, PublicKey) {
    let (nh, nk) = v.w.key();
    let possession = v.w.possession(&nh, v.first, KeyClass::Device);
    (WayBackAsk { person: v.first, new_key: nk, class: KeyClass::Device, possession, remove: lost }, nk)
}

fn signed(w: &mut World, by: &KeyHandle, d: ActDraft, parents: Vec<ActId>, at: u64) -> SignedAct {
    w.seq += 1;
    let signer = w.ks.public(by).unwrap();
    SignedAct::sign(d.body(Some(w.vault), signer, w.seq, parents, Moment(at)), &w.ks, by).unwrap()
}

// ---------------------------------------------------------------------------------------------
// Card T23: whom a signer proves
// ---------------------------------------------------------------------------------------------

fn proves(v: &Vault, key: PublicKey) -> Option<(PersonId, ProvedBy)> {
    let seen = SignerSeen::key_now(key);
    whom_signer_proves(&v.part, &v.rooting, &seen).map(|p| (p.person, p.by))
}

#[test]
fn pe_12_a_rented_nodes_sign_in_proves_nobody() {
    // A vault rooted by the owner's own key, run on a rented node: the node's key is no host of ours.
    let (mut v, _, _) = start_a();
    let (node, node_key) = v.w.key();
    assert_eq!(proves(&v, node_key), None);
    let ch = challenge(40);
    assert_eq!(word(prove(&v.part, &v.rooting, &ch, &v.w.sign_in(&node, v.first, &ch))), words::NOT_HOSTED);
    // On a vault we host, a sign-in vouched for by any key but our host's proves nobody either.
    let (mut b, _) = start_b();
    let (other, other_key) = b.w.key();
    assert_eq!(proves(&b, other_key), None);
    assert_eq!(word(prove(&b.part, &b.rooting, &ch, &b.w.sign_in(&other, b.first, &ch))), words::BAD_PROOF);
}

// Guards our host's own key being enrolled for a person, where staff-held material would speak as them.
#[test]
fn pe_13_a_key_our_host_holds_is_nobodys() {
    let (mut v, hh) = start_b();
    let host = v.w.ks.public(&hh).unwrap();
    let h = v.as_owner();
    let enrol_itself = ActDraft::of(KIND_KEY_ENROLLED, &KeyEnrolment { person: v.first, key: host, class: KeyClass::Device, possession: None });
    assert_eq!(word(v.fold(&hh, enrol_itself, &h)), words::HOST_ALONE);
    let (dh, _) = first_owner_key_on_host(&mut v, &hh);
    let poss = v.w.possession(&hh, v.first, KeyClass::RecoveryRoot);
    let as_root = ActDraft::of(KIND_RECOVERY_ROOT_SET, &RecoveryRootSet { person: v.first, root: host, possession: Some(poss), anchor: v.w.key().1 });
    assert_eq!(word(v.fold(&dh, as_root, &h)), words::HOST_ALONE);
    assert_eq!(v.part.person_of_key(&host), None);
}

// ---------------------------------------------------------------------------------------------
// Card T2: ends, and the joins with Vault, Project and Scope
// ---------------------------------------------------------------------------------------------

#[test]
fn t2_each_end_says_what_it_took_and_the_holder_of_the_root_is_always_among_the_taken() {
    assert_eq!(ends(&KIND_KEY_REMOVED), Some(STANDING_KEY));
    assert_eq!(ends(&KIND_PERSON_PUT_OUT), Some(STANDING_PERSON_IN));
    assert_eq!(ends(&KIND_HUMAN_BINDING), Some(STANDING_HOST_WORD_FOR_OWNING));
    assert!(ACT_KINDS.iter().filter(|k| ends(k).is_some()).count() == 3, "no other kind of People's is an end");
    // Two Owners on a vault the first one's key roots: whichever of them an end names, and
    // however many keys they hold, every key of theirs is handed to Vault's `end_spares_root`,
    // so the root's holder is always seen.
    for extra_keys in 0..4 {
        let (mut v, oh, _) = start_a();
        let root = v.rooting.root_key().unwrap();
        let power = Handed { power: Power::Holds, ..v.as_owner() };
        for _ in 0..extra_keys {
            v.enrol(&oh, v.first, KeyClass::Device, &power).unwrap();
        }
        let second = v.invite_and_accept(&oh, v.first, PersonKind::Human);
        let (sh, sk) = v.enrol(&oh, second, KeyClass::Device, &power).unwrap();
        let out = |who| ActDraft::of(KIND_PERSON_PUT_OUT, &PutOut { person: who, how: PutOutHow::Remove });
        let removes_first = v.w.sign(&sh, out(v.first), 0);
        let removes_second = v.w.sign(&oh, out(second), 0);
        let taken = standing_taken(&v.part, &removes_first);
        assert!(taken.contains(&root) && taken.len() == extra_keys + 2, "every key of the root's holder, the kit's too");
        assert_eq!(standing_taken(&v.part, &removes_second), vec![sk]);
        let removal = v.w.sign(&sh, remove_key(&v.part, v.first, root).unwrap(), 0);
        assert_eq!(standing_taken(&v.part, &removal), vec![root]);
        // An end that counted says what it ended.
        let before = v.part.clone();
        fold_act(&mut v.part, &removes_second, &power).unwrap();
        let mut ended = v.part.ended_since(&before);
        ended.sort();
        assert_eq!(ended, vec![Ended::Key(sk), Ended::Person(second)]);
    }
}

// ---------------------------------------------------------------------------------------------
// Old fixes kept as properties
// ---------------------------------------------------------------------------------------------

#[test]
fn the_first_persons_row_is_the_same_bytes_on_every_machine() {
    // No clock, no random number and no machine id enters it: the same values give the same batch.
    let agent = PersonId::of(&[b"seeded agent"]);
    let one = first_person(agent, PersonKind::Agent, "the assistant", place());
    assert_eq!(one, first_person(agent, PersonKind::Agent, "the assistant", place()));
    assert_ne!(one, first_person(agent, PersonKind::Human, "the assistant", place()));
    // Committed on two machines, each under its own stamp: the stored row's kind, place and body
    // are the same bytes. Only the stamp differs, and the stamp is the machine's.
    let stored = |name: &str| {
        use core_rows::store::{RowKey, View};
        let (store, mut wh) = Store::open_in_memory();
        let stamp = Stamp { machine: machine(name), ..stamp() };
        wh.apply(Change::from_batch(first_person(agent, PersonKind::Agent, "the assistant", place()), &stamp)).unwrap();
        let snapshot = store.snapshot();
        let row = snapshot.get(&RowKey::by_id(core_rows::memory::TABLE_ENTITY, agent.0)).expect("the row is stored");
        (row.kind.clone(), row.place.clone(), row.body.clone(), row.stamp.clone())
    };
    let (here, there) = (stored("here"), stored("there"));
    assert_eq!((&here.0, &here.1, &here.2), (&there.0, &there.1, &there.2));
    assert_ne!(here.3, there.3);
}

// Guards against a hold ending at its own stamp, landing at once and enrolling and removing keys with no wait.
#[test]
fn a_hold_ends_at_its_stamp_plus_the_wait_in_force() {
    let (mut v, _, _, rh) = hosted_with_kit();
    let h = Handed { now: Moment(0), recovery_wait: Some(1_000), ..v.as_owner() };
    let (a, _) = ask(&mut v, vec![]);
    let start = open_hold(&v.part, a, Moment(0), 0, machine("here")).unwrap();
    assert_eq!(word(v.fold(&rh, start.act, &h)), words::WAIT_NOT_IN_FORCE);
    let (a, _) = ask(&mut v, vec![]);
    let start = open_hold(&v.part, a, Moment(0), 1_000, machine("here")).unwrap();
    assert!(v.fold(&rh, start.act, &h).is_ok());
}

// Guards against the box-released key alone enrolling a new owner key or removing the owner's keys at once.
#[test]
fn the_boxs_key_alone_enrols_nothing_and_removes_nothing() {
    let (mut v, _, dh, rh) = hosted_with_kit();
    let h = v.as_owner();
    let device = v.w.ks.public(&dh).unwrap();
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    let enrol = enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(poss)).unwrap();
    assert_eq!(word(v.fold(&rh, enrol, &h)), words::BOX_OPENS_A_HOLD_ONLY);
    assert_eq!(word(v.fold(&rh, remove_key(&v.part, v.first, device).unwrap(), &h)), words::BOX_OPENS_A_HOLD_ONLY);
    let (nh, nk) = v.w.key();
    let poss = v.w.possession(&nh, v.first, KeyClass::Device);
    v.fold_kit(&rh, enrol_key(&v.part, v.first, nk, KeyClass::Device, Some(poss)).unwrap(), &h).unwrap();
}
