//! First owner-key setup on a device whose hardware checks and counts local unlock attempts.
//! The device holds the wrapping key under that check, and only ciphertext under the handle.

use super::Keystore;
use crate::envelope::{self, Secret32};
use crate::{KeyHandle, PublicKey, public_of};
use core_base::fingerprint::{Id, Purpose};
use leaf_keystore::{
    AuthBoundError, AuthBoundSecretStore, DeviceKeystore, KeystoreError, KeystoreSlot,
    SealedBytesName, SealedBytesStore, SlotKind,
};
use std::fmt;
use zeroize::Zeroizing;

pub(crate) const PURPOSE_LOCAL_UNLOCK_AUTH: Purpose = Purpose::new("secret.local_unlock_auth");
pub(crate) const PURPOSE_LOCAL_UNLOCK_OWNER_KEY: Purpose =
    Purpose::new("secret.local_unlock_owner_key");

/// Only the device's retry interval may travel with an error.
#[derive(Debug, PartialEq, Eq)]
pub enum LocalUnlockError {
    EmptySecret,
    Unsupported,
    WrongSecret,
    LockedOut { wait_secs: u64 },
    MissingKey,
    Damaged,
}

impl fmt::Display for LocalUnlockError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptySecret => f.write_str("a PIN or passphrase is required"),
            Self::Unsupported => f.write_str("this device does not support local unlock"),
            Self::WrongSecret => f.write_str("incorrect PIN or passphrase"),
            Self::LockedOut { wait_secs } => {
                write!(f, "local unlock locked for up to {wait_secs}s")
            }
            Self::MissingKey => f.write_str("no such owner key on this device"),
            Self::Damaged => f.write_str("the device could not store or verify the owner key"),
        }
    }
}

impl std::error::Error for LocalUnlockError {}

impl From<KeystoreError> for LocalUnlockError {
    fn from(_: KeystoreError) -> Self {
        Self::Damaged
    }
}

impl From<AuthBoundError> for LocalUnlockError {
    fn from(error: AuthBoundError) -> Self {
        match error {
            AuthBoundError::WrongAuth => Self::WrongSecret,
            AuthBoundError::LockedOut { wait_secs } => Self::LockedOut { wait_secs },
            AuthBoundError::Keystore(_) => Self::Damaged,
        }
    }
}

// Keep the digest itself in wiped storage rather than copying its bytes out of an unwiped Id.
// The replacement is public: the digest of no parts, never the digest of a setup secret.
#[derive(Clone, Copy)]
struct Auth(Id);

impl Default for Auth {
    fn default() -> Self {
        Self(Id::of(PURPOSE_LOCAL_UNLOCK_AUTH, &[]))
    }
}

impl zeroize::DefaultIsZeroes for Auth {}

struct LocalUnlock<'a> {
    auth_store: &'a dyn AuthBoundSecretStore,
    sealed_store: &'a dyn SealedBytesStore,
    auth: Zeroizing<Auth>,
}

impl<'a> LocalUnlock<'a> {
    fn new(device: &'a dyn DeviceKeystore, unlock_secret: &[u8]) -> Result<Self, LocalUnlockError> {
        if unlock_secret.is_empty() {
            return Err(LocalUnlockError::EmptySecret);
        }
        let auth_store = device
            .auth_bound_secret()
            .ok_or(LocalUnlockError::Unsupported)?;
        let sealed_store = device.sealed_bytes().ok_or(LocalUnlockError::Unsupported)?;
        Ok(Self {
            auth_store,
            sealed_store,
            auth: Zeroizing::new(Auth(Id::of_secret(
                PURPOSE_LOCAL_UNLOCK_AUTH,
                &[unlock_secret],
            ))),
        })
    }

    fn open_seed(&self, handle: &KeyHandle) -> Result<Secret32, LocalUnlockError> {
        let wrap_key = self
            .auth_store
            .open_auth_bound(self.auth.0.as_bytes())?
            .ok_or(LocalUnlockError::MissingKey)?;
        let sealed = self
            .sealed_store
            .get_sealed(&owner_name(handle))?
            .ok_or(LocalUnlockError::MissingKey)?;
        let plain = envelope::open_with(
            &wrap_key,
            PURPOSE_LOCAL_UNLOCK_OWNER_KEY,
            &handle.0.to_stored(),
            &sealed,
        )
        .ok_or(LocalUnlockError::Damaged)?;
        let plain = Zeroizing::new(plain);
        Ok(Secret32(
            plain
                .as_slice()
                .try_into()
                .map_err(|_| LocalUnlockError::Damaged)?,
        ))
    }
}

// No vault or install id is involved: the handle names the device-local sealed bytes.
fn owner_name(handle: &KeyHandle) -> SealedBytesName {
    SealedBytesName::Slot(KeystoreSlot {
        vault_id: *handle.0.as_bytes(),
        install: [0; 16],
        kind: SlotKind::OwnerSigning,
    })
}

impl Keystore {
    /// Make a locked owner key. Run setup exclusively: the device has just one auth-bound
    /// secret and putting a new one would strand any key already wrapped under it.
    pub fn bind_new_owner_key_to_local_unlock(
        &mut self,
        device: &dyn DeviceKeystore,
        unlock_secret: &[u8],
    ) -> Result<KeyHandle, LocalUnlockError> {
        let local = LocalUnlock::new(device, unlock_secret)?;
        if local.auth_store.holds_auth_bound()? {
            return Err(LocalUnlockError::Damaged);
        }
        let seed = Secret32::fresh();
        let handle = KeyHandle(public_of(&seed.0).id());
        let wrap_key = Secret32::fresh();
        let envelope = envelope::seal_with(
            &wrap_key.0,
            PURPOSE_LOCAL_UNLOCK_OWNER_KEY,
            &handle.0.to_stored(),
            &seed.0,
        );
        local
            .auth_store
            .put_auth_bound(local.auth.0.as_bytes(), &wrap_key.0)?;
        if local
            .sealed_store
            .put_sealed(&owner_name(&handle), &envelope.into_bytes())
            .is_err()
        {
            local.auth_store.delete_auth_bound()?;
            return Err(LocalUnlockError::Damaged);
        }
        Ok(handle)
    }

    /// Ask the device on every attempt. Only a verified key may become usable in memory.
    pub fn reopen_local_unlock_owner_key(
        &mut self,
        device: &dyn DeviceKeystore,
        handle: &KeyHandle,
        unlock_secret: &[u8],
    ) -> Result<PublicKey, LocalUnlockError> {
        let seed = LocalUnlock::new(device, unlock_secret)?.open_seed(handle)?;
        let public = public_of(&seed.0);
        if KeyHandle(public.id()) != *handle {
            return Err(LocalUnlockError::Damaged);
        }
        let kept = self.kept_key(seed, public);
        self.held_only.insert(*handle);
        self.local_owners.insert(*handle);
        self.keys.insert(*handle, kept);
        Ok(public)
    }

    /// Drop just this unlocked key. Neither disk keys nor held recovery keys are local owners.
    pub fn lock_local_unlock_owner_key(&mut self, handle: &KeyHandle) {
        if self.local_owners.remove(handle) {
            self.held_only.remove(handle);
            self.keys.remove(handle);
        }
    }
}
