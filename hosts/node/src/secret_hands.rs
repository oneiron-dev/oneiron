//! The host ends of Secret's two post-commit handovers. No value goes into a Gate answer.

use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::types::Clock;
use core_rows::scope::Moment;
use core_secret::custody::{LendTarget, RevealRecipient, Sandbox};
use core_secret::{LendId, LendRecord, LendState, SecretId, words};
use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use zeroize::Zeroizing;

struct Slot {
    sandbox: Id,
    until: Moment,
    bytes: Zeroizing<Vec<u8>>,
}

struct State {
    clock: Arc<dyn Clock + Send + Sync>,
    lent_root: PathBuf,
    data: PathBuf,
    lends: Mutex<BTreeMap<LendId, Slot>>,
    reveals: Mutex<BTreeMap<(SecretId, u32), Zeroizing<Vec<u8>>>>,
}

/// A handle for the host, not for callers of the Gate. Dropping the last handle wipes the maps.
#[derive(Clone)]
pub struct SecretHands {
    state: Arc<State>,
}

impl fmt::Debug for SecretHands {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretHands(..)")
    }
}

impl SecretHands {
    /// `keys` is this machine's keystore folder, outside the Store and all backups.
    pub fn new(keys: &Path, data: &Path, clock: Arc<dyn Clock + Send + Sync>) -> Self {
        Self {
            state: Arc::new(State {
                clock,
                lent_root: keys.join("lent-secrets"),
                data: data.to_owned(),
                lends: Mutex::default(),
                reveals: Mutex::default(),
            }),
        }
    }

    pub fn sandbox(&self) -> HostSecretSandbox {
        HostSecretSandbox(self.clone())
    }

    pub fn reveal_recipient(&self) -> HostRevealRecipient {
        HostRevealRecipient(Recipient::Once(self.clone()))
    }

    /// No new copy after the cutoff, even if the tick ending the lend has not yet run.
    pub fn read_sandbox_lend(&self, sandbox_id: Id, lend_id: LendId) -> Option<Zeroizing<Vec<u8>>> {
        let now = self.state.clock.now().authority;
        let lends = self.state.lends.lock().unwrap();
        let slot = lends.get(&lend_id)?;
        (slot.sandbox == sandbox_id && now < slot.until).then(|| slot.bytes.clone())
    }

    pub fn drop_sandbox_lend(&self, lend_id: LendId) -> bool {
        self.state.lends.lock().unwrap().remove(&lend_id).is_some()
    }

    pub fn take_revealed(&self, secret: SecretId, version: u32) -> Option<Zeroizing<Vec<u8>>> {
        self.state
            .reveals
            .lock()
            .unwrap()
            .remove(&(secret, version))
    }
}

pub struct HostSecretSandbox(SecretHands);

impl Sandbox for HostSecretSandbox {
    fn take_lent_bytes(&mut self, lend: &LendRecord, bytes: &[u8]) -> Result<(), Refusal> {
        let hands = &self.0;
        if lend.state != LendState::Open || lend.cutoff_passed(hands.state.clock.now().authority) {
            return Err(Refusal::new(words::NO_SANDBOX, "the lend is not open"));
        }
        match &lend.target {
            LendTarget::Sandbox(id) => {
                let slot = Slot {
                    sandbox: *id,
                    until: lend.until,
                    bytes: Zeroizing::new(bytes.to_vec()),
                };
                hands.state.lends.lock().unwrap().insert(lend.id, slot);
                Ok(())
            }
            LendTarget::File(path) => hands
                .state
                .file(path)
                .and_then(|file| file.write(lend.id, bytes))
                .map_err(|_| Refusal::new(words::NO_SANDBOX, "no new private file for this lend")),
        }
    }

    fn cleanup_seen_done(&mut self, lend: &LendRecord) -> bool {
        if lend.state != LendState::Ended {
            return false;
        }
        match &lend.target {
            LendTarget::Sandbox(_) => {
                self.0.drop_sandbox_lend(lend.id);
                true
            }
            LendTarget::File(path) => self.0.state.cleaned(path, lend.id),
        }
    }
}

/// The opener authenticates the recipient. Its refusals, like the host's, must carry no bytes.
pub trait RevealSink: Send + Sync {
    fn receive_reveal(&self, secret: SecretId, version: u32, bytes: &[u8]) -> Result<(), Refusal>;
}

