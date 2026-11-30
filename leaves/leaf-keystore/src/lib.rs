// COPIED FROM crates/oneiron-keystore/src/lib.rs @ fc850abbb26
//! This-device-only key slots for one install.
//!
//! A slot holds one 32-byte secret that must never leave the machine. It must not
//! reach a synced keychain, an OS backup, a vault checkpoint or sync. The engine
//! keeps install-local keys here. The machine's hybrid encryption seed opens the
//! world keys wrapped to it; another owner's machine or the recovery kit wraps
//! those keys again for a new seed. A host's legal-clone order seed instead has no
//! exported recovery copy: losing or deleting it loses that order's clone.
//! One slot's secret has a second home the engine owns: a
//! vault's host issuer seed ([`SlotKind::HostIssuerSeed`]) is also escrowed in
//! that vault's protected key custody, never through this crate, so a new install
//! takes the same seed back into its own slot (FIX-LIST 10770).
//!
//! Adapters, each with the assurance it reports ([`KeystoreAssurance`]):
//! - Apple: `AppleKeychain`, the data-protection keychain, with the attributes
//!   `AfterFirstUnlockThisDeviceOnly` and not synchronizable (platform).
//! - Apple, hardware tier: `SecureEnclaveKeychain`, the same items sealed to a
//!   P-256 key the Secure Enclave holds and never releases (hardware).
//! - Windows: `WindowsDpapiKeystore`, one file per slot sealed by DPAPI to this
//!   user on this machine (platform).
//! - Linux, hardware tier: `LinuxTpmKeystore`, one file per slot holding a
//!   TPM 2.0 sealed data object under this machine's storage key (hardware).
//! - Other Unix: `LocalFileKeystore`, 0600 files in a 0700 directory outside the
//!   vault, tagged so that backup tools skip it (software).
//! - Apple, by the owner's explicit choice only: the same `LocalFileKeystore`,
//!   for a build the keychain will not serve, such as an unsigned one with no
//!   keychain access group (software). Never a fallback: [`file_keystore`]
//!   opens it, and [`platform_keystore`] never does on Apple.
//! - Tests: `MemoryKeystore`, process memory only, built under `cfg(test)` or the
//!   `test-keystore` feature and never for a host.
//!
//! [`platform_keystore`] picks the platform tier; [`hardware_keystore`] the
//! hardware one, refused where this platform has none: never a silent downgrade
//! to software (identity, signature suites). [`file_keystore`] picks the file
//! tier on any Unix system, Apple included.
//!
//! The crate also asks whether this device's user is present now
//! ([`UserPresence`], [`PresenceGate`]): the question an owner's act waits on
//! before the owner key signs it. It is a gate before a signature. It reads
//! and changes no slot.
//!
//! A device with no unlock prompt confirms with a device PIN instead (row
//! OCS-OWNER-PIN). The gate takes the PIN the host collected
//! ([`PresenceGate::confirm_with_secret`]) and counts wrong ones. What the
//! PIN guards, the engine seals; the file tier keeps those sealed bytes
//! beside its slots ([`SealedBytesStore`], through
//! [`DeviceKeystore::sealed_bytes`]), and so do the TPM tier and the Windows
//! tier, which seals each of those files with DPAPI as it seals a slot. The
//! two Apple tiers keep them as keychain items beside their slots' items.
//! This crate sees neither a key nor a way to check a PIN.
//!
//! On the TPM tier the chip itself guards the device PIN key
//! ([`AuthBoundSecretStore`], through [`DeviceKeystore::auth_bound_secret`]):
//! it releases the key only for an auth value the engine derives from the
//! PIN, counts the wrong ones, and after enough of them takes none for a
//! while ([`AuthBoundError::LockedOut`]).

use std::borrow::Cow;

use zeroize::Zeroizing;

#[cfg(target_vendor = "apple")]
mod apple;
#[cfg(target_vendor = "apple")]
mod apple_enclave;
#[cfg(any(target_vendor = "apple", test))]
mod apple_names;
mod auth_bound;
#[cfg(any(windows, test))]
mod dpapi_names;
#[cfg(unix)]
mod file;
#[cfg(any(unix, windows))]
mod key_dir;
#[cfg(target_os = "linux")]
mod linux_tpm;
#[cfg(target_os = "macos")]
mod macos_presence;
#[cfg(any(test, feature = "test-keystore"))]
mod memory;
mod sealed_bytes;
mod user_presence;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
mod windows_presence;

