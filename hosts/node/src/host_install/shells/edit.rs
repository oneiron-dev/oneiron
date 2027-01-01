//! Both shells preserve the existing file mode. Check device and inode first after
//! opening and again before renaming the staged file over the original.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

const STAGE_ATTEMPTS: usize = 128;
static STAGE_SEQ: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, PartialEq, Eq)]
pub(super) enum EditPlan {
    Unchanged,
    Write(Vec<u8>),
}

pub(super) struct ExistingTarget {
    pub(super) bytes: Vec<u8>,
    #[cfg(unix)]
    mode: u32,
    #[cfg(unix)]
    id: (u64, u64),
}

struct Staged {
    path: PathBuf,
    armed: bool,
}

impl Staged {
    fn new(path: PathBuf) -> Self {
        Self { path, armed: true }
    }

    fn rename_to(mut self, dest: &Path) -> Result<(), String> {
        fs::rename(&self.path, dest)
            .map_err(|err| format!("cannot replace {}: {err}", dest.display()))?;
        self.armed = false;
        Ok(())
    }
}

impl Drop for Staged {
    fn drop(&mut self) {
        if self.armed {
            let _ = fs::remove_file(&self.path);
        }
    }
}

pub(super) fn apply(
    target: &Path,
    plan: impl FnOnce(Option<&[u8]>) -> Result<EditPlan, String>,
) -> Result<(), String> {
    let existing = read(target)?;
    match plan(existing.as_ref().map(|e| e.bytes.as_slice()))? {
        EditPlan::Unchanged => Ok(()),
        EditPlan::Write(bytes) => write_staged_atomic(target, &bytes, existing.as_ref()),
    }
}

pub(super) fn read(path: &Path) -> Result<Option<ExistingTarget>, String> {
    let meta = match fs::symlink_metadata(path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(err) => return Err(format!("cannot inspect {}: {err}", path.display())),
    };
    ensure_regular_non_symlink(path, &meta)?;
    let mut file =
        File::open(path).map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    let opened_meta = file
        .metadata()
        .map_err(|err| format!("cannot inspect opened {}: {err}", path.display()))?;
    if !opened_meta.is_file() {
        return Err(format!(
            "refusing non-regular startup target {}",
            path.display()
        ));
    }
    #[cfg(unix)]
    let (mode, id) = {
        use std::os::unix::fs::{MetadataExt, PermissionsExt};
        let expected_id = (meta.dev(), meta.ino());
        let actual_id = (opened_meta.dev(), opened_meta.ino());
        if expected_id != actual_id {
            return Err(format!(
                "startup target {} changed while reading",
                path.display()
            ));
        }
        (meta.permissions().mode() & 0o777, expected_id)
    };
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|err| format!("cannot read {}: {err}", path.display()))?;
    Ok(Some(ExistingTarget {
        bytes,
        #[cfg(unix)]
        mode,
        #[cfg(unix)]
        id,
    }))
}

fn ensure_regular_non_symlink(path: &Path, meta: &fs::Metadata) -> Result<(), String> {
    if meta.file_type().is_symlink() {
        return Err(format!(
            "refusing symlink startup target {}",
            path.display()
        ));
    }
    if !meta.file_type().is_file() {
        return Err(format!(
            "refusing non-regular startup target {}",
            path.display()
        ));
    }
    Ok(())
}

fn write_staged_atomic(
    target: &Path,
    bytes: &[u8],
    existing: Option<&ExistingTarget>,
) -> Result<(), String> {
    let (staged, mut file) = create_exclusive_temp(target)?;
    file.write_all(bytes)
        .map_err(|err| format!("cannot write {}: {err}", staged.path.display()))?;
    #[cfg(unix)]
    if let Some(existing) = existing {
        use std::os::unix::fs::PermissionsExt;
        file.set_permissions(fs::Permissions::from_mode(existing.mode))
            .map_err(|err| format!("cannot preserve mode on {}: {err}", target.display()))?;
    }
    file.sync_all()
        .map_err(|err| format!("cannot sync {}: {err}", staged.path.display()))?;
    drop(file);
    verify_target_unchanged(target, existing)?;
    staged.rename_to(target)
}

fn verify_target_unchanged(target: &Path, existing: Option<&ExistingTarget>) -> Result<(), String> {
    match (fs::symlink_metadata(target), existing) {
        (Err(err), None) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        (Ok(_), None) => Err(format!(
            "startup target {} appeared during edit",
            target.display()
        )),
        (Err(err), Some(_)) => Err(format!(
            "startup target {} changed during edit: {err}",
            target.display()
        )),
        (Ok(meta), Some(_existing)) => {
            ensure_regular_non_symlink(target, &meta)?;
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if (meta.dev(), meta.ino()) != _existing.id {
                    return Err(format!(
                        "startup target {} changed during edit",
                        target.display()
                    ));
                }
            }
            Ok(())
        }
        (Err(err), None) => Err(format!("cannot inspect {}: {err}", target.display())),
    }
}

fn create_exclusive_temp(target: &Path) -> Result<(Staged, File), String> {
    let parent = target.parent().ok_or_else(|| {
        format!(
            "startup target {} has no parent directory",
            target.display()
        )
    })?;
    let pid = std::process::id();
    let stem = target.file_name().unwrap_or_default().to_string_lossy();
    let stem = stem.trim_start_matches('.');
    for _ in 0..STAGE_ATTEMPTS {
        let seq = STAGE_SEQ.fetch_add(1, Ordering::Relaxed);
        let nonce = random_nonce()?;
        let path = parent.join(format!(".{stem}.oneiron-tmp-{pid}-{seq}-{nonce:016x}"));
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(file) => return Ok((Staged::new(path), file)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(err) => {
                return Err(format!(
                    "cannot stage temp file in {}: {err}",
                    parent.display()
                ));
            }
        }
    }
    Err(format!(
        "cannot stage temp file in {}: no free temporary name",
        parent.display()
    ))
}

fn random_nonce() -> Result<u64, String> {
    let mut bytes = [0u8; 8];
    getrandom::getrandom(&mut bytes).map_err(|err| format!("cannot generate nonce: {err}"))?;
    Ok(u64::from_le_bytes(bytes))
}
