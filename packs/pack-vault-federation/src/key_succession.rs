//! Vault key succession and transport `EndpointId` decoupling (Patch F6).
//!
//! A vault's signing key rotates through strictly contiguous epochs (`to_epoch == from_epoch + 1`)
//! up to [`MAX_SUCCESSION_HOPS`] hops. Each rotation requires proof-of-possession by the new key
//! plus either continuity authorization by the previous key or, on compromise revocation, an
//! emergency witness quorum.
//!
//! - **Normal scheduled rotation** (`revocation.is_none()`): the superseded key stays valid for
//!   in-flight deliveries during `[effective_at_ms, grace_until_ms]`; all new outbound work uses
//!   only the latest epoch key.
//! - **Compromise revocation** (`revocation.is_some()`): `grace_until_ms` is forced to
//!   `effective_at_ms` (zero grace window). The revoked key is rejected immediately at
//!   `now_ms >= effective_at_ms` for any new envelope or [`DeviceCert`], while historical
//!   deliveries stamped strictly before `effective_at_ms` remain verifiable.
//! - **Transport decoupling**: [`DeviceCert`] authorizes a per-device transport `endpoint_id` for
//!   `[valid_from_ms, valid_until_ms]` under a verified `key_epoch`, leaving `VaultId` and
//!   `PactId` completely invariant across transport endpoint rotations.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Maximum number of succession hops allowed in one verified chain walk.
pub const MAX_SUCCESSION_HOPS: usize = 16;

/// Signing domain for a succession link's continuity signature.
pub const SUCCESSION_LINK_DOMAIN: &[u8] = b"oneiron/federation/key-succession/link/v1";
/// Signing domain for a new key's proof-of-possession signature.
pub const SUCCESSION_POP_DOMAIN: &[u8] = b"oneiron/federation/key-succession/pop/v1";
/// Signing domain for an emergency witness attestation on compromise revocation.
pub const COMPROMISE_WITNESS_DOMAIN: &[u8] =
    b"oneiron/federation/key-succession/compromise-witness/v1";
/// Signing domain for a per-device transport [`DeviceCert`].
pub const DEVICE_CERT_DOMAIN: &[u8] = b"oneiron/federation/key-succession/device-cert/v1";

/// Subject passed to the cryptographic verifier callback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VerifyKey<'a> {
    /// A vault epoch public key (old-key continuity, new-key PoP, or [`DeviceCert`]).
    VaultKey(&'a [u8]),
    /// An emergency recovery witness identity endorsing a compromise revocation.
    Witness(&'a [u8; 32]),
}

/// One witness's endorsement of an emergency compromise succession link.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct WitnessAttestation {
    pub witness_id: [u8; 32],
    pub signature: Vec<u8>,
}

/// Compromise revocation attached to a [`KeySuccessionLink`].
///
/// Forces zero grace (`grace_until_ms == effective_at_ms`) and allows an emergency witness quorum
/// to authorize succession when the compromised key is unavailable or untrusted.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompromiseRevocation {
    pub reason: String,
    pub required_quorum: u16,
    pub witness_attestations: Vec<WitnessAttestation>,
}

/// One link rotating a vault's signing key from `from_epoch` to `to_epoch == from_epoch + 1`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeySuccessionLink {
    pub vault_id: [u8; 32],
    pub from_epoch: u64,
    pub to_epoch: u64,
    pub from_public_key: Vec<u8>,
    pub to_public_key: Vec<u8>,
    pub effective_at_ms: u64,
    pub grace_until_ms: u64,
    /// Continuity signature by `from_public_key` over [`link_signing_bytes`].
    /// Required for normal rotations; optional on compromise when a witness quorum signs.
    pub old_key_sig: Option<Vec<u8>>,
    /// Proof-of-possession by `to_public_key` over [`pop_signing_bytes`]. Always required.
    pub new_key_pop_sig: Vec<u8>,
    /// Present when `from_public_key` is revoked due to compromise (forces zero grace).
    pub revocation: Option<CompromiseRevocation>,
}

impl KeySuccessionLink {
    /// Effective grace deadline: forced to `effective_at_ms` (zero grace) on compromise revocation.
    #[must_use]
    pub const fn effective_grace_until_ms(&self) -> u64 {
        if self.revocation.is_some() {
            self.effective_at_ms
        } else {
            self.grace_until_ms
        }
    }
}

