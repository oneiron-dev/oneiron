// COPIED FROM crates/oneiron-crypto/src/envelope/mod.rs @ fc850abbb26
//! The sealed envelope: its typed header, the canonical encoding and the strict
//! parser. Sealing and opening live in `seal`; the hybrid combiner in `hybrid`.

mod hybrid;
mod list;
mod parts;
mod seal;

use self::list::Extra;
pub use self::list::{CapsuleClass, CapsuleList, CapsulePart, KEY_RECORD_REFERENCE_LEN, MAX_PARTS};
pub use self::parts::{PartKey, PartRecipient};

pub use self::seal::{
    OpenKey, OpenPolicy, SealKey, SealParams, seal, seal_with_aad, seal_with_aad_into,
};

use crate::catalogue::{Algorithm, AlgorithmId, KEM_X25519_MLKEM1024_V1_PARTS};
use crate::codec::{Reader, check_len, put_lp8};
use crate::error::{Error, Result};
use crate::keys::{Argon2Cost, MLKEM1024_CIPHERTEXT_LEN, X25519_ENCAPSULATION_LEN};
use crate::suite::{Suite, SuiteId, SuiteKind};
use crate::{MAX_ID_LEN, MAX_PLAINTEXT_LEN, TAG_LEN};

/// Also the stretch behind `crate::stretch_passphrase`.
pub(crate) use self::seal::argon2id;

const MAGIC: &[u8; 4] = b"ONEV";
/// The canonical encoding version this build writes and reads.
const VERSION: u16 = 1;
const KDF_SALT_LEN: usize = 32;
const SHARE_SET_ID_LEN: usize = 16;
/// Most shares a Shamir share set may have.
const MAX_SHARES: u8 = 16;

/// The fewest bytes a canonical header takes ([`Header::parse_prefix`]): one-byte
/// ids, HKDF, no wrap parameters, a 12-byte nonce. Derived from the format; a
/// reader that must find a header's end reads at least this much.
pub const ONEV_HEADER_PREFIX_MIN: usize = 74;
/// The most bytes a canonical header takes: 64-byte ids, HKDF, a capsule that names
/// every row of the catalogue once, a 24-byte nonce. Worked out from the format and
/// the catalogue, never a bound on what an envelope may carry: the ciphertext after
/// the header is not counted. A header with a part that is no row of the catalogue
/// ([`Envelope::parse_for_inspection`]) is not bounded by it.
pub const ONEV_HEADER_PREFIX_MAX: usize =
    4 + 2 + 2 + 1 + 2 + 8 + 3 * (1 + MAX_ID_LEN) + 1 + KDF_SALT_LEN + list::LIST_FIELD_MAX + 24 + 4;

/// How the payload key is wrapped. Wire form: one byte.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum WrapType {
    /// A local 256-bit key-encryption key (PQC-1 B).
    SymmetricKek = 1,
    /// A KEK derived from a user passphrase with Argon2id.
    Passphrase = 2,
    /// A KEK held by the platform keystore (Keychain, Secure Enclave, OS keystore).
    DeviceKeystore = 3,
    /// A KEK derived by the platform from a passkey (for example a WebAuthn PRF output).
    Passkey = 4,
    /// A KEK recovered from a Shamir share set (the recovery kit).
    ShamirRecovery = 5,
    /// A hybrid X25519 + ML-KEM-1024 capsule for another party's public key (PQC-3 B).
    HybridCapsule = 6,
}

impl WrapType {
    fn from_wire(byte: u8) -> Result<Self> {
        Ok(match byte {
            1 => Self::SymmetricKek,
            2 => Self::Passphrase,
            3 => Self::DeviceKeystore,
            4 => Self::Passkey,
            5 => Self::ShamirRecovery,
            6 => Self::HybridCapsule,
            other => return Err(Error::UnknownWrap(other)),
        })
    }
}