#[cfg(target_vendor = "apple")]
pub use apple::AppleKeychain;
#[cfg(target_vendor = "apple")]
pub use apple_enclave::SecureEnclaveKeychain;
pub use auth_bound::{AUTH_VALUE_MAX, AuthBoundError, AuthBoundSecretStore};
#[cfg(unix)]
pub use file::LocalFileKeystore;
#[cfg(target_os = "linux")]
pub use linux_tpm::LinuxTpmKeystore;
#[cfg(target_os = "macos")]
pub use macos_presence::MacosUserPresence;
#[cfg(any(test, feature = "test-keystore"))]
pub use memory::MemoryKeystore;
pub use sealed_bytes::{SEALED_BYTES_MAX, SealedBytesName, SealedBytesStore};
pub use user_presence::{
    DEVICE_PIN_WAIT_SECS, DEVICE_PIN_WRONG_TRIES, NoPromptPresence, PRESENCE_PROMPT_SECS,
    PRESENCE_WINDOW_SECS, PendingPresenceConfirm, PresenceCapability, PresenceClock,
    PresenceConfirmation, PresenceError, PresenceGate, PresenceInstant, PresenceWindow,
    SCREEN_LOCK_POLL_MS, SystemPresenceClock, UserPresence, WindowsScreenSession,
    platform_user_presence,
};
#[cfg(any(test, feature = "test-keystore"))]
pub use user_presence::{ManualPresenceClock, ScriptedPresence};
// `self::`: the `windows` crate is a dependency on this platform, so the
// bare name would be ambiguous here.
#[cfg(windows)]
pub use self::windows::WindowsDpapiKeystore;
#[cfg(windows)]
pub use windows_presence::WindowsUserPresence;

/// What a slot holds. One variant per secret the engine keeps at rest.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum SlotKind {
    /// The seed of this machine's hybrid encryption key for one vault.
    MachineEncryption,
    /// The seed this install's signing keys are derived from: the machine key and
    /// the device key that signs receipts.
    DeviceSigning,
    /// The key that unlocks the vault data key on this device (OF-570 E1).
    VaultUnlock,
    /// The seed this install's checkpoint signing keys are remade from: an Ed25519
    /// key and an SLH-DSA-SHA2-256s key (OF-570 (e)).
    CheckpointSigning,
    /// The host root secret of a vault this install rooted itself as a new local
    /// origin with no configured secret, such as the desktop app's own vault
    /// (FIX 4730). The root's recovery material, on this device only.
    HostRoot,
    /// The independent seed this install's host issuer signs with for one
    /// vault (FIX-LIST 3018): drawn once from the OS CSPRNG when the install
    /// roots a new vault, never derived from a shared secret, a data key or
    /// the vault id, and never minted again for a vault already rooted. The
    /// engine escrows the same seed in the vault's protected key custody; a
    /// new install's empty slot takes it back from there only when its issuer
    /// is the vault's live root, and a filled slot is never replaced by it
    /// (FIX-LIST 10770). The slot itself stays this device's.
    HostIssuerSeed,
    /// The seed of this install's own Ed25519 owner signing key for one vault
    /// (FIX 4921): made on first use, put on the roster only by the owner's
    /// enrollment act, and used only to sign checkpoint statements as that
    /// owner root.
    OwnerSigning,
    /// One of the slots that keep this machine's own piece of a vault's
    /// recovery kit (FIX 2063). A piece is longer than one slot, so it spans
    /// a head and a tail slot, and each kit kind has its own pair: issuing
    /// one kind of kit replaces only that kind's piece. Each recovery-root kit
    /// drawn and not yet confirmed also has a pending pair of its own, named
    /// by its kit id (FIX 11977, 12046). Install-name slots filed by the vault
    /// id alone name each current piece's install (FIX 12054, FIX 12055) and
    /// each pending recovery-root kit's install.
    KitPiece(KitPieceSlot),
    /// An independent legal-clone order's hybrid-key seed, held only by the host
    /// process in its own store namespace. The order id belongs here, never in
    /// the slot's real host install id. No exported or ordinary-vault copy.
    LegalCloneOrder([u8; 16]),
    /// The install-level key of one vault's owner-hold sealed copies: it
    /// wraps each hold's own key, so the copies outlive a full vault erase.
    /// Filed under the all-zero install, no machine's id, so the vault id
    /// alone names it; no vault erase, delete, key retirement or forget
    /// path deletes it.
    LegalHoldStore,
    /// A box recovery's held authority seed (OPUS-WAYBACK): R's released
    /// seed, kept on the door install from the hold until the landing or
    /// the cancel, keyed by the successor key's bytes. Deleted at landing,
    /// on cancel, and when the hold voids.
    RecoveryHold([u8; 32]),
}

