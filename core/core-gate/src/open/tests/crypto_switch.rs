//! The encryption switch joined in the Gate (the switch's design, version 2, parts 8 to 10), through the real entry
//! points: the Owner's signed acts on `vault.crypto_policy`, `call`, the commit door's change hook and `tick`.
//!
//! The one seal to a public key the Gate's own bodies make is the hand-over's image, whose route through `call` is
//! not built (`call/hands.rs`, `Step::HandOverHome`). So the park is proved with a core verb whose body is the
//! SAME seal (`core_secret::seal_for_machine` under `crypto_policy::policy_read`), put in the table of verbs the way
//! `open` builds it.

use super::*;
use crate::types::{CallAnswer, CallReq};
use crate::walk::crypto_policy::next_revision;
use core_decls::setting::Value;
use core_gate_read::crypto_policy::{Inventory, not_under_read, registration_of, retire_registration, store_registration};
use core_secret::inventory::TABLE_CAPSULE_REGISTRATION;
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy, Span};
use core_secret::{AlgorithmId, PolicyRead, PolicyStanding};
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};

pub(super) const X25519: AlgorithmId = AlgorithmId(0x0301);
pub(super) const ML_KEM: AlgorithmId = AlgorithmId(0x0302);
pub(super) const FRODO: AlgorithmId = AlgorithmId(0x0303);
/// The class "between your machines" in a policy's `classes`.
const BETWEEN: usize = 1;

/// The Owner's own signed act that states `policy`, over the heads of the slot as this machine holds them.
pub(super) fn owner_states(gate: &mut Gate, what: &[u8], policy: &Policy, t: u64) -> Result<(), Refusal> {
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let payload = SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &policy.to_value(), gate.folded.setting.heads(&slot))] }.encode();
    let acts = sign_chain(gate, vec![(None, core_setting::ACT_SET, payload)], at(t));
    commit_signed(gate, what, acts, Batch::new(), at(t))
}

/// Revision 2: a list this build cannot seal (today's two parts and FrodoKEM-1344) is written between machines.
fn second_with_a_list_not_built() -> Policy {
    let mut second = next_revision(&Policy::default_of_the_build());
    let today = second.classes[BETWEEN].written.clone();
    second.classes[BETWEEN].written = vec![X25519, ML_KEM, FRODO];
    second.classes[BETWEEN].read = vec![Span { list: today, from: 1, to: 1 }, Span { list: vec![X25519, ML_KEM, FRODO], from: 2, to: 2 }];
    second
}

/// Revision 3: today's two parts are written between machines again.
fn third_with_todays_list(second: &Policy) -> Policy {
    let mut third = next_revision(second);
    let today = vec![X25519, ML_KEM];
    third.classes[BETWEEN].written = today.clone();
    third.classes[BETWEEN].read = vec![Span { list: today.clone(), from: 1, to: 1 }, Span { list: vec![X25519, ML_KEM, FRODO], from: 2, to: 2 }, Span { list: today, from: 3, to: 3 }];
    third
}

const PURPOSE_SEALED_IN_THE_TEST: core_base::fingerprint::Purpose = PURPOSE_IMAGE_FOR_NEXT_HOME_IN_TEST;
const PURPOSE_IMAGE_FOR_NEXT_HOME_IN_TEST: core_base::fingerprint::Purpose = crate::core_body::part_b::replica::PURPOSE_IMAGE_FOR_NEXT_HOME;

/// A core body that seals to a machine's public key as the hand-over's does: under the policy read on the view it
/// runs on, the registration in its batch. The key sealed to is of a keystore made here.
fn seals_for_a_machine(_cx: &ActContext, view: &dyn View, _input: &[u8], facts: &crate::types::CoreFacts<'_>) -> Result<crate::types::CoreAnswer, Refusal> {
    let policy = core_gate_read::crypto_policy::policy_read(view, &facts.tables.keys, facts.copy.joined);
    let to = Keystore::in_memory().receiving_key()?;
    let (_, registration) = core_secret::seal_for_machine(&policy, &to, PURPOSE_SEALED_IN_THE_TEST, b"this hand-over", b"the image")?.sealed()?.into_parts();
    Ok(crate::types::CoreAnswer { output: Vec::new(), batch: store_registration(Batch::new(), core_vault::log::log_place(), &registration), acts: Vec::new() })
}