/// What the sealed payload is for. Wire form: big-endian `u16`. A reader states the
/// purpose it expects; any other purpose is refused.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum Purpose {
    VaultDek = 1,
    RecoveryKek = 2,
    CheckpointArtifact = 3,
    BackupArtifact = 4,
    ExportBundle = 5,
    SecretFile = 6,
    DeviceSigningSeed = 7,
    FederationGrant = 8,
    GuestShare = 9,
    EscrowRecipient = 10,
    /// One world's data key, wrapped to a machine or to the recovery root. The owner
    /// binds the world and key generation in `key_id` and checks them on open.
    WorldDek = 11,
    /// A slice of one private world's content, sealed under a key derived from the
    /// world's key so a machine that may not read the world can still hold it.
    /// Reserved and unused (FIX 3535): nothing seals under it now, as the sealed
    /// bundle uses 13 and 14. 12 keeps this name and is never given to another purpose.
    SealedWorldContent = 12,
    /// The vault's one sealed cloud bundle: its reader capsules, its outer body and
    /// the world sections inside it. Its binding names a generation, never a world.
    SealedVaultBundle = 13,
    /// The sealed copy of the vault's world key pads beside each bundle generation.
    SealedKeyPads = 14,
    /// One private world's signed settings and key wraps inside a sealed bundle,
    /// sealed to the machines that read the world and to the recovery root, so a
    /// publisher that may not read the world carries it unchanged (FIX 4211).
    SealedWorldAuthority = 15,
    /// One kept pad object's outer key, sealed to a machine admitted after that
    /// generation was sealed, and to the generation's kit root where known, so
    /// its erase sweep opens the object (FIX 4271). A pad object's own capsules
    /// are 14 and never open as one.
    SealedPadAdmission = 16,
    /// One body file's data key, wrapped under the vault's body-file wrap key. The
    /// owner binds the file's digest, instance, length and format in `key_id`, and
    /// the scope that may open it as the recipient.
    BodyFileKey = 17,
    /// One chunk, or the terminal record, of a body file, sealed under that file's
    /// data key. The owner binds the format version, the instance, the chunk's index
    /// and whether it is the last in `key_id`.
    BodyFileChunk = 18,
    /// One chunk of a publisher training offer, sealed to the publisher's intake.
    /// The vault binds the submission and the chunk's part in `key_id`, and the
    /// offer's recipient label as the recipient, so no other envelope opens as an
    /// offer's and no offer chunk opens as an export (FIX 5371).
    PublisherTrainingOffer = 19,
    /// One compartment of a vault's sealed key-custody head (KS-4), sealed under a
    /// fresh random compartment key. The owner binds the head's position and the
    /// compartment's place, scope and kinds in `key_id`, so no compartment moves to
    /// another head or another place in one.
    CustodyCompartment = 20,
    /// One custody compartment's key, wrapped to one recipient: the recovery root's
    /// hybrid key, or the vault data key's custody subkey for a host-readable scope.
    /// The owner binds the head's position and the compartment's place in `key_id`.
    CustodyCompartmentKey = 21,
    /// The body of one frame of a vault's keyless custody log: which ids a frame
    /// mints or retires, never a key. The owner binds the frame's header in
    /// `recipient`.
    CustodyLogFrame = 22,
    /// One home-to-home handoff: the typed rows a vault's old home froze,
    /// sealed to its new home's machine (FIX 5661). The owner binds the
    /// handoff's id in `key_id` and the target machine as the recipient.
    HomeHandoff = 23,
    /// One owner's compartment of a checkpoint's ordinary payload (KS-7), sealed under
    /// that compartment's custody key. The owner binds the custody id (kind, item,
    /// generation), the row locator and the chunk's position in `key_id`, so no
    /// compartment opens as another owner's or at another place.
    CheckpointPayload = 24,
    /// One chunk of a vault-owned inference snapshot, sealed under that
    /// snapshot's own data key. The owner binds the format version, the
    /// snapshot's id, the chunk's index and whether it is the last in
    /// `key_id`, and the snapshot's manifest as extra associated data, so no
    /// chunk opens reordered, truncated or under another manifest.
    InferenceSnapshotChunk = 25,
    /// One erasable custody key's use: the content a home handoff seals under it, or
    /// the key in transit to a live target's session-ephemeral key (FIX 8875). The
    /// owner binds the key's ref in `key_id`; content binds the caller's associated
    /// data, transit the target machine and session.
    ErasableKey = 26,
    /// One piece of a checkpoint's host-private member (FIX 6598): the
    /// host-order legal-hold family, sealed under that member's fresh key.
    /// The owner binds the member's binding digest, the piece's index and the
    /// piece count in `key_id`, the host recipient as the recipient, and the
    /// binding again inside the plaintext.
    CheckpointHostOrderHolds = 27,
    /// The member key of one checkpoint's host-private member, sealed to the
    /// host's hybrid recipient (FIX 6598). The owner binds the member's
    /// binding digest in `key_id` and the binding again inside the plaintext.
    CheckpointHostOrderHoldsKey = 28,
    /// One private-world side-table row, sealed under its exact world key. The
    /// caller binds the world key id in `key_id`, its row family as the recipient,
    /// and its native row identity and revisions as extra associated data.
    WorldSideRow = 29,
    /// One private world's window update, sealed under a key derived from the
    /// world's key for a home that may not read the world to store and relay
    /// between the owner's machines (DEC-0005 fix 8). Its `key_id` is a fresh
    /// salt and a holder-only hint, never the world or the key.
    SealedWorldUpdate = 30,
    /// A legal-clone content chunk or encrypted descriptor/summary, sealed only
    /// to the host's independently destroyable per-order hybrid key.
    LegalClone = 31,
    /// A device's PIN key, sealed under the device PIN on a device whose
    /// keystore has no hardware that counts wrong PINs (row OCS-OWNER-PIN).
    /// It belongs to the device, not to a vault: the caller binds constant
    /// ids.
    DevicePinKey = 32,
    /// One keystore slot's secret, sealed under the device PIN key in place
    /// of resting in the slot (row OCS-OWNER-PIN). The caller binds the
    /// slot's vault as `vault_id`, its install as the recipient, the
    /// secret's public half as `key_id`, and the slot's name as extra
    /// associated data.
    DevicePinSlotSecret = 33,
}

