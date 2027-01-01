// COPIED FROM crates/oneiron-keystore/src/sealed_bytes.rs @ fc850abbb26
//! A this-device-only home for bytes the caller sealed (row OCS-OWNER-PIN).
//!
//! A device with no unlock prompt confirms with a device PIN, and that PIN
//! guards keys: the device PIN key, and under it a slot's secret. The engine
//! seals them. This home keeps the sealed bytes on this device and never
//! sees a key or a PIN. It is a sibling of the 32-byte slots under names of
//! its own, so no tier reads a sealed value as a slot, or a slot as a sealed
//! value.
//!
//! It also keeps one value that is no secret: the engine's mark that a PIN
//! of this device was forgotten ([`SealedBytesName::DevicePinForgotten`]).

use crate::{KeystoreSlot, Result};

/// The longest sealed value a home takes, in bytes. The sealed form of a
/// 32-byte secret is a few hundred.
pub const SEALED_BYTES_MAX: usize = 4096;

const DEVICE_PIN_KEY_NAME: &str = "device-pin-key";
const DEVICE_PIN_FORGOTTEN_NAME: &str = "device-pin-forgotten";

/// Which sealed value: its name in the home.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SealedBytesName {
    /// This device's PIN key, sealed under the device PIN. One per device,
    /// whatever vaults it holds.
    DevicePinKey,
    /// The engine's mark that a PIN of this device was forgotten. It holds
    /// no secret and is never removed: what a forgotten PIN lost stays lost,
    /// whatever PIN the device takes later.
    DevicePinForgotten,
    /// One slot's secret, sealed under the device PIN key. The slot itself
    /// stays empty while its secret rests here.
    Slot(KeystoreSlot),
}

impl SealedBytesName {
    /// The backend's name for the value: `device-pin-key`,
    /// `device-pin-forgotten`, or the slot's [`KeystoreSlot::name`], which
    /// never equals either. It carries no secret.
    #[must_use]
    pub fn name(&self) -> String {
        match self {
            Self::DevicePinKey => DEVICE_PIN_KEY_NAME.to_owned(),
            Self::DevicePinForgotten => DEVICE_PIN_FORGOTTEN_NAME.to_owned(),
            Self::Slot(slot) => slot.name(),
        }
    }
}

/// A slot name starts with hex. The "s" keeps these Apple accounts and
/// Windows DPAPI bindings separate even for a value named after its slot.
#[cfg(any(target_vendor = "apple", windows, test))]
pub(crate) fn tagged_name(name: &SealedBytesName) -> String {
    format!("sealed-bytes:{}", name.name())
}

#[cfg(any(unix, windows, test))]
pub(crate) fn sealed_file_name(name: &SealedBytesName) -> String {
    format!("{}.sealed", name.name())
}

/// A this-device-only home for bytes the caller sealed. A keystore that has
/// one hands it out through [`crate::DeviceKeystore::sealed_bytes`]. Its
/// methods carry `sealed` in their names, so a keystore that is both homes
/// never has two methods of one name.
pub trait SealedBytesStore: Send + Sync + 'static {
    /// The sealed value under `name`, or `None` when there is none.
    fn get_sealed(&self, name: &SealedBytesName) -> Result<Option<Vec<u8>>>;
    /// Keeps `sealed` under `name`, in place of any value there, in one
    /// step: a reader sees the old value or the new one, never a part of
    /// either, and never none where one was.
    ///
    /// # Errors
    /// [`crate::KeystoreError::Unsupported`], with nothing written, when
    /// `sealed` is empty or longer than [`SEALED_BYTES_MAX`].
    fn put_sealed(&self, name: &SealedBytesName, sealed: &[u8]) -> Result<()>;
    /// Removes the value under `name`. None there is not an error.
    fn delete_sealed(&self, name: &SealedBytesName) -> Result<()>;
}

/// Refuses a value no home keeps: an empty one, and one longer than
/// [`SEALED_BYTES_MAX`].
#[cfg(any(unix, windows, test, feature = "test-keystore"))]
pub(crate) fn check_sealed_len(sealed: &[u8]) -> Result<()> {
    if sealed.is_empty() {
        return Err(crate::KeystoreError::Unsupported(
            "an empty sealed value is not kept",
        ));
    }
    if sealed.len() > SEALED_BYTES_MAX {
        return Err(crate::KeystoreError::Unsupported(
            "the sealed value is longer than a home keeps",
        ));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;
    use crate::apple_names::{SELECTOR_ACCOUNT, sealed_account, slot_account};
    use crate::dpapi_names::{sealed_entropy, sealed_file_name, slot_entropy, slot_file_name};
    use crate::{KitPieceSlot::*, SlotKind::*};

    // A renamed slot or selector strands the corresponding Keychain item.
    // Windows also binds a DPAPI value to the entropy used at creation.
    #[test]
    fn apple_accounts_windows_entropy_and_files_bind_the_same_distinct_names() {
        let slots = [
            MachineEncryption,
            DeviceSigning,
            VaultUnlock,
            CheckpointSigning,
            HostRoot,
            HostIssuerSeed,
            OwnerSigning,
            LegalHoldStore,
            LegalCloneOrder([0xcd; 16]),
            RecoveryHold([0xde; 32]),
            KitPiece(VaultKeyHead),
            KitPiece(VaultKeyTail),
            KitPiece(VaultKeyInstall),
            KitPiece(RecoveryRootHead),
            KitPiece(RecoveryRootTail),
            KitPiece(RecoveryRootInstall),
            KitPiece(RecoveryRootPendingHead([0xab; 4])),
            KitPiece(RecoveryRootPendingTail([0xab; 4])),
            KitPiece(RecoveryRootPendingInstall([0xab; 4])),
        ]
        .map(|kind| KeystoreSlot {
            vault_id: [0xde; 32],
            install: [3; 16],
            kind,
        });
        assert_eq!(SELECTOR_ACCOUNT, "enclave-key-selector.v1");
        let mut accounts = BTreeSet::from([SELECTOR_ACCOUNT.to_owned()]);
        let mut files = BTreeSet::new();
        for slot in slots {
            let name = slot.name();
            if slot.kind == OwnerSigning {
                assert_eq!(
                    name,
                    format!("{}.{}.owner-signing", "de".repeat(32), "03".repeat(16))
                );
            }
            assert!(name.as_bytes()[0].is_ascii_hexdigit());
            assert_eq!(slot_account(&slot), name);
            assert_eq!(slot_entropy(&slot), name.as_bytes());
            let file = slot_file_name(&slot);
            assert_eq!(file, format!("{name}.dpapi"));
            assert!(accounts.insert(name));
            assert!(files.insert(file));
        }

        use SealedBytesName::{DevicePinForgotten, DevicePinKey, Slot};
        assert_eq!(DevicePinKey.name(), "device-pin-key");
        assert_eq!(DevicePinForgotten.name(), "device-pin-forgotten");
        for name in slots
            .map(Slot)
            .into_iter()
            .chain([DevicePinKey, DevicePinForgotten])
        {
            let account = sealed_account(&name);
            let file = sealed_file_name(&name);
            assert_eq!(account, format!("sealed-bytes:{}", name.name()));
            assert_eq!(sealed_entropy(&name), account.as_bytes());
            assert_eq!(file, format!("{}.sealed", name.name()));
            if let Slot(slot) = name {
                assert_eq!(name.name(), slot.name());
            }
            assert!(accounts.insert(account));
            assert!(files.insert(file));
        }
    }
}
