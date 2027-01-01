//! Crash-safe private state: every file is written whole to a fresh temporary beside it (0600, `create_new`),
//! synced, renamed over the old one and its folder synced, so a crash leaves the old file or the new one and never a
//! torn one. This replaces the plain `fs::write` + `chmod` of `patches/seatattach-driver` (`write_private`), which a
//! crash mid-write could truncate.

use serde::Serialize;
use serde::de::DeserializeOwned;
use std::fs::{self, File};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT: AtomicU64 = AtomicU64::new(0);

/// Make `dir` (and its parents) private to this user: 0700.
pub fn private_dir(dir: &Path) -> io::Result<PathBuf> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(dir)?;
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(dir.to_path_buf())
}

/// Write `bytes` to `path` atomically: temporary (0600) + `sync_all` + `rename` + folder sync.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "no file name"))?;
    let temp = parent.join(format!(
        ".{}.tmp.{}.{}",
        name.to_string_lossy(),
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let result = (|| {
        let mut file = File::options()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)?;
        File::open(parent)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}

/// Serialize `value` as pretty JSON and write it atomically.
pub fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    let mut bytes = serde_json::to_vec_pretty(value).map_err(io::Error::other)?;
    bytes.push(b'\n');
    write_atomic(path, &bytes)
}

/// Read JSON state: `Ok(None)` when the file does not exist; an unreadable file is an error, never a silent reset.
pub fn load_json<T: DeserializeOwned>(path: &Path) -> io::Result<Option<T>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// Remove the temporaries a crash left beside `path` (they never replaced it).
pub fn sweep_temporaries(path: &Path) -> io::Result<usize> {
    let (Some(parent), Some(name)) = (path.parent(), path.file_name()) else {
        return Ok(0);
    };
    let prefix = format!(".{}.tmp.", name.to_string_lossy());
    let mut swept = 0;
    for entry in fs::read_dir(parent)? {
        let entry = entry?;
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            fs::remove_file(entry.path())?;
            swept += 1;
        }
    }
    Ok(swept)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::os::unix::fs::MetadataExt;

    #[test]
    fn atomic_write_is_private_whole_and_survives_a_torn_temporary() {
        let dir = tempfile::tempdir().unwrap();
        let state = private_dir(&dir.path().join("state")).unwrap();
        assert_eq!(fs::metadata(&state).unwrap().mode() & 0o777, 0o700);
        let path = state.join("kagebunshin-state.json");
        save_json(&path, &serde_json::json!({"cursor": 1})).unwrap();
        assert_eq!(fs::metadata(&path).unwrap().mode() & 0o777, 0o600);
        // A crash between the temporary's write and its rename: the temporary is torn, the state is the old one.
        let torn = state.join(".kagebunshin-state.json.tmp.1.1");
        fs::write(&torn, b"{\"cursor\": 2, \"for").unwrap();
        let read: serde_json::Value = load_json(&path).unwrap().unwrap();
        assert_eq!(read["cursor"], 1);
        assert_eq!(sweep_temporaries(&path).unwrap(), 1);
        save_json(&path, &serde_json::json!({"cursor": 3})).unwrap();
        let read: serde_json::Value = load_json(&path).unwrap().unwrap();
        assert_eq!(read["cursor"], 3);
        assert!(load_json::<serde_json::Value>(&state.join("missing.json")).unwrap().is_none());
        fs::write(&path, b"{not json").unwrap();
        assert!(load_json::<serde_json::Value>(&path).is_err(), "never a silent reset");
    }
}