impl Purpose {
    fn from_wire(value: u16) -> Result<Self> {
        Ok(match value {
            1 => Self::VaultDek,
            2 => Self::RecoveryKek,
            3 => Self::CheckpointArtifact,
            4 => Self::BackupArtifact,
            5 => Self::ExportBundle,
            6 => Self::SecretFile,
            7 => Self::DeviceSigningSeed,
            8 => Self::FederationGrant,
            9 => Self::GuestShare,
            10 => Self::EscrowRecipient,
            11 => Self::WorldDek,
            12 => Self::SealedWorldContent,
            13 => Self::SealedVaultBundle,
            14 => Self::SealedKeyPads,
            15 => Self::SealedWorldAuthority,
            16 => Self::SealedPadAdmission,
            17 => Self::BodyFileKey,
            18 => Self::BodyFileChunk,
            19 => Self::PublisherTrainingOffer,
            20 => Self::CustodyCompartment,
            21 => Self::CustodyCompartmentKey,
            22 => Self::CustodyLogFrame,
            23 => Self::HomeHandoff,
            24 => Self::CheckpointPayload,
            25 => Self::InferenceSnapshotChunk,
            26 => Self::ErasableKey,
            27 => Self::CheckpointHostOrderHolds,
            28 => Self::CheckpointHostOrderHoldsKey,
            29 => Self::WorldSideRow,
            30 => Self::SealedWorldUpdate,
            31 => Self::LegalClone,
            32 => Self::DevicePinKey,
            33 => Self::DevicePinSlotSecret,
            other => return Err(Error::UnknownPurpose(other)),
        })
    }
}

/// The KDF that turns the wrap secret into the payload AEAD key, with its parameters.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kdf {
    /// `hkdf-sha256-v1` (id 1): HKDF-SHA256 over the wrap secret with a fresh salt.
    HkdfSha256 { salt: [u8; 32] },
    /// `argon2id-hkdf-sha256-v1` (id 2): Argon2id v0x13 (32-byte output) over the
    /// passphrase, then the same HKDF-SHA256 step with the same salt.
    Argon2idHkdfSha256 { cost: Argon2Cost, salt: [u8; 32] },
}

impl Kdf {
    pub(crate) fn salt(&self) -> &[u8; 32] {
        match self {
            Self::HkdfSha256 { salt } | Self::Argon2idHkdfSha256 { salt, .. } => salt,
        }
    }

    /// The Argon2id cost; `None` for HKDF alone.
    fn argon2(&self) -> Option<&Argon2Cost> {
        match self {
            Self::HkdfSha256 { .. } => None,
            Self::Argon2idHkdfSha256 { cost, .. } => Some(cost),
        }
    }
}

fn kdf_name(argon2: Option<&Argon2Cost>) -> &'static str {
    match argon2 {
        None => "hkdf-sha256-v1",
        Some(_) => "argon2id-hkdf-sha256-v1",
    }
}

/// The closed KDF/wrap matrix: Argon2id (`argon2` is its cost) only for
/// passphrases, HKDF for the rest.
fn check_kdf_wrap(argon2: Option<&Argon2Cost>, wrap: WrapType) -> Result<()> {
    match (argon2, wrap == WrapType::Passphrase) {
        (Some(cost), true) => cost.check(),
        (None, false) => Ok(()),
        _ => Err(Error::KdfWrapMismatch {
            wrap,
            kdf: kdf_name(argon2),
        }),
    }
}

/// A share set has 2 to [`MAX_SHARES`] shares and a threshold within them.
fn check_shamir(threshold: u8, shares: u8) -> Result<()> {
    if threshold < 2 || threshold > shares || shares > MAX_SHARES {
        return Err(Error::ShamirParamsInvalid { threshold, shares });
    }
    Ok(())
}

