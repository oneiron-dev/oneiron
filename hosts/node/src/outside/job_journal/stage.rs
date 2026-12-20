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
use std::io::{ErrorKind, Read, Write};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt, PermissionsExt};
use std::path::{Component, Path, PathBuf};

const STAGE_PIN_PURPOSE: Purpose = Purpose::new("host.job.stage.pin");
const HEX_ID_LEN: usize = 66;
const MIRROR_PREFIX: &str = "m-";
const MIRROR_SUFFIX: &str = "-v1";
const PENDING_PREFIX: &str = ".pub-pending-";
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
    let (mut locked, state) = open_or_prepare_root(root, &plan)?;

    let mirror = locked.abs_root.join(&plan.mirror_name);
    let pending = locked.abs_root.join(&plan.pending_name);
    if let Some(pending_ack) = state.warm_pending() {
        locked.root_guard.disarm();
        verify_published_tree(&mirror, &plan.expected_files, &plan.expected_dirs)?;
        if pending_ack {
            host.published(&mirror)?;
            clear_pending_ack_locked(&locked.dir_lock, &pending)?;
        }
        return Ok(mirror);
    }

    let mut temp_guard = stage_into_temp(&locked.abs_root, m, host, &plan)?;
    require_grants(host, m)?;
    ensure_absent(&mirror)?;
    let mut pending_guard =
        record_pending_ack_locked(&locked.dir_lock, &pending, state.has_stale_pending())?;
    fs::rename(&temp_guard.path, &mirror).map_err(io)?;
    temp_guard.disarm();
    locked.root_guard.disarm();
    pending_guard.disarm();
    locked.dir_lock.sync_all().map_err(io)?;

    verify_published_tree(&mirror, &plan.expected_files, &plan.expected_dirs)?;
    host.published(&mirror)?;
    clear_pending_ack_locked(&locked.dir_lock, &pending)?;
    Ok(mirror)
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

    fn has_stale_pending(self) -> bool {
        matches!(
            self,
            Self::Cold {
                stale_pending: true
            }
        )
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

struct RootGuard {
    created_dirs: Vec<PathBuf>,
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
}

impl Drop for RootGuard {
    fn drop(&mut self) {
        for dir in self.created_dirs.iter().rev() {
            let _ = fs::remove_dir(dir);
        }
    }
}

struct LockedRoot {
    root_guard: RootGuard,
    dir_lock: File,
    abs_root: PathBuf,
}

enum CreateOutcome {
    Ready(RootGuard),
    Retry,
}

fn open_or_prepare_root(
    root: &Path,
    plan: &ValidatedManifest,
) -> Result<(LockedRoot, RootState), Error> {
    let raw = root.as_os_str().as_bytes();
    if raw.is_empty() || raw.contains(&0) {
        return Err(Error::Invalid);
    }
    for _ in 0..8 {
        let (abs_root, to_create) = inspect_root_components(root)?;
        if !to_create.is_empty() && plan.over_allowance {
            return Err(Error::Pin);
        }
        let root_guard = match prepare_root_dirs(&to_create)? {
            CreateOutcome::Ready(guard) => guard,
            CreateOutcome::Retry => continue,
        };
        let Some(dir_lock) = lock_directory_if_present(&abs_root)? else {
            continue;
        };
        let mut locked = LockedRoot {
            root_guard,
            dir_lock,
            abs_root,
        };
        if !verify_locked_dir(&locked.abs_root, &locked.dir_lock)? {
            locked.root_guard.disarm();
            continue;
        }
        let state = scan_root_locked(&mut locked, plan)?;
        if plan.over_allowance {
            return Err(Error::Pin);
        }
        return Ok((locked, state));
    }
    Err(Error::Io)
}

fn scan_root_locked(locked: &mut LockedRoot, plan: &ValidatedManifest) -> Result<RootState, Error> {
    match scan_root(&locked.abs_root, plan) {
        Ok(state) => Ok(state),
        Err(Error::Conflict) => {
            locked.root_guard.disarm();
            Err(Error::Conflict)
        }
        Err(err) => Err(err),
    }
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
            Ok(()) => guard.created_dirs.push(dir.clone()),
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

fn verify_locked_dir(abs_root: &Path, dir_lock: &File) -> Result<bool, Error> {
    let mut cur = PathBuf::new();
    for comp in abs_root.components() {
        match comp {
            Component::Prefix(p) => cur.push(p.as_os_str()),
            Component::RootDir => {
                cur.push(Component::RootDir);
                if !check_component_dir(&cur)? {
                    return Ok(false);
                }
            }
            Component::Normal(seg) => {
                cur.push(seg);
                if !check_component_dir(&cur)? {
                    return Ok(false);
                }
            }
            _ => return Err(Error::Invalid),
        }
    }
    let path_meta = match fs::symlink_metadata(abs_root) {
        Ok(meta) => meta,
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(false),
        Err(_) => return Err(Error::Io),
    };
    if path_meta.file_type().is_symlink() || !path_meta.file_type().is_dir() {
        return Err(Error::Invalid);
    }
    let opened = dir_lock.metadata().map_err(io)?;
    if !opened.is_dir() {
        return Err(Error::Invalid);
    }
    Ok(opened.dev() == path_meta.dev() && opened.ino() == path_meta.ino())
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

struct PendingGuard {
    path: PathBuf,
    armed: bool,
}

impl PendingGuard {
    fn armed(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn disarmed() -> Self {
        Self {
            path: PathBuf::new(),
            armed: false,
        }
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

fn record_pending_ack_locked(
    dir_lock: &File,
    pending: &Path,
    stale_pending: bool,
) -> Result<PendingGuard, Error> {
    if stale_pending {
        let meta = fs::symlink_metadata(pending).map_err(io)?;
        if meta.file_type().is_symlink() || !meta.file_type().is_file() {
            return Err(Error::Pin);
        }
        let file = File::open(pending).map_err(io)?;
        file.sync_all().map_err(io)?;
        dir_lock.sync_all().map_err(io)?;
        return Ok(PendingGuard::disarmed());
    }
    let file = match OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(FILE_IMMUTABLE)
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
    file.sync_all().map_err(io)?;
    dir_lock.sync_all().map_err(io)?;
    Ok(guard)
}

fn clear_pending_ack_locked(dir_lock: &File, pending: &Path) -> Result<(), Error> {
    let meta = fs::symlink_metadata(pending).map_err(io)?;
    if meta.file_type().is_symlink() || !meta.file_type().is_file() {
        return Err(Error::Pin);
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

fn stage_into_temp(
    abs_root: &Path,
    m: &Manifest,
    host: &dyn Host,
    plan: &ValidatedManifest,
) -> Result<TempGuard, Error> {
    let guard = create_temp_dir(abs_root)?;
    for rel_dir in &plan.expected_dirs {
        DirBuilder::new()
            .mode(DIR_WRITABLE)
            .create(guard.path.join(rel_dir))
            .map_err(io)?;
    }

    let mut entry_reader = host.code(&m.commit, &m.entry.path)?;
    stage_file(
        &guard.path.join(&m.entry.path),
        entry_reader.as_mut(),
        m.entry.bytes,
        m.entry.digest,
        FILE_IMMUTABLE,
    )?;

    for item in &m.inputs {
        require_grants(host, m)?;
        let mut reader = host.data(item.digest)?;
        stage_file(
            &guard.path.join(&item.path),
            reader.as_mut(),
            item.bytes,
            item.digest,
            FILE_IMMUTABLE,
        )?;
    }

    for rel_dir in plan.expected_dirs.iter().rev() {
        fs::set_permissions(
            guard.path.join(rel_dir),
            Permissions::from_mode(DIR_IMMUTABLE),
        )
        .map_err(io)?;
    }
    fs::set_permissions(&guard.path, Permissions::from_mode(DIR_IMMUTABLE)).map_err(io)?;
    Ok(guard)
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
    }
}