/// Puts [`seals_for_a_machine`] in the table of verbs, built as `open` builds it, under the name of a core verb the
/// Owner may call with no ask. The first tick after an open builds the table of verbs again from the core's own
/// bodies, so a test puts this one in after that tick.
fn with_the_body_that_seals(gate: &mut Gate) {
    let mut core = crate::core_body::all();
    core.iter_mut().find(|verb| verb.decl.name == crate::core_body::part_a::setting::SET).expect("the verb").run = seals_for_a_machine;
    gate.verbs = Arc::new(crate::verbs::build_verb_table(&gate.tables, &core, &gate.bodies, &gate.store.snapshot()).expect("the table of verbs"));
}

/// The Owner calls the verb whose body seals.
fn owner_calls_the_seal(gate: &mut Gate, what: &[u8], t: u64) -> (CallId, CallAnswer) {
    use crate::core_body::part_a::setting::{SET, SlotValue};
    let call = CallId::of(&[what]);
    let presented = gate.present_signing_key(call, at(t)).expect("the Owner's key is this machine's");
    let args = SlotValue { key: crate::tables::keys::KEEP_WHAT_WAS_SENT, place: SettingPlace::Vault, value: Value::Bool(true) };
    let input = core_pack_api::ActInput { args: postcard::to_allocvec(&args).expect("encodes"), ..Default::default() }.encode();
    (call, gate.call(CallReq { call, verb: SET, input, presented, for_whom: None, place: core_vault::log::log_place() }, at(t)))
}

pub(super) fn epochs_registered(gate: &Gate) -> Vec<u64> {
    let inventory = Inventory::read(&gate.store.snapshot());
    assert!(inventory.unreadable.is_empty(), "every registration reads");
    let mut epochs: Vec<u64> = inventory.live.iter().map(|registration| registration.epoch).collect();
    epochs.sort_unstable();
    epochs
}

