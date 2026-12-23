//! A seal and its open move together (the second reading of the switch's list form, HIGH: the hand-over's seal in
//! core-gate-bodies `core_body/replica.rs` against its open): under a list other than X25519 + ML-KEM-1024 for
//! "between your machines", the Owner's `replica.hand_over_home` freezes the old home and seals the image in the list
//! form to the next home's ACTIVE key records, and the next home opens it by the records its parts name and adopts.
//! The hand-over is the one caller in core-gate-bodies of a door that seals to another machine's public key
//! (`SealedForItsProfile`); the world key's wrap and a travelling value have no caller in the Gate yet.

use super::bench::*;
use super::crypto_policy::next_revision;
use super::hand_over_under_the_policy::{compared, hand_over, owner_states};
use super::item_04_machines::bench_b::*;
use crate::CallAnswer;
use crate::core_body::part_b::machine::PUBLISH_KEY_RECORD;
use crate::core_body::part_b::replica::{OpenedByThisMachine, PURPOSE_IMAGE_FOR_NEXT_HOME};
use core_decls::grant::Holder;
use core_gate_read::crypto_policy::Inventory;
use core_grant::fold::Give;
use core_grant::{GrantKind, Reach};
use core_machine::{KeyMaterial, KeyRecordRef, KeyStated, MachineId, PURPOSE_RECEIVES_SEALED, Recipient};
use core_replica::copies::{HomeState, OpenSealedHere};
use core_secret::policy::{Policy, Span};
use core_secret::world_key::{WorldKey, WorldKeyBinding, WorldKeyPad};
use core_secret::{AlgorithmId, KeyHandle, Keystore, PolicyRead};

const TRIPLE: [AlgorithmId; 3] = [AlgorithmId::X25519, AlgorithmId::ML_KEM_1024, AlgorithmId::HQC_5];
/// The class "between your machines" in a policy's `classes`.
const BETWEEN: usize = 1;

/// The next home's open as it stood before this run: `0x0101` alone. Kept to prove that the image is in the list form
/// and that the open by records is what lets the next home adopt it.
struct PairFormOnly<'a>(&'a Keystore, &'a PolicyRead);

impl OpenSealedHere for PairFormOnly<'_> {
    fn open_sealed(&self, binding: &[u8], sealed: &[u8]) -> Option<Vec<u8>> {
        let envelope = core_secret::Envelope::from_bytes(sealed.to_vec())?;
        self.0.open_sealed_for_this_machine(self.1, PURPOSE_IMAGE_FOR_NEXT_HOME, binding, &envelope).ok()
    }
}