impl SlotKind {
    /// Stable name in the backend: part of the keychain account or the file name.
    #[must_use]
    pub fn label(self) -> Cow<'static, str> {
        let label = match self {
            Self::MachineEncryption => "machine-encryption",
            Self::DeviceSigning => "device-signing",
            Self::VaultUnlock => "vault-unlock",
            Self::CheckpointSigning => "checkpoint-signing",
            Self::HostRoot => "host-root",
            Self::HostIssuerSeed => "host-issuer-seed",
            Self::OwnerSigning => "owner-signing",
            Self::LegalHoldStore => "legal-hold-store",
            Self::KitPiece(slot) => return slot.label(),
            Self::LegalCloneOrder(order) => {
                let mut label = String::from("legal-clone-order-");
                for byte in order {
                    push_hex(&mut label, byte);
                }
                return Cow::Owned(label);
            }
            Self::RecoveryHold(successor) => {
                let mut label = String::from("recovery-hold-");
                for byte in successor {
                    push_hex(&mut label, byte);
                }
                return Cow::Owned(label);
            }
        };
        Cow::Borrowed(label)
    }
}

/// Which slot of this machine's kit pieces: the kit kind, the current pair or
/// one drawn kit's pending pair, the piece's first 32 bytes (head) or rest
/// (tail), or an install-name slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum KitPieceSlot {
    /// The data-key kit's piece, its first 32 bytes.
    VaultKeyHead,
    /// The data-key kit's piece, its remaining bytes.
    VaultKeyTail,
    /// The recovery-root kit's piece, its first 32 bytes.
    RecoveryRootHead,
    /// The recovery-root kit's piece, its remaining bytes.
    RecoveryRootTail,
    /// The piece of the recovery-root kit whose 4-byte id this holds, drawn
    /// and not yet confirmed, its first 32 bytes (FIX 11977, 12046): each
    /// drawn kit keeps its own. A data-key kit has no confirm, so its issue
    /// fills the current pair and it has no pending one.
    RecoveryRootPendingHead([u8; 4]),
    /// The piece of the recovery-root kit whose id this holds, drawn and not
    /// yet confirmed, its remaining bytes.
    RecoveryRootPendingTail([u8; 4]),
    /// The 16-byte machine id of the install whose slots keep this pending
    /// recovery-root kit's piece, then zeros. Filed under the all-zero install
    /// so a sealed vault can find that exact pending kit before its pages open.
    RecoveryRootPendingInstall([u8; 4]),
    /// The 16-byte machine id of the install whose slots keep the data-key
    /// kit's piece, then zeros (FIX 12054). Filed under the all-zero install,
    /// so the vault id alone names it: a sealed vault's pages open before its
    /// machine id can be read.
    VaultKeyInstall,
    /// The 16-byte machine id of the install whose slots keep the
    /// recovery-root kit's piece, then zeros (FIX 12055): the twin of
    /// [`Self::VaultKeyInstall`] for the world kit, filed the same way, so a
    /// sealed vault's kept recovery-root piece is found before its pages
    /// open too.
    RecoveryRootInstall,
}

