//! Card T26's hand-over of the home through `call`, under the encryption policy (the switch's design, version 2,
//! parts 8 and 9; the second reading of the switch's join, MED 5): a REAL act of a vault reaches the seal to a
//! public key, the park and the inventory. Two machines of one vault, set up through the Gate's entries alone.

use super::bench::*;
use super::item_04_machines::bench_b::*;
use super::crypto_policy::next_revision;
use crate::core_body::part_a::setting::SlotValue;
use crate::core_body::part_b::replica::HandOverOnCompareArgs;
use crate::{CallAnswer, Gate};
use core_gate_read::crypto_policy::Inventory;
use core_machine::{MachineId, PURPOSE_RECEIVES_SEALED, Recipient};
use core_secret::AlgorithmId;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy, Span};
use core_setting::SettingPlace;

const X25519: AlgorithmId = AlgorithmId(0x0301);
const ML_KEM: AlgorithmId = AlgorithmId(0x0302);
const FRODO: AlgorithmId = AlgorithmId(0x0303);
/// The class "between your machines" in a policy's `classes`.
const BETWEEN: usize = 1;

pub(super) fn owner_states(a: &mut Gate, name: &str, policy: &Policy, t: u64) {
    let me = owner(a);
    let set = SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: policy.to_value() };
    done(call(a, me, name, "setting.set", &set, vault_place(), at(t)));
}

/// The compare of card T26 through the Gate's entries: the home's point, the copy's signature, the home's.
pub(super) fn compared(a: &Gate, b: &Gate, m: MachineId, t: u64) -> HandOverOnCompareArgs {
    let point = a.home_point(at(t));
    let by_copy = b.compare_with_home(&point).unwrap_or_else(|r| panic!("the copy lacks no row of the home's point: {r}"));
    let compare = a.countersign_compare(&point, &by_copy).unwrap_or_else(|r| panic!("the home signs the compare too: {r}"));
    HandOverOnCompareArgs { to: m, compare }
}

pub(super) fn hand_over(a: &mut Gate, name: &str, args: &HandOverOnCompareArgs, t: u64) -> CallAnswer {
    let me = owner(a);
    call(a, me, name, "replica.hand_over_home", args, vault_place(), at(t))
}