/// The promise: B states its keys and its own key publishes a record of a third part (HQC-5) that the Owner makes
/// active; under revision 2, which writes the three parts between machines, the hand-over through `call` freezes A and
/// seals the image to B's three active records; B, with its own keystore, its own fold of Machine and its own read of
/// the policy, opens the image by the references its parts carry and adopts it. The door: the open of `0x0101` alone
/// cannot adopt that image (the fault the second reading found: the old home frozen, the image never opened). Then
/// the world key's wrap and a travelling value, sealed on A to B's records through their added doors, open on B.
#[test]
fn what_a_machine_seals_under_a_three_part_list_is_opened_by_its_receiver_on_the_other_machine() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_000));
    b.gate.state_this_machines_keys(at(4_100)).unwrap_or_else(|r| panic!("B states its keys: {r}"));
    in_step(&mut a, &mut b.gate, 4_200);

    // The Owner lets B publish its own key records; B's keystore makes the third part's key and B's own key publishes
    // its record (a machine's trust path).
    let me = owner(&a);
    let publish = Give { holder: Holder::machine(m.0), role: None, powers: [PUBLISH_KEY_RECORD].into_iter().collect(), reach: Reach::Vault, kind: GrantKind::Ordinary, line_maxima: Default::default(), widens: None };
    done(call(&mut a, me, "the Owner lets B publish its key records", "grant.give", &publish, vault_place(), at(4_250)));
    in_step(&mut a, &mut b.gate, 4_260);
    let mut draw = |bytes: &mut [u8]| {
        bytes.copy_from_slice(&Keystore::random(bytes.len()));
        Ok(())
    };
    let (_, hqc) = b.gate.keystore.make_part_key(AlgorithmId::HQC_5, &mut draw).expect("B's HQC-5 key");
    let vault = a.folded.vault.vault().expect("a rooted vault");
    let third = KeyStated { vault, recipient: Recipient::machine(m), purpose: PURPOSE_RECEIVES_SEALED, algorithm: AlgorithmId::HQC_5, material: KeyMaterial::Bytes(hqc.to_vec()), generation: 1 };
    let b_key = KeyHandle(b.gate.folded.machine.record(&m).expect("B's record").key.id());
    let published = call(&mut b.gate, Caller::Key(b_key), "B publishes its third part", "machine.publish_key_record", &third, vault_place(), at(4_300));
    assert!(matches!(published, CallAnswer::Held { .. }), "a machine's act waits for the Owner's word: {published:?}");
    // The Owner answers on B, the Owner's key signing the proof of the call.
    let owners_key = a.signing_key.expect("the Owner's key is A's");
    let asks: Vec<OpenAskSeen> = done_as(call_signed(&mut b.gate, &a.keystore, &owners_key, "the Owner's asks on B", "checkin.open_asks", &(), vault_place(), at(4_320)));
    assert_eq!(asks.len(), 1, "B's ask waits for the Owner");
    let yes = AnswerArgs { ask: asks[0].ask, reply: core_checkin::Reply::ApproveOnce, proof: core_checkin::ProofKind::ConfirmByHand, effect: asks[0].effect };
    done(call_signed(&mut b.gate, &a.keystore, &owners_key, "yes", "checkin.answer", &yes, vault_place(), at(4_330)));
    let _ = b.gate.tick(at(4_350), crate::tick::TickBudget::default());
    in_step(&mut a, &mut b.gate, 4_400);
    let record = a.folded.machine.key_records_of(&Recipient::machine(m)).into_iter().find(|record| record.stated.algorithm == AlgorithmId::HQC_5).map(|record| record.id).expect("B's third record is published");
    done(call(&mut a, me, "the Owner makes it active", "machine.activate_key_record", &KeyRecordRef { record }, vault_place(), at(4_500)));
    in_step(&mut a, &mut b.gate, 4_600);

    let mut second = next_revision(&Policy::default_of_the_build());
    second.classes[BETWEEN].written = TRIPLE.to_vec();
    second.classes[BETWEEN].read = vec![Span { list: TRIPLE[..2].to_vec(), from: 1, to: 1 }, Span { list: TRIPLE.to_vec(), from: 2, to: 2 }];
    owner_states(&mut a, "the Owner states revision 2", &second, 4_700);
    in_step(&mut a, &mut b.gate, 4_800);
    let args = compared(&a, &b.gate, m, 4_900);
    let (bytes, _) = done(hand_over(&mut a, "hand over", &args, 4_910));
    assert!(!core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "A is frozen");
    let active: Vec<_> = TRIPLE.iter().map(|algorithm| a.folded.machine.active_key_record(&Recipient::machine(m), &PURPOSE_RECEIVES_SEALED, *algorithm).expect("B's active record").id.0).collect();
    let live = Inventory::read(&a.store.snapshot()).live;
    assert_eq!(live.iter().map(|registration| (registration.epoch, registration.list.clone(), registration.key_records.clone())).collect::<Vec<_>>(), vec![(2, TRIPLE.iter().map(|algorithm| algorithm.0).collect(), active)], "the image is sealed in the list form to B's three active records");
    in_step(&mut a, &mut b.gate, 5_000);

    // B adopts with its own keystore, its own fold of Machine and its own read of the policy.
    let image = core_replica::copies::SavedImage::from_bytes(&bytes).expect("the sealed image for B");
    let view = b.gate.store.snapshot();
    let offer = core_replica::copies::rows::handovers(&view).into_iter().find(|record| record.image == Some(image.content)).expect("the hand-over's record reached B");
    let policy = b.gate.read_state(at(5_100)).crypto_policy();
    let kinds: Vec<core_rows::store::KindDecl> = b.gate.tables.kinds.iter().map(|d| d.what.clone()).collect();
    let custody = core_replica::copies::KeyCustody::default();
    let facts = core_replica::copies::RestoreFacts { kinds: &kinds, custody: &custody, now: core_rows::scope::Moment(5_100), by: first_person(&a).0, zones: &core_schedule::NO_ZONE };
    let adopt = |opener: &dyn OpenSealedHere| core_replica::copies::adopt(&view, &offer, &image, opener, &facts, &b.gate.folded.machine, m, &b.gate.keystore, &b_key);
    assert_eq!(adopt(&PairFormOnly(&b.gate.keystore, &policy)).unwrap_err().word, core_replica::copies::words::IMAGE_UNREADABLE, "the open of 0x0101 alone cannot adopt it");
    let opener = OpenedByThisMachine { keystore: &b.gate.keystore, policy: &policy, machines: &b.gate.folded.machine, this: m };
    let (adopted, _) = adopt(&opener).unwrap_or_else(|r| panic!("B opens the image by its key records and adopts it: {r}"));
    assert_eq!(adopted.state, HomeState::HomeIsB);

    // The world key's wrap and a travelling value through their doors with records: sealed on A under A's read of the
    // policy to B's records in A's fold, opened on B by B's own fold, keystore and read. Neither has a caller in the
    // Gate yet; these are the doors a caller takes.
    let on_a = a.read_state(at(5_200)).crypto_policy();
    let receives_sealed = PURPOSE_RECEIVES_SEALED;
    let records = core_secret::CapsuleContext { key_records: Some(&*a.folded.machine), expected_slot: Some((m.0, receives_sealed.as_str())), ..core_secret::CapsuleContext::between_machines(core_secret::Protects::Payload) };
    let opens_on_b = core_secret::OpenContext { by_role: core_secret::CapsuleClass::BetweenYourMachines, declared: None, key_records: &*b.gate.folded.machine, slot: (m.0, receives_sealed.as_str()) };
    let receives = a.folded.machine.active_receiving_key(&m).expect("B's receiving key");
    let (key, pad) = (WorldKey::fresh(), WorldKeyPad::fresh());
    let made_up = |what: &[u8]| core_base::fingerprint::Id::of(PURPOSE_IMAGE_FOR_NEXT_HOME, &[what]);
    let binding = WorldKeyBinding { vault: made_up(b"vault"), world: made_up(b"world"), generation: 1, owner: made_up(b"owner"), policy_revision: made_up(b"revision 2"), commitment: key.commitment() };
    let (wrap, registration) = core_secret::world_key::seal_world_key_to_records(&on_a, &records, &receives, &binding, &key, &pad).and_then(core_secret::Sealing::sealed).expect("the wrap is sealed").into_parts();
    assert_eq!(registration.list.len(), 3, "the wrap is in the list form");
    assert_eq!(b.gate.keystore.open_world_key_by_records(&policy, &opens_on_b, &binding, &wrap, &pad).map(|opened| opened.commitment()), Ok(key.commitment()), "B opens the wrap");
    let value = core_secret::SecretValue::from_text("stand-in-token-0001");
    let (sealed, registration) = core_secret::custody::seal_value_for_custody_to_records(&on_a, &records, &receives, &value, b"request").and_then(core_secret::Sealing::sealed).expect("the value is sealed").into_parts();
    assert_eq!(registration.list.len(), 3, "the value is in the list form");
    assert!(core_secret::custody::deposit_travelled_by_records(&mut b.gate.keystore, &policy, &opens_on_b, &sealed, b"request", None).is_ok(), "B deposits the value");
}
