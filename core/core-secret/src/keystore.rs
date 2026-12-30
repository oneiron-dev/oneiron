//! The machine's keystore (step 2, 4.3: "the keys in the machine's keystore, outside the Store").
//!
//! What it keeps: the machine's private signing keys; the Store's file key, one per store; the
//! wrapping key of every version of every kept value (ARCH-0069 `#key-store-secrets`: "Each secret
//! generation gets its own random key in the key store, outside every restorable image"); and the
//! index of known values with its index key, which masking reads (ARCH-0069 `#restore-masking`:
//! "Their fingerprints and the index key live in the key store outside the backup, history
//! included").
//!
//! On disk it is a folder on this machine, outside the Store: `machine.key` (32 random bytes, mode
//! 0600) and `keystore.sealed` (the contents in the one envelope format, sealed under the machine
//! key), replaced whole and atomically on every change, and `keystore.lock`, held by the folder's one
//! writer while it has the keystore open ([`Keystore::open`]); a reader takes no lock ([`Keystore::read`]).
//! A real machine keeps the machine key in the operating system's keystore (NOTES.md).
//!
//! Second pass: the witness of a commit ([`witness`], store-15), the file key found by a name kept
//! beside the store's files and the seals of an image and an archive ([`file_keys`], g6-2,
//! replica-copies-7), and the one public draw of random bytes ([`Keystore::random`], g6-1).
//!
//! The encryption switch, piece 6: the private half of every key record this machine holds, one
//! key per part ([`part_keys`]). They follow the rest of the contents and only when there is one,
//! so a keystore file made before them is read and written byte for byte as before.

pub mod file_keys;
pub mod local_unlock;
pub mod owner_confirm;
pub mod part_keys;
pub mod presence;
pub mod witness;

pub use local_unlock::LocalUnlockError;
pub use owner_confirm::{ConfirmedOwnerSignature, OwnerActClass, OwnerConfirmError};
pub use presence::{
    LOCAL_CONFIRM_WINDOW_MINUTES, LOCAL_CONFIRM_WINDOW_SECS, LocalConfirmMethod,
    LocalConfirmStatus, read_local_confirm_status,
};

use crate::codec::{Reader, Writer};
use crate::custody::{CustodyRecord, ValueState};
use crate::envelope::{
    Envelope, ReceivingKey, Secret32, fill_random, open_for_machine, open_with, seal_with, wipe,
    wipe_vec,
};
use crate::{
    KeyHandle, PublicKey, SecretId, Signature, WrapKeyHandle, public_of, sign_with, words,
};
use core_base::fingerprint::{Id, Purpose};
use core_base::register::{Name, Refusal};
use leaf_keystore::PresenceGate;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
#[cfg(test)]
use std::sync::atomic::AtomicUsize;

/// Classification of a blob's secret taint, carrying no secret bytes, ids or handles.
/// Severity order: `TaintedLive > TaintedStale > Clean`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BlobTaint {
    Clean,
    TaintedLive,
    TaintedStale,
}

impl BlobTaint {
    fn max_severity(self, other: Self) -> Self {
        match (self, other) {
            (Self::TaintedLive, _) | (_, Self::TaintedLive) => Self::TaintedLive,
            (Self::TaintedStale, _) | (_, Self::TaintedStale) => Self::TaintedStale,
            (Self::Clean, Self::Clean) => Self::Clean,
        }
    }
}

/// The purpose of a known value's fingerprint, keyed by the index key.
pub const PURPOSE_KNOWN_VALUE: Purpose = Purpose::new("secret.known_value");
/// The purpose of a sealed piece of a Store file.
pub const PURPOSE_FILE_PIECE: Purpose = Purpose::new("secret.store_file_piece");
/// The purpose of the keystore's sealed file.
pub const PURPOSE_KEYSTORE_FILE: Purpose = Purpose::new("secret.keystore_file");
/// The purpose of the seed of a recovery kit's authority key, made from the kit's seed.
pub const PURPOSE_KIT_AUTHORITY_KEY: Purpose = Purpose::new("secret.kit_authority_key");
/// The purpose of the seed of a recovery kit's second key, made from the kit's seed.
pub const PURPOSE_KIT_SECOND_KEY: Purpose = Purpose::new("secret.kit_second_key");

/// The version of the sealed format of the Store's files: the one envelope format.
pub const FILE_SEAL_FORMAT: u8 = crate::envelope::ENVELOPE_FORMAT;

pub(crate) const CONTENTS_VERSION: u8 = 3;
/// The label under which the receiving key is made from its kept seed.
const RECEIVING_KEY_LABEL: &[u8] = b"core-secret.receiving_key";
pub(crate) const MACHINE_KEY_FILE: &str = "machine.key";
pub(crate) const SEALED_FILE: &str = "keystore.sealed";
pub(crate) const SEALED_NEXT_FILE: &str = "keystore.sealed.next";
const LOCK_FILE: &str = "keystore.lock";

/// One entry of the index of known values: the length of the bytes, and for each kept value that
/// holds these bytes how many holders (a committed version or a pending deposit) of it need them.
/// Equal bytes of two kept values are one entry with two ids: a drop or an erase takes its own id's
/// share only, the mask names an id that still holds the bytes, and the entry goes with its last id.
#[derive(Clone, PartialEq, Eq)]
pub(crate) struct KnownValue {
    pub(crate) len: u32,
    pub(crate) holders: BTreeMap<SecretId, u32>,
}

/// The keyed fingerprints of every proper beginning of each value remembered in this process, by
/// the entry of the index of known values it begins: what lets a reply that arrives in parts hold
/// back an end that could still begin a known value, and no more (`broker::ReleasePrefix`). Beside
/// them, each framed apart, those of the value's base64 cores ([`base64_cores`]), whole and every
/// proper beginning: what lets the release mask a core, find one in its final check and hold back
/// an end that could still begin one. In this process only: no save writes them, so the form on
/// disk is as it was. An entry read from disk has them only when a pending deposit holds its value
/// ([`Keystore::open`]). They go with their entry (SE-6), and are wiped when they go or drop.
#[derive(Default)]
struct KnownPrefixes(BTreeMap<Id, Vec<[u8; 32]>>);

/// The frames of the fingerprints [`KnownPrefixes`] holds, apart from that of a whole value and
/// from each other: a proper beginning of a value, a base64 core of it whole, a proper beginning of
/// such a core.
const FRAME_BEGINNING: &[u8] = b"proper beginning";
const FRAME_CORE: &[u8] = b"base64 core";
const FRAME_CORE_BEGINNING: &[u8] = b"proper beginning of a base64 core";

/// The standard base64 alphabet; the URL-safe one writes `-` and `_` for its last two characters.
const BASE64_STANDARD: &[u8; 64] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

impl KnownPrefixes {
    /// Drops, wiped, the beginnings of an entry that left the index.
    fn forget(&mut self, fp: &Id) {
        if let Some(mut prefixes) = self.0.remove(fp) {
            zeroize::Zeroize::zeroize(&mut prefixes);
        }
    }

    /// Keeps the beginnings of the entries `known` still holds only; the others go wiped.
    fn keep_only(&mut self, known: &BTreeMap<Id, KnownValue>) {
        self.0.retain(|fp, prefixes| {
            let kept = known.contains_key(fp);
            if !kept {
                zeroize::Zeroize::zeroize(prefixes);
            }
            kept
        });
    }

    /// True when `fp` is the fingerprint of a proper beginning of a remembered value.
    fn holds(&self, fp: &[u8; 32]) -> bool {
        self.0.values().any(|p| p.binary_search(fp).is_ok())
    }

    /// The entry whose remembered fingerprints hold `fp`.
    fn entry_holding(&self, fp: &[u8; 32]) -> Option<Id> {
        self.entries_holding(fp).next()
    }

    /// Every entry whose remembered fingerprints hold `fp`.
    fn entries_holding<'a>(&'a self, fp: &'a [u8; 32]) -> impl Iterator<Item = Id> + 'a {
        self.0
            .iter()
            .filter_map(move |(entry, p)| p.binary_search(fp).is_ok().then_some(*entry))
    }
}

impl Drop for KnownPrefixes {
    fn drop(&mut self) {
        for prefixes in self.0.values_mut() {
            zeroize::Zeroize::zeroize(prefixes);
        }
    }
}

/// A pending deposit: the kept value it is for, its sealed bytes, and the entry of the known-value
/// index it holds a reference to.
struct Deposited {
    secret: SecretId,
    sealed: Vec<u8>,
    known: Option<Id>,
}

/// The OS lock on `keystore.lock`, held for as long as the keystore is open.
///
/// Unlocked on drop before the file closes, so a duplicate of its handle held by
/// a started process holds nothing after the keystore closes.
struct KeystoreLock {
    file: File,
}

impl KeystoreLock {
    fn take(folder: &Path) -> Result<KeystoreLock, Refusal> {
        let file = OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(folder.join(LOCK_FILE))
            .map_err(|e| io_refusal("open its lock file", e))?;
        match file.try_lock() {
            Ok(()) => Ok(KeystoreLock { file }),
            Err(fs::TryLockError::WouldBlock) => Err(Refusal::new(
                words::KEYSTORE_LOCKED,
                "another process holds this keystore",
            )),
            Err(fs::TryLockError::Error(e)) => Err(io_refusal("lock its folder", e)),
        }
    }
}

impl Drop for KeystoreLock {
    fn drop(&mut self) {
        // Unlock before the file closes so a copy of the handle in a started process holds nothing.
        let _ = self.file.unlock();
    }
}

struct Disk {
    folder: PathBuf,
    machine_key: Secret32,
    /// Held for as long as the keystore is open and dropped last: every write finishes before it
    /// unlocks and closes.
    _lock: KeystoreLock,
}

/// One signing key of a keystore that signs under one purpose and no other: what a thread beside the one that holds
/// the keystore signs with (a host's door proves its machine to a peer with it while the Gate's loop holds the
/// keystore). Its seed never leaves this type and is wiped when it is dropped.
pub struct PurposeSigner {
    seed: Secret32,
    public: PublicKey,
    purpose: Purpose,
}

impl PurposeSigner {
    pub fn public(&self) -> PublicKey {
        self.public
    }
    /// The one purpose it signs under.
    pub fn purpose(&self) -> Purpose {
        self.purpose
    }
    /// Signs `message` under its one purpose.
    pub fn sign(&self, message: &[u8]) -> Signature {
        sign_with(&self.seed.0, &self.public, self.purpose, message)
    }
    /// A secret of 32 bytes derived from this key for `usage` and no other: the hash under `usage` of this signer's
    /// one purpose and its seed. The same key, purpose and usage give the same secret on every open; another usage,
    /// another purpose or another key gives an unrelated one, and the seed cannot be read back from it. What it is
    /// for is the caller's (a transport identity, OF-535); it is wiped when dropped.
    pub fn derive_secret(&self, usage: Purpose) -> zeroize::Zeroizing<[u8; 32]> {
        let id = Id::of(usage, &[self.purpose.as_str().as_bytes(), &self.seed.0[..]]);
        let stored = id.to_stored();
        let mut secret = zeroize::Zeroizing::new([0u8; 32]);
        secret.copy_from_slice(&stored[stored.len() - 32..]);
        secret
    }
}

impl fmt::Debug for PurposeSigner {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "PurposeSigner({:?})", self.public.id())
    }
}

/// One signing key kept in memory: its 32-byte seed, classical public key, and process-only
/// expanded signing key cache. Owned by [`Keystore::keys`], so removing, replacing, locking, or
/// dropping the keystore drops and zeroizes every cached expanded key alongside the seed.
/// Never persisted by [`Keystore::encode`].
pub(crate) struct KeptSigningKey {
    pub(crate) seed: Secret32,
    pub(crate) public: PublicKey,
    pub(crate) expanded: crate::signing::ExpandedSigningCache,
}

