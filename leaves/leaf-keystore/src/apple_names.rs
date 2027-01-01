// COPIED FROM crates/oneiron-keystore/src/apple_names.rs @ fc850abbb26
//! Stable keychain accounts for both Apple tiers.

use crate::KeystoreSlot;
pub(crate) use crate::sealed_bytes::tagged_name as sealed_account;

/// The account of the record that selects the hardware tier's enclave key.
pub(crate) const SELECTOR_ACCOUNT: &str = "enclave-key-selector.v1";

pub(crate) fn slot_account(slot: &KeystoreSlot) -> String {
    slot.name()
}