enum Recipient {
    Sink(Arc<dyn RevealSink>),
    Once(SecretHands),
}

/// A sink has no local store, even when it refuses the reveal.
pub struct HostRevealRecipient(Recipient);

impl HostRevealRecipient {
    pub fn with_sink(sink: Arc<dyn RevealSink>) -> Self {
        Self(Recipient::Sink(sink))
    }
}

impl RevealRecipient for HostRevealRecipient {
    fn take_revealed_bytes(
        &mut self,
        secret: SecretId,
        version: u32,
        bytes: &[u8],
    ) -> Result<(), Refusal> {
        match &self.0 {
            Recipient::Sink(sink) => sink.receive_reveal(secret, version, bytes),
            Recipient::Once(hands) => {
                let mut reveals = hands.state.reveals.lock().unwrap();
                reveals.insert((secret, version), Zeroizing::new(bytes.to_vec()));
                Ok(())
            }
        }
    }
}

mod files {
    use super::{LendId, Path, State};
    use rustix::fs::{
        AtFlags, CWD, FileType, Mode, OFlags, XattrFlags, fgetxattr, fsetxattr, fstat, mkdirat,
        openat, statat, unlinkat,
    };
    use rustix::io::Errno;
    use std::ffi::OsStr;
    use std::fs::{self, File};
    use std::io::{self, ErrorKind, Read, Seek, Write};
    use std::os::unix::fs::PermissionsExt;
    use std::path::Component;

    // The Gate commits before handing us the bytes. In particular, a refused create_new can
    // still owe cleanup. Never wipe the earlier occupant, even after a host restart.
    const LEND_ID: &str = "user.oneiron.lend";