/// Per-device transport certificate authorizing `endpoint_id` for `[valid_from_ms, valid_until_ms]`
/// under a vault's verified `key_epoch`, decoupled from `VaultId` and `PactId`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceCert {
    pub vault_id: [u8; 32],
    pub key_epoch: u64,
    pub endpoint_id: [u8; 32],
    pub valid_from_ms: u64,
    pub valid_until_ms: u64,
    /// Signature by the vault key at `key_epoch` over [`device_cert_signing_bytes`].
    pub signature: Vec<u8>,
}

/// Recorded supersession details for a key epoch that has been replaced by a successor.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SupersededState {
    pub effective_at_ms: u64,
    /// Always equal to `effective_at_ms` when `compromised` is `true` (zero grace window).
    pub grace_until_ms: u64,
    pub compromised: bool,
}

/// Verified state of one epoch key within a [`KeySuccessionChain`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EpochKeyRecord {
    pub epoch: u64,
    pub public_key: Vec<u8>,
    pub activated_at_ms: u64,
    pub superseded: Option<SupersededState>,
}

/// Reasons a key succession link, chain, epoch query, or [`DeviceCert`] is refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuccessionError {
    EmptyPublicKey,
    KeyUnchangedOrReused,
    VaultMismatch,
    NonContiguousEpoch,
    FromKeyMismatch,
    NonMonotonicEffectiveTime,
    InvalidGraceWindow,
    MaxHopsExceeded,
    MissingOldKeySignature,
    InvalidOldKeySignature,
    InvalidNewKeyPopSignature,
    EmptyRevocationReason,
    DuplicateWitness,
    InsufficientWitnessQuorum,
    EncodingError,
    UnknownEpoch,
    NotYetActive,
    KeyRevoked,
    GraceExpired,
    InvalidCertWindow,
    CertOutsideValidityWindow,
    InvalidDeviceCertSignature,
}

#[derive(Serialize)]
struct LinkTranscript<'a> {
    vault_id: &'a [u8; 32],
    from_epoch: u64,
    to_epoch: u64,
    from_public_key: &'a [u8],
    to_public_key: &'a [u8],
    effective_at_ms: u64,
    effective_grace_until_ms: u64,
    revocation_reason: Option<&'a str>,
    revocation_required_quorum: Option<u16>,
}

#[derive(Serialize)]
struct PopTranscript<'a> {
    vault_id: &'a [u8; 32],
    from_epoch: u64,
    to_epoch: u64,
    to_public_key: &'a [u8],
    effective_at_ms: u64,
}

#[derive(Serialize)]
struct WitnessTranscript<'a> {
    vault_id: &'a [u8; 32],
    from_epoch: u64,
    to_epoch: u64,
    from_public_key: &'a [u8],
    to_public_key: &'a [u8],
    effective_at_ms: u64,
    reason: &'a str,
    required_quorum: u16,
    witness_id: &'a [u8; 32],
}

#[derive(Serialize)]
struct DeviceCertTranscript<'a> {
    vault_id: &'a [u8; 32],
    key_epoch: u64,
    endpoint_id: &'a [u8; 32],
    valid_from_ms: u64,
    valid_until_ms: u64,
}

/// Canonical domain-separated bytes signed by `from_public_key` for continuity.
///
/// # Errors
/// Returns [`SuccessionError::EncodingError`] if canonical serialization fails.
pub fn link_signing_bytes(link: &KeySuccessionLink) -> Result<Vec<u8>, SuccessionError> {
    let payload = postcard::to_allocvec(&LinkTranscript {
        vault_id: &link.vault_id,
        from_epoch: link.from_epoch,
        to_epoch: link.to_epoch,
        from_public_key: &link.from_public_key,
        to_public_key: &link.to_public_key,
        effective_at_ms: link.effective_at_ms,
        effective_grace_until_ms: link.effective_grace_until_ms(),
        revocation_reason: link.revocation.as_ref().map(|r| r.reason.as_str()),
        revocation_required_quorum: link.revocation.as_ref().map(|r| r.required_quorum),
    })
    .map_err(|_| SuccessionError::EncodingError)?;
    Ok([SUCCESSION_LINK_DOMAIN, &payload].concat())
}