/// Parameters that belong to one wrap type.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WrapParams {
    /// Symmetric, passphrase, keystore and passkey wraps carry none.
    None,
    /// The share set the recovery secret came from.
    Shamir {
        threshold: u8,
        shares: u8,
        share_set_id: [u8; 16],
    },
    /// The capsule: KEM suite, X25519 ephemeral public key, ML-KEM-1024 ciphertext.
    Hybrid {
        kem_suite: SuiteId,
        x25519_ephemeral: [u8; X25519_ENCAPSULATION_LEN],
        mlkem_ciphertext: Box<[u8; MLKEM1024_CIPHERTEXT_LEN]>,
    },
    /// The capsule in the list form, under the exchange id [`CapsuleList::EXCHANGE`].
    Parts(CapsuleList),
}

impl WrapParams {
    /// The exchange id of a capsule; `None` for every other wrap.
    pub fn exchange(&self) -> Option<SuiteId> {
        match self {
            Self::Hybrid { kem_suite, .. } => Some(*kem_suite),
            Self::Parts(_) => Some(CapsuleList::EXCHANGE),
            Self::None | Self::Shamir { .. } => None,
        }
    }

    /// The parts of a capsule in the order its bytes carry them, each with what it
    /// put into the capsule: a capsule of `0x0101` reads as X25519, then ML-KEM-1024.
    /// Empty for every other wrap.
    pub fn encapsulations(&self) -> Vec<(AlgorithmId, &[u8])> {
        match self {
            Self::Hybrid {
                x25519_ephemeral,
                mlkem_ciphertext,
                ..
            } => KEM_X25519_MLKEM1024_V1_PARTS
                .into_iter()
                .zip([&x25519_ephemeral[..], &mlkem_ciphertext[..]])
                .collect(),
            Self::Parts(list) => list
                .parts
                .iter()
                .map(|part| (part.algorithm, &part.encapsulation[..]))
                .collect(),
            Self::None | Self::Shamir { .. } => Vec::new(),
        }
    }

    /// The checks of the wrap's own fields. The law of a capsule's list is not
    /// here: [`Header::validate`] asks it of a list a caller built, and a list read
    /// from bytes was judged by [`CapsuleList::accept`] before it was copied.
    fn check(&self, wrap: WrapType, epoch: u64) -> Result<()> {
        match (wrap, self) {
            (
                WrapType::ShamirRecovery,
                Self::Shamir {
                    threshold, shares, ..
                },
            ) => check_shamir(*threshold, *shares),
            // The pair's bytes are never written under the list's id.
            (WrapType::HybridCapsule, Self::Hybrid { kem_suite, .. })
                if *kem_suite == CapsuleList::EXCHANGE =>
            {
                Err(Error::WrongKeyForWrap { wrap })
            }
            (WrapType::HybridCapsule, Self::Hybrid { kem_suite, .. }) => {
                Suite::require(*kem_suite, &[SuiteKind::Kem], epoch).map(|_| ())
            }
            (WrapType::HybridCapsule, Self::Parts(_)) => {
                Suite::require(CapsuleList::EXCHANGE, &[SuiteKind::Kem], epoch).map(|_| ())
            }
            (WrapType::ShamirRecovery | WrapType::HybridCapsule, _)
            | (_, Self::Shamir { .. } | Self::Hybrid { .. } | Self::Parts(_)) => {
                Err(Error::WrongKeyForWrap { wrap })
            }
            (_, Self::None) => Ok(()),
        }
    }
}

/// The authenticated envelope header. Every field is bound into the AEAD associated
/// data (the exact canonical header bytes) and into the payload key derivation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    /// The payload AEAD suite.
    pub suite: SuiteId,
    pub wrap: WrapType,
    pub purpose: Purpose,
    /// The crypto epoch the envelope was sealed at. Never 0.
    pub epoch: u64,
    /// The id of the wrapping key (KEK id or recipient key id), 1..=64 bytes.
    pub key_id: Vec<u8>,
    /// Who can open it, 1..=64 bytes.
    pub recipient: Vec<u8>,
    /// The vault the payload belongs to, 1..=64 bytes.
    pub vault_id: Vec<u8>,
    pub kdf: Kdf,
    pub wrap_params: WrapParams,
    /// Random, of the suite's nonce length.
    pub nonce: Vec<u8>,
    /// Plaintext length plus the 16-byte tag.
    pub ciphertext_len: u32,
}

impl Header {
    /// Every check that does not need a key, for a header a caller built: the
    /// fields ([`Self::check_fields`]), then the law of a capsule's list. `extra`
    /// are the parts a caller holds beside the engine's catalogue.
    fn validate(&self, extra: Extra<'_>) -> Result<()> {
        self.check_fields()?;
        match &self.wrap_params {
            WrapParams::Parts(list) => list.check_by(extra),
            _ => Ok(()),
        }
    }