impl KitPieceSlot {
    /// Stable name in the backend, as [`SlotKind::label`]. A pending slot's
    /// name carries its kit's id: `kit-piece-recovery-root-pending-<kit id
    /// hex>-head|tail|install`.
    #[must_use]
    pub fn label(self) -> Cow<'static, str> {
        let (kit, half) = match self {
            Self::VaultKeyHead => return Cow::Borrowed("kit-piece-vault-key-head"),
            Self::VaultKeyTail => return Cow::Borrowed("kit-piece-vault-key-tail"),
            Self::RecoveryRootHead => return Cow::Borrowed("kit-piece-recovery-root-head"),
            Self::RecoveryRootTail => return Cow::Borrowed("kit-piece-recovery-root-tail"),
            Self::VaultKeyInstall => return Cow::Borrowed("kit-piece-vault-key-install"),
            Self::RecoveryRootInstall => return Cow::Borrowed("kit-piece-recovery-root-install"),
            Self::RecoveryRootPendingHead(kit) => (kit, "head"),
            Self::RecoveryRootPendingTail(kit) => (kit, "tail"),
            Self::RecoveryRootPendingInstall(kit) => (kit, "install"),
        };
        let mut label = String::from("kit-piece-recovery-root-pending-");
        for byte in kit {
            push_hex(&mut label, byte);
        }
        label.push('-');
        label.push_str(half);
        Cow::Owned(label)
    }
}

/// One slot: a vault, the install that owns the secret, and what it is for.
///
/// `install` is the install's incarnation, the engine's machine id. A restore that
/// makes a new machine gets a new id, so it never opens the slot of the install it
/// was copied from, even on the same host with the same keystore. Install-name
/// slots are filed under the all-zero install, no machine's id, so the vault id
/// alone names them (FIX 12054, FIX 12055).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct KeystoreSlot {
    pub vault_id: [u8; 32],
    pub install: [u8; 16],
    pub kind: SlotKind,
}

impl KeystoreSlot {
    /// `<vault id hex>.<install hex>.<kind>`: the backend's name for the slot. It
    /// carries no secret.
    #[must_use]
    pub fn name(&self) -> String {
        let label = self.kind.label();
        let mut name = String::with_capacity(64 + 1 + 32 + 1 + label.len());
        for byte in self.vault_id {
            push_hex(&mut name, byte);
        }
        name.push('.');
        for byte in self.install {
            push_hex(&mut name, byte);
        }
        name.push('.');
        name.push_str(&label);
        name
    }
}

fn push_hex(name: &mut String, byte: u8) {
    core_base::hex::encode_into(&[byte], name);
}

/// Where a backend's secrets can travel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeystoreLocality {
    /// Persistent on this machine only: never synced, never restored onto another machine.
    ThisDeviceOnly,
    /// This process's memory only. Lost on exit.
    ProcessOnly,
}

/// What keeps a backend's slots at rest, as the owner is told it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeystoreAssurance {
    /// Each slot is sealed to a key this device's secure hardware holds and never
    /// releases; a copy of the stored bytes opens nowhere else.
    Hardware,
    /// The operating system's protected store, bound to this device or to this
    /// user's logon on it.
    Platform,
    /// Files only the owner's account may read.
    Software,
    /// This process's memory.
    Process,
}

impl KeystoreAssurance {
    /// Stable name for reports.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Hardware => "hardware",
            Self::Platform => "platform",
            Self::Software => "software",
            Self::Process => "process",
        }
    }
}