/// Piece 1 of the join: the Gate's one read of the policy is Setting's read of the key. A rooted vault reads the
/// value of Secret's "never changed", settled by its rooting; after the Owner's act the read is settled at the new
/// revision; a copy that has not joined says so in the read.
#[test]
fn the_gates_read_of_the_encryption_policy_is_settings_read_of_the_key() {
    let mut gate = open(Start::OwnersKey);
    // A rooted vault states revision 1 in its rooting: the default's value, settled.
    assert_eq!(gate.read_state(at(1_050)).crypto_policy(), PolicyRead { standing: PolicyStanding::Settled, ..PolicyRead::never_changed() });
    let second = next_revision(&Policy::default_of_the_build());
    owner_states(&mut gate, b"the Owner states revision 2", &second, 1_100).expect("the Owner's act counts");
    assert_eq!(gate.read_state(at(1_150)).crypto_policy(), PolicyRead { value: second.to_value(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() });
    // A copy that has not joined a live machine is never sealed under: the read says so, whatever the slot holds.
    gate.copy.joined = false;
    assert!(gate.read_state(at(1_200)).crypto_policy().restored_copy);
}

/// Pieces 1 and 2 of the join. A seal reads the policy at the seal and stamps its revision; a seal that must wait
/// PARKS its act: nothing is sealed under another revision, the act is neither refused nor dropped, a tick with no
/// change of the policy leaves it parked, and the commit that changes the policy's row owes its next run, which
/// seals under the revision then in force. The registration lands with each seal, and the question "which live
/// rows are not under read" is answered from those rows.
#[test]
fn a_seal_that_waits_for_the_policy_is_parked_and_runs_again_when_the_policy_changes() {
    let mut gate = open(Start::OwnersKey);
    // The first tick after the open drains what the open owes (it builds the table of verbs again); then the body.
    let first = gate.tick(at(1_050), crate::tick::TickBudget { max_steps: 64 });
    assert!(first.refused.is_empty() && !gate.parked_seals_owed, "{:?}", first.refused);
    with_the_body_that_seals(&mut gate);

    // Revision 1 is today's policy: the seal goes at once, object epoch 1.
    let (_, first) = owner_calls_the_seal(&mut gate, b"a seal at revision 1", 1_100);
    assert!(matches!(first, CallAnswer::Done { .. }), "{first:?}");
    assert_eq!(epochs_registered(&gate), vec![1]);

    // The Owner writes a list this build cannot seal. The next seal waits: its act is parked, and nothing is sealed.
    let second = second_with_a_list_not_built();
    owner_states(&mut gate, b"the Owner states revision 2", &second, 1_200).expect("the Owner's act counts");
    assert_eq!(gate.read_state(at(1_250)).crypto_policy().standing, PolicyStanding::Settled);
    let (call, waits) = owner_calls_the_seal(&mut gate, b"a seal at revision 2", 1_300);
    assert!(matches!(waits, CallAnswer::Held { .. }), "parked, not refused: {waits:?}");
    let parked = crate::call::parked_of(call);
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &parked).is_some(), "the act is kept");
    assert_eq!(epochs_registered(&gate), vec![1], "nothing was sealed under the old revision");

    // No change of the policy: a tick runs nothing and the act stays parked.
    let idle = gate.tick(at(1_400), crate::tick::TickBudget { max_steps: 8 });
    assert!(idle.refused.is_empty() && idle.receipts.iter().all(|receipt| receipt.call != call), "{idle:?}");
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &parked).is_some(), "still parked");
    // After an open, and after a copy joined by receiving, the Gate owes every parked act one more run (a new
    // build may seal what the build before could not). The mark is set here as those two set it: the act runs,
    // must still wait, and is parked again; nothing is sealed.
    gate.parked_seals_owed = true;
    let after_an_open = gate.tick(at(1_450), crate::tick::TickBudget { max_steps: 8 });
    assert!(after_an_open.refused.is_empty(), "{:?}", after_an_open.refused);
    assert!(after_an_open.receipts.iter().any(|receipt| receipt.call == call) && !gate.parked_seals_owed, "run again once");
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &parked).is_some(), "parked again");
    assert_eq!(epochs_registered(&gate), vec![1], "and still nothing sealed");

    // The Owner writes today's list again, revision 3: that commit owes the parked act its next run.
    let third = third_with_todays_list(&second);
    owner_states(&mut gate, b"the Owner states revision 3", &third, 1_500).expect("the Owner's act counts");
    let woken = gate.tick(at(1_600), crate::tick::TickBudget { max_steps: 8 });
    assert!(woken.refused.is_empty(), "{:?}", woken.refused);
    assert!(crate::call::read_waiting(&gate.store.snapshot(), &parked).is_none(), "the act ran and its row left");
    assert_eq!(epochs_registered(&gate), vec![1, 3], "sealed under the revision in force when it ran again");

    // The question, from stored rows: under revision 3 every live row is read; under revision 2, which does not
    // read today's list at epoch 3, exactly that row is answered; under a value that is no policy, every row.
    let view = gate.store.snapshot();
    assert!(not_under_read(&view, &gate.read_state(at(1_700)).crypto_policy()).is_none());
    let at_second = PolicyRead { value: second.to_value(), standing: PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    assert_eq!(not_under_read(&view, &at_second).live.iter().map(|registration| registration.epoch).collect::<Vec<_>>(), vec![3]);
    let no_policy = PolicyRead { value: Value::Absent, standing: PolicyStanding::Unreadable, restored_copy: false, heads: Vec::new() };
    assert_eq!(not_under_read(&view, &no_policy).live.len(), 2);

    // A registration is retired with its capsule: its row leaves, and the inventory no longer holds it.
    let gone = Inventory::read(&view).live[0].clone();
    assert_eq!(registration_of(&view, gone.capsule), Some(gone.clone()));
    let mut plan = plan_of(CallId::of(&[b"the capsule ends"]), core_setting::ACT_SET, Holder::person(first_person(&gate)), Origin::Host, ReceiptEnd::Applied, retire_registration(Batch::new(), gone.capsule));
    plan.acts = Vec::new();
    commit::commit_at(&mut gate, plan, at(1_800)).expect("the capsule's end lands");
    let view = gate.store.snapshot();
    assert_eq!((registration_of(&view, gone.capsule), view.scan(&TABLE_CAPSULE_REGISTRATION, &[]).len()), (None, 1));
}

/// The second reading of the join's first run (MED 3): the kind of a registration says by name what a restore over
/// a live vault does with it. The live vault's rows stand, as for every other kind of Secret's, and the kind
/// travels, so each machine answers the question from the same rows.
#[test]
fn a_restore_over_a_live_vault_keeps_the_live_vaults_registrations() {
    let gate = open(Start::OwnersKey);
    let kind = gate.tables.kinds.iter().map(|declared| &declared.what).find(|kind| kind.name == core_secret::inventory::KIND_CAPSULE_REGISTRATION).expect("the kind is declared");
    assert_eq!(kind.over_live, core_rows::store::OverLive::Live, "an image's inventory is the past: the live vault's stands");
    assert!(kind.travels());
}