    /// Suite table, epoch, lengths, matrices: every key-free check but the law of a
    /// capsule's list, which is judged once, where the list comes from.
    fn check_fields(&self) -> Result<()> {
        let suite = Suite::require(self.suite, &[SuiteKind::Aead], self.epoch)?;
        check_ids(&self.key_id, &self.recipient, &self.vault_id)?;
        check_kdf_wrap(self.kdf.argon2(), self.wrap)?;
        self.wrap_params.check(self.wrap, self.epoch)?;
        check_len(
            "nonce",
            self.nonce.len(),
            suite.nonce_len(),
            suite.nonce_len(),
        )?;
        check_ciphertext_len(self.ciphertext_len)
    }

    /// The canonical header bytes (the AAD). Callers have validated the header.
    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&VERSION.to_be_bytes());
        out.extend_from_slice(&self.suite.0.to_be_bytes());
        out.push(self.wrap as u8);
        out.extend_from_slice(&(self.purpose as u16).to_be_bytes());
        out.extend_from_slice(&self.epoch.to_be_bytes());
        put_lp8(&mut out, &self.key_id);
        put_lp8(&mut out, &self.recipient);
        put_lp8(&mut out, &self.vault_id);
        match &self.kdf {
            Kdf::HkdfSha256 { salt } => {
                out.push(1);
                out.extend_from_slice(salt);
            }
            Kdf::Argon2idHkdfSha256 { cost, salt } => {
                out.push(2);
                out.extend_from_slice(&cost.m_kib.to_be_bytes());
                out.extend_from_slice(&cost.t.to_be_bytes());
                out.push(cost.p);
                out.extend_from_slice(salt);
            }
        }
        match &self.wrap_params {
            WrapParams::None => {}
            WrapParams::Shamir {
                threshold,
                shares,
                share_set_id,
            } => {
                out.push(*threshold);
                out.push(*shares);
                out.extend_from_slice(share_set_id);
            }
            WrapParams::Hybrid {
                kem_suite,
                x25519_ephemeral,
                mlkem_ciphertext,
            } => {
                out.extend_from_slice(&kem_suite.0.to_be_bytes());
                out.extend_from_slice(x25519_ephemeral);
                out.extend_from_slice(&mlkem_ciphertext[..]);
            }
            WrapParams::Parts(list) => {
                out.extend_from_slice(&CapsuleList::EXCHANGE.0.to_be_bytes());
                list.encode(&mut out);
            }
        }
        out.extend_from_slice(&self.nonce);
        out.extend_from_slice(&self.ciphertext_len.to_be_bytes());
        out
    }

    /// Reads the header at the start of `prefix`, with no ciphertext: the header,
    /// and how many bytes of `prefix` it took (`H`). Every check [`Envelope::parse`]
    /// makes of a header is made here, through the same decoder and the same
    /// canonical-bytes check, so the two cannot drift; the bytes after `H` are not
    /// read, copied or checked, so a caller with the whole envelope checks
    /// `H + ciphertext_len` against its length itself. A prefix that ends inside the
    /// header is [`Error::Truncated`]: read more and ask again
    /// ([`ONEV_HEADER_PREFIX_MAX`] bytes always hold a header).
    ///
    /// The header is not authentic: it is bound into the envelope's AEAD and only
    /// an open proves it.
    pub fn parse_prefix(prefix: &[u8]) -> Result<(Header, usize)> {
        let mut r = Reader::new(prefix);
        let (header, _) = Self::decode_canonical(&mut r, prefix, &|_| None, None, false)?;
        Ok((header, r.position()))
    }

    /// [`Self::decode`], then the canonical-bytes check against what it read of
    /// `bytes`: the header and its canonical encoding.
    fn decode_canonical(
        r: &mut Reader<'_>,
        bytes: &[u8],
        extra: Extra<'_>,
        class: Option<CapsuleClass>,
        whole: bool,
    ) -> Result<(Self, Vec<u8>)> {
        let header = Self::decode(r, extra, class, whole)?;
        let header_bytes = header.encode();
        if header_bytes[..] != bytes[..r.position()] {
            return Err(Error::NonCanonical);
        }
        Ok((header, header_bytes))
    }

    /// Reads and validates a header: [`HeaderRef::read`] judges every field where
    /// the bytes lie, refusing at the first bad one, and only an accepted header is
    /// copied. `extra`, `class` and `whole` are that reader's.
    fn decode(
        r: &mut Reader<'_>,
        extra: Extra<'_>,
        class: Option<CapsuleClass>,
        whole: bool,
    ) -> Result<Self> {
        let header = HeaderRef::read(r, extra, class, whole)?.to_header();
        // The list was judged on the borrowed bytes above, once.
        header.check_fields()?;
        Ok(header)
    }
}

