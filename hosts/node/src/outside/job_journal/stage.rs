//! Protected host staging adapter between an authorized frozen manifest and a local immutable
//! mirror under a caller-owned root directory.

use super::Error;
use core_base::fingerprint::{FileHasher, Fingerprinter};
use core_base::{Id, Purpose};
use core_machine::MachineId;
use core_pack_api::ContentHash;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirBuilder, File, OpenOptions, Permissions};
use std::io::{ErrorKind, Read, Seek, SeekFrom, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, OnceLock};

const STAGE_PIN_PURPOSE: Purpose = Purpose::new("host.job.stage.pin");
const HEX_ID_LEN: usize = 66;
const MIRROR_PREFIX: &str = "m-";
const MIRROR_SUFFIX: &str = "-v1";
const PENDING_PREFIX: &str = ".pub-pending-";
const PENDING_STATE_AWAITING: &[u8; 8] = b"AWAITING";
const PENDING_STATE_ACCEPTED: &[u8; 8] = b"ACCEPTED";
const MIRROR_NAME_LEN: usize =
    MIRROR_PREFIX.len() + HEX_ID_LEN + 1 + HEX_ID_LEN + MIRROR_SUFFIX.len();
const DIR_WRITABLE: u32 = 0o700;
const DIR_IMMUTABLE: u32 = 0o500;
const FILE_WRITABLE: u32 = 0o600;
const FILE_IMMUTABLE: u32 = 0o400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Input {
    pub path: PathBuf,
    pub digest: ContentHash,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub key: Id,
    pub issuer: MachineId,
    pub target: MachineId,
    pub commit: String,
    pub entry: Input,
    pub inputs: Vec<Input>,
    pub cwd: PathBuf,
    pub allowance: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Grants {
    pub execution: bool,
    pub source: bool,
    pub destination: bool,
}

pub trait Host {
    fn grants(&self, request: &Manifest) -> Grants;
    fn code(&self, commit: &str, path: &Path) -> Result<Box<dyn Read>, Error>;
    fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error>;
    /// Acknowledge a new verified publication. A lost acknowledgement is not a new request.
    fn published(&self, mirror: &Path) -> Result<(), Error>;
}

pub fn materialise(root: &Path, m: &Manifest, host: &dyn Host) -> Result<PathBuf, Error> {
    require_grants(host, m)?;
    let plan = ValidatedManifest::build(m)?;
    let (mut locked, state) = prepare_and_lock_key(root, &plan)?;

    let mirror = locked.abs_root().join(&plan.mirror_name);
    let pending = locked.abs_root().join(&plan.pending_name);
    if let Some(pending_ack) = state.warm_pending() {
        locked.disarm_root_guard();
        let session = locked.unlock();
        return finish_warm_path(&session, &mirror, &pending, host, &plan, pending_ack);
    }

    let staged = locked.create_temp_and_unlock()?;

    populate_temp_dir(&staged.temp_guard.path, m, host, &plan)?;
    require_grants(host, m)?;

    match commit_publish_under_dir_lock(staged, &mirror, &pending, &plan)? {
        (session, PublishOutcome::AlreadyWarm { pending_ack }) => {
            finish_warm_path(&session, &mirror, &pending, host, &plan, pending_ack)
        }
        (session, PublishOutcome::Published(writable_pending)) => complete_writable_publication(
            &session,
            &mirror,
            &pending,
            host,
            &plan,
            writable_pending,
        ),
    }
}

fn io(_: std::io::Error) -> Error {
    Error::Io
}

fn require_grants(host: &dyn Host, m: &Manifest) -> Result<(), Error> {
    let grants = host.grants(m);
    if grants.execution && grants.source && grants.destination {
        Ok(())
    } else {
        Err(Error::Authority)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RootState {
    Cold { stale_pending: bool },
    Warm { pending_ack: bool },
}

impl RootState {
    fn warm_pending(self) -> Option<bool> {
        match self {
            Self::Warm { pending_ack } => Some(pending_ack),
            Self::Cold { .. } => None,
        }
    }
}

struct ValidatedManifest {
    key_hex: String,
    pin_hex: String,
    mirror_name: String,
    pending_name: String,
    over_allowance: bool,
    expected_files: BTreeMap<PathBuf, (ContentHash, u64)>,
    expected_dirs: Vec<PathBuf>,
}

impl ValidatedManifest {
    fn build(m: &Manifest) -> Result<Self, Error> {
        if m.commit.trim().is_empty() || m.commit.contains('\0') {
            return Err(Error::Invalid);
        }
        let entry_parts = validate_file_path(&m.entry.path)?;
        let cwd_parts = validate_cwd_path(&m.cwd)?;
        let mut all_file_parts = Vec::with_capacity(1 + m.inputs.len());
        all_file_parts.push(entry_parts);

        let mut total_bytes = m.entry.bytes;
        let mut overflow = false;
        for item in &m.inputs {
            all_file_parts.push(validate_file_path(&item.path)?);
            match total_bytes.checked_add(item.bytes) {
                Some(sum) => total_bytes = sum,
                None => overflow = true,
            }
        }
        check_path_collisions(&mut all_file_parts, &cwd_parts)?;
        let over_allowance = overflow || total_bytes > m.allowance;

        let key_hex = m.key.to_hex();
        let pin_hex = manifest_pin_hex(m);
        let mirror_name = format!("{MIRROR_PREFIX}{key_hex}-{pin_hex}{MIRROR_SUFFIX}");
        let pending_name = format!("{PENDING_PREFIX}{key_hex}-{pin_hex}");

        let mut expected_files = BTreeMap::new();
        let mut dir_set = BTreeSet::new();
        register_file(&mut expected_files, &mut dir_set, &m.entry);
        for item in &m.inputs {
            register_file(&mut expected_files, &mut dir_set, item);
        }
        register_part_prefixes(&mut dir_set, &cwd_parts);

        let mut expected_dirs: Vec<PathBuf> = dir_set.into_iter().collect();
        expected_dirs.sort_by(|a, b| {
            a.components()
                .count()
                .cmp(&b.components().count())
                .then_with(|| a.cmp(b))
        });

        Ok(Self {
            key_hex,
            pin_hex,
            mirror_name,
            pending_name,
            over_allowance,
            expected_files,
            expected_dirs,
        })
    }
}

fn validate_file_path(path: &Path) -> Result<Vec<OsString>, Error> {
    let raw = path.as_os_str().as_bytes();
    if raw.is_empty() {
        return Err(Error::Invalid);
    }
    validate_clean_rel_segments(path, raw)
}

fn validate_cwd_path(path: &Path) -> Result<Vec<OsString>, Error> {
    let raw = path.as_os_str().as_bytes();
    if raw.is_empty() {
        return Ok(Vec::new());
    }
    validate_clean_rel_segments(path, raw)
}

fn validate_clean_rel_segments(path: &Path, raw: &[u8]) -> Result<Vec<OsString>, Error> {
    if path.is_absolute()
        || raw.starts_with(b"/")
        || raw.ends_with(b"/")
        || raw.iter().any(|&b| b < 0x20 || b == 0x7f || b == b'\\')
    {
        return Err(Error::Invalid);
    }
    let mut parts = Vec::new();
    for seg in raw.split(|&b| b == b'/') {
        if seg.is_empty() || seg == b"." || seg == b".." || seg.len() > 255 {
            return Err(Error::Invalid);
        }
        parts.push(OsStr::from_bytes(seg).to_os_string());
    }
    let mut comp_count = 0usize;
    for comp in path.components() {
        match comp {
            Component::Normal(_) => comp_count += 1,
            _ => return Err(Error::Invalid),
        }
    }
    if comp_count != parts.len() {
        return Err(Error::Invalid);
    }
    Ok(parts)
}

fn check_path_collisions(
    file_parts: &mut [Vec<OsString>],
    cwd_parts: &[OsString],
) -> Result<(), Error> {
    file_parts.sort();
    for pair in file_parts.windows(2) {
        if pair[1].starts_with(&pair[0]) {
            return Err(Error::Invalid);
        }
    }
    if !cwd_parts.is_empty() {
        for f in file_parts.iter() {
            if cwd_parts.starts_with(f) {
                return Err(Error::Invalid);
            }
        }
    }
    Ok(())
}

fn manifest_pin_hex(m: &Manifest) -> String {
    let mut fp = Fingerprinter::new(STAGE_PIN_PURPOSE);
    fp.part(&m.key.to_stored());
    fp.part(&m.issuer.id().to_stored());
    fp.part(&m.target.id().to_stored());
    fp.part(m.commit.as_bytes());
    fp.part(m.cwd.as_os_str().as_bytes());
    fp.part(m.entry.path.as_os_str().as_bytes());
    fp.part(&m.entry.digest.0);
    fp.u64(m.entry.bytes);
    fp.u64(m.inputs.len() as u64);
    for item in &m.inputs {
        fp.part(item.path.as_os_str().as_bytes());
        fp.part(&item.digest.0);
        fp.u64(item.bytes);
    }
    fp.finish().to_hex()
}

fn register_file(
    expected_files: &mut BTreeMap<PathBuf, (ContentHash, u64)>,
    dir_set: &mut BTreeSet<PathBuf>,
    item: &Input,
) {
    expected_files.insert(item.path.clone(), (item.digest, item.bytes));
    if let Some(parent) = item.path.parent() {
        let mut current = PathBuf::new();
        for comp in parent.components() {
            current.push(comp);
            dir_set.insert(current.clone());
        }
    }
}

fn register_part_prefixes(dir_set: &mut BTreeSet<PathBuf>, parts: &[OsString]) {
    let mut current = PathBuf::new();
    for part in parts {
        current.push(part);
        dir_set.insert(current.clone());
    }
}

struct CreatedDir {
    path: PathBuf,
    id: (u64, u64),
}

struct RootGuard {
    created_dirs: Vec<CreatedDir>,
}

impl RootGuard {
    fn none() -> Self {
        Self {
            created_dirs: Vec::new(),
        }
    }

    fn disarm(&mut self) {
        self.created_dirs.clear();
    }

    fn matches_root(&self, abs_root: &Path, root_id: (u64, u64)) -> bool {
        match self.created_dirs.last() {
            Some(deepest) if deepest.path == abs_root => deepest.id == root_id,
            _ => true,
        }
    }

    fn rollback_with_held_lock(&mut self, abs_root: &Path, root_id: (u64, u64), dir_lock: File) {
        let dirs = std::mem::take(&mut self.created_dirs);
        if dirs.is_empty() {
            drop(dir_lock);
            return;
        }
        let mut iter = dirs.into_iter().rev().peekable();
        if iter.peek().is_some_and(|dir| dir.path == abs_root) {
            let deepest = iter.next().expect("peeked deepest created dir");
            let removed = remove_dir_under_held_lock(&deepest, root_id, &dir_lock);
            drop(dir_lock);
            if !removed {
                return;
            }
        } else {
            drop(dir_lock);
        }
        for dir in iter {
            if !lock_and_remove_dir(&dir) {
                break;
            }
        }
    }

    fn rollback_unlocked(&mut self) {
        let dirs = std::mem::take(&mut self.created_dirs);
        for dir in dirs.into_iter().rev() {
            if !lock_and_remove_dir(&dir) {
                break;
            }
        }
    }
}

impl Drop for RootGuard {
    fn drop(&mut self) {
        self.rollback_unlocked();
    }
}

fn dir_is_empty(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_none(),
        Err(_) => false,
    }
}

fn remove_dir_under_held_lock(dir: &CreatedDir, root_id: (u64, u64), dir_lock: &File) -> bool {
    if dir.id != root_id {
        return false;
    }
    let Ok(Some(cur_id)) = verify_locked_dir(&dir.path, dir_lock) else {
        return false;
    };
    if cur_id != dir.id || !dir_is_empty(&dir.path) {
        return false;
    }
    fs::remove_dir(&dir.path).is_ok()
}

fn lock_and_remove_dir(dir: &CreatedDir) -> bool {
    if !matches!(check_component_dir(&dir.path), Ok(true)) {
        return false;
    }
    let Ok(Some(dir_lock)) = lock_directory_if_present(&dir.path) else {
        return false;
    };
    let Ok(Some(cur_id)) = verify_locked_dir(&dir.path, &dir_lock) else {
        return false;
    };
    if cur_id != dir.id || !dir_is_empty(&dir.path) {
        return false;
    }
    fs::remove_dir(&dir.path).is_ok()
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct KeyLockId {
    dev: u64,
    ino: u64,
    key_hex: String,
}

struct KeyLockSlot {
    locked: bool,
    refs: usize,
    cv: Arc<Condvar>,
}

struct KeyLockGuard {
    id: KeyLockId,
}

static KEY_LOCKS: OnceLock<Mutex<BTreeMap<KeyLockId, KeyLockSlot>>> = OnceLock::new();

fn key_locks() -> &'static Mutex<BTreeMap<KeyLockId, KeyLockSlot>> {
    KEY_LOCKS.get_or_init(|| Mutex::new(BTreeMap::new()))
}

fn acquire_key_lock(id: KeyLockId) -> KeyLockGuard {
    let mut table = key_locks().lock().unwrap_or_else(|e| e.into_inner());
    let cv = {
        let slot = table.entry(id.clone()).or_insert_with(|| KeyLockSlot {
            locked: false,
            refs: 0,
            cv: Arc::new(Condvar::new()),
        });
        slot.refs += 1;
        Arc::clone(&slot.cv)
    };
    while table.get(&id).is_some_and(|slot| slot.locked) {
        table = cv.wait(table).unwrap_or_else(|e| e.into_inner());
    }
    if let Some(slot) = table.get_mut(&id) {
        slot.locked = true;
    }
    KeyLockGuard { id }
}

impl Drop for KeyLockGuard {
    fn drop(&mut self) {
        let mut table = key_locks().lock().unwrap_or_else(|e| e.into_inner());
        let notify = if let Some(slot) = table.get_mut(&self.id) {
            slot.locked = false;
            slot.refs -= 1;
            if slot.refs == 0 {
                table.remove(&self.id);
                None
            } else {
                Some(Arc::clone(&slot.cv))
            }
        } else {
            None
        };
        drop(table);
        if let Some(cv) = notify {
            cv.notify_one();
        }
    }
}

struct KeySession {
    abs_root: PathBuf,
    root_id: (u64, u64),
    root_guard: RootGuard,
    _key_lock: KeyLockGuard,
}

struct LockedKeySession {
    dir_lock: Option<File>,
    session: Option<KeySession>,
}

impl LockedKeySession {
    fn from_parts(session: KeySession, dir_lock: File) -> Self {
        Self {
            dir_lock: Some(dir_lock),
            session: Some(session),
        }
    }

    fn abs_root(&self) -> &Path {
        &self
            .session
            .as_ref()
            .expect("locked session active")
            .abs_root
    }

    fn dir_lock(&self) -> &File {
        self.dir_lock.as_ref().expect("locked session active")
    }

    fn disarm_root_guard(&mut self) {
        self.session
            .as_mut()
            .expect("locked session active")
            .root_guard
            .disarm();
    }

    fn unlock(mut self) -> KeySession {
        drop(self.dir_lock.take());
        self.session.take().expect("locked session active")
    }

    fn create_temp_and_unlock(self) -> Result<StagedWork, Error> {
        let temp_guard = create_temp_dir(self.abs_root())?;
        let session = self.unlock();
        Ok(StagedWork {
            temp_guard,
            session,
        })
    }
}

impl Drop for LockedKeySession {
    fn drop(&mut self) {
        if let (Some(mut session), Some(dir_lock)) = (self.session.take(), self.dir_lock.take()) {
            session.root_guard.rollback_with_held_lock(
                &session.abs_root,
                session.root_id,
                dir_lock,
            );
            drop(session);
        }
    }
}

// Field order is load-bearing: `temp_guard` drops before `session` so `.stage-*` is removed
// before `RootGuard` rolls back a newly created root under `dir_lock`.
struct StagedWork {
    temp_guard: TempGuard,
    session: KeySession,
}

impl StagedWork {
    fn lock_verified_dir(self) -> Result<LockedStagedWork, Error> {
        let dir_lock = lock_verified_session_dir(&self.session)?;
        Ok(LockedStagedWork {
            temp_guard: self.temp_guard,
            locked: LockedKeySession::from_parts(self.session, dir_lock),
        })
    }
}

// Field order is load-bearing: `temp_guard` drops before `locked` so `.stage-*` is removed
// before `LockedKeySession::drop` rolls back `RootGuard` under the held `dir_lock`.
struct LockedStagedWork {
    temp_guard: TempGuard,
    locked: LockedKeySession,
}

enum CreateOutcome {
    Ready(RootGuard),
    Retry,
}

fn prepare_and_lock_key(
    root: &Path,
    plan: &ValidatedManifest,
) -> Result<(LockedKeySession, RootState), Error> {
    let raw = root.as_os_str().as_bytes();
    if raw.is_empty() || raw.contains(&0) {
        return Err(Error::Invalid);
    }
    for _ in 0..16 {
        let (abs_root, to_create) = inspect_root_components(root)?;
        if !to_create.is_empty() && plan.over_allowance {
            return Err(Error::Pin);
        }
        let mut root_guard = match prepare_root_dirs(&to_create)? {
            CreateOutcome::Ready(guard) => guard,
            CreateOutcome::Retry => continue,
        };
        let root_id = {
            let Some(dir_lock) = lock_directory_if_present(&abs_root)? else {
                continue;
            };
            let Some(root_id) = verify_locked_dir(&abs_root, &dir_lock)? else {
                root_guard.disarm();
                continue;
            };
            root_id
        };
        if !root_guard.matches_root(&abs_root, root_id) {
            root_guard.disarm();
        }
        let key_lock = acquire_key_lock(KeyLockId {
            dev: root_id.0,
            ino: root_id.1,
            key_hex: plan.key_hex.clone(),
        });
        let Some(dir_lock) = lock_directory_if_present(&abs_root)? else {
            continue;
        };
        let Some(cur_root_id) = verify_locked_dir(&abs_root, &dir_lock)? else {
            root_guard.disarm();
            continue;
        };
        if cur_root_id != root_id {
            root_guard.disarm();
            continue;
        }
        let mut locked = LockedKeySession::from_parts(
            KeySession {
                abs_root,
                root_id,
                root_guard,
                _key_lock: key_lock,
            },
            dir_lock,
        );
        let state = match scan_root(locked.abs_root(), plan) {
            Ok(state) => state,
            Err(Error::Conflict) => {
                locked.disarm_root_guard();
                return Err(Error::Conflict);
            }
            Err(err) => return Err(err),
        };
        if plan.over_allowance {
            return Err(Error::Pin);
        }
        return Ok((locked, state));
    }
    Err(Error::Io)
}

fn lock_verified_session_dir(session: &KeySession) -> Result<File, Error> {
    let Some(dir_lock) = lock_directory_if_present(&session.abs_root)? else {
        return Err(Error::Io);
    };
    let Some(cur_root_id) = verify_locked_dir(&session.abs_root, &dir_lock)? else {
        return Err(Error::Io);
    };
    if cur_root_id != session.root_id {
        return Err(Error::Io);
    }
    Ok(dir_lock)
}

fn check_component_dir(path: &Path) -> Result<bool, Error> {
    match fs::symlink_metadata(path) {
        Ok(meta) => {
            if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                Err(Error::Invalid)
            } else {
                Ok(true)
            }
        }
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(_) => Err(Error::Io),
    }
}

fn inspect_root_components(root: &Path) -> Result<(PathBuf, Vec<PathBuf>), Error> {
    let full = if root.is_absolute() {
        root.to_path_buf()
    } else {
        std::env::current_dir().map_err(io)?.join(root)
    };
    let mut cur = PathBuf::new();
    let mut to_create = Vec::new();
    let mut missing_started = false;
    for comp in full.components() {
        match comp {
            Component::Prefix(p) => cur.push(p.as_os_str()),
            Component::RootDir => {
                cur.push(Component::RootDir);
                if !check_component_dir(&cur)? {
                    return Err(Error::Io);
                }
            }
            Component::CurDir => {
                if missing_started {
                    return Err(Error::Invalid);
                }
            }
            Component::ParentDir => {
                if missing_started {
                    return Err(Error::Invalid);
                }
                cur.pop();
            }
            Component::Normal(seg) => {
                cur.push(seg);
                if missing_started || !check_component_dir(&cur)? {
                    missing_started = true;
                    to_create.push(cur.clone());
                }
            }
        }
    }
    if cur.as_os_str().is_empty() {
        return Err(Error::Invalid);
    }
    Ok((cur, to_create))
}

fn prepare_root_dirs(to_create: &[PathBuf]) -> Result<CreateOutcome, Error> {
    let mut guard = RootGuard::none();
    for dir in to_create {
        match DirBuilder::new().mode(DIR_WRITABLE).create(dir) {
            Ok(()) => {
                let meta = match fs::symlink_metadata(dir) {
                    Ok(meta) => meta,
                    Err(err) if err.kind() == ErrorKind::NotFound => {
                        return Ok(CreateOutcome::Retry);
                    }
                    Err(err) => return Err(io(err)),
                };
                if meta.file_type().is_symlink() || !meta.file_type().is_dir() {
                    return Err(Error::Invalid);
                }
                guard.created_dirs.push(CreatedDir {
                    path: dir.clone(),
                    id: (meta.dev(), meta.ino()),
                });
            }
            Err(err) if err.kind() == ErrorKind::AlreadyExists => {
                if !check_component_dir(dir)? {
                    return Ok(CreateOutcome::Retry);
                }
            }
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(CreateOutcome::Retry),
            Err(err) => return Err(io(err)),
        }
    }
    Ok(CreateOutcome::Ready(guard))
}

fn lock_directory_if_present(dir: &Path) -> Result<Option<File>, Error> {
    let file = match File::open(dir) {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(io(err)),
    };
    file.lock().map_err(io)?;
    Ok(Some(file))
}

fn verify_locked_dir(abs_root: &Path, dir_lock: &File) -> Result<Option<(u64, u64)>, Error> {
    let mut cur = PathBuf::new();
    for comp in abs_root.components() {
        match comp {
            Component::Prefix(p) => cur.push(p.as_os_str()),
            Component::RootDir => {
                cur.push(Component::RootDir);
                if !check_component_dir(&cur)? {
                    return Ok(None);
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                if !check_component_dir(&cur)? {
                    return Ok(None);
                }
            }
            _ => return Err(Error::Invalid),
        }
    }
    let path_meta = match fs::symlink_metadata(abs_root) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        Err(_) => return Err(Error::Io),
    };
    if path_meta.file_type().is_symlink() || !path_meta.file_type().is_dir() {
        return Err(Error::Invalid);
    }
    let opened = dir_lock.metadata().map_err(io)?;
    if !opened.is_dir() {
        return Err(Error::Invalid);
    }
    if opened.dev() == path_meta.dev() && opened.ino() == path_meta.ino() {
        Ok(Some((opened.dev(), opened.ino())))
    } else {
        Ok(None)
    }
}

fn parse_mirror_name(name: &str) -> Option<(&str, &str)> {
    if name.len() != MIRROR_NAME_LEN {
        return None;
    }
    let body = name
        .strip_prefix(MIRROR_PREFIX)?
        .strip_suffix(MIRROR_SUFFIX)?;
    let bytes = body.as_bytes();
    if bytes.get(HEX_ID_LEN) != Some(&b'-') {
        return None;
    }
    let key = &body[..HEX_ID_LEN];
    let pin = &body[HEX_ID_LEN + 1..];
    if is_lower_hex(key) && is_lower_hex(pin) {
        Some((key, pin))
    } else {
        None
    }
}

fn is_lower_hex(s: &str) -> bool {
    s.bytes()
        .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn scan_root(abs_root: &Path, plan: &ValidatedManifest) -> Result<RootState, Error> {
    let mut found_exact = false;
    let mut found_pending = false;
    for entry in fs::read_dir(abs_root).map_err(io)? {
        let entry = entry.map_err(io)?;
        let file_name = entry.file_name();
        let Some(name) = file_name.to_str() else {
            continue;
        };
        if name == plan.pending_name {
            let ft = entry.file_type().map_err(io)?;
            if ft.is_symlink() || !ft.is_file() {
                return Err(Error::Pin);
            }
            found_pending = true;
            continue;
        }
        let Some((entry_key, entry_pin)) = parse_mirror_name(name) else {
            continue;
        };
        if entry_key != plan.key_hex {
            continue;
        }
        if entry.file_type().map_err(io)?.is_symlink() {
            return Err(Error::Pin);
        }
        if entry_pin != plan.pin_hex {
            return Err(Error::Conflict);
        }
        found_exact = true;
    }
    if found_exact {
        Ok(RootState::Warm {
            pending_ack: found_pending,
        })
    } else {
        Ok(RootState::Cold {
            stale_pending: found_pending,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PendingState {
    AwaitingAcceptance,
    AcceptedAwaitingCleanup,
}

struct WritablePending {
    file: File,
    dev: u64,
    ino: u64,
}

impl WritablePending {
    fn mark_accepted(mut self) -> Result<AcceptedPending, Error> {
        self.file.seek(SeekFrom::Start(0)).map_err(io)?;
        self.file.write_all(PENDING_STATE_ACCEPTED).map_err(io)?;
        self.file
            .set_len(PENDING_STATE_ACCEPTED.len() as u64)
            .map_err(io)?;
        self.file.sync_all().map_err(io)?;
        Ok(AcceptedPending {
            _file: self.file,
            dev: self.dev,
            ino: self.ino,
        })
    }
}

struct AcceptedPending {
    _file: File,
    dev: u64,
    ino: u64,
}

enum LockedPending {
    Awaiting(WritablePending),
    ReadOnlyAwaiting { file: File },
    Accepted(AcceptedPending),
}

enum PendingOpen {
    Locked(LockedPending),
    Vanished,
    Retry,
}

enum PublishOutcome {
    AlreadyWarm { pending_ack: bool },
    Published(WritablePending),
}

struct PendingGuard {
    path: PathBuf,
    armed: bool,
}

impl PendingGuard {
    fn armed(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for PendingGuard {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

fn commit_publish_under_dir_lock(
    staged: StagedWork,
    mirror: &Path,
    pending: &Path,
    plan: &ValidatedManifest,
) -> Result<(KeySession, PublishOutcome), Error> {
    let mut locked_staged = staged.lock_verified_dir()?;
    let state = match scan_root(locked_staged.locked.abs_root(), plan) {
        Ok(state) => state,
        Err(Error::Conflict) => {
            locked_staged.locked.disarm_root_guard();
            return Err(Error::Conflict);
        }
        Err(err) => return Err(err),
    };
    let stale_pending = match state {
        RootState::Warm { pending_ack } => {
            locked_staged.locked.disarm_root_guard();
            let LockedStagedWork { temp_guard, locked } = locked_staged;
            drop(temp_guard);
            let session = locked.unlock();
            return Ok((session, PublishOutcome::AlreadyWarm { pending_ack }));
        }
        RootState::Cold { stale_pending } => stale_pending,
    };
    if let Err(err) = ensure_absent(mirror) {
        if err == Error::Conflict {
            locked_staged.locked.disarm_root_guard();
        }
        return Err(err);
    }
    let (mut pending_guard, writable) =
        create_pending_ack_locked(locked_staged.locked.dir_lock(), pending, stale_pending)?;
    fs::rename(&locked_staged.temp_guard.path, mirror).map_err(io)?;
    locked_staged.temp_guard.disarm();
    locked_staged.locked.disarm_root_guard();
    pending_guard.disarm();
    locked_staged.locked.dir_lock().sync_all().map_err(io)?;
    let LockedStagedWork { temp_guard, locked } = locked_staged;
    drop(temp_guard);
    let session = locked.unlock();
    Ok((session, PublishOutcome::Published(writable)))
}

fn finish_warm_path(
    session: &KeySession,
    mirror: &Path,
    pending: &Path,
    host: &dyn Host,
    plan: &ValidatedManifest,
    pending_ack: bool,
) -> Result<PathBuf, Error> {
    if !pending_ack {
        verify_published_tree(mirror, &plan.expected_files, &plan.expected_dirs)?;
        return Ok(mirror.to_path_buf());
    }
    finish_warm_pending(session, mirror, pending, host, plan)
}

fn finish_warm_pending(
    session: &KeySession,
    mirror: &Path,
    pending: &Path,
    host: &dyn Host,
    plan: &ValidatedManifest,
) -> Result<PathBuf, Error> {
    for _ in 0..8 {
        match open_and_lock_existing_pending(pending)? {
            PendingOpen::Retry => continue,
            PendingOpen::Vanished => {
                let state = {
                    let _dir_lock = lock_verified_session_dir(session)?;
                    scan_root(&session.abs_root, plan)?
                };
                match state {
                    RootState::Warm { pending_ack: false } => {
                        verify_published_tree(mirror, &plan.expected_files, &plan.expected_dirs)?;
                        return Ok(mirror.to_path_buf());
                    }
                    RootState::Warm { pending_ack: true } => continue,
                    RootState::Cold { .. } => return Err(Error::Io),
                }
            }
            PendingOpen::Locked(LockedPending::Awaiting(writable)) => {
                return complete_writable_publication(
                    session, mirror, pending, host, plan, writable,
                );
            }
            PendingOpen::Locked(LockedPending::Accepted(accepted)) => {
                verify_published_tree(mirror, &plan.expected_files, &plan.expected_dirs)?;
                clear_pending_ack(session, pending, &accepted)?;
                return Ok(mirror.to_path_buf());
            }
            PendingOpen::Locked(LockedPending::ReadOnlyAwaiting { file }) => {
                verify_published_tree(mirror, &plan.expected_files, &plan.expected_dirs)?;
                file.set_permissions(Permissions::from_mode(FILE_WRITABLE))
                    .map_err(io)?;
                drop(file);
                continue;
            }
        }
    }
    Err(Error::Io)
}

fn complete_writable_publication(
    session: &KeySession,
    mirror: &Path,
    pending: &Path,
    host: &dyn Host,
    plan: &ValidatedManifest,
    writable: WritablePending,
) -> Result<PathBuf, Error> {
    verify_published_tree(mirror, &plan.expected_files, &plan.expected_dirs)?;
    host.published(mirror)?;
    let accepted = writable.mark_accepted()?;
    clear_pending_ack(session, pending, &accepted)?;
    Ok(mirror.to_path_buf())
}

fn read_pending_state(file: &mut File) -> Result<PendingState, Error> {
    file.seek(SeekFrom::Start(0)).map_err(io)?;
    let mut buf = [0u8; 16];
    let mut len = 0usize;
    while len < buf.len() {
        let n = read_retry(file, &mut buf[len..])?;
        if n == 0 {
            break;
        }
        len += n;
    }
    match &buf[..len] {
        b"ACCEPTED" => Ok(PendingState::AcceptedAwaitingCleanup),
        b"AWAITING" | b"" => Ok(PendingState::AwaitingAcceptance),
        _ => Err(Error::Pin),
    }
}

fn open_and_lock_existing_pending(pending: &Path) -> Result<PendingOpen, Error> {
    let meta = match fs::symlink_metadata(pending) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(PendingOpen::Vanished),
        Err(err) => return Err(io(err)),
    };
    if meta.file_type().is_symlink() || !meta.file_type().is_file() || meta.nlink() != 1 {
        return Err(Error::Pin);
    }
    let (mut file, writable) = match OpenOptions::new().read(true).write(true).open(pending) {
        Ok(file) => (file, true),
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(PendingOpen::Vanished),
        Err(err) if err.kind() == ErrorKind::PermissionDenied => match File::open(pending) {
            Ok(file) => (file, false),
            Err(err) if err.kind() == ErrorKind::NotFound => return Ok(PendingOpen::Vanished),
            Err(err) => return Err(io(err)),
        },
        Err(err) => return Err(io(err)),
    };
    file.lock().map_err(io)?;
    let cur_meta = match fs::symlink_metadata(pending) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(PendingOpen::Vanished),
        Err(err) => return Err(io(err)),
    };
    if cur_meta.file_type().is_symlink() || !cur_meta.file_type().is_file() || cur_meta.nlink() != 1
    {
        return Err(Error::Pin);
    }
    let opened = file.metadata().map_err(io)?;
    if !opened.is_file() || opened.nlink() != 1 {
        return Err(Error::Pin);
    }
    if opened.dev() != cur_meta.dev() || opened.ino() != cur_meta.ino() {
        return Ok(PendingOpen::Retry);
    }
    let state = read_pending_state(&mut file)?;
    let locked = match (state, writable) {
        (PendingState::AcceptedAwaitingCleanup, _) => LockedPending::Accepted(AcceptedPending {
            _file: file,
            dev: opened.dev(),
            ino: opened.ino(),
        }),
        (PendingState::AwaitingAcceptance, true) => LockedPending::Awaiting(WritablePending {
            file,
            dev: opened.dev(),
            ino: opened.ino(),
        }),
        (PendingState::AwaitingAcceptance, false) => LockedPending::ReadOnlyAwaiting { file },
    };
    Ok(PendingOpen::Locked(locked))
}

fn create_pending_ack_locked(
    dir_lock: &File,
    pending: &Path,
    stale_pending: bool,
) -> Result<(PendingGuard, WritablePending), Error> {
    if stale_pending {
        let meta = fs::symlink_metadata(pending).map_err(io)?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() || meta.nlink() != 1 {
            return Err(Error::Pin);
        }
        fs::remove_file(pending).map_err(io)?;
    }
    let mut file = match OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .mode(FILE_WRITABLE)
        .open(pending)
    {
        Ok(file) => file,
        Err(err) if err.kind() == ErrorKind::AlreadyExists => {
            let meta = fs::symlink_metadata(pending).map_err(io)?;
            if meta.file_type().is_symlink() || !meta.file_type().is_file() {
                return Err(Error::Pin);
            }
            return Err(Error::Io);
        }
        Err(err) => return Err(io(err)),
    };
    let guard = PendingGuard::armed(pending.to_path_buf());
    file.try_lock().map_err(|_| Error::Io)?;
    file.write_all(PENDING_STATE_AWAITING).map_err(io)?;
    file.sync_all().map_err(io)?;
    dir_lock.sync_all().map_err(io)?;
    let opened = file.metadata().map_err(io)?;
    Ok((
        guard,
        WritablePending {
            file,
            dev: opened.dev(),
            ino: opened.ino(),
        },
    ))
}

fn clear_pending_ack(
    session: &KeySession,
    pending: &Path,
    accepted: &AcceptedPending,
) -> Result<(), Error> {
    let dir_lock = lock_verified_session_dir(session)?;
    let meta = fs::symlink_metadata(pending).map_err(io)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(Error::Pin);
    }
    if meta.dev() != accepted.dev || meta.ino() != accepted.ino {
        return Err(Error::Io);
    }
    fs::remove_file(pending).map_err(io)?;
    dir_lock.sync_all().map_err(io)?;
    Ok(())
}

struct TempGuard {
    path: PathBuf,
    armed: bool,
}

impl TempGuard {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarm(&mut self) {
        self.armed = false;
    }
}

impl Drop for TempGuard {
    fn drop(&mut self) {
        if self.armed {
            make_dirs_writable(&self.path);
            let _ = fs::remove_dir_all(&self.path);
        }
    }
}

fn make_dirs_writable(dir: &Path) {
    let _ = fs::set_permissions(dir, Permissions::from_mode(DIR_WRITABLE));
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if fs::symlink_metadata(&path).is_ok_and(|m| m.file_type().is_dir()) {
                make_dirs_writable(&path);
            }
        }
    }
}

fn create_temp_dir(abs_root: &Path) -> Result<TempGuard, Error> {
    let mut nonce = [0u8; 16];
    getrandom::getrandom(&mut nonce).map_err(|_| Error::Io)?;
    let path = abs_root.join(format!(".stage-{}", core_base::hex::encode(&nonce)));
    DirBuilder::new()
        .mode(DIR_WRITABLE)
        .create(&path)
        .map_err(io)?;
    Ok(TempGuard::new(path))
}

fn populate_temp_dir(
    dir: &Path,
    m: &Manifest,
    host: &dyn Host,
    plan: &ValidatedManifest,
) -> Result<(), Error> {
    for rel_dir in &plan.expected_dirs {
        DirBuilder::new()
            .mode(DIR_WRITABLE)
            .create(dir.join(rel_dir))
            .map_err(io)?;
    }

    let mut entry_reader = host.code(&m.commit, &m.entry.path)?;
    stage_file(
        &dir.join(&m.entry.path),
        entry_reader.as_mut(),
        m.entry.bytes,
        m.entry.digest,
        FILE_IMMUTABLE,
    )?;

    for item in &m.inputs {
        require_grants(host, m)?;
        let mut reader = host.data(item.digest)?;
        stage_file(
            &dir.join(&item.path),
            reader.as_mut(),
            item.bytes,
            item.digest,
            FILE_IMMUTABLE,
        )?;
    }

    for rel_dir in plan.expected_dirs.iter().rev() {
        fs::set_permissions(dir.join(rel_dir), Permissions::from_mode(DIR_IMMUTABLE))
            .map_err(io)?;
    }
    fs::set_permissions(dir, Permissions::from_mode(DIR_IMMUTABLE)).map_err(io)?;
    Ok(())
}

fn read_retry(reader: &mut dyn Read, buf: &mut [u8]) -> Result<usize, Error> {
    loop {
        match reader.read(buf) {
            Ok(n) => return Ok(n),
            Err(err) if err.kind() == ErrorKind::Interrupted => continue,
            Err(_) => return Err(Error::Io),
        }
    }
}

fn stage_file(
    dest: &Path,
    reader: &mut dyn Read,
    want_bytes: u64,
    want_digest: ContentHash,
    final_mode: u32,
) -> Result<(), Error> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_WRITABLE)
        .open(dest)
        .map_err(io)?;
    let mut hasher = FileHasher::new();
    let mut written: u64 = 0;
    let mut buf = [0u8; 8192];
    loop {
        let remaining = want_bytes - written;
        let max_read = if remaining >= buf.len() as u64 {
            buf.len()
        } else {
            (remaining as usize) + 1
        };
        let n = read_retry(reader, &mut buf[..max_read])?;
        if n == 0 {
            break;
        }
        if (n as u64) > remaining {
            return Err(Error::Pin);
        }
        file.write_all(&buf[..n]).map_err(io)?;
        hasher.update(&buf[..n]);
        written += n as u64;
    }
    if written != want_bytes || ContentHash(hasher.finish()) != want_digest {
        return Err(Error::Pin);
    }
    file.sync_all().map_err(io)?;
    file.set_permissions(Permissions::from_mode(final_mode))
        .map_err(io)?;
    Ok(())
}

fn ensure_absent(path: &Path) -> Result<(), Error> {
    match fs::symlink_metadata(path) {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Ok(_) => Err(Error::Conflict),
        Err(_) => Err(Error::Io),
    }
}

fn verify_published_tree(
    mirror: &Path,
    expected_files: &BTreeMap<PathBuf, (ContentHash, u64)>,
    expected_dirs: &[PathBuf],
) -> Result<(), Error> {
    let root_meta = fs::symlink_metadata(mirror).map_err(io)?;
    if root_meta.file_type().is_symlink() || !root_meta.file_type().is_dir() {
        return Err(Error::Pin);
    }
    if !root_meta.permissions().readonly() {
        return Err(Error::Pin);
    }
    let expected_dir_set: BTreeSet<&Path> = expected_dirs.iter().map(PathBuf::as_path).collect();
    let mut seen_files = BTreeSet::new();
    let mut seen_dirs = BTreeSet::new();
    walk_verify(
        mirror,
        Path::new(""),
        expected_files,
        &expected_dir_set,
        &mut seen_files,
        &mut seen_dirs,
    )?;
    if seen_files.len() != expected_files.len() || seen_dirs.len() != expected_dir_set.len() {
        return Err(Error::Pin);
    }
    Ok(())
}

fn walk_verify(
    base: &Path,
    rel: &Path,
    expected_files: &BTreeMap<PathBuf, (ContentHash, u64)>,
    expected_dirs: &BTreeSet<&Path>,
    seen_files: &mut BTreeSet<PathBuf>,
    seen_dirs: &mut BTreeSet<PathBuf>,
) -> Result<(), Error> {
    let current = if rel.as_os_str().is_empty() {
        base.to_path_buf()
    } else {
        base.join(rel)
    };
    for entry in fs::read_dir(&current).map_err(io)? {
        let entry = entry.map_err(io)?;
        let child_rel = if rel.as_os_str().is_empty() {
            PathBuf::from(entry.file_name())
        } else {
            rel.join(entry.file_name())
        };
        let child_abs = base.join(&child_rel);
        let meta = fs::symlink_metadata(&child_abs).map_err(io)?;
        let ft = meta.file_type();
        if ft.is_symlink() {
            return Err(Error::Pin);
        }
        if ft.is_dir() {
            if !expected_dirs.contains(child_rel.as_path()) || !meta.permissions().readonly() {
                return Err(Error::Pin);
            }
            seen_dirs.insert(child_rel.clone());
            walk_verify(
                base,
                &child_rel,
                expected_files,
                expected_dirs,
                seen_files,
                seen_dirs,
            )?;
        } else if ft.is_file() {
            let Some(&(want_digest, want_bytes)) = expected_files.get(&child_rel) else {
                return Err(Error::Pin);
            };
            verify_regular_file(&child_abs, &meta, want_bytes, want_digest)?;
            seen_files.insert(child_rel);
        } else {
            return Err(Error::Invalid);
        }
    }
    Ok(())
}

fn verify_regular_file(
    path: &Path,
    meta: &fs::Metadata,
    want_bytes: u64,
    want_digest: ContentHash,
) -> Result<(), Error> {
    if meta.nlink() != 1 {
        return Err(Error::Pin);
    }
    if !meta.permissions().readonly() || meta.len() != want_bytes {
        return Err(Error::Pin);
    }
    let mut file = File::open(path).map_err(io)?;
    let opened = file.metadata().map_err(io)?;
    if opened.dev() != meta.dev()
        || opened.ino() != meta.ino()
        || !opened.is_file()
        || opened.nlink() != 1
    {
        return Err(Error::Invalid);
    }
    if !opened.permissions().readonly() || opened.len() != want_bytes {
        return Err(Error::Pin);
    }
    verify_stream_digest(&mut file, want_bytes, want_digest)
}

fn verify_stream_digest(
    reader: &mut dyn Read,
    want_bytes: u64,
    want_digest: ContentHash,
) -> Result<(), Error> {
    let mut hasher = FileHasher::new();
    let mut read_total: u64 = 0;
    let mut buf = [0u8; 8192];
    loop {
        let remaining = want_bytes - read_total;
        let max_read = if remaining >= buf.len() as u64 {
            buf.len()
        } else {
            (remaining as usize) + 1
        };
        let n = read_retry(reader, &mut buf[..max_read])?;
        if n == 0 {
            break;
        }
        if (n as u64) > remaining {
            return Err(Error::Pin);
        }
        hasher.update(&buf[..n]);
        read_total += n as u64;
    }
    if read_total != want_bytes || ContentHash(hasher.finish()) != want_digest {
        return Err(Error::Pin);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;
    use std::cell::Cell;
    use std::io::Cursor;

    #[derive(Clone, Debug, PartialEq, Eq)]
    enum SnapKind {
        Dir,
        File(Vec<u8>),
        Symlink(PathBuf),
    }

    #[derive(Clone, Debug, PartialEq, Eq)]
    struct NodeSnap {
        kind: SnapKind,
        mode: u32,
    }

    struct TestDir(tempfile::TempDir);

    impl TestDir {
        fn new() -> Self {
            Self(tempfile::tempdir().unwrap())
        }

        fn path(&self) -> &Path {
            self.0.path()
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            make_dirs_writable(self.0.path());
        }
    }

    fn snapshot_dir(root: &Path) -> BTreeMap<PathBuf, NodeSnap> {
        let mut out = BTreeMap::new();
        record_dir_snap(root, Path::new(""), &mut out);
        out
    }

    fn record_dir_snap(root: &Path, rel: &Path, out: &mut BTreeMap<PathBuf, NodeSnap>) {
        let path = if rel.as_os_str().is_empty() {
            root.to_path_buf()
        } else {
            root.join(rel)
        };
        let meta = fs::symlink_metadata(&path).unwrap();
        let mode = meta.permissions().mode() & 0o7777;
        let ft = meta.file_type();
        if ft.is_symlink() {
            out.insert(
                rel.to_path_buf(),
                NodeSnap {
                    kind: SnapKind::Symlink(fs::read_link(&path).unwrap()),
                    mode,
                },
            );
        } else if ft.is_dir() {
            out.insert(
                rel.to_path_buf(),
                NodeSnap {
                    kind: SnapKind::Dir,
                    mode,
                },
            );
            let mut entries: Vec<_> = fs::read_dir(&path)
                .unwrap()
                .map(|e| e.unwrap().file_name())
                .collect();
            entries.sort();
            for name in entries {
                let child = if rel.as_os_str().is_empty() {
                    PathBuf::from(name)
                } else {
                    rel.join(name)
                };
                record_dir_snap(root, &child, out);
            }
        } else {
            out.insert(
                rel.to_path_buf(),
                NodeSnap {
                    kind: SnapKind::File(fs::read(&path).unwrap()),
                    mode,
                },
            );
        }
    }

    struct CountingHost {
        entry_bytes: Vec<u8>,
        data_bytes: Vec<u8>,
        data_digest: ContentHash,
        code_calls: Cell<usize>,
        data_calls: Cell<usize>,
        published_calls: Cell<usize>,
    }

    impl CountingHost {
        fn new(entry_bytes: &[u8], data_bytes: &[u8]) -> Self {
            Self {
                entry_bytes: entry_bytes.to_vec(),
                data_bytes: data_bytes.to_vec(),
                data_digest: ContentHash::of(data_bytes),
                code_calls: Cell::new(0),
                data_calls: Cell::new(0),
                published_calls: Cell::new(0),
            }
        }

        fn reset(&self) {
            self.code_calls.set(0);
            self.data_calls.set(0);
            self.published_calls.set(0);
        }

        fn total_reads(&self) -> usize {
            self.code_calls.get() + self.data_calls.get()
        }
    }

    impl Host for CountingHost {
        fn grants(&self, _request: &Manifest) -> Grants {
            Grants {
                execution: true,
                source: true,
                destination: true,
            }
        }

        fn code(&self, _commit: &str, _path: &Path) -> Result<Box<dyn Read>, Error> {
            self.code_calls.set(self.code_calls.get() + 1);
            Ok(Box::new(Cursor::new(self.entry_bytes.clone())))
        }

        fn data(&self, digest: ContentHash) -> Result<Box<dyn Read>, Error> {
            self.data_calls.set(self.data_calls.get() + 1);
            if digest == self.data_digest {
                Ok(Box::new(Cursor::new(self.data_bytes.clone())))
            } else {
                Err(Error::Invalid)
            }
        }

        fn published(&self, _mirror: &Path) -> Result<(), Error> {
            self.published_calls.set(self.published_calls.get() + 1);
            Ok(())
        }
    }

    fn sample_fixture() -> (Manifest, CountingHost) {
        let entry_bytes = b"#!/bin/sh\necho ok\n";
        let data_bytes = b"input-payload";
        let entry = Input {
            path: PathBuf::from("code/run.sh"),
            digest: ContentHash::of(entry_bytes),
            bytes: entry_bytes.len() as u64,
        };
        let input = Input {
            path: PathBuf::from("data/in.bin"),
            digest: ContentHash::of(data_bytes),
            bytes: data_bytes.len() as u64,
        };
        let allowance = entry.bytes + input.bytes;
        let manifest = Manifest {
            key: Id::of(Purpose::new("test.stage.prop"), &[b"job-prop"]),
            issuer: MachineId::of(&[b"issuer-prop"]),
            target: MachineId::of(&[b"target-prop"]),
            commit: "commit-prop".to_string(),
            entry,
            inputs: vec![input],
            cwd: PathBuf::from("work"),
            allowance,
        };
        (manifest, CountingHost::new(entry_bytes, data_bytes))
    }

    fn check_materialise_rejected(
        root: &Path,
        m: &Manifest,
        host: &CountingHost,
    ) -> Result<(), TestCaseError> {
        let before = snapshot_dir(root);
        host.reset();
        prop_assert_eq!(materialise(root, m, host), Err(Error::Invalid));
        prop_assert_eq!(host.total_reads(), 0);
        prop_assert_eq!(host.published_calls.get(), 0);
        prop_assert_eq!(snapshot_dir(root), before);
        Ok(())
    }

    proptest! {
        #[test]
        fn raw_traversal_or_dotted_segments_are_always_rejected(
            prefix in "[a-z0-9_-]{0,8}",
            bad in prop_oneof![Just("."), Just("..")],
            suffix in "[a-z0-9_-]{0,8}",
        ) {
            let mut joined = String::new();
            if !prefix.is_empty() {
                joined.push_str(&prefix);
                joined.push('/');
            }
            joined.push_str(bad);
            if !suffix.is_empty() {
                joined.push('/');
                joined.push_str(&suffix);
            }
            let p = Path::new(&joined);
            prop_assert_eq!(validate_file_path(p), Err(Error::Invalid));
            prop_assert_eq!(validate_cwd_path(p), Err(Error::Invalid));

            let root = TestDir::new();
            let (base, host) = sample_fixture();

            let mut bad_entry = base.clone();
            bad_entry.entry.path = PathBuf::from(&joined);
            check_materialise_rejected(root.path(), &bad_entry, &host)?;

            let mut bad_input = base.clone();
            bad_input.inputs[0].path = PathBuf::from(&joined);
            check_materialise_rejected(root.path(), &bad_input, &host)?;

            let mut bad_cwd = base;
            bad_cwd.cwd = PathBuf::from(&joined);
            check_materialise_rejected(root.path(), &bad_cwd, &host)?;
        }

        #[test]
        fn invalid_paths_are_rejected_by_materialise_end_to_end(
            a in "[a-z0-9][a-z0-9_-]{0,8}",
            b in "[a-z0-9][a-z0-9_-]{0,8}",
            kind in 0u8..7u8,
        ) {
            let bad_path = match kind {
                0 => format!("/{a}"),
                1 => format!("{a}/"),
                2 => format!("{a}//{b}"),
                3 => format!("{a}\\{b}"),
                4 => format!("{a}\n{b}"),
                5 => ".".to_string(),
                _ => format!("{a}/../{b}"),
            };
            let root = TestDir::new();
            let (base, host) = sample_fixture();

            let mut bad_entry = base.clone();
            bad_entry.entry.path = PathBuf::from(&bad_path);
            check_materialise_rejected(root.path(), &bad_entry, &host)?;

            let mut bad_input = base.clone();
            bad_input.inputs[0].path = PathBuf::from(&bad_path);
            check_materialise_rejected(root.path(), &bad_input, &host)?;

            let mut bad_cwd = base;
            bad_cwd.cwd = PathBuf::from(&bad_path);
            check_materialise_rejected(root.path(), &bad_cwd, &host)?;
        }

        #[test]
        fn clean_relative_segments_round_trip(
            segs in prop::collection::vec("[a-z0-9][a-z0-9_-]{0,12}", 1..=4),
        ) {
            let joined = segs.join("/");
            let parts = validate_file_path(Path::new(&joined)).unwrap();
            prop_assert_eq!(parts.len(), segs.len());
            for (got, want) in parts.iter().zip(segs.iter()) {
                prop_assert_eq!(got.as_bytes(), want.as_bytes());
            }
        }
    }

    #[test]
    fn empty_cwd_is_allowed_and_dot_cwd_is_rejected() {
        assert_eq!(validate_cwd_path(Path::new("")), Ok(Vec::new()));
        assert_eq!(validate_cwd_path(Path::new(".")), Err(Error::Invalid));

        let ok_root = TestDir::new();
        let (mut m_empty, host_empty) = sample_fixture();
        m_empty.cwd = PathBuf::from("");
        let mirror = materialise(ok_root.path(), &m_empty, &host_empty).unwrap();
        assert!(mirror.is_dir());
        assert_eq!(host_empty.published_calls.get(), 1);

        let bad_root = TestDir::new();
        let (base, host) = sample_fixture();

        let mut dot_cwd = base.clone();
        dot_cwd.cwd = PathBuf::from(".");
        check_materialise_rejected(bad_root.path(), &dot_cwd, &host).unwrap();
        let missing_child = bad_root.path().join("must-not-create");
        let before_missing = snapshot_dir(bad_root.path());
        host.reset();
        assert_eq!(
            materialise(&missing_child, &dot_cwd, &host),
            Err(Error::Invalid)
        );
        assert_eq!(host.total_reads(), 0);
        assert_eq!(host.published_calls.get(), 0);
        assert!(!missing_child.exists());
        assert_eq!(snapshot_dir(bad_root.path()), before_missing);

        let mut dot_entry = base.clone();
        dot_entry.entry.path = PathBuf::from(".");
        check_materialise_rejected(bad_root.path(), &dot_entry, &host).unwrap();

        let mut dot_input = base;
        dot_input.inputs[0].path = PathBuf::from(".");
        check_materialise_rejected(bad_root.path(), &dot_input, &host).unwrap();
    }

    #[test]
    fn locked_session_drop_rolls_back_under_held_dir_lock_without_deadlock() {
        let holder = TestDir::new();
        let nested_parent = holder.path().join("locked-drop-parent");
        let missing_root = nested_parent.join("root");
        let (m, _host) = sample_fixture();
        let plan = ValidatedManifest::build(&m).unwrap();

        let (locked, state) = prepare_and_lock_key(&missing_root, &plan).unwrap();
        assert_eq!(
            state,
            RootState::Cold {
                stale_pending: false
            }
        );
        assert!(missing_root.is_dir());

        let probe = File::open(&missing_root).unwrap();
        assert!(
            probe.try_lock().is_err(),
            "LockedKeySession must hold dir_lock"
        );
        drop(probe);

        drop(locked);
        assert!(!missing_root.exists());
        assert!(!nested_parent.exists());
    }

    #[test]
    fn root_guard_skips_non_empty_or_replaced_dir() {
        let holder = TestDir::new();
        let dir_non_empty = holder.path().join("non-empty-root");
        let CreateOutcome::Ready(guard_non_empty) =
            prepare_root_dirs(std::slice::from_ref(&dir_non_empty)).unwrap()
        else {
            panic!("expected Ready");
        };
        fs::write(dir_non_empty.join("keep"), b"busy").unwrap();
        drop(guard_non_empty);
        assert!(dir_non_empty.is_dir());
        assert!(dir_non_empty.join("keep").is_file());

        let dir_replaced = holder.path().join("replaced-root");
        let CreateOutcome::Ready(guard_replaced) =
            prepare_root_dirs(std::slice::from_ref(&dir_replaced)).unwrap()
        else {
            panic!("expected Ready");
        };
        let old_meta = fs::symlink_metadata(&dir_replaced).unwrap();
        fs::remove_dir(&dir_replaced).unwrap();
        // Create a different directory at another path first, then recreate the target path so
        // the replacement gets a distinct inode if the filesystem immediately reuses freed inodes.
        let decoy = holder.path().join("decoy-inode");
        fs::create_dir(&decoy).unwrap();
        fs::create_dir(&dir_replaced).unwrap();
        let new_meta = fs::symlink_metadata(&dir_replaced).unwrap();
        drop(guard_replaced);
        if (new_meta.dev(), new_meta.ino()) != (old_meta.dev(), old_meta.ino()) {
            assert!(dir_replaced.is_dir());
        }
    }
}