/// The machine's keystore: private keys, outside the Store (step 2, 4.3). Private key bytes never
/// leave this type.
pub struct Keystore {
    /// Each signing key as its seed, public key, and process-only expanded key cache.
    keys: BTreeMap<KeyHandle, KeptSigningKey>,
    /// Process-only signing keys (recovery kit and unlocked local owners). No save writes them.
    held_only: BTreeSet<KeyHandle>,
    /// Distinguish local owners so locking one cannot drop a held recovery key.
    local_owners: BTreeSet<KeyHandle>,
    /// The seed of this machine's one key to receive what is sealed for it (card T26).
    receiving: Option<Secret32>,
    file_keys: BTreeMap<Id, Secret32>,
    wrapping: BTreeMap<WrapKeyHandle, Secret32>,
    index_key: Option<Secret32>,
    known: BTreeMap<Id, KnownValue>,
    /// Process-only: the beginnings of the known values this process remembered (never saved).
    prefixes: KnownPrefixes,
    /// What was deposited and is not yet seen named by a committed record (card T27), by the
    /// handle of its wrapping key.
    deposits: BTreeMap<WrapKeyHandle, Deposited>,
    /// The private half of each key record this machine holds beyond generation 1 of today's two parts.
    part_keys: part_keys::PartKeys,
    /// The one witness key this keystore gave, in this process only (never saved): store-15.
    witness: Option<witness::WitnessHeld>,
    /// Process-local user presence gate (never serialized to disk).
    presence: Arc<PresenceGate>,
    /// Per-keystore ML-DSA-87 provider selection (process-local; never serialized to disk).
    /// When `Some(p)`, ML-DSA-87 keygen and signing use `p` directly without reading global state.
    mldsa87_provider: Option<crate::signing::MlDsa87ProviderId>,
    #[cfg(test)]
    live_cached_pq_keys: Arc<AtomicUsize>,
    unsaved: bool,
    /// Dropped last so every other field is gone before `Disk._lock` unlocks and closes.
    disk: Option<Disk>,
}

impl fmt::Debug for Keystore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Keystore({} keys)", self.keys.len())
    }
}

impl Default for Keystore {
    fn default() -> Self {
        Keystore::in_memory()
    }
}

fn io_refusal(what: &str, e: std::io::Error) -> Refusal {
    Refusal::new(
        words::KEYSTORE_IO,
        format!("the keystore could not {what}: {}", e.kind()),
    )
}

/// Why [`Keystore::make_wrapping_key_from`] made no key.
#[derive(Debug)]
pub(crate) enum NoWrappingKey {
    DrawGaveNoBytes,
    /// The draw repeated the seed of a handle that is kept.
    HandleOccupied,
}

impl Keystore {
    /// A keystore that lives only as long as the process.
    pub fn in_memory() -> Keystore {
        Keystore {
            keys: BTreeMap::new(),
            held_only: BTreeSet::new(),
            local_owners: BTreeSet::new(),
            receiving: None,
            file_keys: BTreeMap::new(),
            wrapping: BTreeMap::new(),
            index_key: None,
            known: BTreeMap::new(),
            prefixes: KnownPrefixes::default(),
            deposits: BTreeMap::new(),
            part_keys: BTreeMap::new(),
            witness: None,
            presence: Arc::new(PresenceGate::platform()),
            mldsa87_provider: None,
            #[cfg(test)]
            live_cached_pq_keys: Arc::new(AtomicUsize::new(0)),
            unsaved: false,
            disk: None,
        }
    }

    /// Configures the ML-DSA-87 provider used for this keystore's ML-DSA-87 key generation
    /// and signing operations without touching process-global provider state.
    pub fn set_mldsa87_provider(&mut self, provider: crate::signing::MlDsa87ProviderId) {
        self.mldsa87_provider = Some(provider);
    }

    /// Returns the ML-DSA-87 provider configured for this keystore, if any.
    pub fn mldsa87_provider(&self) -> Option<crate::signing::MlDsa87ProviderId> {
        self.mldsa87_provider
    }

    /// `n` bytes from the operating system's source of randomness: the one source in the core
    /// (ARCHITECTURE rule 3, "only Secret makes keys"). The Gate draws its ids, nonces and
    /// challenges here, never by sealing a piece under a new key (gate-g6-1).
    // TRIAL[secret-18]: an associated function, so any crate below the Gate can call it; rule 3 ("nothing below the Gate draws randomness") is then held by a workspace check, not by the types.
    pub fn random(n: usize) -> Vec<u8> {
        let mut bytes = vec![0u8; n];
        fill_random(&mut bytes);
        bytes
    }

    /// Opens the keystore in `folder`, or makes a new one there. The folder must lie outside the
    /// Store and outside every backup; Secret cannot check that, the host chooses the folder.
    /// The opener is the folder's writer and holds `keystore.lock` for as long as it is open: one
    /// writer at a time. [`Keystore::read`] takes no lock. The value of each pending deposit it
    /// reads is remembered again in this process ([`Keystore::remember_pending_values`]).
    pub fn open(folder: &Path) -> Result<Keystore, Refusal> {
        fs::create_dir_all(folder).map_err(|e| io_refusal("make its folder", e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            // The folder is its holder's alone before the lock and the key are opened: the mode is set, then read back.
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
                .map_err(|e| io_refusal("make its folder private to its holder", e))?;
            let mode = fs::metadata(folder)
                .map_err(|e| io_refusal("read its folder's permissions", e))?
                .permissions()
                .mode();
            if mode & 0o077 != 0 {
                return Err(Refusal::new(
                    words::KEYSTORE_IO,
                    format!(
                        "the keystore's folder is still open to others after it was made private (mode {:o}); the keys are not opened",
                        mode & 0o777
                    ),
                ));
            }
        }
        let lock = KeystoreLock::take(folder)?;
        // A look that fails says nothing about the file: only "no such file" makes a new keystore, which is written over the name.
        let sealed_exists = folder
            .join(SEALED_FILE)
            .try_exists()
            .map_err(|e| io_refusal("look for its file", e))?;
        let machine_key = match read_machine_key(folder) {
            Ok(key) => key?,
            Err(e) if e.kind() == ErrorKind::NotFound && !sealed_exists => {
                make_machine_key(folder)?
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                return Err(Refusal::new(
                    words::MACHINE_KEY_MISSING,
                    "the keystore file is there and the machine key file is not; the keys cannot be opened",
                ));
            }
            Err(e) => return Err(io_refusal("read the machine key", e)),
        };
        let mut ks = Keystore::in_memory();
        if sealed_exists {
            ks.read_sealed(folder, &machine_key)?;
            ks.remember_pending_values();
        }
        ks.disk = Some(Disk {
            folder: folder.to_path_buf(),
            machine_key,
            _lock: lock,
        });
        if !sealed_exists {
            ks.unsaved = true;
            ks.save()?;
        }
        Ok(ks)
    }

    /// Saves an in-memory keystore into a fresh `folder` on disk (refusing if already bound to
    /// disk or if a keystore already stands in `folder`). Used so a joining box can prove a fresh
    /// key over the wire before writing anything to disk and persist that exact key only once the
    /// door admits it.
    pub fn bind_fresh_folder(&mut self, folder: &Path) -> Result<(), Refusal> {
        if self.disk.is_some() {
            return Err(Refusal::new(
                words::KEYSTORE_IO,
                "this keystore is already bound to a folder on disk",
            ));
        }
        fs::create_dir_all(folder).map_err(|e| io_refusal("make its folder", e))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(folder, fs::Permissions::from_mode(0o700))
                .map_err(|e| io_refusal("make its folder private to its holder", e))?;
            let mode = fs::metadata(folder)
                .map_err(|e| io_refusal("read its folder's permissions", e))?
                .permissions()
                .mode();
            if mode & 0o077 != 0 {
                return Err(Refusal::new(
                    words::KEYSTORE_IO,
                    format!(
                        "the keystore's folder is still open to others after it was made private (mode {:o}); the keys are not saved",
                        mode & 0o777
                    ),
                ));
            }
        }
        let lock = KeystoreLock::take(folder)?;
        let sealed_exists = folder
            .join(SEALED_FILE)
            .try_exists()
            .map_err(|e| io_refusal("look for its file", e))?;
        let machine_key_exists = folder
            .join(MACHINE_KEY_FILE)
            .try_exists()
            .map_err(|e| io_refusal("look for the machine key file", e))?;
        if sealed_exists || machine_key_exists {
            return Err(Refusal::new(
                words::KEYSTORE_IO,
                "the folder already holds a keystore; refusing to overwrite it",
            ));
        }
        let machine_key = make_machine_key(folder)?;
        self.disk = Some(Disk {
            folder: folder.to_path_buf(),
            machine_key,
            _lock: lock,
        });
        self.unsaved = true;
        self.save()?;
        Ok(())
    }

    /// Reads the keystore in `folder` as it stands, to sign and open with its keys, and holds nothing of the
    /// folder: no lock is taken, so any number of processes read one folder at the same time, beside each other
    /// and beside the writer that holds it open (the sealed file is replaced whole by a rename: a read sees it
    /// old or new). `keystore.lock` guards the folder's writer ([`Keystore::open`]), not its readers. What is
    /// read lives in memory ([`Keystore::is_on_disk`] is false): no change of it reaches the folder. A key of
    /// one's own, made once and then only signed with (a seat's), is read so by each of its processes.
    pub fn read(folder: &Path) -> Result<Keystore, Refusal> {
        let machine_key =
            read_machine_key(folder).map_err(|e| io_refusal("read the machine key", e))??;
        let mut ks = Keystore::in_memory();
        ks.read_sealed(folder, &machine_key)?;
        Ok(ks)
    }

    /// The contents of the sealed file in `folder`, opened under `machine_key`, into this empty keystore.
    fn read_sealed(&mut self, folder: &Path, machine_key: &Secret32) -> Result<(), Refusal> {
        let sealed =
            fs::read(folder.join(SEALED_FILE)).map_err(|e| io_refusal("read its file", e))?;
        let mut plain = open_with(
            &machine_key.0,
            PURPOSE_KEYSTORE_FILE,
            &[CONTENTS_VERSION],
            &sealed,
        )
        .ok_or_else(|| {
            Refusal::new(
                words::KEYSTORE_DAMAGED,
                "the keystore file does not open under the machine key",
            )
        })?;
        // The part keys end the contents and are read last, strictly; a tail this build does not read has its own word.
        let read = match self.decode(&plain) {
            None => Err(Refusal::new(
                words::KEYSTORE_DAMAGED,
                "the keystore file is not of a known form",
            )),
            Some(mut tail) => match part_keys::decode(&mut tail) {
                Some(keys) => {
                    self.part_keys = keys;
                    Ok(())
                }
                None => Err(Refusal::new(
                    words::KEYSTORE_PART_KEYS_NOT_READ,
                    "the keystore file opens, and the part keys at its end are not as this build writes them (an algorithm outside its catalogue, a half of another length, entries out of their order or past their count): another build wrote them, or they are damaged; the file is left as it is, and opens under the build that wrote it",
                )),
            },
        };
        wipe_vec(&mut plain);
        read
    }

    /// True when the keystore lives in a folder.
    pub fn is_on_disk(&self) -> bool {
        self.disk.is_some()
    }

    /// True when every change is on disk (always true in memory). The Gate checks this before it
    /// commits a row that names a key made by [`Keystore::generate`].
    pub fn is_saved(&self) -> bool {
        !self.unsaved
    }

    /// Writes the whole keystore to its folder, atomically. Nothing to do in memory.
    pub fn save(&mut self) -> Result<(), Refusal> {
        self.save_from(&mut crate::envelope::hedge::os_source())
    }

    /// [`Keystore::save`] with every random byte of the file's seal from the draw handed in (the host's). Refused,
    /// with the file as it was, when the draw gives no bytes.
    pub fn save_with(&mut self, draw: &mut crate::Draw<'_>) -> Result<(), Refusal> {
        self.save_from(&mut crate::envelope::DrawRng(draw))
    }