/// What a wrap adds to a header, where its bytes lie.
#[derive(Clone, Copy, Debug)]
enum WrapFields<'a> {
    None,
    Shamir {
        threshold: u8,
        shares: u8,
        share_set_id: &'a [u8],
    },
    Pair {
        kem_suite: SuiteId,
        x25519_ephemeral: &'a [u8],
        mlkem_ciphertext: &'a [u8],
    },
    List(list::AcceptedList<'a>),
}

/// One header judged where its bytes lie ([`HeaderRef::parse_prefix`]): the answer
/// of [`Header::parse_prefix`] with no field copied, nothing allocated and nothing
/// encoded. It borrows the bytes it was read from. Like every parsed header it is
/// not authentic: only an open proves it. It reaches no key and opens nothing.
#[derive(Clone, Copy, Debug)]
pub struct HeaderRef<'a> {
    /// The payload AEAD suite: the cipher.
    pub suite: SuiteId,
    pub wrap: WrapType,
    pub purpose: Purpose,
    /// The crypto epoch the envelope was sealed at. Never 0.
    pub epoch: u64,
    pub key_id: &'a [u8],
    pub recipient: &'a [u8],
    pub vault_id: &'a [u8],
    /// The exchange id of a capsule (`0x0101` for the pair, `0x0110` for the list);
    /// `None` for every other wrap.
    pub exchange: Option<SuiteId>,
    /// Plaintext length plus the 16-byte tag.
    pub ciphertext_len: u32,
    /// How many bytes the header takes (`H` of [`Header::parse_prefix`]).
    pub header_len: usize,
    argon2: Option<Argon2Cost>,
    salt: &'a [u8],
    wrap_fields: WrapFields<'a>,
    nonce: &'a [u8],
}

impl<'a> HeaderRef<'a> {
    /// Judges the header at the start of `prefix` and gives what it says, borrowed:
    /// accept or the same refusal as [`Header::parse_prefix`] for every input (the
    /// test `the_borrowed_reader_answers_as_the_owning_reader` holds the two to one
    /// answer). No re-encoding is needed for that: every field has one encoding and
    /// a list's parts use up its extent exactly, so the bytes accepted here are the
    /// canonical ones. The bytes after the header are not read; a caller that holds
    /// one whole envelope compares [`Self::envelope_len`] with its length.
    pub fn parse_prefix(prefix: &'a [u8]) -> Result<Self> {
        Self::read(&mut Reader::new(prefix), &|_| None, None, false)
    }

    /// Bytes of the whole envelope this header begins: the header, then the
    /// ciphertext.
    #[must_use]
    pub fn envelope_len(&self) -> usize {
        self.header_len + self.ciphertext_len as usize
    }

    /// The class a capsule in the list form is stamped with; `None` for the pair
    /// and for every other wrap.
    pub fn class(&self) -> Option<CapsuleClass> {
        match &self.wrap_fields {
            WrapFields::List(list) => Some(list.class()),
            _ => None,
        }
    }

