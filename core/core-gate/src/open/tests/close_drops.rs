//! The close names what it drops (the switch review's close MED):
//! the Owner's call of `setting.set` that closes the policy's window is refused while a live capsule stands at a
//! point that leaves, unless the value it states names that capsule in grammar 2's `drops`: the signed record names
//! what the close dropped.

use super::crypto_switch::{FRODO, ML_KEM, X25519, owner_states};
use super::*;
use crate::types::{CallAnswer, CallReq};
use crate::walk::crypto_policy::next_revision;
use core_gate_read::crypto_policy::{not_under_read, store_registration};
use core_secret::policy::{Close, KEY_CRYPTO_POLICY, Policy, Span};
use core_decls::secret::CapsuleClass as DeclaredClass;
use core_secret::{KeyCommitment, Registration, StoredKind};
use core_setting::SettingPlace;

/// The class "kept for years" in a policy's `classes`.
const KEPT: usize = 0;

/// A made-up id of this test.
fn id_of(what: &[u8]) -> Id {
    Id::of(core_base::Purpose::new("test.close_drops"), &[what])
}

/// The Owner's call of `setting.set` on the policy.
fn owner_sets(gate: &mut Gate, what: &[u8], value: &Policy, t: u64) -> CallAnswer {
    let call = CallId::of(&[what]);
    let presented = gate.present_signing_key(call, at(t)).expect("the Owner's key is this machine's");
    let set = crate::core_body::part_a::setting::SlotValue { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault, value: value.to_value() };
    let args = postcard::to_allocvec(&set).expect("encodes");
    let input = core_pack_api::ActInput { args, ..Default::default() }.encode();
    gate.call(CallReq { call, verb: crate::core_body::part_a::setting::SET, input, presented, for_whom: None, place: core_vault::log::log_place() }, at(t))
}

/// The registration of a capsule kept for years, sealed at revision 1 under today's list, as a seal writes it.
fn kept_at_revision_1(what: &[u8], cipher: u16) -> Registration {
    Registration {
        capsule: id_of(what),
        key: KeyCommitment::of(&[7; 32]),
        kind: StoredKind::Payload,
        class: DeclaredClass::KeptForYears,
        list: vec![X25519.0, ML_KEM.0],
        epoch: 1,
        cipher,
        recipient: id_of(b"the recipient's key"),
        key_records: Vec::new(),
        purpose: "a capsule kept for years".into(),
        bound_to: id_of(b"where it lives"),
    }
}

/// The promise and its door: the window of revision 2 lets today's list leave "kept for years"; a live capsule
/// stands at that point. The Owner's "closes: anyway" is refused while the value the call states names no drop (a
/// value of grammar 1, as an old record is), and while it names another capsule; named, the close counts, and the
/// policy in force is the close, whose signed value names the capsule it dropped.
#[test]
fn a_close_that_drops_a_live_capsule_counts_only_when_the_call_names_it() {
    let mut gate = open(Start::OwnersKey);
    let first = Policy::default_of_the_build();
    let mut window = next_revision(&first);
    window.classes[KEPT].written = vec![X25519, ML_KEM, FRODO];
    window.classes[KEPT].read = vec![Span { list: window.classes[KEPT].written.clone(), from: 2, to: 2 }];
    window.classes[KEPT].leaving = vec![Span { list: vec![X25519, ML_KEM], from: 1, to: 1 }];
    owner_states(&mut gate, b"the Owner opens the window", &window, 1_100).expect("revision 2 counts");
    let registration = kept_at_revision_1(b"a capsule kept for years", first.payload_cipher.read[0].0);
    let plan = plan_of(CallId::of(&[b"a capsule lands"]), core_setting::ACT_SET, Holder::person(first_person(&gate)), Origin::Host, ReceiptEnd::Applied, store_registration(Batch::new(), core_vault::log::log_place(), &registration));
    commit::commit_at(&mut gate, plan, at(1_150)).expect("the registration lands");

    let mut closed = next_revision(&window);
    closed.classes[KEPT].leaving = Vec::new();
    closed.closes = Some(Close::Anyway);
    let dry_run = core_secret::PolicyRead { value: closed.to_value(), standing: core_secret::PolicyStanding::Settled, restored_copy: false, heads: Vec::new() };
    assert_eq!(not_under_read(&gate.store.snapshot(), &dry_run).live, vec![registration.clone()], "the screen's list: the capsule the close drops");
    let refused = |answer: CallAnswer| match answer {
        CallAnswer::Refused { refusal, .. } => refusal.word,
        other => panic!("refused: {other:?}"),
    };
    let unnamed = core_secret::words::POLICY_CLOSE_DROPS_UNNAMED;
    assert_eq!(refused(owner_sets(&mut gate, b"close, naming nothing", &closed, 1_200)), unnamed);
    let naming = |drops: Vec<Id>| Policy { drops, ..closed.clone() };
    assert_eq!(refused(owner_sets(&mut gate, b"close, naming another", &naming(vec![id_of(b"another")]), 1_210)), unnamed);
    let slot = core_setting::SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let in_force = |gate: &Gate| gate.folded.setting.read(&slot, &gate.tables.keys, &core_setting::SlotRead::NoRow).map(|(read, _)| read);
    assert_eq!(in_force(&gate), Some(core_setting::SlotRead::Value(window.to_value())), "the window stays open");

    let named = naming(vec![registration.capsule]);
    let answer = owner_sets(&mut gate, b"close, naming the capsule", &named, 1_300);
    assert!(matches!(answer, CallAnswer::Done { .. }), "{answer:?}");
    assert_eq!(in_force(&gate), Some(core_setting::SlotRead::Value(named.to_value())), "the close counts");
    let stated = Policy::read(&named.to_value(), &core_secret::rule::catalogue_facts()).expect("grammar 2 reads back");
    assert_eq!(stated.drops, vec![registration.capsule], "the signed record names the capsule the close dropped");
}
