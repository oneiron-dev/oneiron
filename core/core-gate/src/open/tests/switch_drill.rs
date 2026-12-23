//! The switch's first test, steps 0 to 2 (the drill of the switch's design, version 2: "Add FrodoKEM as a third
//! part of long-lived capsules in a test vault"), as ONE test through the real entry points, as far as the joined
//! pieces reach: the Owner's `call` of the three verbs of a key record, his signed acts on `vault.crypto_policy`,
//! the commit door and its fold, a seal under the policy read, the stored inventory and its question.
//!
//! The fixture: machine M (this Gate; its secret at hand), escrow E (its secret not at hand: only public halves
//! are here), the kit's root K (the vault's root key). The rows of the steps that this test does NOT reach:
//!
//! TODO step 0: the data key sealed to E and the world key sealed to K, class "kept for years". A capsule of a raised
//!   class is sealed in the list form alone, which Secret seals after the outside review of the combiner.
//! TODO step 0: machine N (offline), the printed sheet S, the pinned keys of the backup signer, the backup `B0`
//!   and the golden vectors under fixed randomness (pieces 9 and 10; Replica's restore).
//! TODO step 2: the dry run's preview (counts, bytes, time, "E needs its own step"): piece 7's second half.
//! TODO step 2: the fence and N's lease ("within its lease it may still seal A@1; after it, it queues"): piece 9.
//! TODO step 2: a new seal of the class "kept for years" by M is F@2, and A@1 and F@2 both open; an F capsule with a
//!   wrong private key for one of its three parts fails; a wrong count, parts out of order, a part twice, a wrong
//!   class stamp and a capsule to E stamped "between your machines" are refused before any key is used: the list
//!   form sealed for real (the leaf proves the parser's refusals on its own bytes today).
//! TODO step 0: the world key sealed to M under M's own key records. In a vault whose first machine holds the
//!   Owner's key no machine key states a profile, so M has no record here: a capsule that NAMES key records needs a
//!   paired machine (N). Until then the registration that names a record is written by hand, once, below.
//! TODO step 1: a record whose key travels as a digest (fetch and verify) is not staged in this test.

use super::crypto_switch::{FRODO, ML_KEM, X25519, epochs_registered, owner_states};
use super::*;
use crate::core_body::part_b::machine::{ACTIVATE_KEY_RECORD, PUBLISH_KEY_RECORD, RETIRE_KEY_RECORD};
use crate::types::{CallAnswer, CallReq};
use crate::walk::crypto_policy::next_revision;
use core_gate_read::crypto_policy::{
    Inventory, not_under_read, registration_key, store_registration,
};
use core_machine::{KeyMaterial, KeyRecordId, KeyRecordRef, KeyRecordState, KeyStated, Recipient, RecipientRole, words};
use core_secret::policy::{Policy, Span};
use core_secret::{ActiveKeyRecords, AlgorithmId, CapsuleContext, Protects};
use serde::Serialize;

/// The purpose of the keys the fixture's recipients receive capsules under.
const RECEIVES: Name = core_machine::PURPOSE_RECEIVES_SEALED;
/// The class "kept for years" in a policy's `classes`.
const KEPT: usize = 0;

/// The Owner's `call` of one of the core's verbs.
fn owner_calls<T: Serialize>(gate: &mut Gate, what: &[u8], verb: Name, args: &T, t: u64) -> CallAnswer {
    let call = CallId::of(&[what]);
    let presented = gate.present_signing_key(call, at(t)).expect("the Owner's key is this machine's");
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(args).expect("encodes"), ..Default::default() }.encode();
    gate.call(CallReq { call, verb, input, presented, for_whom: None, place: core_vault::log::log_place() }, at(t))
}

/// The Owner's own signed act of `draft`, landed through the commit door with `batch` (past every verb's door).
fn owner_signs(gate: &mut Gate, what: &[u8], draft: core_people::ActDraft, batch: Batch, t: u64) -> Result<(), Refusal> {
    let acts = sign_chain(gate, vec![(None, draft.kind, draft.payload)], at(t));
    commit_signed(gate, what, acts, batch, at(t))
}

