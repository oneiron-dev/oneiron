//! Register escrow and recovery keys, open a policy window and verify the
//! capsule inventory. The registration that names a key record is seeded
//! directly because this unpaired machine signs with the owner's key.

use super::*;
use crate::core_body::part_b::machine::{ACTIVATE_KEY_RECORD, PUBLISH_KEY_RECORD, RETIRE_KEY_RECORD};
use crate::types::CallAnswer;
use crate::walk::bench::signed_call;
use proofs_host::openings::plain;
use crate::walk::crypto_policy::next_revision;
use core_gate_read::crypto_policy::{
    Inventory, not_under_read, registration_key, store_registration,
};
use core_machine::{KeyMaterial, KeyRecordId, KeyRecordRef, KeyRecordState, KeyStated, Recipient, RecipientRole, words};
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy, Span};
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};
use core_secret::{ActiveKeyRecords, AlgorithmId, CapsuleContext, Protects};
use serde::Serialize;

const X25519: AlgorithmId = AlgorithmId(0x0301);
const ML_KEM: AlgorithmId = AlgorithmId(0x0302);
const FRODO: AlgorithmId = AlgorithmId(0x0303);

fn owner_states(gate: &mut Gate, what: &[u8], policy: &Policy, t: u64) -> Result<(), Refusal> {
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let payload = SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &policy.to_value(), gate.folded.setting.heads(&slot))] }.encode();
    let acts = sign_chain(gate, vec![(None, core_setting::ACT_SET, payload)], at(t));
    commit_signed(gate, what, acts, Batch::new(), at(t))
}

fn epochs_registered(gate: &Gate) -> Vec<u64> {
    let inventory = Inventory::read(&gate.store.snapshot());
    assert!(inventory.unreadable.is_empty(), "every registration reads");
    let mut epochs: Vec<u64> = inventory.live.iter().map(|registration| registration.epoch).collect();
    epochs.sort_unstable();
    epochs
}

const RECEIVES: Name = core_machine::PURPOSE_RECEIVES_SEALED;
const KEPT: usize = 0;

fn owner_calls<T: Serialize>(gate: &mut Gate, what: &[u8], verb: Name, args: &T, t: u64) -> CallAnswer {
    let key = gate.signing_key.unwrap();
    signed_call(gate, key, CallId::of(&[what]), verb, vault_place(), plain(args), at(t))
}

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

fn publish(gate: &mut Gate, what: &[u8], stated: &KeyStated, t: u64) -> Result<KeyRecordId, Name> {
    match owner_calls(gate, what, PUBLISH_KEY_RECORD, stated, t) {
        CallAnswer::Done { output, .. } => Ok(postcard::from_bytes(&output).expect("the record's id")),
        other => Err(word_of(other)),
    }
}

fn state_of(gate: &Gate, record: &KeyRecordId) -> Option<KeyRecordState> {
    gate.folded.machine.key_record(record).map(|record| record.state)
}

