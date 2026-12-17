//! Device confirmation for local owner acts, separate from unattended signing.

use super::Keystore;
use crate::{KeyHandle, Signature, SignatureUse};
use core_base::fingerprint::Purpose;
use leaf_keystore::{PresenceConfirmation, PresenceError, PresenceGate};
use std::fmt;

/// Which presence check the owner's act needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OwnerActClass {
    /// A routine act may reuse this device's 15-minute presence window.
    Ordinary,
    /// Key enrolment, key removal and switch always require fresh confirmation.
    Identity,
}

#[derive(Debug, PartialEq, Eq)]
pub enum OwnerConfirmError {
    Presence(PresenceError),
    MissingKey,
    SigningFailed,
}

impl fmt::Display for OwnerConfirmError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Presence(error) => error.fmt(f),
            Self::MissingKey => f.write_str("no such owner key on this device"),
            Self::SigningFailed => f.write_str("could not sign the owner act"),
        }
    }
}

impl std::error::Error for OwnerConfirmError {}

/// The signature and how this device confirmed the owner for this act.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConfirmedOwnerSignature {
    pub signature: Signature,
    pub confirmation: PresenceConfirmation,
}

impl Keystore {
    /// Confirm presence before using the owner's key. A device that asks for a PIN
    /// returns [`PresenceError::PinRequired`] when a fresh confirmation is needed.
    pub fn confirm_and_sign_owner_act(
        &self,
        gate: &PresenceGate,
        handle: &KeyHandle,
        act: OwnerActClass,
        reason: &str,
        use_of: SignatureUse,
        purpose: Purpose,
        message: &[u8],
    ) -> Result<ConfirmedOwnerSignature, OwnerConfirmError> {
        let confirmation = loop {
            if act == OwnerActClass::Identity {
                gate.end_window();
            }
            let confirmation = gate.confirm(reason).map_err(OwnerConfirmError::Presence)?;
            // A concurrent confirm can reopen the window while we wait for the prompt.
            if act == OwnerActClass::Ordinary || confirmation == PresenceConfirmation::Prompted {
                break confirmation;
            }
        };
        self.sign_confirmed(handle, use_of, purpose, message, confirmation)
    }

    /// Check a device PIN or passphrase. The gate checks every secret afresh for both
    /// classes of act; there is no OS prompt to display the reason.
    pub fn confirm_with_local_secret_and_sign_owner_act(
        &self,
        gate: &PresenceGate,
        handle: &KeyHandle,
        _act: OwnerActClass,
        _reason: &str,
        secret: &[u8],
        use_of: SignatureUse,
        purpose: Purpose,
        message: &[u8],
    ) -> Result<ConfirmedOwnerSignature, OwnerConfirmError> {
        gate.confirm_with_secret(secret)
            .map_err(OwnerConfirmError::Presence)?;
        self.sign_confirmed(
            handle,
            use_of,
            purpose,
            message,
            PresenceConfirmation::Prompted,
        )
    }

    fn sign_confirmed(
        &self,
        handle: &KeyHandle,
        use_of: SignatureUse,
        purpose: Purpose,
        message: &[u8],
        confirmation: PresenceConfirmation,
    ) -> Result<ConfirmedOwnerSignature, OwnerConfirmError> {
        self.public(handle).ok_or(OwnerConfirmError::MissingKey)?;
        let signature = self
            .sign_for_use(handle, use_of, purpose, message)
            .ok_or(OwnerConfirmError::SigningFailed)?;
        Ok(ConfirmedOwnerSignature {
            signature,
            confirmation,
        })
    }
}