    /// [`Keystore::save`] with every random byte of the file's seal from `rng`: an entry that is handed a draw
    /// saves from that draw. Refused, with the file as it was, when `rng` gives no bytes.
    pub(crate) fn save_from(
        &mut self,
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Result<(), Refusal> {
        let Some(disk) = &self.disk else {
            self.unsaved = false;
            return Ok(());
        };
        let plain = self.encode();
        let sealed = crate::envelope::seal_with_from(
            &disk.machine_key.0,
            PURPOSE_KEYSTORE_FILE,
            &[CONTENTS_VERSION],
            &plain.buf,
            rng,
        );
        drop(plain);
        let sealed = sealed.map_err(|_| Refusal::new(words::KEYSTORE_IO, "the draw handed in gave no random bytes for the keystore file's seal; nothing was written"))?;
        write_replace(&disk.folder, sealed.as_bytes())?;
        self.unsaved = false;
        Ok(())
    }

    fn changed(&mut self) -> Result<(), Refusal> {
        self.unsaved = true;
        self.save()
    }

    pub(crate) fn kept_key(&self, seed: Secret32, public: PublicKey) -> KeptSigningKey {
        KeptSigningKey {
            seed,
            public,
            #[cfg(not(test))]
            expanded: crate::signing::ExpandedSigningCache::new(&public),
            #[cfg(test)]
            expanded: crate::signing::ExpandedSigningCache::with_live_counter(
                &public,
                Arc::clone(&self.live_cached_pq_keys),
            ),
        }
    }

    /// A new signing key, kept in memory; the caller saves.
    fn make_signing_key(&mut self) -> KeyHandle {
        let seed = Secret32::fresh();
        let public = public_of(&seed.0);
        let handle = KeyHandle(public.id());
        let kept = self.kept_key(seed, public);
        self.keys.insert(handle, kept);
        self.unsaved = true;
        handle
    }

    /// Makes a new signing key and keeps it, saved before its handle is given back: a row may name
    /// it at once (card T27: what adds is saved before the row that names it). A machine's `open`
    /// makes its two keys with this and [`Keystore::receiving_key`] before the first commit (card T26).
    pub fn try_generate(&mut self) -> Result<KeyHandle, Refusal> {
        let handle = self.make_signing_key();
        self.save()?;
        Ok(handle)
    }

    /// Makes a new signing key and keeps it. Gives back its handle.
    // TRIAL[secret-3]: the fixed signature cannot report a failed write; it leaves `is_saved()` false and the next `save` writes it. `try_generate` reports it; this one goes when its callers have moved.
    pub fn generate(&mut self) -> KeyHandle {
        let handle = self.make_signing_key();
        let _ = self.save();
        handle
    }

    /// Holds the two signing keys of the recovery kit whose seed is `seed` (card T24: the authority key and the kit's
    /// second key, each made from the seed alone), in memory and NOT in the keystore's file: they sign like a kept
    /// key, and no save writes them. The seed is the kit's: whoever holds the kit makes both keys again, on any
    /// machine. Gives the handles of the authority key and of the second key.
    pub fn hold_kit(&mut self, seed: &[u8; 32]) -> (KeyHandle, KeyHandle) {
        let mut hold = |purpose: Purpose| {
            let key = Secret32(*Id::of_secret(purpose, &[seed]).as_bytes());
            let public = public_of(&key.0);
            let handle = KeyHandle(public.id());
            let kept = self.kept_key(key, public);
            self.keys.insert(handle, kept);
            self.held_only.insert(handle);
            handle
        };
        (
            hold(PURPOSE_KIT_AUTHORITY_KEY),
            hold(PURPOSE_KIT_SECOND_KEY),
        )
    }

    /// Lets go of every key [`Keystore::hold_kit`] holds: from here on only the kit signs with them.
    pub fn let_kit_go(&mut self) {
        for handle in std::mem::take(&mut self.held_only) {
            self.keys.remove(&handle);
        }
    }

    /// The public key of a kept key.
    pub fn public(&self, handle: &KeyHandle) -> Option<PublicKey> {
        self.keys.get(handle).map(|entry| entry.public)
    }

    /// Finds a kept signing key (excluding ephemeral recovery-kit keys) whose public half
    /// satisfies `matches`. Exposes only public keys and returns an opaque handle.
    pub fn find_key(&self, mut matches: impl FnMut(&PublicKey) -> bool) -> Option<KeyHandle> {
        self.keys
            .iter()
            .filter(|(handle, _)| !self.held_only.contains(handle))
            .find(|(_, entry)| matches(&entry.public))
            .map(|(handle, _)| *handle)
    }

    /// Signs `message` for `purpose` with a kept key. `None` when the key is not kept here.
    pub fn sign(&self, handle: &KeyHandle, purpose: Purpose, message: &[u8]) -> Option<Signature> {
        let entry = self.keys.get(handle)?;
        Some(sign_with(&entry.seed.0, &entry.public, purpose, message))
    }

    /// A kept signing key lent out to sign under `purpose` alone ([`PurposeSigner`]). `None` when the key is not kept
    /// here.
    pub fn signer_for(&self, handle: &KeyHandle, purpose: Purpose) -> Option<PurposeSigner> {
        let entry = self.keys.get(handle)?;
        Some(PurposeSigner {
            seed: entry.seed.copy(),
            public: entry.public,
            purpose,
        })
    }

    /// The pinned keys of every part of a kept signing key (format 2): its classical key and the public keys of the
    /// post-quantum keys made from its kept seed (`signing`). `None` when the key is not kept here.
    pub fn signer_keys(&self, handle: &KeyHandle) -> Option<crate::SignerKeys> {
        let entry = self.keys.get(handle)?;
        Some(crate::signing::signer_keys_cached(
            &entry.seed.0,
            &entry.public,
            &entry.expanded,
            self.mldsa87_provider,
        ))
    }

    /// The pinned keys of a kept signing key for ONE dual suite alone (format 2): its classical key
    /// and ONLY that suite's post-quantum public key (`signing`). For [`crate::DualSuite::Ed25519MlDsa87`],
    /// derives and caches only the lattice key without computing an unused `SLH-DSA` keypair.
    /// `None` when the key is not kept here.
    pub fn signer_keys_for(
        &self,
        handle: &KeyHandle,
        dual: crate::DualSuite,
    ) -> Option<crate::SignerKeys> {
        let entry = self.keys.get(handle)?;
        Some(crate::signing::signer_keys_for_cached(
            &entry.seed.0,
            &entry.public,
            &entry.expanded,
            dual,
            self.mldsa87_provider,
        ))
    }

    /// The pinned keys a kept signing key needs for `use_of` alone: its classical key and, when the
    /// rule of `use_of` writes a dual record, ONLY that dual suite's post-quantum public key (so
    /// [`crate::SignatureUse::Receipt`] derives only `ML-DSA-87` and never computes `SLH-DSA`).
    /// `None` when the key is not kept here.
    pub fn signer_keys_for_use(
        &self,
        handle: &KeyHandle,
        use_of: crate::SignatureUse,
    ) -> Option<crate::SignerKeys> {
        let entry = self.keys.get(handle)?;
        Some(match crate::rule_of(use_of).written {
            Some(dual) => crate::signing::signer_keys_for_cached(
                &entry.seed.0,
                &entry.public,
                &entry.expanded,
                dual,
                self.mldsa87_provider,
            ),
            None => crate::SignerKeys::classical_only(entry.public),
        })
    }

    /// Signs `message` for `purpose` with a kept key, in the format the rule of `use_of` writes: format 2 under its
    /// dual record, or format 1 where the rule asks for the classical part alone. `None` when the key is not kept here.
    pub fn sign_for_use(
        &self,
        handle: &KeyHandle,
        use_of: crate::SignatureUse,
        purpose: Purpose,
        message: &[u8],
    ) -> Option<Signature> {
        self.sign_for_use_with(handle, use_of, purpose, message, &mut getrandom::SysRng)
    }

    /// [`Self::sign_for_use`] with every random byte of a format-2 record (each part's hedge) from `draw`, the host's
    /// own; `None` also when the draw fails (nothing is signed, nothing panics). Format 1 draws nothing.
    pub fn sign_for_use_from(
        &self,
        handle: &KeyHandle,
        use_of: crate::SignatureUse,
        purpose: Purpose,
        message: &[u8],
        draw: &mut crate::Draw<'_>,
    ) -> Option<Signature> {
        self.sign_for_use_with(
            handle,
            use_of,
            purpose,
            message,
            &mut crate::envelope::DrawRng(draw),
        )
    }

    fn sign_for_use_with(
        &self,
        handle: &KeyHandle,
        use_of: crate::SignatureUse,
        purpose: Purpose,
        message: &[u8],
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Option<Signature> {
        let entry = self.keys.get(handle)?;
        match crate::rule_of(use_of).written {
            Some(dual) => crate::signing::sign_dual_cached(
                &entry.seed.0,
                &entry.expanded,
                dual,
                purpose,
                message,
                self.mldsa87_provider,
                rng,
            ),
            None => Some(sign_with(&entry.seed.0, &entry.public, purpose, message)),
        }
    }

    /// Signs `message` for `purpose` in format 2 under an explicit [`crate::DualSuite`], reusing
    /// this key's cached expanded post-quantum signing key. Returns an explicit
    /// [`crate::signing::DualSignUnavailable`] on missing key or failed randomness draw, and never
    /// silently substitutes format 1 or another dual suite.
    pub fn sign_dual_suite(
        &self,
        handle: &KeyHandle,
        suite: crate::DualSuite,
        purpose: Purpose,
        message: &[u8],
    ) -> Result<Signature, crate::signing::DualSignUnavailable> {
        self.sign_dual_suite_with(
            handle,
            suite,
            purpose,
            message,
            &mut crate::envelope::hedge::os_source(),
        )
    }

    /// [`Self::sign_dual_suite`] using the host randomness draw `draw` for hedged post-quantum
    /// signing. A failing draw returns `Err(DualSignUnavailable::DrawFailed)` without panicking or
    /// substituting another format or suite.
    pub fn sign_dual_suite_from(
        &self,
        handle: &KeyHandle,
        suite: crate::DualSuite,
        purpose: Purpose,
        message: &[u8],
        draw: &mut crate::Draw<'_>,
    ) -> Result<Signature, crate::signing::DualSignUnavailable> {
        self.sign_dual_suite_with(
            handle,
            suite,
            purpose,
            message,
            &mut crate::envelope::DrawRng(draw),
        )
    }

    fn sign_dual_suite_with(
        &self,
        handle: &KeyHandle,
        suite: crate::DualSuite,
        purpose: Purpose,
        message: &[u8],
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Result<Signature, crate::signing::DualSignUnavailable> {
        let entry = self
            .keys
            .get(handle)
            .ok_or(crate::signing::DualSignUnavailable::KeyNotKept)?;
        crate::signing::sign_dual_cached(
            &entry.seed.0,
            &entry.expanded,
            suite,
            purpose,
            message,
            self.mldsa87_provider,
            rng,
        )
        .ok_or(crate::signing::DualSignUnavailable::DrawFailed)
    }

    /// Signs a group-commit batch root under `suite`, requiring trusted `pinned` keys that carry
    /// a valid post-quantum pin matching this kept key for `suite`. Missing key, missing/invalid
    /// pin, mismatched signer/pin, or failed randomness draw yields an explicit
    /// [`crate::signing::DualSignUnavailable`] — never silent substitution.
    pub fn sign_batch_root(
        &self,
        handle: &KeyHandle,
        suite: crate::DualSuite,
        pinned: Option<&crate::SignerKeys>,
        purpose: Purpose,
        message: &[u8],
    ) -> Result<Signature, crate::signing::DualSignUnavailable> {
        self.sign_batch_root_with(
            handle,
            suite,
            pinned,
            purpose,
            message,
            &mut crate::envelope::hedge::os_source(),
        )
    }

    /// [`Self::sign_batch_root`] drawing all hedge randomness from `draw`.
    pub fn sign_batch_root_from(
        &self,
        handle: &KeyHandle,
        suite: crate::DualSuite,
        pinned: Option<&crate::SignerKeys>,
        purpose: Purpose,
        message: &[u8],
        draw: &mut crate::Draw<'_>,
    ) -> Result<Signature, crate::signing::DualSignUnavailable> {
        self.sign_batch_root_with(
            handle,
            suite,
            pinned,
            purpose,
            message,
            &mut crate::envelope::DrawRng(draw),
        )
    }

    fn sign_batch_root_with(
        &self,
        handle: &KeyHandle,
        suite: crate::DualSuite,
        pinned: Option<&crate::SignerKeys>,
        purpose: Purpose,
        message: &[u8],
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Result<Signature, crate::signing::DualSignUnavailable> {
        use crate::signing::DualSignUnavailable;
        let entry = self
            .keys
            .get(handle)
            .ok_or(DualSignUnavailable::KeyNotKept)?;
        let pinned = pinned.ok_or(DualSignUnavailable::MissingPin(suite))?;
        if pinned.classical != entry.public {
            return Err(DualSignUnavailable::SignerMismatch);
        }
        if !pinned.has_valid_pin_for(suite) {
            return Err(DualSignUnavailable::MissingPin(suite));
        }
        let expected_pq =
            entry
                .expanded
                .verifying_key_for(&entry.seed.0, suite, self.mldsa87_provider);
        if pinned.post_quantum_bytes(suite) != Some(expected_pq) {
            return Err(DualSignUnavailable::SignerMismatch);
        }
        crate::signing::sign_dual_cached(
            &entry.seed.0,
            &entry.expanded,
            suite,
            purpose,
            message,
            self.mldsa87_provider,
            rng,
        )
        .ok_or(DualSignUnavailable::DrawFailed)
    }

    /// Read-only cached signing counters for a kept signing key (derivations and completed dual
    /// signatures per post-quantum suite). Exposes no key material. `None` if the key is not kept.
    pub fn cached_signing_stats(
        &self,
        handle: &KeyHandle,
    ) -> Option<crate::signing::CachedSigningStats> {
        self.keys.get(handle).map(|entry| entry.expanded.stats())
    }

    /// This machine's key to receive what is sealed for it (card T26, MA-6: a machine has two keys
    /// from its first commit, one to sign and one to receive). Made and saved on the first ask,
    /// before any row names it; the same key on every later ask. The public half goes into the
    /// machine's signed profile; the private half never leaves this keystore.
    pub fn receiving_key(&mut self) -> Result<ReceivingKey, Refusal> {
        if self.receiving.is_none() {
            self.receiving = Some(Secret32::fresh());
            self.unsaved = true;
        }
        // Saved before it is given, also when an earlier save failed: a profile may name it at once.
        self.save_changes()?;
        Ok(ReceivingKey::of(
            &self
                .receiving_secret()
                .expect("the seed was made just above"),
        ))
    }

    pub(crate) fn receiving_secret(&self) -> Option<leaf_crypto::HybridSecretKey> {
        let seed = self.receiving.as_ref()?;
        leaf_crypto::HybridSecretKey::from_seed(&seed.0, RECEIVING_KEY_LABEL).ok()
    }

    /// Opens what [`crate::seal_for`] sealed for this machine's receiving key, for the same `purpose`
    /// and `binding` (card T26: "adopt opens with this machine's keystore"): the ONE open of a
    /// capsule. `policy` is the read of the vault's crypto policy made for this open. Today's capsule
    /// carries no class, so it is judged by the one fixed class of its purpose
    /// ([`crate::policy::unstamped_class`]) and by nothing else: no caller hands a class in, and no
    /// registration either, which nothing authenticates. A capsule whose point (list, object epoch)
    /// the policy does not read for that class is refused with `secret.capsule_point_not_read`
    /// BEFORE the private key is derived, and is not consumed. Refused with
    /// `secret.not_sealed_for_this_machine` when a part's header is not one this build's open takes
    /// (its payload cipher among the conditions; asked before the key too), when this keystore has no
    /// receiving key, or the envelope was sealed for another machine, purpose or thing, or was changed.
    pub fn open_sealed_for_this_machine(
        &self,
        policy: &crate::PolicyRead,
        purpose: Purpose,
        binding: &[u8],
        sealed: &Envelope,
    ) -> Result<Vec<u8>, Refusal> {
        let not_for_this_machine = || {
            Refusal::new(
                words::NOT_SEALED_FOR_THIS_MACHINE,
                "the envelope does not open under this machine's receiving key for this purpose and thing",
            )
        };
        let class = crate::policy::unstamped_class(purpose);
        // Before any key, and before a ciphertext or a list is copied: every part is a capsule, and the policy
        // reads each one's point and payload cipher, asked on the borrowed frames and headers.
        if !sealed
            .every_capsule_point(&|point| policy.reads(class, point))
            .ok_or_else(not_for_this_machine)?
        {
            let why = format!(
                "the capsule's list and object epoch do not stand under \"read\" or \"leaving\" of the Setting {} in force here, or its payload cipher is not among those read: the point left, belongs to a revision this machine has not heard of, or the policy cannot be read; nothing was opened",
                crate::policy::KEY_CRYPTO_POLICY
            );
            return Err(Refusal::new(words::CAPSULE_POINT_NOT_READ, why));
        }
        // The receiving key is derived only when the open asks for it, which is after every header passed what the
        // leaf's open holds it to (the cipher this build opens among them): a capsule refused there derives none.
        let derived = std::cell::OnceCell::new();
        open_for_machine(
            &|| derived.get_or_init(|| self.receiving_secret()).as_ref(),
            purpose,
            binding,
            sealed.as_bytes(),
        )
        .ok_or_else(not_for_this_machine)
    }

    /// Opens what [`crate::seal_for`] sealed to this machine in EITHER form, for the same `purpose` and `binding`:
    /// a capsule of `0x0101` exactly as [`Keystore::open_sealed_for_this_machine`] opens it, and a capsule in the
    /// list form (the switch's design, part 3) through the key records its parts name. For the list form, BEFORE
    /// any private key is touched and in this order: the class the capsule carries must be the one the open works
    /// out from `context` ([`crate::policy::class_of`]), else `secret.capsule_class_differs`; its point must stand
    /// under the policy's "read" or "leaving" for that class, else `secret.capsule_point_not_read`; each part's
    /// reference must name ONE record of the slot `context.slot`, of that part's algorithm
    /// (`secret.key_record_not_the_recipients`), and that opens now (`secret.key_record_opens_nothing`). Only after
    /// every header passed the leaf's own check is the private half of each record asked (none held:
    /// `secret.not_sealed_for_this_machine`). Then every part is opened by the
    /// leaf's one combiner, which runs every part's step whether one fails or not; a capsule that does not open is
    /// `secret.not_sealed_for_this_machine`, whichever part failed. A capsule of one form never opens as the other,
    /// and nothing refused is consumed. It can NOT reach a private key of another keystore, nor a record the state
    /// handed does not answer.
    pub fn open_sealed_to_key_records(
        &self,
        policy: &crate::PolicyRead,
        context: &crate::OpenContext<'_>,
        purpose: Purpose,
        binding: &[u8],
        sealed: &Envelope,
    ) -> Result<Vec<u8>, Refusal> {
        let not_for_this_machine = || {
            Refusal::new(
                words::NOT_SEALED_FOR_THIS_MACHINE,
                "the envelope does not open under this machine's keys for this purpose and thing",
            )
        };
        let stamped = match sealed.stamped_class().ok_or_else(not_for_this_machine)? {
            // `0x0101` carries no class byte: its class is its purpose's (`policy::unstamped_class`), whatever class
            // the context names. While "kept for years" writes the pair (revision 1), a capsule sealed under it IS a
            // `0x0101`, so a refusal of the pair under another class would leave that capsule unopenable here; and no
            // list-form capsule can be turned into a `0x0101` one without its plaintext.
            None => return self.open_sealed_for_this_machine(policy, purpose, binding, sealed),
            Some(stamped) => stamped,
        };
        let class = crate::policy::class_of(context.by_role, context.declared);
        if stamped != class {
            return Err(Refusal::new(
                words::CAPSULE_CLASS_DIFFERS,
                format!(
                    "the capsule is stamped \"{}\" and its recipient's role and its purpose give \"{}\"; nothing was opened",
                    stamped.name(),
                    class.name()
                ),
            ));
        }
        if !sealed
            .every_capsule_point(&|point| policy.reads(class, point))
            .ok_or_else(not_for_this_machine)?
        {
            let why = format!(
                "the capsule's list and object epoch do not stand under \"read\" or \"leaving\" of the Setting {} in force here, or its payload cipher is not among those read: the point left, belongs to a revision this machine has not heard of, or the policy cannot be read; nothing was opened",
                crate::policy::KEY_CRYPTO_POLICY
            );
            return Err(Refusal::new(words::CAPSULE_POINT_NOT_READ, why));
        }
        // Every part of every frame is judged by name, with no key, before the leaf is asked for anything. The private
        // halves are asked only inside the open, after every header passed what the leaf's open holds it to.
        for list in sealed.capsule_lists().ok_or_else(not_for_this_machine)? {
            crate::envelope::records_to_open(&list, context)?;
        }
        let parts_of = |list: &leaf_crypto::CapsuleList| {
            let judged = crate::envelope::records_to_open(list, context).ok()?;
            judged
                .into_iter()
                .map(|(part, public)| {
                    Some(crate::envelope::PartToOpen {
                        secret: self.part_secret(part.facts.id, &public)?,
                        part,
                        public,
                    })
                })
                .collect()
        };
        crate::envelope::open_list_form(class, &parts_of, purpose, binding, sealed.as_bytes())
            .ok_or_else(not_for_this_machine)
    }

    pub fn holds(&self, handle: &KeyHandle) -> bool {
        self.keys.contains_key(handle)
    }

    /// The file key of the store `store`, made and kept on first ask (step 2, 4.4: the Store reads
    /// "the key for the files" from Secret at `open`).
    ///
    /// `store` must be known BEFORE the store opens. The storage id is not: it is a row inside the
    /// store this key opens (gate-g6-2). A store in a folder takes its key by the name kept beside
    /// its files instead: [`Keystore::file_key_for_folder`], [`Keystore::file_key_named`].
    pub fn file_key(&mut self, store: Id) -> Result<FileKey, Refusal> {
        if let Some(k) = self.file_keys.get(&store) {
            return Ok(FileKey { key: k.0 });
        }
        let key = Secret32::fresh();
        let out = FileKey { key: key.0 };
        self.file_keys.insert(store, key);
        self.changed()?;
        Ok(out)
    }

    /// True when the wrapping key is kept here (false once it is retired).
    pub fn holds_wrapping_key(&self, wrap: &WrapKeyHandle) -> bool {
        self.wrapping.contains_key(wrap)
    }

    /// How many entries of the index of known values name this kept value (0 after its erase).
    pub fn known_value_count(&self, secret: &SecretId) -> usize {
        self.known
            .values()
            .filter(|k| k.holders.contains_key(secret))
            .count()
    }

    // -- crate-private custody work --------------------------------------------------------------

    /// A new wrapping key, kept in memory; the caller saves before a row names it.
    /// The handle's seed and the key come from `rng`. Nothing is made when it gives no bytes, and when it repeats
    /// the seed of a handle that is kept: an occupied handle is refused, never replaced. The two are told apart.
    pub(crate) fn make_wrapping_key_from(
        &mut self,
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Result<WrapKeyHandle, NoWrappingKey> {
        let mut fresh = || Secret32::fresh_from(rng).ok_or(NoWrappingKey::DrawGaveNoBytes);
        let (seed, key) = (fresh()?, fresh()?);
        let handle = WrapKeyHandle::of(&[&seed.0]);
        if self.wrapping.contains_key(&handle) {
            return Err(NoWrappingKey::HandleOccupied);
        }
        self.wrapping.insert(handle, key);
        self.unsaved = true;
        Ok(handle)
    }

    /// Seals under a kept wrapping key, every random byte of the seal from `rng`. `None` when the key is not kept
    /// here, and when `rng` gives no bytes.
    pub(crate) fn seal_under_from(
        &self,
        wrap: &WrapKeyHandle,
        purpose: Purpose,
        binding: &[u8],
        plain: &[u8],
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Option<Envelope> {
        self.wrapping
            .get(wrap)
            .and_then(|k| crate::envelope::seal_with_from(&k.0, purpose, binding, plain, rng).ok())
    }

    pub(crate) fn open_under(
        &self,
        wrap: &WrapKeyHandle,
        purpose: Purpose,
        binding: &[u8],
        sealed: &Envelope,
    ) -> Option<Vec<u8>> {
        self.wrapping
            .get(wrap)
            .and_then(|k| open_with(&k.0, purpose, binding, sealed.as_bytes()))
    }

    /// True when the index of known values has its key: asked before a deposit, for its rollback.
    pub(crate) fn has_index_key(&self) -> bool {
        self.index_key.is_some()
    }

    /// The ONE rollback of a deposit made in this same move that nothing names: its pending entry goes with its
    /// reference to the index of known values, its wrapping key goes, and the index's key goes where this
    /// deposit made it (`had_index_key`: there was one before; the key is wiped as it drops). The keystore is
    /// as it was before, also in whether it is saved, so a later save writes nothing of the deposit.
    pub(crate) fn roll_back_deposit_just_made(
        &mut self,
        wrap: &WrapKeyHandle,
        had_index_key: bool,
        saved_before: bool,
    ) {
        if let Some(deposit) = self.deposits.remove(wrap)
            && let Some(known) = deposit.known
        {
            self.release_value(&known, &deposit.secret);
        }
        self.wrapping.remove(wrap);
        if !had_index_key {
            self.index_key = None;
        }
        self.unsaved = !saved_before;
    }

    /// Retires a wrapping key: what was sealed under it can never be opened again (SE-6).
    pub(crate) fn retire(&mut self, wrap: &WrapKeyHandle) {
        if self.wrapping.remove(wrap).is_some() {
            self.unsaved = true;
        }
    }

    pub(crate) fn fingerprint(&self, value: &[u8]) -> Option<Id> {
        self.index_key
            .as_ref()
            .map(|k| Id::of_secret(PURPOSE_KNOWN_VALUE, &[&k.0, value]))
    }

    /// Computes a secret-keyed identifier under this keystore's index key, generating and marking
    /// the index key unsaved if it does not exist yet.
    pub(crate) fn keyed_id_from(
        &mut self,
        purpose: Purpose,
        parts: &[&[u8]],
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Option<Id> {
        if self.index_key.is_none() {
            self.index_key = Some(Secret32::fresh_from(rng)?);
            self.unsaved = true;
        }
        self.try_keyed_id(purpose, parts)
    }

    /// Computes a secret-keyed identifier under this keystore's index key without creating or
    /// mutating the key: returns `None` when no index key has been minted yet.
    pub(crate) fn try_keyed_id(&self, purpose: Purpose, parts: &[&[u8]]) -> Option<Id> {
        let key = self.index_key.as_ref()?;
        let mut all = Vec::with_capacity(parts.len() + 1);
        all.push(key.0.as_slice());
        all.extend_from_slice(parts);
        Some(Id::of_secret(purpose, &all))
    }

    /// Adds a value to the index of known values (for masking, SE-4), or one more reference to its
    /// entry for `secret` when it is known already. Gives the entry's fingerprint: the caller holds
    /// one reference of `secret`.
    /// The index's key, where this is the first value, comes from `rng`: `None`, with nothing remembered, when
    /// it gives no bytes.
    pub(crate) fn remember_value_from(
        &mut self,
        secret: SecretId,
        value: &[u8],
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Option<Id> {
        if self.index_key.is_none() {
            self.index_key = Some(Secret32::fresh_from(rng)?);
        }
        let len = u32::try_from(value.len()).expect("a kept value is shorter than 4 GiB");
        let fp = self.fingerprint(value)?;
        let entry = self.known.entry(fp).or_insert_with(|| KnownValue {
            len,
            holders: BTreeMap::new(),
        });
        let refs = entry.holders.entry(secret).or_insert(0);
        *refs = refs.saturating_add(1);
        self.unsaved = true;
        self.remember_prefixes(fp, value);
        Some(fp)
    }

    /// The keyed fingerprint of `part` under the index key, in `frame` ([`FRAME_BEGINNING`] and the
    /// frames beside it): apart from the fingerprint of a whole value ([`KnownPrefixes`]).
    fn prefix_fingerprint(&self, frame: &[u8], part: &[u8]) -> Option<[u8; 32]> {
        let key = self.index_key.as_ref()?;
        Some(*Id::of_secret(PURPOSE_KNOWN_VALUE, &[&key.0, frame, part]).as_bytes())
    }

    /// Remembers, in this process only, the fingerprints of the proper beginnings of the value of
    /// the entry `fp`, and of each of its base64 cores, whole and every proper beginning, where
    /// they are not remembered yet (the entry may come from disk). The cores are wiped once read.
    fn remember_prefixes(&mut self, fp: Id, value: &[u8]) {
        if self.prefixes.0.contains_key(&fp) {
            return;
        }
        let mut cores = base64_cores(value);
        // Sized once: a buffer that grows leaves an unwiped copy behind.
        let size = value.len() + cores.iter().map(Vec::len).sum::<usize>();
        let mut prefixes = Vec::with_capacity(size);
        prefixes.extend(self.beginnings_of(FRAME_BEGINNING, value));
        for core in &mut cores {
            prefixes.extend(self.prefix_fingerprint(FRAME_CORE, core));
            prefixes.extend(self.beginnings_of(FRAME_CORE_BEGINNING, core));
            wipe_vec(core);
        }
        prefixes.sort_unstable();
        self.prefixes.0.insert(fp, prefixes);
    }

    /// The keyed fingerprints, in `frame`, of every proper beginning of `whole`.
    fn beginnings_of<'a>(
        &'a self,
        frame: &'a [u8],
        whole: &'a [u8],
    ) -> impl Iterator<Item = [u8; 32]> + 'a {
        (1..whole.len()).filter_map(move |n| self.prefix_fingerprint(frame, &whole[..n]))
    }

    /// Remembers again, in this process only, the value of each pending deposit read from disk:
    /// its sealed bytes are opened under its own wrapping key, as custody sealed them, and are
    /// remembered only where their fingerprint is the entry the deposit holds; the opened bytes are
    /// wiped. Nothing is written: the form on disk is as it was. A deposit settled before leaves
    /// no sealed bytes here, so its value stays known whole only.
    fn remember_pending_values(&mut self) {
        let pending: Vec<(WrapKeyHandle, Id)> = self
            .deposits
            .iter()
            .filter_map(|(wrap, d)| Some((*wrap, d.known?)))
            .collect();
        for (wrap, fp) in pending {
            let Some(mut value) = self.open_deposit(&wrap) else {
                continue;
            };
            if self.fingerprint(&value) == Some(fp) && self.known.contains_key(&fp) {
                self.remember_prefixes(fp, &value);
            }
            wipe_vec(&mut value);
        }
    }

    /// Rehydrates in-memory prefix and base64-core fingerprints for every known value recoverable
    /// from settled `custody` records (for example after a process restart or vault reopen).
    /// Plaintext bytes are wiped immediately after indexing.
    pub fn rehydrate_known_prefixes(&mut self, custody: &[CustodyRecord]) {
        if self.known.keys().all(|fp| self.prefixes.0.contains_key(fp)) {
            return;
        }
        for record in custody {
            for version in &record.versions {
                let Ok(mut plain) = crate::custody::open_version(self, record, version.number)
                else {
                    continue;
                };
                if let Some(fp) = self.fingerprint(&plain)
                    && self.known.contains_key(&fp)
                {
                    self.remember_prefixes(fp, &plain);
                }
                wipe_vec(&mut plain);
            }
        }
    }

    /// The value a pending deposit holds, opened under its wrapping key for the purpose and the
    /// binding custody sealed it for: the kept value's id, then the wrapping key's handle, each as
    /// stored. `None` where the key is not kept or the bytes do not open.
    fn open_deposit(&self, wrap: &WrapKeyHandle) -> Option<Vec<u8>> {
        let (deposit, key) = (self.deposits.get(wrap)?, self.wrapping.get(wrap)?);
        let binding = [deposit.secret.0.to_stored(), wrap.0.to_stored()].concat();
        let purpose = crate::custody::PURPOSE_KEPT_VALUE_SEAL;
        open_with(&key.0, purpose, &binding, &deposit.sealed)
    }

    /// The first place of `bytes` from which the rest is a proper beginning of a value this process
    /// remembered or of one of its base64 cores, by the fingerprints of their beginnings
    /// ([`KnownPrefixes`]): `bytes.len()` where none is. A value read from disk that no pending
    /// deposit holds has no beginnings here; the release reads ahead for it
    /// ([`Keystore::lengths_known_whole_only`]). It can NOT reach a value: it compares keyed
    /// fingerprints.
    pub(crate) fn known_prefix_from(&self, bytes: &[u8]) -> usize {
        self.remembered_beginning_from(bytes, &[FRAME_BEGINNING, FRAME_CORE_BEGINNING])
    }

    /// [`Keystore::known_prefix_from`] for the base64 cores alone: what bytes whose blanks are left
    /// out are read for (base64 wrapped over lines).
    pub(crate) fn known_core_prefix_from(&self, bytes: &[u8]) -> usize {
        self.remembered_beginning_from(bytes, &[FRAME_CORE_BEGINNING])
    }

    /// The first place of `bytes` from which the rest is a remembered proper beginning in one of
    /// `frames`: `bytes.len()` where none is.
    fn remembered_beginning_from(&self, bytes: &[u8], frames: &[&[u8]]) -> usize {
        let lengths = self
            .remembered()
            .flat_map(|k| core_lengths(k.len).chain([k.len as usize]));
        let longest = lengths.max().unwrap_or(0);
        let end = bytes.len();
        let from = end.saturating_sub(longest.saturating_sub(1));
        let begins = |part: &[u8]| frames.iter().any(|frame| self.begins_known(frame, part));
        // The first byte is hashed before the whole rest: most places begin no known value.
        let may_begin = |i: usize| begins(&bytes[i..=i]) && begins(&bytes[i..]);
        (from..end).find(|&i| may_begin(i)).unwrap_or(end)
    }

    /// The entries of the index whose value this process remembered ([`KnownPrefixes`]).
    fn remembered(&self) -> impl Iterator<Item = &KnownValue> {
        let remembered = self
            .known
            .iter()
            .filter(|(fp, _)| self.prefixes.0.contains_key(fp));
        remembered.map(|(_, k)| k)
    }

    /// The lengths of the base64 cores of the values this process remembered.
    fn remembered_core_lengths(&self) -> BTreeSet<usize> {
        self.remembered()
            .flat_map(|k| core_lengths(k.len))
            .collect()
    }

    /// The entry of the index whose value this process remembered and `bytes` are a base64 core of.
    /// It can NOT reach a value: it compares keyed fingerprints.
    fn core_of(&self, bytes: &[u8]) -> Option<Id> {
        let fp = self.prefix_fingerprint(FRAME_CORE, bytes)?;
        self.prefixes.entry_holding(&fp)
    }

    /// The lengths of the values this keystore knows whole only: read from disk with no pending
    /// deposit that holds them, their beginnings were never seen in this process
    /// ([`KnownPrefixes`]). None where each was remembered here.
    pub(crate) fn lengths_known_whole_only(&self) -> BTreeSet<usize> {
        let unseen = self
            .known
            .iter()
            .filter(|(fp, _)| !self.prefixes.0.contains_key(fp));
        unseen.map(|(_, k)| k.len as usize).collect()
    }

    /// True when `bytes` are, whole, a value this keystore knows. It can NOT reach a value: it
    /// compares keyed fingerprints.
    pub(crate) fn is_known_value(&self, bytes: &[u8]) -> bool {
        self.fingerprint(bytes)
            .is_some_and(|fp| self.known.contains_key(&fp))
    }

    /// True when `part` is a proper beginning, in `frame`, of a value this process remembered or of
    /// one of its base64 cores.
    fn begins_known(&self, frame: &[u8], part: &[u8]) -> bool {
        let fp = self.prefix_fingerprint(frame, part);
        fp.is_some_and(|fp| self.prefixes.holds(&fp))
    }

    /// Gives back one reference of `secret` to an entry of the index; the id leaves the entry with
    /// its last reference, and the entry goes with its last id.
    fn release_value(&mut self, fp: &Id, secret: &SecretId) {
        let Some(k) = self.known.get_mut(fp) else {
            return;
        };
        if let Some(refs) = k.holders.get_mut(secret) {
            *refs = refs.saturating_sub(1);
            if *refs == 0 {
                k.holders.remove(secret);
            }
            self.unsaved = true;
        }
        if k.holders.is_empty() {
            self.known.remove(fp);
            self.prefixes.forget(fp);
        }
    }

    /// Every pending deposit: what [`crate::custody::sweep_deposits`] settles.
    pub fn pending_deposits(&self) -> Vec<crate::custody::PendingDeposit> {
        self.deposits
            .iter()
            .map(|(wrap, d)| crate::custody::PendingDeposit {
                handle: crate::custody::PendingHandle(*wrap),
                secret: d.secret,
            })
            .collect()
    }

    pub(crate) fn add_deposit(
        &mut self,
        wrap: WrapKeyHandle,
        secret: SecretId,
        sealed: Vec<u8>,
        known: Option<Id>,
    ) {
        self.deposits.insert(
            wrap,
            Deposited {
                secret,
                sealed,
                known,
            },
        );
        self.unsaved = true;
    }

    /// The kept value a pending deposit is for, and its sealed bytes.
    pub(crate) fn deposit_of(&self, wrap: &WrapKeyHandle) -> Option<(SecretId, &[u8])> {
        self.deposits.get(wrap).map(|d| (d.secret, &d.sealed[..]))
    }

    /// Ends a deposit's pending state. Kept: only the mark goes; its reference to the index entry
    /// passes to the committed version. Not kept: its wrapping key is retired and its reference to
    /// the index entry given back. The caller saves.
    pub(crate) fn settle_deposit(&mut self, wrap: &WrapKeyHandle, kept: bool) {
        let Some(d) = self.deposits.remove(wrap) else {
            return;
        };
        self.unsaved = true;
        if !kept {
            self.retire(wrap);
            if let Some(fp) = d.known {
                self.release_value(&fp, &d.secret);
            }
        }
    }

    /// Drops everything of this kept value the keystore holds besides the wrapping keys the
    /// caller retires: its id from every entry of the index (an entry no other kept value holds
    /// goes; one another holds stays and masks as that one), and every pending deposit of it with
    /// its sealed bytes and its wrapping key (an erase leaves no fingerprint and no pending entry
    /// behind). The index key stays
    /// TRIAL[secret-11]: after an erase an old text that still holds the value can no longer be masked (SE-6 over SE-4).
    /// (ARCH-0069 `#restore-masking`: "erase drops that one entry, never the shared index key").
    pub(crate) fn forget_values_of(&mut self, secret: &SecretId) {
        let (known, deposits) = (self.known.len(), self.deposits.len());
        let mut left_by_it = false;
        self.known.retain(|_, k| {
            left_by_it |= k.holders.remove(secret).is_some();
            !k.holders.is_empty()
        });
        self.prefixes.keep_only(&self.known);
        let dropped: Vec<WrapKeyHandle> = self
            .deposits
            .iter()
            .filter(|(_, d)| &d.secret == secret)
            .map(|(w, _)| *w)
            .collect();
        for wrap in &dropped {
            if let Some(mut d) = self.deposits.remove(wrap) {
                wipe_vec(&mut d.sealed);
            }
            self.retire(wrap);
        }
        if left_by_it || self.known.len() != known || self.deposits.len() != deposits {
            self.unsaved = true;
        }
    }

    /// The kept value whose handle stands for these bytes: the least id that a settled version
    /// holds them for, so a deposit still pending never takes the place of a kept handle for equal
    /// bytes; only when pending deposits alone hold them, the least of their ids (a put in flight,
    /// whose row the keystore learns of at the next sweep).
    pub(crate) fn known_secret_of(&self, value: &[u8]) -> Option<SecretId> {
        // An unknown fingerprint answers before the pass over the deposits: the scan asks once per value it finds.
        let fp = self
            .fingerprint(value)
            .filter(|fp| self.known.contains_key(fp))?;
        self.masked_as(&fp, &self.pending_counts())
    }

    /// How many pending deposits hold each entry of the index for each kept value: one pass over
    /// the deposits, made once per call that masks, not once per window.
    fn pending_counts(&self) -> BTreeMap<(Id, SecretId), usize> {
        let mut counts = BTreeMap::new();
        for d in self.deposits.values() {
            if let Some(fp) = d.known {
                *counts.entry((fp, d.secret)).or_insert(0) += 1;
            }
        }
        counts
    }

    /// The id that masks the bytes of this entry of the index ([`Keystore::known_secret_of`]),
    /// with `pending` from [`Keystore::pending_counts`].
    fn masked_as(&self, fp: &Id, pending: &BTreeMap<(Id, SecretId), usize>) -> Option<SecretId> {
        let entry = self.known.get(fp)?;
        let settled = entry.holders.iter().find(|(secret, refs)| {
            **refs as usize > pending.get(&(*fp, **secret)).copied().unwrap_or(0)
        });
        settled
            .or_else(|| entry.holders.iter().next())
            .map(|(secret, _)| *secret)
    }

    pub(crate) fn save_changes(&mut self) -> Result<(), Refusal> {
        self.save_changes_from(&mut crate::envelope::hedge::os_source())
    }

    /// [`Keystore::save_changes`] with every random byte of the file's seal from `rng`.
    pub(crate) fn save_changes_from(
        &mut self,
        rng: &mut (impl rand_core::TryCryptoRng + ?Sized),
    ) -> Result<(), Refusal> {
        if self.unsaved {
            self.save_from(rng)
        } else {
            Ok(())
        }
    }

    /// Masks every known value in `text`: each place where a value this keystore has kept (any
    /// version, kept or taken back) stands is replaced by its handle (SE-4), as
    /// [`Keystore::known_secret_of`] picks it. The index lives here,
    /// outside the Store and its backups, so a text restored from an old copy is masked the same.
    ///
    /// Every window of a known length is tried at every character boundary, longest first (a value that is no
    /// text is found by [`Keystore::mask_known_bytes`], the door for bytes from outside), and so
    /// is each base64 core of a value this process remembered: the cost is (length of text) x
    /// (number of distinct known lengths and core lengths) keyed hashes, plus one pass over the
    /// pending deposits per call.
    pub fn mask_known_values(&self, text: &str) -> String {
        String::from_utf8(self.mask_known_bytes(text.as_bytes()))
            .expect("a mark is text and cuts no character of a text")
    }

    /// [`Keystore::mask_known_values`] for bytes that need not be text (an answer from outside): a kept value is
    /// bytes, so in bytes that are no text every window of a known length is tried at EVERY byte; in bytes that
    /// are valid text no character is cut. Both doors end in the one final check of a release
    /// (`broker::release_all`): where the bytes that would leave still hold a known value (one inside a
    /// character, one a mark completed), they give `broker::WITHHELD` and no byte of what they were handed. It
    /// can NOT reach a value: it compares keyed fingerprints and gives back bytes with handles in them.
    pub fn mask_known_bytes(&self, bytes: &[u8]) -> Vec<u8> {
        crate::broker::released(Some(self), &[], bytes)
            .unwrap_or_else(|_| crate::broker::withheld_bytes(Some(self), &[]))
    }

    /// The marks alone, with no check after them (`broker::released` owns it): each known value replaced by its
    /// handle, at any byte of bytes that are no text and at whole characters of valid text, and so
    /// each base64 core of a value this process remembered ([`base64_cores`]), whole.
    pub(crate) fn with_known_masked(&self, bytes: &[u8]) -> Vec<u8> {
        let text = std::str::from_utf8(bytes).ok();
        self.mask_known(bytes, &|at| {
            text.is_none_or(|text| text.is_char_boundary(at))
        })
    }

    /// True when the index of known values holds an entry.
    pub(crate) fn knows_a_value(&self) -> bool {
        !self.known.is_empty()
    }

    /// Classifies `bytes` for secret taint against the known-value index, remembered base64 cores
    /// (verbatim and blank-stripped), on-the-fly custody fallback cores, and the stored-form
    /// pattern scan, walking decoded JSON-escaped, percent-encoded, and per-byte UTF-8 layers.
    /// Severity order: `TaintedLive > TaintedStale > Clean`. Returns no secret bytes or ids.
    pub fn classify_blob_taint(
        &self,
        bytes: &[u8],
        custody: &[CustodyRecord],
        allowed_pattern: Option<&Name>,
    ) -> BlobTaint {
        let mut worst = BlobTaint::Clean;
        if !self.known.is_empty() {
            let by_id: BTreeMap<SecretId, &CustodyRecord> =
                custody.iter().map(|record| (record.id, record)).collect();
            let mut current_fps: BTreeMap<SecretId, Option<Id>> = BTreeMap::new();
            let lengths: BTreeSet<usize> = self.known.values().map(|k| k.len as usize).collect();
            let core_lengths = self.remembered_core_lengths();
            let mut fallback_cores: Vec<(Vec<u8>, BlobTaint)> = Vec::new();
            if !self.lengths_known_whole_only().is_empty() {
                for record in custody {
                    let latest = record.version();
                    for v in &record.versions {
                        let Ok(mut plain) = crate::custody::open_version(self, record, v.number)
                        else {
                            continue;
                        };
                        if let Some(fp) = self.fingerprint(&plain)
                            && self.known.contains_key(&fp)
                            && !self.prefixes.0.contains_key(&fp)
                        {
                            let version_taint =
                                if record.state == ValueState::Kept && v.number == latest {
                                    BlobTaint::TaintedLive
                                } else {
                                    BlobTaint::TaintedStale
                                };
                            let taint = self
                                .classify_known_entry(&fp, &by_id, &mut current_fps)
                                .max_severity(version_taint);
                            for core in base64_cores(&plain) {
                                fallback_cores.push((core, taint));
                            }
                        }
                        wipe_vec(&mut plain);
                    }
                }
            }
            crate::broker::visit_decoded_layers(bytes, &mut |layer| {
                for &len in &lengths {
                    if len == 0 || layer.len() < len {
                        continue;
                    }
                    for window in layer.windows(len) {
                        if let Some(fp) = self.fingerprint(window)
                            && self.known.contains_key(&fp)
                        {
                            worst = worst.max_severity(self.classify_known_entry(
                                &fp,
                                &by_id,
                                &mut current_fps,
                            ));
                            if worst == BlobTaint::TaintedLive {
                                return true;
                            }
                        }
                    }
                }
                if !core_lengths.is_empty() {
                    self.classify_cores(layer, &core_lengths, &by_id, &mut current_fps, &mut worst);
                    if worst == BlobTaint::TaintedLive {
                        return true;
                    }
                }
                if !fallback_cores.is_empty() {
                    classify_fallback_cores(layer, &fallback_cores, &mut worst);
                    if worst == BlobTaint::TaintedLive {
                        return true;
                    }
                }
                if (!core_lengths.is_empty() || !fallback_cores.is_empty())
                    && layer.iter().any(|&b| blank(b))
                {
                    // Sized once: a buffer that grows leaves an unwiped copy behind.
                    let mut compact = Vec::with_capacity(layer.len());
                    compact.extend(layer.iter().filter(|&&b| !blank(b)));
                    if !core_lengths.is_empty() {
                        self.classify_cores(
                            &compact,
                            &core_lengths,
                            &by_id,
                            &mut current_fps,
                            &mut worst,
                        );
                    }
                    if worst != BlobTaint::TaintedLive && !fallback_cores.is_empty() {
                        classify_fallback_cores(&compact, &fallback_cores, &mut worst);
                    }
                    wipe_vec(&mut compact);
                    if worst == BlobTaint::TaintedLive {
                        return true;
                    }
                }
                false
            });
            for (mut core, _) in fallback_cores {
                wipe_vec(&mut core);
            }
            if worst == BlobTaint::TaintedLive {
                return BlobTaint::TaintedLive;
            }
        }
        if worst != BlobTaint::TaintedLive
            && crate::scan::first_pattern_in_stored(bytes, allowed_pattern).is_some()
        {
            return BlobTaint::TaintedLive;
        }
        worst
    }

    fn classify_cores(
        &self,
        bytes: &[u8],
        lengths: &BTreeSet<usize>,
        by_id: &BTreeMap<SecretId, &CustodyRecord>,
        current_fps: &mut BTreeMap<SecretId, Option<Id>>,
        worst: &mut BlobTaint,
    ) {
        for &len in lengths {
            if len == 0 || bytes.len() < len {
                continue;
            }
            for window in bytes.windows(len) {
                let Some(core_fp) = self.prefix_fingerprint(FRAME_CORE, window) else {
                    continue;
                };
                for owning_fp in self.prefixes.entries_holding(&core_fp) {
                    *worst = worst.max_severity(self.classify_known_entry(
                        &owning_fp,
                        by_id,
                        current_fps,
                    ));
                    if *worst == BlobTaint::TaintedLive {
                        return;
                    }
                }
            }
        }
    }

    fn classify_known_entry(
        &self,
        fp: &Id,
        by_id: &BTreeMap<SecretId, &CustodyRecord>,
        current_fps: &mut BTreeMap<SecretId, Option<Id>>,
    ) -> BlobTaint {
        let Some(entry) = self.known.get(fp) else {
            return BlobTaint::Clean;
        };
        let mut worst = BlobTaint::Clean;
        for secret_id in entry.holders.keys() {
            let taint = match by_id.get(secret_id) {
                None => BlobTaint::TaintedLive,
                Some(record) if record.state != ValueState::Kept => BlobTaint::TaintedStale,
                Some(record) if record.versions.len() == 1 => BlobTaint::TaintedLive,
                Some(record) if record.versions.len() > 1 => {
                    let current_fp = *current_fps.entry(*secret_id).or_insert_with(|| {
                        crate::custody::open_version(self, record, record.version())
                            .ok()
                            .and_then(|mut current| {
                                let computed = self.fingerprint(&current);
                                wipe_vec(&mut current);
                                computed
                            })
                    });
                    if current_fp.is_some_and(|cur| cur != *fp) {
                        BlobTaint::TaintedStale
                    } else {
                        BlobTaint::TaintedLive
                    }
                }
                Some(_) => BlobTaint::TaintedLive,
            };
            worst = worst.max_severity(taint);
            if worst == BlobTaint::TaintedLive {
                return BlobTaint::TaintedLive;
            }
        }
        worst
    }

    /// True when a value this keystore knows stands at any byte of `bytes`, or a base64 core of one
    /// this process remembered ([`Keystore::holds_a_core`]): the final check's question.
    pub(crate) fn holds_known_bytes(&self, bytes: &[u8]) -> bool {
        let lengths: BTreeSet<usize> = self.known.values().map(|k| k.len as usize).collect();
        lengths.iter().any(|&len| {
            len > 0
                && bytes.windows(len).any(|window| {
                    self.fingerprint(window)
                        .is_some_and(|fp| self.known.contains_key(&fp))
                })
        }) || self.holds_a_core(bytes)
    }

    /// True when a base64 core of a value this process remembered stands in `bytes`, as they stand
    /// or with their blanks left out (base64 wrapped over lines). It can NOT reach a value: it
    /// compares keyed fingerprints. The copy without blanks is wiped.
    fn holds_a_core(&self, bytes: &[u8]) -> bool {
        let lengths = self.remembered_core_lengths();
        let found = |bytes: &[u8]| {
            let mut windows = lengths.iter().flat_map(|&len| bytes.windows(len));
            windows.any(|window| self.core_of(window).is_some())
        };
        if found(bytes) {
            return true;
        }
        if lengths.is_empty() || !bytes.iter().any(|&b| blank(b)) {
            return false;
        }
        // Sized once: a buffer that grows leaves an unwiped copy behind.
        let mut compact = Vec::with_capacity(bytes.len());
        compact.extend(bytes.iter().filter(|&&b| !blank(b)));
        let held = found(&compact);
        wipe_vec(&mut compact);
        held
    }

    /// The windows the masking tries at each place, longest first: the length of each value this
    /// keystore knows, and (marked `true`) of each base64 core of one this process remembered.
    fn mask_windows(&self) -> Vec<(usize, bool)> {
        let values = self.known.values().map(|k| (k.len as usize, false));
        let cores = self
            .remembered_core_lengths()
            .into_iter()
            .map(|len| (len, true));
        let mut windows: Vec<(usize, bool)> = values.chain(cores).filter(|w| w.0 > 0).collect();
        windows.sort_unstable_by(|a, b| b.cmp(a));
        windows.dedup();
        windows
    }

    /// The entry of the index a window of the masking may stand for: by the fingerprint of a whole
    /// value, or where `core`, of a base64 core of a remembered one ([`Keystore::core_of`]).
    fn window_entry(&self, window: &[u8], core: bool) -> Option<Id> {
        if core {
            return self.core_of(window);
        }
        self.fingerprint(window)
    }

    /// The one body of the two doors: a window is tried only where `may_cut` allows both of its ends.
    fn mask_known(&self, bytes: &[u8], may_cut: &dyn Fn(usize) -> bool) -> Vec<u8> {
        if self.known.is_empty() {
            return bytes.to_vec();
        }
        let windows = self.mask_windows();
        let pending = self.pending_counts();
        // The places first, the bytes after: the output is sized before its first byte is copied, since a buffer
        // that grows frees a copy of the bytes it held, and those may hold a value no mark was written for.
        let mut marks: Vec<(usize, usize, String)> = Vec::new();
        let mut i = 0;
        'next: while i < bytes.len() {
            for &(len, core) in &windows {
                let end = i + len;
                if end <= bytes.len() && may_cut(i) && may_cut(end) {
                    if let Some(secret) = self
                        .window_entry(&bytes[i..end], core)
                        .and_then(|fp| self.masked_as(&fp, &pending))
                    {
                        marks.push((i, end, crate::Handle(secret).text()));
                        i = end;
                        continue 'next;
                    }
                }
            }
            i += 1;
        }
        let mut out = Vec::with_capacity(
            bytes.len() + marks.iter().map(|(_, _, mark)| mark.len()).sum::<usize>()
                - marks
                    .iter()
                    .map(|(start, end, _)| end - start)
                    .sum::<usize>(),
        );
        let mut last = 0;
        for (start, end, mark) in &marks {
            out.extend_from_slice(&bytes[last..*start]);
            out.extend_from_slice(mark.as_bytes());
            last = *end;
        }
        out.extend_from_slice(&bytes[last..]);
        out
    }

    // -- the form on disk ------------------------------------------------------------------------

    fn encode(&self) -> Writer {
        let size = 1
            + 4
            + (self.keys.len() - self.held_only.len()) * (33 + 32)
            + 4
            + self.file_keys.len() * (33 + 32)
            + 4
            + self.wrapping.len() * (33 + 32)
            + 1
            + 32
            + 4
            + self
                .known
                .values()
                .map(|k| 33 + 4 + 4 + k.holders.len() * (33 + 4))
                .sum::<usize>()
            + 1
            + 32
            + 4
            + self
                .deposits
                .values()
                .map(|d| 33 + 33 + 4 + d.sealed.len() + 1 + 33)
                .sum::<usize>()
            + part_keys::encoded_len(&self.part_keys);
        let mut w = Writer::with_capacity(size);
        w.u8(CONTENTS_VERSION);
        w.count(self.keys.len() - self.held_only.len());
        for (h, entry) in self
            .keys
            .iter()
            .filter(|(h, _)| !self.held_only.contains(h))
        {
            w.id(&h.0);
            w.bytes32(&entry.seed.0);
        }
        w.count(self.file_keys.len());
        for (store, k) in &self.file_keys {
            w.id(store);
            w.bytes32(&k.0);
        }
        w.count(self.wrapping.len());
        for (h, k) in &self.wrapping {
            w.id(&h.0);
            w.bytes32(&k.0);
        }
        match &self.index_key {
            Some(k) => {
                w.u8(1);
                w.bytes32(&k.0);
            }
            None => w.u8(0),
        }
        w.count(self.known.len());
        for (fp, k) in &self.known {
            w.id(fp);
            w.u32(k.len);
            w.count(k.holders.len());
            for (secret, refs) in &k.holders {
                w.id(&secret.0);
                w.u32(*refs);
            }
        }
        match &self.receiving {
            Some(k) => {
                w.u8(1);
                w.bytes32(&k.0);
            }
            None => w.u8(0),
        }
        w.count(self.deposits.len());
        for (wrap, d) in &self.deposits {
            w.id(&wrap.0);
            w.id(&d.secret.0);
            w.bytes(&d.sealed);
            match &d.known {
                Some(fp) => {
                    w.u8(1);
                    w.id(fp);
                }
                None => w.u8(0),
            }
        }
        part_keys::encode(&self.part_keys, &mut w);
        w
    }

    fn decode<'p>(&mut self, plain: &'p [u8]) -> Option<Reader<'p>> {
        let mut r = Reader::new(plain);
        if r.u8()? != CONTENTS_VERSION {
            return None;
        }
        for _ in 0..r.u32()? {
            let h = KeyHandle(r.id()?);
            let seed = Secret32(r.bytes32()?);
            let public = public_of(&seed.0);
            let kept = self.kept_key(seed, public);
            self.keys.insert(h, kept);
        }
        for _ in 0..r.u32()? {
            let store = r.id()?;
            self.file_keys.insert(store, Secret32(r.bytes32()?));
        }
        for _ in 0..r.u32()? {
            let h = WrapKeyHandle(r.id()?);
            self.wrapping.insert(h, Secret32(r.bytes32()?));
        }
        self.index_key = match r.u8()? {
            0 => None,
            1 => Some(Secret32(r.bytes32()?)),
            _ => return None,
        };
        for _ in 0..r.u32()? {
            let fp = r.id()?;
            let len = r.u32()?;
            let mut holders = BTreeMap::new();
            for _ in 0..r.u32()? {
                let secret = SecretId(r.id()?);
                holders.insert(secret, r.u32()?);
            }
            self.known.insert(fp, KnownValue { len, holders });
        }
        self.receiving = match r.u8()? {
            0 => None,
            1 => Some(Secret32(r.bytes32()?)),
            _ => return None,
        };
        for _ in 0..r.u32()? {
            let wrap = WrapKeyHandle(r.id()?);
            let secret = SecretId(r.id()?);
            let sealed = r.bytes()?.to_vec();
            let known = match r.u8()? {
                0 => None,
                1 => Some(r.id()?),
                _ => return None,
            };
            self.deposits.insert(
                wrap,
                Deposited {
                    secret,
                    sealed,
                    known,
                },
            );
        }
        Some(r)
    }
}

/// The base64 cores of `value`: at each byte offset a longer base64 stream may set it at (0, 1, 2),
/// the characters that encode its whole groups of three bytes alone, the same whatever stands
/// around them; in the standard alphabet and, where it differs, in the URL-safe one. None at an
/// offset that leaves no whole group. Each is sized once; the caller wipes them.
fn base64_cores(value: &[u8]) -> Vec<Vec<u8>> {
    let mut cores = Vec::with_capacity(6);
    for skip in 0..3 {
        let groups = value.len().saturating_sub(skip) / 3;
        if groups == 0 {
            continue;
        }
        let mut core = Vec::with_capacity(4 * groups);
        for group in value[skip..skip + 3 * groups].chunks_exact(3) {
            let bits =
                (u32::from(group[0]) << 16) | (u32::from(group[1]) << 8) | u32::from(group[2]);
            core.extend((0..4).map(|k| BASE64_STANDARD[((bits >> (18 - 6 * k)) & 63) as usize]));
        }
        if core.iter().any(|&c| matches!(c, b'+' | b'/')) {
            let url = core.iter().map(|&c| match c {
                b'+' => b'-',
                b'/' => b'_',
                c => c,
            });
            cores.push(url.collect());
        }
        cores.push(core);
    }
    cores
}

/// The lengths of the base64 cores of a value of `len` bytes ([`base64_cores`]).
fn core_lengths(len: u32) -> impl Iterator<Item = usize> {
    let len = len as usize;
    (0..3)
        .map(move |skip| len.saturating_sub(skip) / 3 * 4)
        .filter(|&n| n > 0)
}

/// True for the blanks that wrap a base64 line, as the release reads them.
fn blank(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\r' | b'\n')
}

fn classify_fallback_cores(
    bytes: &[u8],
    fallback_cores: &[(Vec<u8>, BlobTaint)],
    worst: &mut BlobTaint,
) {
    for (core, taint) in fallback_cores {
        if !core.is_empty()
            && bytes.len() >= core.len()
            && bytes.windows(core.len()).any(|w| w == core.as_slice())
        {
            *worst = worst.max_severity(*taint);
            if *worst == BlobTaint::TaintedLive {
                return;
            }
        }
    }
}

fn private_file(path: &Path, create_new: bool) -> std::io::Result<File> {
    let mut o = OpenOptions::new();
    o.write(true);
    if create_new {
        o.create_new(true);
    } else {
        o.create(true).truncate(true);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// The machine key in `folder`: the file's error when it does not read, a refusal when it is not 32 bytes.
fn read_machine_key(folder: &Path) -> std::io::Result<Result<Secret32, Refusal>> {
    let mut bytes = fs::read(folder.join(MACHINE_KEY_FILE))?;
    let key: Option<[u8; 32]> = bytes.as_slice().try_into().ok();
    wipe_vec(&mut bytes);
    Ok(key.map(Secret32).ok_or_else(|| {
        Refusal::new(
            words::KEYSTORE_DAMAGED,
            "the machine key file is not 32 bytes",
        )
    }))
}

fn make_machine_key(folder: &Path) -> Result<Secret32, Refusal> {
    let key = Secret32::fresh();
    let mut f = private_file(&folder.join(MACHINE_KEY_FILE), true)
        .map_err(|e| io_refusal("make the machine key", e))?;
    f.write_all(&key.0)
        .and_then(|_| f.sync_all())
        .map_err(|e| io_refusal("write the machine key", e))?;
    Ok(key)
}

/// Writes the sealed file beside the old one, then renames it over: the file is old or new, whole.
fn write_replace(folder: &Path, sealed: &[u8]) -> Result<(), Refusal> {
    let next = folder.join(SEALED_NEXT_FILE);
    let written = private_file(&next, false)
        .and_then(|mut f| f.write_all(sealed).and_then(|_| f.sync_all()))
        .map_err(|e| io_refusal("write its file", e))
        .and_then(|()| {
            fs::rename(&next, folder.join(SEALED_FILE))
                .map_err(|e| io_refusal("replace its file", e))
        });
    if written.is_err() {
        // What could not take the file's place is not left beside it.
        let _ = fs::remove_file(&next);
    }
    written?;
    sync_folder(folder).map_err(|e| io_refusal("flush its folder after replacing its file", e))
}

/// Flushes `folder` itself: a rename in it is durable only after that, so a save that cannot flush it has not
/// saved. Outside Unix a folder does not open as a file, and there is nothing to flush.
pub(crate) fn sync_folder(folder: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    File::open(folder)?.sync_all()?;
    #[cfg(not(unix))]
    let _ = folder;
    Ok(())
}

/// The key that opens the Store's files on this machine (step 2, 4.3: the Store reads "the key
/// for the files" from Secret). The bytes never leave this type.
///
/// Each piece is sealed in the one envelope format, for [`PURPOSE_FILE_PIECE`] and bound to the
/// piece's number, so a piece cannot be moved to another place.
pub struct FileKey {
    key: [u8; 32],
}

impl fmt::Debug for FileKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("FileKey(..)")
    }
}

impl Drop for FileKey {
    fn drop(&mut self) {
        wipe(&mut self.key);
    }
}

impl FileKey {
    /// Makes a new key for a new store, kept nowhere: [`Keystore::file_key`] keeps one.
    pub fn generate() -> FileKey {
        let mut key = FileKey { key: [0u8; 32] };
        fill_random(&mut key.key);
        key
    }

    /// Seals one piece of a file. `piece` is its number in the file; the same number must be
    /// given to [`FileKey::open`].
    pub fn seal(&self, piece: u64, plain: &[u8]) -> Vec<u8> {
        seal_with(&self.key, PURPOSE_FILE_PIECE, &piece.to_le_bytes(), plain).into_bytes()
    }

    /// The same envelope as [`FileKey::seal`], writing one part at a time. The number
    /// of parts is authenticated, so the producer must write exactly `len` bytes.
    /// Discard the partial output on any error.
    pub fn seal_stream(
        &self,
        piece: u64,
        len: usize,
        out: &mut dyn std::io::Write,
        produce: impl FnOnce(&mut dyn std::io::Write) -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        crate::envelope::stream::seal(
            &self.key,
            piece,
            len,
            out,
            produce,
            &mut crate::envelope::hedge::os_source(),
        )
    }

    /// The plain bytes of one piece sealed in the next `len` bytes of `from`, opened a part at a time as they are read:
    /// what [`FileKey::open`] gives, never held whole. A read that fails where `open` gives `None` says
    /// [`std::io::ErrorKind::InvalidData`]. Keep nothing made from the bytes until the last of them is read.
    pub fn open_stream<R: std::io::Read>(
        &self,
        piece: u64,
        len: usize,
        from: R,
    ) -> impl std::io::Read + use<R> {
        crate::envelope::stream::open(&self.key, piece, len, from)
    }

    /// Opens one sealed piece. `None` when the bytes were changed, belong to another piece or
    /// another key, or are of an unknown format.
    pub fn open(&self, piece: u64, sealed: &[u8]) -> Option<Vec<u8>> {
        open_with(&self.key, PURPOSE_FILE_PIECE, &piece.to_le_bytes(), sealed)
    }
}

#[cfg(test)]
impl Keystore {
    pub(crate) fn test_insert_seed(&mut self, seed: [u8; 32]) -> KeyHandle {
        let seed = Secret32(seed);
        let public = public_of(&seed.0);
        let handle = KeyHandle(public.id());
        let kept = self.kept_key(seed, public);
        self.keys.insert(handle, kept);
        handle
    }

    pub(crate) fn test_live_cached_pq_keys(&self) -> Arc<AtomicUsize> {
        Arc::clone(&self.live_cached_pq_keys)
    }

    pub(crate) fn test_pq_derivations(&self, handle: &KeyHandle) -> Option<usize> {
        self.keys
            .get(handle)
            .map(|entry| entry.expanded.pq_derivation_count())
    }

    pub(crate) fn test_has_pq_cached(
        &self,
        handle: &KeyHandle,
        key: crate::signing::PqCacheKey,
    ) -> bool {
        self.keys
            .get(handle)
            .is_some_and(|entry| entry.expanded.has_pq_cached(key))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_keystore_opens_again_while_a_copy_of_its_lock_handle_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let mut ks = Keystore::open(dir.path()).unwrap();
        let key = ks.generate();
        let copy = ks.disk.as_ref().unwrap()._lock.file.try_clone().unwrap();
        drop(ks);
        let again = Keystore::open(dir.path())
            .expect("a closed keystore opens again while a copy of its lock handle is held");
        assert!(again.holds(&key));
        drop(copy);
        assert_eq!(
            Keystore::open(dir.path()).unwrap_err().word,
            words::KEYSTORE_LOCKED
        );
        drop(again);
    }

    #[test]
    fn an_open_keystore_refuses_a_second_opener_while_a_copy_of_its_lock_handle_is_held() {
        let dir = tempfile::tempdir().unwrap();
        let ks = Keystore::open(dir.path()).unwrap();
        let copy = ks.disk.as_ref().unwrap()._lock.file.try_clone().unwrap();
        assert_eq!(
            Keystore::open(dir.path()).unwrap_err().word,
            words::KEYSTORE_LOCKED
        );
        drop(ks);
        drop(copy);
    }

    #[test]
    fn bind_fresh_folder_persists_in_memory_key_and_refuses_occupied_folder() {
        let dir = tempfile::tempdir().unwrap();
        let mut ks = Keystore::in_memory();
        let handle = ks.generate();
        let public = ks.public(&handle).unwrap();
        ks.bind_fresh_folder(dir.path())
            .expect("binds fresh folder");
        drop(ks);

        let reopened = Keystore::read(dir.path()).expect("reads saved keystore");
        assert_eq!(reopened.public(&handle), Some(public));

        let mut second = Keystore::in_memory();
        let _ = second.generate();
        let err = second
            .bind_fresh_folder(dir.path())
            .expect_err("must refuse overwriting an existing keystore");
        assert_eq!(err.word, words::KEYSTORE_IO);
        let still = Keystore::read(dir.path()).expect("original keystore untouched");
        assert_eq!(still.public(&handle), Some(public));
    }

    #[test]
    fn p18_hold_dual_suite_and_batch_root_surface_draw_failed_and_use_fallible_rng() {
        use crate::signing::{DualEvidenceVerdict, DualSignUnavailable, verify_dual_evidence};

        struct FailingRng;
        impl rand_core::TryRng for FailingRng {
            type Error = leaf_crypto::Error;
            fn try_next_u32(&mut self) -> Result<u32, Self::Error> {
                Err(leaf_crypto::Error::Rng)
            }
            fn try_next_u64(&mut self) -> Result<u64, Self::Error> {
                Err(leaf_crypto::Error::Rng)
            }
            fn try_fill_bytes(&mut self, _dst: &mut [u8]) -> Result<(), Self::Error> {
                Err(leaf_crypto::Error::Rng)
            }
        }
        impl rand_core::TryCryptoRng for FailingRng {}

        let mut ks = Keystore::in_memory();
        let handle = ks.generate();
        let pinned = ks.signer_keys(&handle).expect("pinned keys");
        let purpose = Purpose::new("test.secret.p18_hold_rng");
        let message = b"p18-hold-batch-root";

        for suite in [
            crate::DualSuite::Ed25519SlhDsa,
            crate::DualSuite::Ed25519MlDsa87,
        ] {
            let dual_sig = ks
                .sign_dual_suite(&handle, suite, purpose, message)
                .expect("sign_dual_suite succeeds under OS RNG");
            assert_eq!(
                verify_dual_evidence(&pinned, suite, purpose, message, &dual_sig),
                DualEvidenceVerdict::Verified(suite)
            );

            let batch_sig = ks
                .sign_batch_root(&handle, suite, Some(&pinned), purpose, message)
                .expect("sign_batch_root succeeds under OS RNG");
            assert_eq!(
                verify_dual_evidence(&pinned, suite, purpose, message, &batch_sig),
                DualEvidenceVerdict::Verified(suite)
            );

            let before = ks
                .cached_signing_stats(&handle)
                .expect("stats")
                .total_dual_signs();
            let mut fail_draw = |_bytes: &mut [u8]| Err(leaf_crypto::Error::Rng);
            assert_eq!(
                ks.sign_dual_suite_from(&handle, suite, purpose, message, &mut fail_draw),
                Err(DualSignUnavailable::DrawFailed)
            );
            assert_eq!(
                ks.sign_batch_root_from(
                    &handle,
                    suite,
                    Some(&pinned),
                    purpose,
                    message,
                    &mut fail_draw,
                ),
                Err(DualSignUnavailable::DrawFailed)
            );
            assert_eq!(
                ks.sign_dual_suite_with(&handle, suite, purpose, message, &mut FailingRng),
                Err(DualSignUnavailable::DrawFailed)
            );
            assert_eq!(
                ks.sign_batch_root_with(
                    &handle,
                    suite,
                    Some(&pinned),
                    purpose,
                    message,
                    &mut FailingRng,
                ),
                Err(DualSignUnavailable::DrawFailed)
            );
            assert_eq!(
                ks.cached_signing_stats(&handle)
                    .expect("stats")
                    .total_dual_signs(),
                before,
                "failed draws must not increment dual-sign counts"
            );
        }
    }
}
