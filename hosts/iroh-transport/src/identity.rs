//! The transport identity of a machine: an iroh secret key derived from the machine's own key, and the binding that
//! the machine's key signs for the endpoint id of that secret.

use core_machine::MachineId;
use core_replica::path::{
    PURPOSE_TRANSPORT_BINDING, PURPOSE_TRANSPORT_SECRET, transport_binding_message,
    transport_binding_proved,
};
use core_secret::{PublicKey, PurposeSigner, Signature};
use iroh::{EndpointId, SecretKey};
use serde::{Deserialize, Serialize};
use std::fmt;

/// Why a binding or an identity is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BindingFault {
    /// The signer handed in signs under another purpose than `PURPOSE_TRANSPORT_BINDING`.
    WrongPurpose,
    /// The signature does not check against the key, or the key does not make the machine id.
    NotSigned,
    /// The 32 bytes named as the endpoint are no endpoint id (no point of the curve).
    NotAnEndpoint,
}

impl fmt::Display for BindingFault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BindingFault::WrongPurpose => {
                "the signer does not sign under the transport binding's purpose"
            }
            BindingFault::NotSigned => {
                "the binding is not signed by the key its machine id is made from"
            }
            BindingFault::NotAnEndpoint => "the binding names no endpoint id",
        })
    }
}

/// A machine's word that an iroh endpoint is its own: the machine, its key (the one its id is made from, the one the
/// vault's `MACHINE` row holds), the endpoint id, and the key's signature under `PURPOSE_TRANSPORT_BINDING` of
/// `transport_binding_message(machine, endpoint)`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct EndpointBinding {
    pub machine: MachineId,
    pub key: PublicKey,
    pub endpoint: [u8; 32],
    pub signature: Signature,
}

impl EndpointBinding {
    /// The endpoint id the binding names, when the signature checks; whether the machine stands in the vault is the
    /// roster's question, asked apart.
    pub fn check(&self) -> Result<EndpointId, BindingFault> {
        if !transport_binding_proved(self.machine, &self.endpoint, &self.key, &self.signature) {
            return Err(BindingFault::NotSigned);
        }
        EndpointId::from_bytes(&self.endpoint).map_err(|_| BindingFault::NotAnEndpoint)
    }
}

/// This machine's transport identity. The secret is derived from the machine's own key under
/// `PURPOSE_TRANSPORT_SECRET`: the same key gives the same endpoint id on every open, another install another one.
pub struct TransportIdentity {
    secret: SecretKey,
    binding: EndpointBinding,
}

impl TransportIdentity {
    /// Derives the identity from the signer the Gate lends for it (`Gate::transport_binding_signer`).
    pub fn of_machine(signer: &PurposeSigner) -> Result<TransportIdentity, BindingFault> {
        if signer.purpose() != PURPOSE_TRANSPORT_BINDING {
            return Err(BindingFault::WrongPurpose);
        }
        let derived = signer.derive_secret(PURPOSE_TRANSPORT_SECRET);
        let secret = SecretKey::from_bytes(&derived);
        let endpoint = *secret.public().as_bytes();
        let machine = MachineId::of_key(&signer.public());
        let signature = signer.sign(&transport_binding_message(machine, &endpoint));
        let binding = EndpointBinding {
            machine,
            key: signer.public(),
            endpoint,
            signature,
        };
        binding.check()?;
        Ok(TransportIdentity { secret, binding })
    }
    pub fn machine(&self) -> MachineId {
        self.binding.machine
    }
    pub fn endpoint_id(&self) -> EndpointId {
        self.secret.public()
    }
    pub fn binding(&self) -> &EndpointBinding {
        &self.binding
    }
    pub(crate) fn secret_key(&self) -> SecretKey {
        self.secret.clone()
    }
}

impl fmt::Debug for TransportIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "TransportIdentity({}, {})",
            self.binding.machine,
            self.secret.public().fmt_short()
        )
    }
}

#[cfg(test)]
pub(crate) fn test_signer() -> PurposeSigner {
    let mut keys = core_secret::Keystore::in_memory();
    let handle = keys.generate();
    keys.signer_for(&handle, PURPOSE_TRANSPORT_BINDING).unwrap()
}

#[cfg(test)]
pub(crate) fn test_identity() -> TransportIdentity {
    TransportIdentity::of_machine(&test_signer()).unwrap()
}