/// The promise: the Owner's `replica.hand_over_home` seals the image for the next home's ACTIVE receiving key under
/// the policy in force, stores the capsule's registration with the hand-over's record, names its key records in the
/// log, and from then on a retirement of one of those records is refused by the fold. While the policy writes a
/// list this build cannot seal, the same act is PARKED: nothing sealed, the home not frozen, the caller told it is
/// held. The doors: a machine that stated no receiving key is sealed nothing.
#[test]
fn the_owners_hand_over_seals_under_the_policy_parks_while_it_must_wait_and_names_its_key_records() {
    let f = Folders::new();
    let (mut a, mut b, m) = two_machines_in_step(&f);
    let here = MachineId(a.machine);
    done(pick_home(&mut a, here, 4_000));
    in_step(&mut a, &mut b.gate, 4_100);

    // B stated no receiving key yet: nothing is sealed for it, and the home is not frozen.
    let args = compared(&a, &b.gate, m, 4_200);
    assert_eq!(word(hand_over(&mut a, "hand over, no key stated", &args, 4_210)), core_machine::words::NO_RECEIVING_KEY);
    b.gate.state_this_machines_keys(at(4_300)).unwrap_or_else(|r| panic!("B states its keys: {r}"));
    in_step(&mut a, &mut b.gate, 4_400);
    let active = |a: &Gate, algorithm| a.folded.machine.active_key_record(&Recipient::machine(m), &PURPOSE_RECEIVES_SEALED, algorithm).expect("B's active record").id;
    let records = vec![active(&a, X25519).0, active(&a, ML_KEM).0];

    // Revision 2 writes a list this build cannot seal between machines: the hand-over PARKS.
    let default = Policy::default_of_the_build();
    let mut second = next_revision(&default);
    second.classes[BETWEEN].written = vec![X25519, ML_KEM, FRODO];
    second.classes[BETWEEN].read = vec![Span { list: vec![X25519, ML_KEM], from: 1, to: 1 }, Span { list: vec![X25519, ML_KEM, FRODO], from: 2, to: 2 }];
    owner_states(&mut a, "the Owner states revision 2", &second, 4_500);
    in_step(&mut a, &mut b.gate, 4_600);
    let args = compared(&a, &b.gate, m, 4_700);
    let parked = hand_over(&mut a, "hand over, parked", &args, 4_710);
    assert!(matches!(parked, CallAnswer::Held { .. }), "{parked:?}");
    assert!(Inventory::read(&a.store.snapshot()).is_none(), "nothing was sealed");
    assert!(core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "the home is not frozen by an act that waits");

    // Revision 3 writes today's list again: the hand-over goes through, sealed under revision 3.
    let mut third = next_revision(&second);
    third.classes[BETWEEN].written = vec![X25519, ML_KEM];
    third.classes[BETWEEN].read = vec![Span { list: vec![X25519, ML_KEM], from: 1, to: 1 }, Span { list: vec![X25519, ML_KEM, FRODO], from: 2, to: 2 }, Span { list: vec![X25519, ML_KEM], from: 3, to: 3 }];
    owner_states(&mut a, "the Owner states revision 3", &third, 4_800);
    // That commit owed the parked act its next run. It ran: its row left. Its compare was of the rows BEFORE the
    // policy changed, so Replica's own check ends it ("freeze and compare again"); nothing was sealed by it.
    let parked_under = crate::call::parked_of(crate::CallId::of(&["hand over, parked".as_bytes()]));
    assert!(crate::call::read_waiting(&a.store.snapshot(), &parked_under).is_some(), "kept until its next run");
    let woken = a.tick(at(4_810), crate::tick::TickBudget { max_steps: 8 });
    assert!(crate::call::read_waiting(&a.store.snapshot(), &parked_under).is_none(), "the parked act ran again: {:?}", woken.refused);
    assert!(Inventory::read(&a.store.snapshot()).is_none() && core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "its stale compare sealed nothing");
    in_step(&mut a, &mut b.gate, 4_900);
    let args = compared(&a, &b.gate, m, 5_000);
    let (image, _) = done(hand_over(&mut a, "hand over", &args, 5_010));
    assert!(core_replica::copies::SavedImage::from_bytes(&image).is_some(), "the sealed image for B, for the host");
    // The image is kept with its call (the second readings of the switch's join 2, MED hands.rs:609): a host that lost
    // the answer, or whose offer's commit failed, calls again and is handed the same image, not an empty output.
    let (again, _) = done(hand_over(&mut a, "hand over", &args, 5_020));
    assert_eq!(again, image, "a repeat of the call hands the image again");
    assert!(!core_replica::copies::home_work_allowed(&a.store.snapshot(), &a.folded.machine, here), "A is frozen");
    let inventory = Inventory::read(&a.store.snapshot());
    assert_eq!(inventory.live.iter().map(|registration| (registration.epoch, registration.key_records.clone())).collect::<Vec<_>>(), vec![(3, records.clone())], "one capsule, of epoch 3, naming B's two active records");
    assert_eq!(a.folded.machine.live_capsules_now().records.iter().map(|record| record.0).collect::<Vec<_>>(), { let mut sorted = records.clone(); sorted.sort(); sorted }, "the naming is in the log");
    // The naming is THIS machine's word, signed with its own key whatever key the Owner acts with (the second readings
    // of the switch's join 2, MED hands.rs:461): no frame of a device's is asked for it, and its namer may release it.
    let naming = core_vault::log::acts(&a.store.snapshot()).into_iter().find(|act| act.body.kind == core_machine::acts::KIND_KEY_RECORDS_NAMED).expect("the naming act");
    assert_eq!(a.folded.machine.machine_of_key(&naming.body.signer), Some(here), "signed by the machine that sealed");

    // A retirement of a record the capsule names is refused, and by the fold too on the machine that receives it.
    let me = owner(&a);
    let named = core_machine::KeyRecordRef { record: core_machine::KeyRecordId(records[0]) };
    assert_eq!(word(call(&mut a, me, "retire a named record", "machine.retire_key_record", &named, vault_place(), at(5_100))), core_machine::words::KEY_RECORD_NAMED_BY_LIVE_CAPSULE);
}