    /// The algorithm of each part of a capsule in the order its bytes carry them,
    /// as [`WrapParams::encapsulations`] names them: a capsule of `0x0101` reads as
    /// X25519, then ML-KEM-1024. Empty for every other wrap.
    pub fn algorithms(&self) -> impl Iterator<Item = AlgorithmId> + '_ {
        let (pair, list) = match &self.wrap_fields {
            WrapFields::Pair { .. } => (Some(KEM_X25519_MLKEM1024_V1_PARTS), None),
            WrapFields::List(list) => (None, Some(list.algorithms())),
            WrapFields::None | WrapFields::Shamir { .. } => (None, None),
        };
        let pair = pair.into_iter().flatten();
        pair.chain(list.into_iter().flatten())
    }

    /// Judges a header field by field, refusing at the first bad field; no byte is
    /// allocated or copied. `extra` are parts a caller hands in beside the engine's
    /// catalogue; `class` is the class a reader worked out for a capsule in the list
    /// form. `whole` says the bytes are a whole envelope: then what is left after
    /// the header must be the ciphertext exactly, one byte short or long is refused.
    fn read(
        r: &mut Reader<'a>,
        extra: Extra<'_>,
        class: Option<CapsuleClass>,
        whole: bool,
    ) -> Result<Self> {
        if r.take(MAGIC.len(), "magic")? != MAGIC {
            return Err(Error::BadMagic {
                expected: "envelope",
            });
        }
        let version = r.u16("version")?;
        if version != VERSION {
            return Err(Error::UnsupportedVersion(version));
        }
        let suite_id = SuiteId(r.u16("suite")?);
        let suite = Suite::require(suite_id, &[SuiteKind::Aead], u64::MAX)?;
        let wrap = WrapType::from_wire(r.u8("wrap")?)?;
        let purpose = Purpose::from_wire(r.u16("purpose")?)?;
        let epoch = r.u64("epoch")?;
        Suite::require(suite_id, &[SuiteKind::Aead], epoch)?;
        let key_id = r.lp8("key_id", 1, MAX_ID_LEN)?;
        let recipient = r.lp8("recipient", 1, MAX_ID_LEN)?;
        let vault_id = r.lp8("vault_id", 1, MAX_ID_LEN)?;
        let argon2 = match r.u8("kdf")? {
            1 => None,
            2 => Some(Argon2Cost {
                m_kib: r.u32("argon2id m_kib")?,
                t: r.u32("argon2id t")?,
                p: r.u8("argon2id p")?,
            }),
            other => return Err(Error::UnknownKdf(other)),
        };
        let salt = r.take(KDF_SALT_LEN, "kdf salt")?;
        check_kdf_wrap(argon2.as_ref(), wrap)?;
        let mut exchange = None;
        let wrap_fields = match wrap {
            WrapType::ShamirRecovery => WrapFields::Shamir {
                threshold: r.u8("shamir threshold")?,
                shares: r.u8("shamir shares")?,
                share_set_id: r.take(SHARE_SET_ID_LEN, "shamir share_set_id")?,
            },
            WrapType::HybridCapsule => {
                let kem_suite = SuiteId(r.u16("kem suite")?);
                Suite::require(kem_suite, &[SuiteKind::Kem], epoch)?;
                exchange = Some(kem_suite);
                if kem_suite == CapsuleList::EXCHANGE {
                    WrapFields::List(CapsuleList::accept(r, extra, class)?)
                } else {
                    WrapFields::Pair {
                        kem_suite,
                        x25519_ephemeral: r.take(X25519_ENCAPSULATION_LEN, "x25519 ephemeral")?,
                        mlkem_ciphertext: r.take(MLKEM1024_CIPHERTEXT_LEN, "mlkem ciphertext")?,
                    }
                }
            }
            _ => WrapFields::None,
        };
        let nonce = r.take(suite.nonce_len(), "nonce")?;
        let ciphertext_len = r.u32("ciphertext_len")?;
        check_ciphertext_len(ciphertext_len)?;
        if whole {
            r.require_rest(ciphertext_len as usize, "ciphertext")?;
        }
        if let WrapFields::Shamir {
            threshold, shares, ..
        } = wrap_fields
        {
            check_shamir(threshold, shares)?;
        }
        Ok(Self {
            suite: suite_id,
            wrap,
            purpose,
            epoch,
            key_id,
            recipient,
            vault_id,
            exchange,
            ciphertext_len,
            header_len: r.position(),
            argon2,
            salt,
            wrap_fields,
            nonce,
        })
    }

    /// The accepted header as a value of its own: the one place its fields are copied.
    fn to_header(&self) -> Header {
        let salt = array(self.salt);
        Header {
            suite: self.suite,
            wrap: self.wrap,
            purpose: self.purpose,
            epoch: self.epoch,
            key_id: self.key_id.to_vec(),
            recipient: self.recipient.to_vec(),
            vault_id: self.vault_id.to_vec(),
            kdf: match self.argon2 {
                None => Kdf::HkdfSha256 { salt },
                Some(cost) => Kdf::Argon2idHkdfSha256 { cost, salt },
            },
            wrap_params: match &self.wrap_fields {
                WrapFields::None => WrapParams::None,
                WrapFields::Shamir {
                    threshold,
                    shares,
                    share_set_id,
                } => WrapParams::Shamir {
                    threshold: *threshold,
                    shares: *shares,
                    share_set_id: array(share_set_id),
                },
                WrapFields::Pair {
                    kem_suite,
                    x25519_ephemeral,
                    mlkem_ciphertext,
                } => {
                    let mut ciphertext = Box::new([0u8; MLKEM1024_CIPHERTEXT_LEN]);
                    ciphertext.copy_from_slice(mlkem_ciphertext);
                    WrapParams::Hybrid {
                        kem_suite: *kem_suite,
                        x25519_ephemeral: array(x25519_ephemeral),
                        mlkem_ciphertext: ciphertext,
                    }
                }
                WrapFields::List(list) => WrapParams::Parts(list.copy()),
            },
            nonce: self.nonce.to_vec(),
            ciphertext_len: self.ciphertext_len,
        }
    }
}

/// A slice the reader took at exactly `N` bytes, as an array.
fn array<const N: usize>(bytes: &[u8]) -> [u8; N] {
    let mut out = [0u8; N];
    out.copy_from_slice(bytes);
    out
}

/// The three ids of a header are each 1 to [`MAX_ID_LEN`] bytes. A seal asks this
/// of its caller's slices before it draws anything and before any part's step.
fn check_ids(key_id: &[u8], recipient: &[u8], vault_id: &[u8]) -> Result<()> {
    check_len("key_id", key_id.len(), 1, MAX_ID_LEN)?;
    check_len("recipient", recipient.len(), 1, MAX_ID_LEN)?;
    check_len("vault_id", vault_id.len(), 1, MAX_ID_LEN)
}