// Deterministic bytes for test key generation only.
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

    // Escrow and recovery use distinct keystores.
    let mut escrow_keys = Keystore::in_memory();
    let e_receives = escrow_keys.receiving_key().expect("E's receiving key");
    let (mut seed_e, mut seed_k) = (7u8, 9u8);
    let (_, e_frodo) = escrow_keys.make_part_key(FRODO, &mut |buffer: &mut [u8]| { repeatable(&mut seed_e, buffer); Ok(()) }).expect("E's FrodoKEM key");
    let e = Recipient { role: RecipientRole::Escrow, id: e_receives.id() };
    let k = Recipient { role: RecipientRole::RecoveryRoot, id: root.id() };
    let mut kit_keys = Keystore::in_memory();
    let k_receives = kit_keys.receiving_key().expect("K's receiving key");
    let (_, k_frodo) = kit_keys.make_part_key(FRODO, &mut |buffer: &mut [u8]| { repeatable(&mut seed_k, buffer); Ok(()) }).expect("K's FrodoKEM key");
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
    // This unpaired machine has no profile. Its signing key belongs to the owner.
    let m_receives = gate.keystore.receiving_key().expect("M's receiving key");
    let seal_for_m = |gate: &mut Gate, what: &[u8], t: u64| {
        let read = gate.read_state(at(t));
        let sealed = core_secret::seal_for_machine(&read.crypto_policy(), &m_receives, crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME, what, b"the world key's bundle").and_then(core_secret::Sealing::sealed)?;
        let (capsule, registration) = sealed.into_parts();
        let plan = plan_of(CallId::of(&[b"a capsule lands", what]), core_setting::ACT_SET, Holder::person(first_person(gate)), Origin::Host, ReceiptEnd::Applied, store_registration(Batch::new(), core_vault::log::log_place(), &registration));
        commit::commit_at(gate, plan, at(t)).map(|_| (capsule, registration))
    };
    let (at_one, registered) = seal_for_m(&mut gate, b"baseline", 1_400).expect("sealed at revision 1");
    assert_eq!((registered.epoch, registered.key_records.len()), (1, 0));
    let opens = |gate: &Gate, capsule: &core_secret::Envelope, what: &[u8], t: u64| gate.keystore.open_sealed_for_this_machine(&gate.read_state(at(t)).crypto_policy(), crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME, what, capsule).map_err(|refusal| refusal.word);
    assert_eq!(opens(&gate, &at_one, b"baseline", 1_450).as_deref(), Ok(&b"the world key's bundle"[..]));
    let inventory = Inventory::read(&gate.store.snapshot());
    assert_eq!(inventory.live.iter().map(|way| way.class).collect::<Vec<_>>(), vec![core_decls::secret::CapsuleClass::BetweenYourMachines]);
    assert!(not_under_read(&gate.store.snapshot(), &gate.read_state(at(1_460)).crypto_policy()).is_none(), "the question answers none");

    let e_staged = publish(&mut gate, b"E stages FrodoKEM", &stated(e, FRODO, &e_frodo, 1), 1_500).expect("staged");
    let k_staged = publish(&mut gate, b"K stages FrodoKEM", &stated(k, FRODO, &k_frodo, 1), 1_510).expect("staged");
    assert_eq!((state_of(&gate, &e_staged), state_of(&gate, &k_staged)), (Some(KeyRecordState::Staged), Some(KeyRecordState::Staged)));
    // Staged records must remain invisible to senders.
    assert!(gate.folded.machine.active_key_record(&e, &RECEIVES, FRODO).is_none());
    let chosen: Vec<_> = gate.folded.machine.active_set(e.id, RECEIVES.as_str()).iter().map(|record| (record.algorithm, KeyRecordId(record.id))).collect();
    assert_eq!(chosen, vec![(X25519, active[0]), (ML_KEM, active[1])]);
    let (_, still) = seal_for_m(&mut gate, b"after the staging", 1_520).expect("sealed");
    assert_eq!((still.list.clone(), still.epoch), (vec![X25519.0, ML_KEM.0], 1));
    let not_the_root = Recipient { role: RecipientRole::RecoveryRoot, id: e_receives.id() };
    assert_eq!(publish(&mut gate, b"a root that is not the root", &stated(not_the_root, FRODO, &e_frodo, 1), 1_530), Err(words::KEY_SIGNER_NOT_ON_TRUST_PATH));
    let elsewhere = KeyStated { vault: core_vault::VaultId::of(&[b"another vault"]), ..stated(e, FRODO, &e_frodo, 2) };
    assert_eq!(publish(&mut gate, b"another vault's record", &elsewhere, 1_540), Err(words::KEY_RECORD_OTHER_VAULT));
    assert_eq!(publish(&mut gate, b"no such algorithm", &stated(e, AlgorithmId(0x03ff), &e_frodo, 1), 1_550), Err(words::KEY_RECORD_OTHER_ALGORITHM));
    assert_eq!(publish(&mut gate, b"an ML-KEM key stated as FrodoKEM", &stated(e, FRODO, &e_receives.parts()[1].1, 2), 1_560), Err(words::KEY_RECORD_OTHER_ALGORITHM));
    assert_eq!(publish(&mut gate, b"a second generation 1", &stated(e, FRODO, &k_frodo, 1), 1_570), Err(words::KEY_GENERATION_CONFLICT));
    assert_eq!(publish(&mut gate, b"generation 3 before 2", &stated(e, FRODO, &k_frodo, 3), 1_580), Err(words::KEY_GENERATION_NOT_NEXT));
    // R3 binds each selection to its recipient, purpose and algorithm.
    let staged = gate.folded.machine.key_record(&e_staged).expect("E's staged record");
    let presented = |recipient: &Recipient, purpose: &Name, algorithm| staged.answers(&vault, recipient, purpose, algorithm).err().map(|refusal| refusal.word);
    assert_eq!(presented(&e, &RECEIVES, FRODO), None);
    assert_eq!(presented(&k, &RECEIVES, FRODO), Some(words::KEY_RECORD_OTHER_RECIPIENT));
    assert_eq!(presented(&e, &Name::new("machine.another_purpose"), FRODO), Some(words::KEY_RECORD_OTHER_PURPOSE));
    assert_eq!(presented(&e, &RECEIVES, ML_KEM), Some(words::KEY_RECORD_OTHER_ALGORITHM));
    assert!(active.iter().all(|record| state_of(&gate, record) == Some(KeyRecordState::Active)));
    // The live capsule has no machine key record here. A signed registration supplies its escrow references.
    let (sealed_now, its_registration) = seal_for_m(&mut gate, b"a capsule that names records", 1_585).expect("sealed");
    let capsule = core_secret::capsule_id(&sealed_now);
    assert_eq!(capsule, its_registration.capsule, "Secret's public id of a capsule is the id its registration names");
    let naming = core_machine::key_records_named_draft(capsule, &[active[0].0, active[1].0]);
    owner_signs(&mut gate, b"the capsule names E's records", naming, Batch::new(), 1_590).expect("the naming lands");
    let named = KeyRecordRef { record: active[0] };
    assert_eq!(word_of(owner_calls(&mut gate, b"retire a record a capsule names", RETIRE_KEY_RECORD, &named, 1_600)), words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
    let retirement = core_machine::key_retirement_draft(named.record);
    let _ = owner_signs(&mut gate, b"a signed retirement past the door", retirement, Batch::new(), 1_602);
    assert_eq!(state_of(&gate, &named.record), Some(KeyRecordState::Active), "the fold refuses a retirement that saw the naming");
    let release = core_machine::key_records_released_draft(capsule);
    let ends = Batch::new().delete(registration_key(core_secret::capsule_id(&sealed_now)));
    owner_signs(&mut gate, b"that capsule ends", release, ends, 1_605)
        .expect("the capsule's end lands");
    assert!(Inventory::read(&gate.store.snapshot()).live.iter().all(|way| way.capsule != capsule), "retired from the capsule alone");
    let retired = owner_calls(&mut gate, b"retire the record after the release", RETIRE_KEY_RECORD, &named, 1_607);
    assert!(matches!(retired, CallAnswer::Done { .. }), "{retired:?}");
    assert_eq!(state_of(&gate, &named.record), Some(KeyRecordState::Retired));
    let taken_back = owner_calls(&mut gate, b"K's staged record is taken back", RETIRE_KEY_RECORD, &KeyRecordRef { record: k_staged }, 1_610);
    assert!(matches!(taken_back, CallAnswer::Done { .. }), "{taken_back:?}");
    assert_eq!(state_of(&gate, &k_staged), Some(KeyRecordState::Retired));

    // Rule Three for "kept for years" (one classical, two post-quantum of two families), written F, A@1 leaving.
    let first = Policy::default_of_the_build();
    let today = vec![X25519, ML_KEM];
    let f = vec![X25519, ML_KEM, FRODO];
    let mut window = next_revision(&first);
    window.classes[KEPT].written = f.clone();
    window.classes[KEPT].read = vec![Span { list: f.clone(), from: 2, to: 2 }];
    window.classes[KEPT].leaving = vec![Span { list: today.clone(), from: 1, to: 1 }];
    // A preview must use the proposed policy and exclude other capsule classes.
    let dry_run = core_secret::PolicyRead { value: window.to_value(), standing: core_secret::PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    assert!(not_under_read(&gate.store.snapshot(), &dry_run).is_none(), "no capsule between machines would have to move");
    owner_states(&mut gate, b"the Owner opens the window", &window, 1_700).expect("revision 2 counts");
    assert_eq!(gate.read_state(at(1_750)).crypto_policy(), dry_run);
    assert_eq!(opens(&gate, &at_one, b"baseline", 1_760).as_deref(), Ok(&b"the world key's bundle"[..]));
    let (at_two, in_the_window) = seal_for_m(&mut gate, b"in the window", 1_770).expect("sealed");
    assert_eq!((in_the_window.list.clone(), in_the_window.epoch), (vec![X25519.0, ML_KEM.0], 2));
    assert_eq!(opens(&gate, &at_two, b"in the window", 1_780).as_deref(), Ok(&b"the world key's bundle"[..]));
    // The build must wait if it cannot seal the exact list required by the policy.
    let read = gate.read_state(at(1_790));
    let kept = CapsuleContext { by_role: e.role.class(), ..CapsuleContext::between_machines(Protects::Payload) };
    let for_e = core_secret::seal_for(&read.crypto_policy(), &kept, &e_receives, crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME, b"the data key for E", b"a data key").and_then(core_secret::Sealing::sealed);
    assert_eq!(for_e.map(|_| ()).map_err(|refusal| refusal.word), Err(core_secret::words::SEAL_WAITS_FOR_POLICY));
    assert_eq!(epochs_registered(&gate), vec![1, 1, 2]);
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