/// Canonical domain-separated bytes signed by `to_public_key` for proof of possession.
///
/// # Errors
/// Returns [`SuccessionError::EncodingError`] if canonical serialization fails.
pub fn pop_signing_bytes(link: &KeySuccessionLink) -> Result<Vec<u8>, SuccessionError> {
    let payload = postcard::to_allocvec(&PopTranscript {
        vault_id: &link.vault_id,
        from_epoch: link.from_epoch,
        to_epoch: link.to_epoch,
        to_public_key: &link.to_public_key,
        effective_at_ms: link.effective_at_ms,
    })
    .map_err(|_| SuccessionError::EncodingError)?;
    Ok([SUCCESSION_POP_DOMAIN, &payload].concat())
}

/// Canonical domain-separated bytes signed by one emergency witness endorsing `link`.
///
/// # Errors
/// Returns [`SuccessionError::EmptyRevocationReason`] if no revocation or an empty reason is
/// present, [`SuccessionError::InsufficientWitnessQuorum`] if `required_quorum` is zero, or
/// [`SuccessionError::EncodingError`] if canonical serialization fails.
pub fn witness_signing_bytes(
    link: &KeySuccessionLink,
    witness_id: &[u8; 32],
) -> Result<Vec<u8>, SuccessionError> {
    let rev = link
        .revocation
        .as_ref()
        .ok_or(SuccessionError::EmptyRevocationReason)?;
    if rev.reason.trim().is_empty() {
        return Err(SuccessionError::EmptyRevocationReason);
    }
    if rev.required_quorum == 0 {
        return Err(SuccessionError::InsufficientWitnessQuorum);
    }
    let payload = postcard::to_allocvec(&WitnessTranscript {
        vault_id: &link.vault_id,
        from_epoch: link.from_epoch,
        to_epoch: link.to_epoch,
        from_public_key: &link.from_public_key,
        to_public_key: &link.to_public_key,
        effective_at_ms: link.effective_at_ms,
        reason: rev.reason.as_str(),
        required_quorum: rev.required_quorum,
        witness_id,
    })
    .map_err(|_| SuccessionError::EncodingError)?;
    Ok([COMPROMISE_WITNESS_DOMAIN, &payload].concat())
}

/// Canonical domain-separated bytes signed by the vault's `key_epoch` for a [`DeviceCert`].
///
/// # Errors
/// Returns [`SuccessionError::EncodingError`] if canonical serialization fails.
pub fn device_cert_signing_bytes(cert: &DeviceCert) -> Result<Vec<u8>, SuccessionError> {
    let payload = postcard::to_allocvec(&DeviceCertTranscript {
        vault_id: &cert.vault_id,
        key_epoch: cert.key_epoch,
        endpoint_id: &cert.endpoint_id,
        valid_from_ms: cert.valid_from_ms,
        valid_until_ms: cert.valid_until_ms,
    })
    .map_err(|_| SuccessionError::EncodingError)?;
    Ok([DEVICE_CERT_DOMAIN, &payload].concat())
}

/// Verified chain of vault epoch keys rooted at a genesis epoch key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeySuccessionChain {
    vault_id: [u8; 32],
    min_witness_quorum: u16,
    latest_epoch: u64,
    last_effective_at_ms: u64,
    epochs: BTreeMap<u64, EpochKeyRecord>,
    seen_keys: BTreeSet<Vec<u8>>,
}

impl KeySuccessionChain {
    /// Starts a chain at `genesis_epoch` with `genesis_public_key` and verifier policy
    /// `min_witness_quorum`.
    ///
    /// A `min_witness_quorum` of `0` fails closed for witness-only compromise revocations
    /// (`old_key_sig: None`), permitting only old-key-signed rotations and self-revocations.
    ///
    /// # Errors
    /// Returns [`SuccessionError::EmptyPublicKey`] if `genesis_public_key` is empty.
    pub fn new_genesis(
        vault_id: [u8; 32],
        genesis_epoch: u64,
        genesis_public_key: Vec<u8>,
        min_witness_quorum: u16,
    ) -> Result<Self, SuccessionError> {
        if genesis_public_key.is_empty() {
            return Err(SuccessionError::EmptyPublicKey);
        }
        let mut seen_keys = BTreeSet::new();
        seen_keys.insert(genesis_public_key.clone());
        let mut epochs = BTreeMap::new();
        epochs.insert(
            genesis_epoch,
            EpochKeyRecord {
                epoch: genesis_epoch,
                public_key: genesis_public_key,
                activated_at_ms: 0,
                superseded: None,
            },
        );
        Ok(Self {
            vault_id,
            min_witness_quorum,
            latest_epoch: genesis_epoch,
            last_effective_at_ms: 0,
            epochs,
            seen_keys,
        })
    }

