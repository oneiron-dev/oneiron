//! The parent sees the clock and its children across their PID namespaces.
use std::{fs, io::ErrorKind, path::PathBuf};

pub fn read(path: PathBuf) -> Option<Vec<u8>> {
    match fs::read(&path) {
        Ok(bytes) => Some(bytes),
        // A process can exit between enumeration and read. Other users' environments are private.
        Err(e)
            if matches!(e.kind(), ErrorKind::NotFound | ErrorKind::PermissionDenied)
                || e.raw_os_error() == Some(libc::ESRCH) =>
        {
            None
        }
        Err(e) => panic!("reading {path:?}: {e}"),
    }
}

pub fn matching(words: &[&str]) -> Vec<PathBuf> {
    fs::read_dir("/proc")
        .unwrap()
        .map(Result::unwrap)
        .filter(|entry| {
            entry
                .file_name()
                .as_encoded_bytes()
                .iter()
                .all(u8::is_ascii_digit)
        })
        .filter_map(|entry| {
            let path = entry.path();
            let bytes = read(path.join("cmdline"))?;
            let line = String::from_utf8_lossy(&bytes);
            words.iter().all(|word| line.contains(word)).then_some(path)
        })
        .collect()
}
