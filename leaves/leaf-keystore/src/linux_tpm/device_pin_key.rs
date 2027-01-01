// COPIED FROM crates/oneiron-keystore/src/linux_tpm/device_pin_key.rs @ fc850abbb26
//! The device PIN key of the TPM tier (row OCS-OWNER-PIN): one sealed object
//! under an auth value that the TPM counts, kept as `device-pin-key.tpm2`.
//! What the TPM does with a wrong auth value and in lockout is in the tier's
//! own module documentation.

use std::fs;
use std::io::ErrorKind;

use zeroize::Zeroizing;

use super::{DEVICE_PIN_KEY, LinuxTpmKeystore, Refusal, io};
use crate::auth_bound::check_auth_value;
use crate::{AuthBoundError, AuthBoundSecretStore, DEVICE_PIN_WAIT_SECS, Result, SealedBytesName};

impl AuthBoundSecretStore for LinuxTpmKeystore {
    fn holds_auth_bound(&self) -> Result<bool> {
        match fs::symlink_metadata(self.device_pin_key_path()) {
            Ok(_) => Ok(true),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(false),
            Err(e) => Err(io(e)),
        }
    }

    fn put_auth_bound(&self, auth: &[u8], secret: &[u8; 32]) -> Result<()> {
        check_auth_value(auth)?;
        self.files.overwrite_file(
            &self.device_pin_key_path(),
            &SealedBytesName::DevicePinKey.name(),
            || self.seal(&DEVICE_PIN_KEY, auth, secret),
        )
    }

    /// Asks the TPM to unseal the file's object for `auth`. A wrong value is
    /// counted by the TPM; in lockout the wait is the TPM's recovery
    /// interval, or [`DEVICE_PIN_WAIT_SECS`] when it gives none.
    fn open_auth_bound(
        &self,
        auth: &[u8],
    ) -> std::result::Result<Option<Zeroizing<[u8; 32]>>, AuthBoundError> {
        check_auth_value(auth)?;
        let Some(sealed) = self.read_sealed(&DEVICE_PIN_KEY, &self.device_pin_key_path())? else {
            return Ok(None);
        };
        match self.unseal(&DEVICE_PIN_KEY, &sealed, auth) {
            Ok(secret) => Ok(Some(secret)),
            Err(Refusal::WrongAuth) => Err(AuthBoundError::WrongAuth),
            Err(Refusal::Lockout { interval_secs }) => Err(AuthBoundError::LockedOut {
                wait_secs: interval_secs.unwrap_or(DEVICE_PIN_WAIT_SECS),
            }),
            Err(Refusal::Other(error)) => Err(AuthBoundError::Keystore(error)),
        }
    }

    fn delete_auth_bound(&self) -> Result<()> {
        self.files.delete_file(
            &self.device_pin_key_path(),
            &SealedBytesName::DevicePinKey.name(),
        )
    }
}