    /// A pinned parent and one leaf name. No write or unlink resolves the caller's directory
    /// components a second time.
    pub(super) struct LentFile<'a> {
        dir: File,
        name: &'a OsStr,
    }

    impl State {
        pub(super) fn file<'a>(&self, raw: &'a str) -> io::Result<LentFile<'a>> {
            let path = Path::new(raw);
            let root = std::path::absolute(&self.lent_root)?;
            let parent = path.parent().ok_or(ErrorKind::InvalidInput)?;
            if !path.is_absolute()
                || !parent.starts_with(&root)
                || raw.contains('\0')
                || raw.ends_with('/')
                || raw.ends_with("/.")
                || path.components().any(|part| part == Component::ParentDir)
            {
                return Err(ErrorKind::InvalidInput.into());
            }
            let data = self
                .data
                .canonicalize()
                .map_err(|_| ErrorKind::PermissionDenied)?;
            if root.starts_with(&data) || data.starts_with(&root) {
                return Err(ErrorKind::PermissionDenied.into());
            }
            let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC | OFlags::NOFOLLOW;
            let mut dir = File::from(openat(CWD, "/", flags, Mode::empty())?);
            let mut at = Path::new("/").to_path_buf();
            for part in parent.iter().skip(1) {
                at.push(part);
                if at == root {
                    match mkdirat(&dir, part, Mode::RWXU) {
                        Ok(()) | Err(Errno::EXIST) => {}
                        Err(e) => return Err(e.into()),
                    }
                }
                dir = File::from(openat(&dir, part, flags, Mode::empty())?);
                if at == root {
                    if root.canonicalize()? != root {
                        return Err(ErrorKind::PermissionDenied.into());
                    }
                    if dir.metadata()?.permissions().mode() & 0o7777 != 0o700 {
                        dir.set_permissions(fs::Permissions::from_mode(0o700))?;
                    }
                }
            }
            let name = path.file_name().ok_or(ErrorKind::InvalidInput)?;
            Ok(LentFile { dir, name })
        }

        pub(super) fn cleaned(&self, path: &str, id: LendId) -> bool {
            match self.file(path) {
                Ok(file) => {
                    if file.remove(id).is_err() {
                        return false;
                    }
                }
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(_) => return false,
            }
            matches!(fs::symlink_metadata(path), Err(e) if e.kind() == ErrorKind::NotFound)
        }
    }

    impl LentFile<'_> {
        #[cfg(target_os = "linux")]
        fn create(&self) -> io::Result<File> {
            use std::os::fd::AsRawFd;
            use std::os::unix::fs::OpenOptionsExt;
            let dir = format!("/proc/self/fd/{}", self.dir.as_raw_fd());
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .mode(0o600)
                .custom_flags(libc::O_NOFOLLOW)
                .open(Path::new(&dir).join(self.name))
        }

        #[cfg(not(target_os = "linux"))]
        fn create(&self) -> io::Result<File> {
            // The same exclusive create relative to the pinned parent on hosts without procfs.
            let flags =
                OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
            Ok(File::from(openat(
                &self.dir,
                self.name,
                flags,
                Mode::RUSR | Mode::WUSR,
            )?))
        }

        pub(super) fn write(&self, id: LendId, bytes: &[u8]) -> io::Result<()> {
            let mut file = self.create()?;
            let result = (|| {
                fsetxattr(&file, LEND_ID, &id.0.to_stored(), XattrFlags::CREATE)?;
                file.write_all(bytes)?;
                file.sync_all()
            })();
            if result.is_err() {
                // Even a short write may have left secret bytes.
                let _ = self.wipe_and_unlink(file);
            }
            result
        }

        fn remove(&self, id: LendId) -> io::Result<()> {
            let flags = AtFlags::SYMLINK_NOFOLLOW;
            let stat = match statat(&self.dir, self.name, flags) {
                Err(Errno::NOENT) => return Ok(()),
                stat => stat?,
            };
            if FileType::from_raw_mode(stat.st_mode as _) != FileType::RegularFile {
                return Err(ErrorKind::InvalidInput.into());
            }
            let how = OFlags::WRONLY | OFlags::CLOEXEC | OFlags::NOFOLLOW | OFlags::NONBLOCK;
            let file = File::from(openat(&self.dir, self.name, how, Mode::empty())?);
            let expected = id.0.to_stored();
            let mut tag = expected.map(|_| 0);
            let len = fgetxattr(&file, LEND_ID, &mut tag[..])?;
            if tag[..len] != expected {
                return Err(ErrorKind::PermissionDenied.into());
            }
            self.wipe_and_unlink(file)
        }

        fn wipe_and_unlink(&self, mut file: File) -> io::Result<()> {
            let opened = fstat(&file)?;
            if opened.st_nlink != 1
                || FileType::from_raw_mode(opened.st_mode as _) != FileType::RegularFile
            {
                return Err(ErrorKind::PermissionDenied.into());
            }
            file.rewind()?;
            io::copy(&mut io::repeat(0).take(file.metadata()?.len()), &mut file)?;
            file.sync_all()?;
            let named = statat(&self.dir, self.name, AtFlags::SYMLINK_NOFOLLOW)?;
            if named.st_ino != opened.st_ino || named.st_dev != opened.st_dev {
                return Err(ErrorKind::InvalidData.into());
            }
            unlinkat(&self.dir, self.name, AtFlags::empty())?;
            Ok(())
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_secret::custody::LendBasis;
    use proofs_host::{Machine, host_account};
    use std::fs;
    use std::io::{ErrorKind, Read};
    use std::os::unix::fs::{PermissionsExt, symlink};

    const VALUE: &[u8] = b"only for this recipient";

    fn lend(target: LendTarget) -> LendRecord {
        LendRecord {
            id: LendId::of(&[b"lend"]),
            secret: SecretId::of(&[b"login"]),
            state: LendState::Open,
            version: 1,
            holder: host_account("holder"),
            target,
            until: Moment(5_000),
            basis: LendBasis::OwnerYes(host_account("owner")),
            hold: None,
            renewals: 0,
            ended: None,
            cleaned_up: false,
        }
    }

    #[test]
    fn b5_secret_sandbox_file_confinement_rejects_escape_symlink_and_overwrite() {
        let machine = Machine::new();
        let _host = machine.open();
        let keys = machine.keys();
        let hands = SecretHands::new(&keys, &machine.data(), machine.opening().clock);
        let mut sandbox = hands.sandbox();
        let root = keys.join("lent-secrets");
        let path = root.join("login");
        let file_lend = |p: &Path| lend(LendTarget::File(p.to_str().unwrap().into()));
        let mut record = file_lend(&path);
        assert!(!root.exists());
        sandbox.take_lent_bytes(&record, VALUE).unwrap();
        let mode = |p| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode(&root), mode(&path)), (0o700, 0o600));
        assert!(!sandbox.cleanup_seen_done(&record));

        let outside = machine.data().join("outside");
        let link = root.join("link");
        let ancestor = root.join("ancestor");
        symlink(&outside, &link).unwrap();
        symlink(machine.data(), &ancestor).unwrap();
        for bad in [
            PathBuf::new(),
            PathBuf::from("relative"),
            root.join("bad\0name"),
            root.join("../lent-secrets/other"),
            outside.clone(),
            keys.join("lent-secrets-other/file"),
            ancestor.join("outside"),
            link,
            path.clone(),
        ] {
            let mut other = file_lend(&bad);
            other.id = LendId::of(&[b"other"]);
            let refusal = sandbox
                .take_lent_bytes(&other, b"another login")
                .unwrap_err();
            assert_eq!(refusal.word, words::NO_SANDBOX);
            assert!(!refusal.why.contains("another login"));
            other.state = LendState::Ended;
            assert!(!sandbox.cleanup_seen_done(&other));
        }
        assert!(!outside.exists());
        assert_eq!(fs::read(&path).unwrap(), VALUE);
        let mut open = fs::File::open(&path).unwrap();
        record.state = LendState::Ended;
        let moved = root.join("moved");
        fs::rename(&path, &moved).unwrap();
        symlink(&moved, &path).unwrap();
        assert!(!sandbox.cleanup_seen_done(&record));
        assert_eq!(fs::read(&moved).unwrap(), VALUE);
        fs::rename(&moved, &path).unwrap();
        assert!(sandbox.cleanup_seen_done(&record));
        assert_eq!(
            fs::symlink_metadata(&path).unwrap_err().kind(),
            ErrorKind::NotFound
        );
        let mut wiped = Vec::new();
        open.read_to_end(&mut wiped).unwrap();
        assert_eq!(wiped, vec![0; VALUE.len()]);
        assert!(sandbox.cleanup_seen_done(&record));
    }

    #[test]
    fn b5_secret_sandbox_memory_and_reveal_one_shot_wipe() {
        let machine = Machine::new();
        let hands = SecretHands::new(&machine.keys(), &machine.data(), machine.opening().clock);
        let mut sandbox = hands.sandbox();
        let id = host_account("sandbox");
        let mut record = lend(LendTarget::Sandbox(id));
        sandbox.take_lent_bytes(&record, VALUE).unwrap();
        assert!(!sandbox.cleanup_seen_done(&record));
        assert!(hands.read_sandbox_lend(record.holder, record.id).is_none());
        assert_eq!(
            hands.read_sandbox_lend(id, record.id).unwrap().as_slice(),
            VALUE
        );
        assert!(hands.drop_sandbox_lend(record.id));
        assert!(hands.read_sandbox_lend(id, record.id).is_none());
        sandbox.take_lent_bytes(&record, VALUE).unwrap();
        let secret = record.secret;
        hands
            .reveal_recipient()
            .take_revealed_bytes(secret, 1, VALUE)
            .unwrap();
        let debug = format!("{hands:?}");
        assert!(
            !debug.contains("only for this recipient") && !debug.contains(&format!("{VALUE:?}"))
        );
        assert!(hands.take_revealed(secret, 2).is_none());
        assert_eq!(
            hands.clone().take_revealed(secret, 1).unwrap().as_slice(),
            VALUE
        );
        assert!(hands.take_revealed(secret, 1).is_none());
        machine.at(record.until.0);
        assert!(hands.read_sandbox_lend(id, record.id).is_none());
        record.state = LendState::Ended;
        assert!(sandbox.cleanup_seen_done(&record));
        assert!(!hands.drop_sandbox_lend(record.id));

        struct Receiver(SecretId);
        impl RevealSink for Receiver {
            fn receive_reveal(
                &self,
                secret: SecretId,
                version: u32,
                bytes: &[u8],
            ) -> Result<(), Refusal> {
                assert_eq!((secret, bytes), (self.0, VALUE));
                if version == 1 {
                    Ok(())
                } else {
                    Err(core_secret::custody::no_recipient())
                }
            }
        }
        let mut recipient = HostRevealRecipient::with_sink(Arc::new(Receiver(secret)));
        recipient.take_revealed_bytes(secret, 1, VALUE).unwrap();
        let refused = recipient.take_revealed_bytes(secret, 2, VALUE).unwrap_err();
        assert_eq!(refused.word, words::NO_RECIPIENT);
        assert!(!machine.keys().exists());
    }
}
