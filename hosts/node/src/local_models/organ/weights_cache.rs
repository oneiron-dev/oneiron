//! Per-file atomic publication under `<cache>/<pin digest>/<pinned path>`. The cache
//! root is operator-configured. Walk it and the validated pin by directory handle:
//! never follow links, including between the check and the final rename.

use pack_local_inference::forms::PinnedFile;
use pack_local_inference::weights_pin::{PARTIAL_SUFFIX, is_sha256_hex, sha256_bytes};
use ring::digest::{Context, SHA256};
use rustix::fs::{AtFlags, CWD, Mode, OFlags, mkdirat, openat, renameat, unlinkat};
use rustix::io::Errno;
use std::ffi::OsStr;
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::Path;

pub(super) struct Entry<'a> {
    dir: File,
    name: &'a str,
    pin: &'a PinnedFile,
}

impl<'a> Entry<'a> {
    pub(super) fn open(root: &Path, digest: &str, pin: &'a PinnedFile) -> io::Result<Self> {
        let plain = |s: &str| !matches!(s, "" | "." | "..");
        if root.as_os_str().is_empty() || !is_sha256_hex(digest) || !pin.path.split('/').all(plain)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let (parent, name) = pin.path.rsplit_once('/').unwrap_or(("", &pin.path));
        let parents = root
            .iter()
            .chain([OsStr::new(digest)])
            .chain(Path::new(parent));
        let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut dir = File::from(openat(CWD, ".", flags, Mode::empty())?);
        // For absolute roots the first component is `/`, which resets openat to the root.
        for part in parents {
            let next = match openat(&dir, part, flags, Mode::empty()) {
                Ok(fd) => fd,
                Err(Errno::NOENT) => {
                    match mkdirat(&dir, part, Mode::RWXU) {
                        Ok(()) => dir.sync_all()?,
                        Err(Errno::EXIST) => {}
                        Err(e) => return Err(e.into()),
                    }
                    openat(&dir, part, flags, Mode::empty())?
                }
                Err(e) => return Err(e.into()),
            };
            dir = File::from(next);
        }
        Ok(Self { dir, name, pin })
    }

    /// A hit requires a fresh, bounded hash of the entire file, not a stamp or a
    /// Present row. A corrupt regular file stays in place until we have its replacement.
    pub(super) fn verified(&self) -> io::Result<Option<[u8; 32]>> {
        let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC | OFlags::NONBLOCK;
        let mut file = match openat(&self.dir, self.name, flags, Mode::empty()) {
            Ok(fd) => File::from(fd),
            Err(Errno::NOENT) => return Ok(None),
            Err(e) => return Err(e.into()),
        };
        let meta = file.metadata()?;
        if !meta.is_file() {
            return Err(io::ErrorKind::InvalidData.into());
        }
        if meta.len() != self.pin.bytes {
            return Ok(None);
        }
        let mut sum = Context::new(&SHA256);
        let mut piece = vec![0u8; 128 * 1024];
        let mut total = 0_u64;
        loop {
            let read = file.read(&mut piece)?;
            if read == 0 {
                break;
            }
            total += read as u64;
            if total > self.pin.bytes {
                return Ok(None);
            }
            sum.update(&piece[..read]);
        }
        let hash = sum
            .finish()
            .as_ref()
            .try_into()
            .expect("SHA-256 is 32 bytes");
        Ok(
            (total == self.pin.bytes && sha256_bytes(&self.pin.sha256) == Some(hash))
                .then_some(hash),
        )
    }

    /// Called only after `file_held` accepted the length and SHA-256 of these bytes.
    pub(super) fn publish(&self, bytes: &[u8]) -> io::Result<()> {
        let mut salt = [0u8; 16];
        getrandom::getrandom(&mut salt).map_err(|_| io::Error::other("no temporary name"))?;
        let tmp = format!(".{}{PARTIAL_SUFFIX}", core_base::hex::encode(&salt));
        let flags =
            OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC;
        let mut file = File::from(openat(&self.dir, &tmp, flags, Mode::RUSR | Mode::WUSR)?);
        let written = file.write_all(bytes).and_then(|()| file.sync_all());
        drop(file);
        let published = written.and_then(|()| {
            renameat(&self.dir, &tmp, &self.dir, self.name)?;
            Ok(())
        });
        if let Err(err) = published {
            let _ = unlinkat(&self.dir, &tmp, AtFlags::empty());
            return Err(err);
        }
        self.dir.sync_all()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proofs_host::Machine;
    use ring::digest::digest;
    use std::fs;

    const DIGEST: &str = "aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa";

    fn pinned(path: &str) -> PinnedFile {
        PinnedFile {
            path: path.into(),
            bytes: 4,
            sha256: core_base::hex::encode(digest(&SHA256, b"good").as_ref()),
        }
    }

    #[test]
    fn atomic_replacement_preserves_open_readers_and_cleans_up_a_failed_rename() {
        let root = Machine::new();
        let pin = pinned("sub/model.gguf");
        let entry = Entry::open(root.folder(), DIGEST, &pin).unwrap();
        let parent = root.folder().join(DIGEST).join("sub");
        let file = parent.join("model.gguf");
        fs::write(&file, b"junk").unwrap();
        let mut reader = File::open(&file).unwrap();
        assert_eq!(entry.verified().unwrap(), None);
        entry.publish(b"good").unwrap();
        let mut old = [0; 4];
        reader.read_exact(&mut old).unwrap();
        assert_eq!(&old, b"junk");
        assert_eq!(fs::read(&file).unwrap(), b"good");
        assert!(entry.verified().unwrap().is_some());

        fs::remove_file(&file).unwrap();
        fs::create_dir(&file).unwrap();
        assert!(entry.publish(b"good").is_err());
        assert_eq!(fs::read_dir(parent).unwrap().count(), 1);
    }

    #[test]
    fn neither_traversal_nor_links_can_redirect_a_pin() {
        let root = Machine::new();
        let outside = Machine::new();
        for path in ["../file", "sub/../../file", "/file", "sub//file"] {
            assert!(Entry::open(root.folder(), DIGEST, &pinned(path)).is_err());
        }
        let pin = pinned("model.gguf");
        let dir = root.folder().join(DIGEST);
        std::os::unix::fs::symlink(outside.folder(), &dir).unwrap();
        assert!(Entry::open(root.folder(), DIGEST, &pin).is_err());
        let nested_root = dir.join("other");
        assert!(Entry::open(&nested_root, DIGEST, &pin).is_err());
        assert!(!outside.folder().join("other").exists());
        fs::remove_file(&dir).unwrap();
        let entry = Entry::open(root.folder(), DIGEST, &pin).unwrap();
        let victim = outside.folder().join("file");
        fs::write(&victim, b"good").unwrap();
        std::os::unix::fs::symlink(&victim, dir.join("model.gguf")).unwrap();
        assert!(entry.verified().is_err());
    }
}