    /// Walks and verifies a bounded succession chain (`<= MAX_SUCCESSION_HOPS`) from genesis
    /// under verifier policy `min_witness_quorum`.
    ///
    /// # Errors
    /// The first continuity, contiguity, hop-bound, signature, or quorum rule broken.
    pub fn verify<F>(
        vault_id: [u8; 32],
        genesis_epoch: u64,
        genesis_public_key: Vec<u8>,
        min_witness_quorum: u16,
        links: &[KeySuccessionLink],
        verify: F,
    ) -> Result<Self, SuccessionError>
    where
        F: Fn(VerifyKey<'_>, &[u8], &[u8]) -> bool,
    {
        if links.len() > MAX_SUCCESSION_HOPS {
            return Err(SuccessionError::MaxHopsExceeded);
        }
        let mut chain = Self::new_genesis(
            vault_id,
            genesis_epoch,
            genesis_public_key,
            min_witness_quorum,
        )?;
        for link in links {
            chain.append_link(link, &verify)?;
        }
        Ok(chain)
    }

    /// Verifies and appends a single contiguous succession link to this chain.
    ///
    /// # Errors
    /// The continuity, contiguity, hop-bound, timestamp, signature, or quorum rule broken.
    pub fn append_link<F>(
        &mut self,
        link: &KeySuccessionLink,
        verify: F,
    ) -> Result<(), SuccessionError>
    where
        F: Fn(VerifyKey<'_>, &[u8], &[u8]) -> bool,
    {
        if self.hops() >= MAX_SUCCESSION_HOPS {
            return Err(SuccessionError::MaxHopsExceeded);
        }
        if link.vault_id != self.vault_id {
            return Err(SuccessionError::VaultMismatch);
        }
        let expected_to = link
            .from_epoch
            .checked_add(1)
            .ok_or(SuccessionError::NonContiguousEpoch)?;
        if link.from_epoch != self.latest_epoch || link.to_epoch != expected_to {
            return Err(SuccessionError::NonContiguousEpoch);
        }
        if link.from_public_key.is_empty() || link.to_public_key.is_empty() {
            return Err(SuccessionError::EmptyPublicKey);
        }
        let current_key = self.latest_public_key();
        if link.from_public_key.as_slice() != current_key {
            return Err(SuccessionError::FromKeyMismatch);
        }
        if self.seen_keys.contains(&link.to_public_key) {
            return Err(SuccessionError::KeyUnchangedOrReused);
        }
        if link.effective_at_ms < self.last_effective_at_ms {
            return Err(SuccessionError::NonMonotonicEffectiveTime);
        }

        let compromised = link.revocation.is_some();
        if !compromised && link.grace_until_ms < link.effective_at_ms {
            return Err(SuccessionError::InvalidGraceWindow);
        }
        let effective_grace_until_ms = link.effective_grace_until_ms();

        // Proof of possession by the new key is always mandatory.
        if link.new_key_pop_sig.is_empty() {
            return Err(SuccessionError::InvalidNewKeyPopSignature);
        }
        let pop_msg = pop_signing_bytes(link)?;
        if !verify(
            VerifyKey::VaultKey(&link.to_public_key),
            &pop_msg,
            &link.new_key_pop_sig,
        ) {
            return Err(SuccessionError::InvalidNewKeyPopSignature);
        }

        let link_msg = link_signing_bytes(link)?;
        match &link.revocation {
            None => {
                let sig = link
                    .old_key_sig
                    .as_deref()
                    .filter(|s| !s.is_empty())
                    .ok_or(SuccessionError::MissingOldKeySignature)?;
                if !verify(VerifyKey::VaultKey(&link.from_public_key), &link_msg, sig) {
                    return Err(SuccessionError::InvalidOldKeySignature);
                }
            }
            Some(rev) => {
                if rev.reason.trim().is_empty() {
                    return Err(SuccessionError::EmptyRevocationReason);
                }
                let mut old_key_verified = false;
                if let Some(sig) = link.old_key_sig.as_deref() {
                    if sig.is_empty()
                        || !verify(VerifyKey::VaultKey(&link.from_public_key), &link_msg, sig)
                    {
                        return Err(SuccessionError::InvalidOldKeySignature);
                    }
                    old_key_verified = true;
                }

                let mut seen_witnesses = BTreeSet::new();
                for att in &rev.witness_attestations {
                    if !seen_witnesses.insert(att.witness_id) {
                        return Err(SuccessionError::DuplicateWitness);
                    }
                }
                let mut valid_witnesses: usize = 0;
                for att in &rev.witness_attestations {
                    if att.signature.is_empty() {
                        continue;
                    }
                    let witness_msg = witness_signing_bytes(link, &att.witness_id)?;
                    if verify(
                        VerifyKey::Witness(&att.witness_id),
                        &witness_msg,
                        &att.signature,
                    ) {
                        valid_witnesses += 1;
                    }
                }
                let wire_required = usize::from(rev.required_quorum);
                let policy_min = usize::from(self.min_witness_quorum);
                if old_key_verified {
                    if wire_required > 0 && valid_witnesses < wire_required {
                        return Err(SuccessionError::InsufficientWitnessQuorum);
                    }
                } else if policy_min == 0
                    || wire_required < policy_min
                    || valid_witnesses < wire_required.max(policy_min)
                {
                    return Err(SuccessionError::InsufficientWitnessQuorum);
                }
            }
        }

        if let Some(prev) = self.epochs.get_mut(&link.from_epoch) {
            prev.superseded = Some(SupersededState {
                effective_at_ms: link.effective_at_ms,
                grace_until_ms: effective_grace_until_ms,
                compromised,
            });
        }
        self.seen_keys.insert(link.to_public_key.clone());
        self.epochs.insert(
            link.to_epoch,
            EpochKeyRecord {
                epoch: link.to_epoch,
                public_key: link.to_public_key.clone(),
                activated_at_ms: link.effective_at_ms,
                superseded: None,
            },
        );
        self.latest_epoch = link.to_epoch;
        self.last_effective_at_ms = link.effective_at_ms;
        Ok(())
    }

    /// The vault identity owned by this chain.
    #[must_use]
    pub const fn vault_id(&self) -> [u8; 32] {
        self.vault_id
    }

    /// Minimum emergency witness quorum required by verifier policy for witness-only revocations.
    #[must_use]
    pub const fn min_witness_quorum(&self) -> u16 {
        self.min_witness_quorum
    }

    /// Number of succession hops walked past genesis.
    #[must_use]
    pub fn hops(&self) -> usize {
        self.epochs.len().saturating_sub(1)
    }

    /// The latest verified epoch number.
    #[must_use]
    pub const fn latest_epoch(&self) -> u64 {
        self.latest_epoch
    }

    /// The public key of the latest verified epoch.
    #[must_use]
    pub fn latest_public_key(&self) -> &[u8] {
        &self.epochs[&self.latest_epoch].public_key
    }

    /// Record for a verified epoch, if present in this chain.
    #[must_use]
    pub fn epoch_record(&self, epoch: u64) -> Option<&EpochKeyRecord> {
        self.epochs.get(&epoch)
    }

    /// All new outbound work must use the latest epoch key only (never a superseded epoch, even
    /// while that epoch is inside a scheduled grace window).
    #[must_use]
    pub const fn can_sign_outbound(&self, key_epoch: u64) -> bool {
        key_epoch == self.latest_epoch
    }

    /// Resolves the public key for verifying a live or in-flight inbound delivery at `now_ms`.
    ///
    /// - Latest epoch: valid for `now_ms >= activated_at_ms`.
    /// - Normally rotated old epoch: valid during `[activated_at_ms, grace_until_ms]` (covering
    ///   in-flight deliveries during `[effective_at_ms, grace_until_ms]`), rejected after.
    /// - Compromise-revoked old epoch: zero grace (`grace_until_ms == effective_at_ms`), rejected
    ///   immediately for every `now_ms >= effective_at_ms`.
    ///
    /// # Errors
    /// Returns the reason the epoch key cannot verify an inbound delivery at `now_ms`.
    pub fn verify_inbound_delivery_key(
        &self,
        key_epoch: u64,
        now_ms: u64,
    ) -> Result<&[u8], SuccessionError> {
        let record = self
            .epochs
            .get(&key_epoch)
            .ok_or(SuccessionError::UnknownEpoch)?;
        if now_ms < record.activated_at_ms {
            return Err(SuccessionError::NotYetActive);
        }
        match record.superseded {
            None => Ok(&record.public_key),
            Some(SupersededState {
                effective_at_ms,
                compromised: true,
                ..
            }) => {
                if now_ms >= effective_at_ms {
                    Err(SuccessionError::KeyRevoked)
                } else {
                    Ok(&record.public_key)
                }
            }
            Some(SupersededState {
                grace_until_ms,
                compromised: false,
                ..
            }) => {
                if now_ms <= grace_until_ms {
                    Ok(&record.public_key)
                } else {
                    Err(SuccessionError::GraceExpired)
                }
            }
        }
    }

    /// Resolves the public key for verifying a historical delivery stamped at `stamped_at_ms`.
    ///
    /// Historical deliveries stamped strictly before a compromise revocation's `effective_at_ms`
    /// remain verifiable; anything stamped at or after `effective_at_ms` is rejected.
    ///
    /// # Errors
    /// Returns the reason the epoch key cannot verify a delivery stamped at `stamped_at_ms`.
    pub fn verify_historical_delivery_key(
        &self,
        key_epoch: u64,
        stamped_at_ms: u64,
    ) -> Result<&[u8], SuccessionError> {
        self.verify_inbound_delivery_key(key_epoch, stamped_at_ms)
    }

    /// Verifies a per-device transport [`DeviceCert`] at `now_ms` without coupling `endpoint_id`
    /// to `VaultId` or `PactId`.
    ///
    /// # Errors
    /// Rejects certificates outside `[valid_from_ms, valid_until_ms]`, bound to another vault,
    /// signed under an unknown/revoked/expired epoch, or with an invalid signature.
    pub fn verify_device_cert<F>(
        &self,
        cert: &DeviceCert,
        now_ms: u64,
        verify: F,
    ) -> Result<(), SuccessionError>
    where
        F: Fn(VerifyKey<'_>, &[u8], &[u8]) -> bool,
    {
        if cert.vault_id != self.vault_id {
            return Err(SuccessionError::VaultMismatch);
        }
        if cert.valid_from_ms > cert.valid_until_ms {
            return Err(SuccessionError::InvalidCertWindow);
        }
        if now_ms < cert.valid_from_ms || now_ms > cert.valid_until_ms {
            return Err(SuccessionError::CertOutsideValidityWindow);
        }
        let record = self
            .epochs
            .get(&cert.key_epoch)
            .ok_or(SuccessionError::UnknownEpoch)?;
        if now_ms < record.activated_at_ms {
            return Err(SuccessionError::NotYetActive);
        }
        match record.superseded {
            None => {}
            Some(SupersededState {
                effective_at_ms,
                compromised: true,
                ..
            }) => {
                if now_ms >= effective_at_ms || cert.valid_from_ms >= effective_at_ms {
                    return Err(SuccessionError::KeyRevoked);
                }
            }
            Some(SupersededState {
                grace_until_ms,
                compromised: false,
                ..
            }) => {
                if now_ms > grace_until_ms {
                    return Err(SuccessionError::GraceExpired);
                }
            }
        }
        if cert.signature.is_empty() {
            return Err(SuccessionError::InvalidDeviceCertSignature);
        }
        let msg = device_cert_signing_bytes(cert)?;
        if !verify(
            VerifyKey::VaultKey(&record.public_key),
            &msg,
            &cert.signature,
        ) {
            return Err(SuccessionError::InvalidDeviceCertSignature);
        }
        Ok(())
    }
}
