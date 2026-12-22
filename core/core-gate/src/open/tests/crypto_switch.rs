//! The encryption switch joined in the Gate (the switch's design, version 2, parts 8 to 10), through the real entry
//! points: the Owner's signed acts on `vault.crypto_policy`, `call`, the commit door's change hook and `tick`.
//!
//! The one seal to a public key the Gate's own bodies make is the hand-over's image, whose route through `call` is
//! not built (`call/hands.rs`, `Step::HandOverHome`). So the park is proved with a core verb whose body is the
//! SAME seal (`core_secret::seal_for_machine` under `crypto_policy::policy_read`), put in the table of verbs the way
//! `open` builds it.

use super::*;
use core_gate_read::crypto_policy::{Inventory};
use core_secret::policy::{KEY_CRYPTO_POLICY, Policy};
use core_secret::{AlgorithmId};
use core_setting::{SettingActPayload, SettingPlace, SlotId, SlotWrite};

pub(super) const X25519: AlgorithmId = AlgorithmId(0x0301);
pub(super) const ML_KEM: AlgorithmId = AlgorithmId(0x0302);
pub(super) const FRODO: AlgorithmId = AlgorithmId(0x0303);

/// The Owner's own signed act that states `policy`, over the heads of the slot as this machine holds them.
pub(super) fn owner_states(gate: &mut Gate, what: &[u8], policy: &Policy, t: u64) -> Result<(), Refusal> {
    let slot = SlotId { key: KEY_CRYPTO_POLICY, place: SettingPlace::Vault };
    let payload = SettingActPayload { writes: vec![SlotWrite::set(KEY_CRYPTO_POLICY, SettingPlace::Vault, &policy.to_value(), gate.folded.setting.heads(&slot))] }.encode();
    let acts = sign_chain(gate, vec![(None, core_setting::ACT_SET, payload)], at(t));
    commit_signed(gate, what, acts, Batch::new(), at(t))
}

pub(super) fn epochs_registered(gate: &Gate) -> Vec<u64> {
    let inventory = Inventory::read(&gate.store.snapshot());
    assert!(inventory.unreadable.is_empty(), "every registration reads");
    let mut epochs: Vec<u64> = inventory.live.iter().map(|registration| registration.epoch).collect();
    epochs.sort_unstable();
    epochs
}
