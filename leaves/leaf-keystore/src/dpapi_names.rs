// COPIED FROM crates/oneiron-keystore/src/dpapi_names.rs @ fc850abbb26
//! Windows DPAPI files bind their contents to the slot name or its
//! tagged counterpart. Existing records need both names to remain stable.

pub(crate) use crate::sealed_bytes::sealed_file_name;
use crate::sealed_bytes::tagged_name;
use crate::{KeystoreSlot, SealedBytesName};

/// The file of one slot in the key directory.
pub(crate) fn slot_file_name(slot: &KeystoreSlot) -> String {
    format!("{}.dpapi", slot.name())
}

/// The extra entropy one slot's file is sealed with: the slot's name.
pub(crate) fn slot_entropy(slot: &KeystoreSlot) -> Vec<u8> {
    slot.name().into_bytes()
}

pub(crate) fn sealed_entropy(name: &SealedBytesName) -> Vec<u8> {
    tagged_name(name).into_bytes()
}