fn word_of(answer: CallAnswer) -> Name {
    match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("refused: {other:?}"),
    }
}

/// Publishes a record through `machine.publish_key_record`; the id the verb answers.
fn publish(gate: &mut Gate, what: &[u8], stated: &KeyStated, t: u64) -> Result<KeyRecordId, Name> {
    match owner_calls(gate, what, PUBLISH_KEY_RECORD, stated, t) {
        CallAnswer::Done { output, .. } => Ok(postcard::from_bytes(&output).expect("the record's id")),
        other => Err(word_of(other)),
    }
}

fn state_of(gate: &Gate, record: &KeyRecordId) -> Option<KeyRecordState> {
    gate.folded.machine.key_record(record).map(|record| record.state)
}

/// Fills `buffer` with bytes that repeat for one seed: for the keys of a test's fixture alone.
fn repeatable(next: &mut u8, buffer: &mut [u8]) {
    for byte in buffer.iter_mut() {
        *next = next.wrapping_mul(167).wrapping_add(13);
        *byte = *next;
    }
}

#[test]
fn the_drills_steps_0_to_2_through_the_real_entry_points() {
    let mut gate = open(Start::OwnersKey);
    let vault = gate.folded.vault.vault().expect("a rooted vault");
    let root = gate.folded.vault.root().expect("the root").key;
    let stated = |recipient: Recipient, algorithm: AlgorithmId, public: &[u8], generation: u64| KeyStated { vault, recipient, purpose: RECEIVES, algorithm, material: KeyMaterial::Bytes(public.to_vec()), generation };

    // ---- Step 0, the baseline at revision 1 -----------------------------------------------------------------
    // E: an escrow holder whose keystore is not this machine's. K: the kit's root, the vault's root key.
    let mut escrow_keys = Keystore::in_memory();
    let e_receives = escrow_keys.receiving_key().expect("E's receiving key");
    let (mut seed_e, mut seed_k) = (7u8, 9u8);
    let (_, e_frodo) = escrow_keys.make_part_key(FRODO, &mut |buffer: &mut [u8]| { repeatable(&mut seed_e, buffer); Ok(()) }).expect("E's FrodoKEM key");
    let e = Recipient { role: RecipientRole::Escrow, id: e_receives.id() };
    let k = Recipient { role: RecipientRole::RecoveryRoot, id: root.id() };
    let mut kit_keys = Keystore::in_memory();
    let k_receives = kit_keys.receiving_key().expect("K's receiving key");
    let (_, k_frodo) = kit_keys.make_part_key(FRODO, &mut |buffer: &mut [u8]| { repeatable(&mut seed_k, buffer); Ok(()) }).expect("K's FrodoKEM key");
    // Each recipient's key of today is two records, one for each algorithm, published and made active.
    let mut active = Vec::new();
    let mut t = 1_100;
    for (who, recipient, key) in [("E", e, &e_receives), ("K", k, &k_receives)] {
        for (algorithm, public) in key.parts() {
            t += 10;
            let record = publish(&mut gate, format!("{who} publishes {algorithm:?}").as_bytes(), &stated(recipient, algorithm, &public, 1), t).expect("published on its trust path");
            assert_eq!(state_of(&gate, &record), Some(KeyRecordState::Staged));
            let activated = owner_calls(&mut gate, format!("{who} activates {algorithm:?}").as_bytes(), ACTIVATE_KEY_RECORD, &KeyRecordRef { record }, t + 5);
            assert!(matches!(activated, CallAnswer::Done { .. }), "{activated:?}");
            assert_eq!(state_of(&gate, &record), Some(KeyRecordState::Active));
            active.push(record);
        }
    }
    // M's receiving key. In this start the machine's signing key is the Owner's, so no machine key states a
    // profile and M has no key record: the seal is handed no state of key records for it.
    let m_receives = gate.keystore.receiving_key().expect("M's receiving key");
    // A capsule between machines, sealed for M under the policy read; its registration lands in a commit.
    let seal_for_m = |gate: &mut Gate, what: &[u8], t: u64| {
        let read = gate.read_state(at(t));
        let sealed = core_secret::seal_for_machine(&read.crypto_policy(), &m_receives, crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME, what, b"the world key's bundle").and_then(core_secret::Sealing::sealed)?;
        let (capsule, registration) = sealed.into_parts();
        let plan = plan_of(CallId::of(&[b"a capsule lands", what]), core_setting::ACT_SET, Holder::person(first_person(gate)), Origin::Host, ReceiptEnd::Applied, store_registration(Batch::new(), core_vault::log::log_place(), &registration));
        commit::commit_at(gate, plan, at(t)).map(|_| (capsule, registration))
    };
    let (at_one, registered) = seal_for_m(&mut gate, b"baseline", 1_400).expect("sealed at revision 1");
    assert_eq!((registered.epoch, registered.key_records.len()), (1, 0));
    // Everything opens; the inventory lists every live way, each with its class; the question answers "none".
    let opens = |gate: &Gate, capsule: &core_secret::Envelope, what: &[u8], t: u64| gate.keystore.open_sealed_for_this_machine(&gate.read_state(at(t)).crypto_policy(), crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME, what, capsule).map_err(|refusal| refusal.word);
    assert_eq!(opens(&gate, &at_one, b"baseline", 1_450).as_deref(), Ok(&b"the world key's bundle"[..]));
    let inventory = Inventory::read(&gate.store.snapshot());
    assert_eq!(inventory.live.iter().map(|way| way.class).collect::<Vec<_>>(), vec![core_decls::secret::CapsuleClass::BetweenYourMachines]);
    assert!(not_under_read(&gate.store.snapshot(), &gate.read_state(at(1_460)).crypto_policy()).is_none(), "the question answers none");

    // ---- Step 1, stage: FrodoKEM keys for E and K, one record for each algorithm -----------------------------
    let e_staged = publish(&mut gate, b"E stages FrodoKEM", &stated(e, FRODO, &e_frodo, 1), 1_500).expect("staged");
    let k_staged = publish(&mut gate, b"K stages FrodoKEM", &stated(k, FRODO, &k_frodo, 1), 1_510).expect("staged");
    assert_eq!((state_of(&gate, &e_staged), state_of(&gate, &k_staged)), (Some(KeyRecordState::Staged), Some(KeyRecordState::Staged)));
    // No staged key is chosen: a sender is answered the two active records of E and never the staged one.
    assert!(gate.folded.machine.active_key_record(&e, &RECEIVES, FRODO).is_none());
    let chosen: Vec<_> = gate.folded.machine.active_set(e.id, RECEIVES.as_str()).iter().map(|record| (record.algorithm, KeyRecordId(record.id))).collect();
    assert_eq!(chosen, vec![(X25519, active[0]), (ML_KEM, active[1])]);
    // Writers still write today's list: the next seal for M is of the same two parts.
    let (_, still) = seal_for_m(&mut gate, b"after the staging", 1_520).expect("sealed");
    assert_eq!((still.list.clone(), still.epoch), (vec![X25519.0, ML_KEM.0], 1));
    // The refusals. A signer who is not the recipient's trust path (the root's record is the root's own to state):
    let not_the_root = Recipient { role: RecipientRole::RecoveryRoot, id: e_receives.id() };
    assert_eq!(publish(&mut gate, b"a root that is not the root", &stated(not_the_root, FRODO, &e_frodo, 1), 1_530), Err(words::KEY_SIGNER_NOT_ON_TRUST_PATH));
    // another vault:
    let elsewhere = KeyStated { vault: core_vault::VaultId::of(&[b"another vault"]), ..stated(e, FRODO, &e_frodo, 2) };
    assert_eq!(publish(&mut gate, b"another vault's record", &elsewhere, 1_540), Err(words::KEY_RECORD_OTHER_VAULT));
    // an algorithm the catalogue does not hold, and a key of another algorithm's length:
    assert_eq!(publish(&mut gate, b"no such algorithm", &stated(e, AlgorithmId(0x03ff), &e_frodo, 1), 1_550), Err(words::KEY_RECORD_OTHER_ALGORITHM));
    assert_eq!(publish(&mut gate, b"an ML-KEM key stated as FrodoKEM", &stated(e, FRODO, &e_receives.parts()[1].1, 2), 1_560), Err(words::KEY_RECORD_OTHER_ALGORITHM));
    // a generation that conflicts, and one that is not the next:
    assert_eq!(publish(&mut gate, b"a second generation 1", &stated(e, FRODO, &k_frodo, 1), 1_570), Err(words::KEY_GENERATION_CONFLICT));
    assert_eq!(publish(&mut gate, b"generation 3 before 2", &stated(e, FRODO, &k_frodo, 3), 1_580), Err(words::KEY_GENERATION_NOT_NEXT));
    // a record presented for another recipient, purpose or algorithm than the one asked for (R3's check):
    let staged = gate.folded.machine.key_record(&e_staged).expect("E's staged record");
    let presented = |recipient: &Recipient, purpose: &Name, algorithm| staged.answers(&vault, recipient, purpose, algorithm).err().map(|refusal| refusal.word);
    assert_eq!(presented(&e, &RECEIVES, FRODO), None);
    assert_eq!(presented(&k, &RECEIVES, FRODO), Some(words::KEY_RECORD_OTHER_RECIPIENT));
    assert_eq!(presented(&e, &Name::new("machine.another_purpose"), FRODO), Some(words::KEY_RECORD_OTHER_PURPOSE));
    assert_eq!(presented(&e, &RECEIVES, ML_KEM), Some(words::KEY_RECORD_OTHER_ALGORITHM));
    // E's and K's X25519 and ML-KEM records are untouched.
    assert!(active.iter().all(|record| state_of(&gate, record) == Some(KeyRecordState::Active)));
    // A retirement is refused while a live capsule names the record, by the FOLD (the guard is the same on every
    // machine): the capsule's naming is a signed act of Machine's. The capsule here is a real one, sealed for M; M
    // has no key record in this start, so the naming of E's records is signed by hand, as the hand-over's seal
    // signs it for the records it sealed to (`walk::hand_over_under_the_policy` proves that through `call`).
    let (sealed_now, its_registration) = seal_for_m(&mut gate, b"a capsule that names records", 1_585).expect("sealed");
    let capsule = core_secret::capsule_id(&sealed_now);
    assert_eq!(capsule, its_registration.capsule, "Secret's public id of a capsule is the id its registration names");
    let naming = core_machine::key_records_named_draft(capsule, &[active[0].0, active[1].0]);
    owner_signs(&mut gate, b"the capsule names E's records", naming, Batch::new(), 1_590).expect("the naming lands");
    let named = KeyRecordRef { record: active[0] };
    assert_eq!(word_of(owner_calls(&mut gate, b"retire a record a capsule names", RETIRE_KEY_RECORD, &named, 1_600)), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    // Past the door: the Owner's own signed retirement, landed through the commit door, counts for nothing.
    let retirement = core_machine::key_retirement_draft(named.record);
    let _ = owner_signs(&mut gate, b"a signed retirement past the door", retirement, Batch::new(), 1_602);
    assert_eq!(state_of(&gate, &named.record), Some(KeyRecordState::Active), "the fold refuses a retirement that saw the naming");
    // The capsule ends: its registration is retired from the capsule alone, and its release is said in the log.
    let release = core_machine::key_records_released_draft(capsule);
    let ends = Batch::new().delete(registration_key(core_secret::capsule_id(&sealed_now)));
    owner_signs(&mut gate, b"that capsule ends", release, ends, 1_605)
        .expect("the capsule's end lands");
    assert!(Inventory::read(&gate.store.snapshot()).live.iter().all(|way| way.capsule != capsule), "retired from the capsule alone");
    let retired = owner_calls(&mut gate, b"retire the record after the release", RETIRE_KEY_RECORD, &named, 1_607);
    assert!(matches!(retired, CallAnswer::Done { .. }), "{retired:?}");
    assert_eq!(state_of(&gate, &named.record), Some(KeyRecordState::Retired));
    // A staged record that no capsule names is taken back by its retirement.
    let taken_back = owner_calls(&mut gate, b"K's staged record is taken back", RETIRE_KEY_RECORD, &KeyRecordRef { record: k_staged }, 1_610);
    assert!(matches!(taken_back, CallAnswer::Done { .. }), "{taken_back:?}");
    assert_eq!(state_of(&gate, &k_staged), Some(KeyRecordState::Retired));

    // ---- Step 2, the dry run's question, then the window: revision 2 -----------------------------------------
    // Rule Three for "kept for years" (one classical, two post-quantum of two families), written F, A@1 leaving.
    let first = Policy::default_of_the_build();
    let today = vec![X25519, ML_KEM];
    let f = vec![X25519, ML_KEM, FRODO];
    let mut window = next_revision(&first);
    window.classes[KEPT].written = f.clone();
    window.classes[KEPT].read = vec![Span { list: f.clone(), from: 2, to: 2 }];
    window.classes[KEPT].leaving = vec![Span { list: today.clone(), from: 1, to: 1 }];
    // The dry run: the question asked of the stored rows under the policy that is NOT yet in force. No capsule
    // of the class "kept for years" is registered in this fixture, and none between machines is in the answer.
    let dry_run = core_secret::PolicyRead { value: window.to_value(), standing: core_secret::PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    assert!(not_under_read(&gate.store.snapshot(), &dry_run).is_none(), "no capsule between machines would have to move");
    owner_states(&mut gate, b"the Owner opens the window", &window, 1_700).expect("revision 2 counts");
    assert_eq!(gate.read_state(at(1_750)).crypto_policy(), dry_run);
    // Capsules between machines are still A, untouched: the old one opens, a new one is A at epoch 2.
    assert_eq!(opens(&gate, &at_one, b"baseline", 1_760).as_deref(), Ok(&b"the world key's bundle"[..]));
    let (at_two, in_the_window) = seal_for_m(&mut gate, b"in the window", 1_770).expect("sealed");
    assert_eq!((in_the_window.list.clone(), in_the_window.epoch), (vec![X25519.0, ML_KEM.0], 2));
    assert_eq!(opens(&gate, &at_two, b"in the window", 1_780).as_deref(), Ok(&b"the world key's bundle"[..]));
    // A request to seal for the class "kept for years" does not seal today's list on M: it waits (this build
    // cannot seal F, and never writes another list than the policy's).
    let read = gate.read_state(at(1_790));
    let kept = CapsuleContext { by_role: e.role.class(), ..CapsuleContext::between_machines(Protects::Payload) };
    let for_e = core_secret::seal_for(&read.crypto_policy(), &kept, &e_receives, crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME, b"the data key for E", b"a data key").and_then(core_secret::Sealing::sealed);
    assert_eq!(for_e.map(|_| ()).map_err(|refusal| refusal.word), Err(core_secret::words::SEAL_WAITS_FOR_POLICY));
    assert_eq!(epochs_registered(&gate), vec![1, 1, 2]);
    // The capsule of the baseline ends: its registration is retired with it, and the inventory holds the two others.
    let plan = plan_of(
        CallId::of(&[b"the baseline capsule ends"]),
        core_setting::ACT_SET,
        Holder::person(first_person(&gate)),
        Origin::Host,
        ReceiptEnd::Applied,
        Batch::new().delete(registration_key(registered.capsule)),
    );
    commit::commit_at(&mut gate, plan, at(1_800)).expect("lands");
    assert_eq!(epochs_registered(&gate), vec![1, 2]);
}