/// The ciphertext is the plaintext and its tag, within the format's bound.
fn check_ciphertext_len(len: u32) -> Result<()> {
    check_len(
        "ciphertext",
        len as usize,
        TAG_LEN,
        MAX_PLAINTEXT_LEN + TAG_LEN,
    )
}

/// A parsed or freshly sealed envelope. Only [`Envelope::parse`] and [`fn@seal`] build
/// one, so its header has passed every key-free check.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    header: Header,
    header_bytes: Vec<u8>,
    ciphertext: Vec<u8>,
    /// A capsule in the list form that was read with no class: it shows its header
    /// and opens nothing ([`Error::ReadForInspection`]).
    for_inspection: bool,
}

impl Envelope {
    /// Strict parse: magic, version, suite table, epoch floor, every length bound,
    /// the KDF/wrap matrix, exact consumption. Runs no KDF and no cipher.
    ///
    /// A capsule in the list form is read here as by [`Self::parse_for_inspection`]:
    /// it shows its header and opens nothing. The way from bytes to an open of a
    /// list is [`Self::parse_as_class`].
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        Self::parse_for_inspection(bytes, &[])
    }

    /// [`Self::parse`] for this crate's own tests, which hold stand-ins that are no
    /// rows of the catalogue (a megabyte part, a shared-secret part). A part of a
    /// capsule's list is looked up in the catalogue first and then among the
    /// stand-ins in `extra`, so a row is never replaced; a part a caller made
    /// ([`Algorithm::new`]) is not looked at, so for every caller `extra` changes
    /// nothing. `extra` reaches nothing but the lengths this one call checks;
    /// [`Self::parse`] and [`Header::parse_prefix`] know the catalogue alone.
    ///
    /// No class is asked for, so a capsule in the list form that is read here is
    /// for inspection alone: its header can be looked at, and every open of it is
    /// refused ([`Error::ReadForInspection`]) before a key is used.
    pub fn parse_for_inspection(bytes: &[u8], extra: &[Algorithm<'_>]) -> Result<Self> {
        Self::parse_inner(bytes, extra, None)
    }

    /// The one way from bytes to an open of a capsule in the list form, for a reader
    /// that has worked out the capsule's class from the purpose and the recipient's
    /// role: a list that is stamped with another class is refused
    /// ([`Error::ClassMismatch`]) on the borrowed bytes, before a part, the header
    /// or the ciphertext is copied. A capsule of `0x0101` and every other wrap carry
    /// no class and parse as in [`Self::parse`]. `extra` is as in
    /// [`Self::parse_for_inspection`]: a list with an id outside the catalogue is
    /// [`Error::UnknownAlgorithm`] here, whatever a caller hands in.
    pub fn parse_as_class(
        bytes: &[u8],
        class: CapsuleClass,
        extra: &[Algorithm<'_>],
    ) -> Result<Self> {
        Self::parse_inner(bytes, extra, Some(class))
    }

    fn parse_inner(
        bytes: &[u8],
        extra: &[Algorithm<'_>],
        class: Option<CapsuleClass>,
    ) -> Result<Self> {
        let mut r = Reader::new(bytes);
        let extra = |id| list::handed_in(extra, id);
        let (header, header_bytes) = Header::decode_canonical(&mut r, bytes, &extra, class, true)?;
        let ciphertext = r
            .take(header.ciphertext_len as usize, "ciphertext")?
            .to_vec();
        r.finish()?;
        Ok(Self {
            for_inspection: class.is_none() && matches!(header.wrap_params, WrapParams::Parts(_)),
            header,
            header_bytes,
            ciphertext,
        })
    }

    /// The canonical bytes: header, then ciphertext.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len());
        out.extend_from_slice(&self.header_bytes);
        out.extend_from_slice(&self.ciphertext);
        out
    }

    /// Length of [`Self::to_bytes`]: header, then ciphertext.
    #[must_use]
    pub fn len(&self) -> usize {
        self.header_bytes.len() + self.ciphertext.len()
    }

    /// Whether [`Self::to_bytes`] is empty. Every valid envelope has a header.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.header_bytes.is_empty() && self.ciphertext.is_empty()
    }

    /// Writes the canonical bytes ([`Self::to_bytes`]) without joining them in
    /// a new Vec.
    pub fn write_to(&self, writer: &mut impl std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.header_bytes)?;
        writer.write_all(&self.ciphertext)
    }

    /// The authenticated header (authentic only after a successful open).
    pub fn header(&self) -> &Header {
        &self.header
    }
}