/// No secret appears in these errors.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum KeystoreError {
    /// This platform or build has no this-device-only keystore.
    #[error("no this-device-only keystore is available: {0}")]
    Unavailable(&'static str),
    /// `create` found the slot already filled. Slots are never overwritten.
    #[error("key slot already exists")]
    AlreadyExists,
    /// The stored slot is not a 32-byte secret, or its protection is wrong.
    #[error("key slot is corrupt: {0}")]
    Corrupt(&'static str),
    /// The platform refused access.
    #[error("keystore denied access")]
    Denied,
    /// Any other platform failure, by name and code only.
    #[error("keystore failure: {0} ({1})")]
    Platform(&'static str, i64),
    /// This backend cannot do what was asked in one platform operation, so it
    /// did nothing rather than fake it: a [`DeviceKeystore::replace`] where
    /// there is no in-place update.
    #[error("keystore operation not supported: {0}")]
    Unsupported(&'static str),
}

pub type Result<T> = std::result::Result<T, KeystoreError>;

/// A this-device-only home for 32-byte secrets.
pub trait DeviceKeystore: Send + Sync + 'static {
    /// The slot's secret, or `None` when the slot is empty.
    fn get(&self, slot: &KeystoreSlot) -> Result<Option<Zeroizing<[u8; 32]>>>;
    /// Fills an empty slot. A filled slot is `AlreadyExists` and keeps its secret.
    fn create(&self, slot: &KeystoreSlot, secret: &[u8; 32]) -> Result<()>;
    /// Empties the slot. An empty slot is not an error.
    fn delete(&self, slot: &KeystoreSlot) -> Result<()>;
    /// Overwrites a filled slot's secret in place, in one platform operation,
    /// so a reader sees the old secret or the new one and never an empty slot
    /// (FIX 5571: the retained host root a re-key replaces). `Ok(false)` when
    /// the slot is empty: a replace never fills one, which is `create`'s. A
    /// backend with no in-place update answers `Unsupported` and writes
    /// nothing; it never deletes and creates again.
    fn replace(&self, slot: &KeystoreSlot, secret: &[u8; 32]) -> Result<bool> {
        let _ = (slot, secret);
        Err(KeystoreError::Unsupported(
            "this keystore cannot replace a slot in place",
        ))
    }
    fn locality(&self) -> KeystoreLocality;
    /// What keeps the slots at rest. An adapter that claims more than files
    /// says so; nothing else does.
    fn assurance(&self) -> KeystoreAssurance {
        match self.locality() {
            KeystoreLocality::ThisDeviceOnly => KeystoreAssurance::Software,
            KeystoreLocality::ProcessOnly => KeystoreAssurance::Process,
        }
    }
    /// This keystore's home for bytes the caller sealed, where the tier has
    /// one: the file tier, the TPM tier (the same files; the chip does not
    /// seal them), the Windows tier (a file per name, sealed by DPAPI as a
    /// slot is), the two Apple tiers (a keychain item per name beside the
    /// slots' items; the Secure Enclave key does not seal them), and the
    /// process-memory tier of tests. `None` elsewhere, never a weaker home.
    fn sealed_bytes(&self) -> Option<&dyn SealedBytesStore> {
        None
    }
    /// The one secret this keystore's secure hardware releases only for an
    /// auth value, counting the wrong ones: the TPM tier, and a
    /// process-memory keystore a test made with a counter. `None` elsewhere:
    /// a tier whose hardware does not count holds no such secret.
    fn auth_bound_secret(&self) -> Option<&dyn AuthBoundSecretStore> {
        None
    }
}

/// The keychain service the Apple adapter files slots under by default.
pub const DEFAULT_KEYCHAIN_SERVICE: &str = "oneiron.device-keys";

/// The default key directory on Unix systems other than Apple:
/// `$XDG_STATE_HOME/oneiron/keys`, else `$HOME/.local/state/oneiron/keys`. On
/// Windows, `%LOCALAPPDATA%\Oneiron\keys`, the profile part that never roams.
/// Unset, empty and relative variables name no place a key may be written, so
/// `None`.
#[must_use]
pub fn default_key_dir() -> Option<std::path::PathBuf> {
    let absolute = |key: &str| {
        let path = std::path::PathBuf::from(std::env::var_os(key)?);
        path.is_absolute().then_some(path)
    };
    if cfg!(windows) {
        return absolute("LOCALAPPDATA").map(|local| local.join("Oneiron").join("keys"));
    }
    if let Some(state) = absolute("XDG_STATE_HOME") {
        return Some(state.join("oneiron").join("keys"));
    }
    absolute("HOME").map(|home| {
        home.join(".local")
            .join("state")
            .join("oneiron")
            .join("keys")
    })
}

/// [`platform_keystore`] at the defaults: [`DEFAULT_KEYCHAIN_SERVICE`] and
/// [`default_key_dir`]. For a local host with no keystore settings of its own.
pub fn default_platform_keystore(
    vault_dirs: &[&std::path::Path],
) -> Result<std::sync::Arc<dyn DeviceKeystore>> {
    #[cfg(all(unix, not(target_vendor = "apple")))]
    let dir = default_key_dir().ok_or(KeystoreError::Unavailable(
        "neither XDG_STATE_HOME nor HOME names an absolute key directory",
    ))?;
    #[cfg(windows)]
    let dir = default_key_dir().ok_or(KeystoreError::Unavailable(
        "LOCALAPPDATA names no absolute key directory",
    ))?;
    #[cfg(not(any(all(unix, not(target_vendor = "apple")), windows)))]
    let dir = default_key_dir().unwrap_or_default();
    platform_keystore(DEFAULT_KEYCHAIN_SERVICE, &dir, vault_dirs)
}

/// This platform's this-device-only keystore.
/// - `service` names the keychain service on Apple.
/// - `dir` is the key directory on Windows and on other Unix systems. It must
///   lie outside every vault directory in `vault_dirs`.
pub fn platform_keystore(
    service: &str,
    dir: &std::path::Path,
    vault_dirs: &[&std::path::Path],
) -> Result<std::sync::Arc<dyn DeviceKeystore>> {
    #[cfg(target_vendor = "apple")]
    {
        let _ = (dir, vault_dirs);
        Ok(std::sync::Arc::new(AppleKeychain::new(service)?))
    }
    #[cfg(all(unix, not(target_vendor = "apple")))]
    {
        let _ = service;
        Ok(std::sync::Arc::new(LocalFileKeystore::open(
            dir, vault_dirs,
        )?))
    }
    #[cfg(windows)]
    {
        let _ = service;
        Ok(std::sync::Arc::new(WindowsDpapiKeystore::open(
            dir, vault_dirs,
        )?))
    }
    #[cfg(not(any(unix, windows)))]
    {
        let _ = (service, dir, vault_dirs);
        Err(KeystoreError::Unavailable(
            "no adapter for this platform yet",
        ))
    }
}

/// The file tier on any Unix system, Apple included: one 0600 file per slot in
/// the 0700 directory `dir`, which must lie outside every vault directory in
/// `vault_dirs`. On Unix systems other than Apple it is the platform tier
/// itself. On Apple it is the owner's explicit choice for a build the keychain
/// will not serve (an unsigned one has no keychain access group): file modes
/// alone guard the slots, never the keychain, and Time Machine does not honour
/// the directory's `CACHEDIR.TAG`. Refused elsewhere: Windows keeps its slots
/// in DPAPI-sealed files, its platform tier.
pub fn file_keystore(
    dir: &std::path::Path,
    vault_dirs: &[&std::path::Path],
) -> Result<std::sync::Arc<dyn DeviceKeystore>> {
    #[cfg(unix)]
    {
        Ok(std::sync::Arc::new(LocalFileKeystore::open(
            dir, vault_dirs,
        )?))
    }
    #[cfg(not(unix))]
    {
        let _ = (dir, vault_dirs);
        Err(KeystoreError::Unavailable(
            "no plain file keystore on this platform; its platform tier keeps the slots",
        ))
    }
}

/// This platform's hardware-wrapped keystore: the Secure Enclave on Apple,
/// the TPM 2.0 on Linux (its sealed slots in `dir`, which must lie outside
/// every vault directory in `vault_dirs`). Refused where there is none, never
/// answered with a weaker one; the caller picks the platform tier itself if
/// it wants it.
pub fn hardware_keystore(
    service: &str,
    dir: &std::path::Path,
    vault_dirs: &[&std::path::Path],
) -> Result<std::sync::Arc<dyn DeviceKeystore>> {
    #[cfg(target_vendor = "apple")]
    {
        let _ = (dir, vault_dirs);
        Ok(std::sync::Arc::new(SecureEnclaveKeychain::new(service)?))
    }
    #[cfg(target_os = "linux")]
    {
        let _ = service;
        Ok(std::sync::Arc::new(LinuxTpmKeystore::open(
            dir, vault_dirs,
        )?))
    }
    #[cfg(not(any(target_vendor = "apple", target_os = "linux")))]
    {
        let _ = (service, dir, vault_dirs);
        Err(KeystoreError::Unavailable(
            "no hardware-wrapped keystore on this platform",
        ))
    }
}
