//! Tests of immutable output must also be able to remove it, without following symlinks.

use std::collections::BTreeMap;
use std::fs::{self, FileType, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

pub struct Root(tempfile::TempDir);

impl Root {
    pub fn new() -> Self {
        Self(tempfile::tempdir_in(std::env::temp_dir().canonicalize().unwrap()).unwrap())
    }

    pub fn path(&self) -> &Path {
        self.0.path()
    }
}

impl Drop for Root {
    fn drop(&mut self) {
        folders(self.path(), 0o700);
    }
}

pub fn mode(path: &Path, bits: u32) {
    fs::set_permissions(path, Permissions::from_mode(bits)).unwrap();
}

pub fn folders(root: &Path, bits: u32) {
    mode(root, bits);
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        if entry.file_type().unwrap().is_dir() {
            folders(&entry.path(), bits);
        }
    }
}

pub fn contents(root: &Path) -> BTreeMap<PathBuf, (FileType, u32, Vec<u8>)> {
    let mut all = BTreeMap::new();
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let path = entry.path();
        let meta = entry.metadata().unwrap();
        let bytes = if meta.is_dir() {
            all.extend(contents(&path));
            Vec::new()
        } else if meta.is_symlink() {
            fs::read_link(&path)
                .unwrap()
                .into_os_string()
                .into_encoded_bytes()
        } else {
            fs::read(&path).unwrap()
        };
        all.insert(path, (meta.file_type(), meta.permissions().mode(), bytes));
    }
    all
}
