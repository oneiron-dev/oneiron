//! The files a proof hands in to stop a store at a named step: one adapter for this crate's own
//! tests and for the Store's pilot (`proofs/store-pilot`), which cut a commit or a compaction
//! through it and not through a build flag. It wraps [`FolderFiles`] and writes nothing of its own.

use crate::engine::hold;
use crate::files::{FolderFiles, StoreFiles, io};
use crate::{CommitStep, CompactionStep, StoreStep, WriteHandle};
use core_base::register::Refusal;
use std::path::Path;
use std::sync::{Arc, Mutex};

/// The store's files as a proof hands them in: the folder (none for a store in memory), and a
/// stop armed after one named step of the next call that commits or compacts (ST-2's crash
/// points, with no build flag). Armed after "part written", the write of that step lands half
/// its bytes (a torn write).
pub struct StepFiles {
    folder: Option<FolderFiles>,
    armed: Mutex<Option<StoreStep>>,
}

impl StepFiles {
    pub fn new(dir: Option<&Path>) -> StepFiles {
        StepFiles { folder: dir.map(FolderFiles::new), armed: Mutex::new(None) }
    }
    fn armed(&self) -> Option<StoreStep> {
        *hold(&self.armed)
    }
    fn folder(&self) -> std::io::Result<&FolderFiles> {
        self.folder.as_ref().ok_or_else(|| std::io::Error::other("a store in memory has no files"))
    }
}

impl StoreFiles for StepFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.folder()?.read(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        self.folder()?.exists(name)
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder()?.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder()?.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let torn = self.armed() == Some(StoreStep::Compaction(CompactionStep::ImagePartWritten)) && name.starts_with("oneiron.image.");
        self.folder()?.write_new(name, if torn { &bytes[..bytes.len() / 2] } else { bytes })
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let torn = self.armed() == Some(StoreStep::Commit(CommitStep::PartWritten));
        self.folder()?.append(name, if torn { &bytes[..bytes.len() / 2] } else { bytes })
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.folder()?.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.folder()?.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.folder()?.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.folder()?.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder()?.flush_folder(under)
    }
    fn list_folders(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder()?.list_folders(under)
    }
    fn remove_tree(&self, under: &str) -> std::io::Result<()> {
        self.folder()?.remove_tree(under)
    }
    fn read_beneath(&self, under: &str, name: &Path) -> std::io::Result<Option<Vec<u8>>> {
        self.folder()?.read_beneath(under, name)
    }
    fn hash_beneath(&self, under: &str, name: &Path) -> std::io::Result<Option<crate::BlobHash>> {
        self.folder()?.hash_beneath(under, name)
    }
    fn walk_beneath(&self, under: &str) -> std::io::Result<Vec<std::path::PathBuf>> {
        self.folder()?.walk_beneath(under)
    }
    fn remove_beneath_if(&self, under: &str, name: &Path, erased: &dyn Fn(Option<&crate::BlobHash>) -> bool) -> std::io::Result<bool> {
        self.folder()?.remove_beneath_if(under, name, erased)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.folder().map_err(|e| io("take the writer lock", e))?.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.as_ref().and_then(|f| f.folder())
    }
    fn step_done(&self, step: StoreStep) -> std::io::Result<()> {
        if self.armed() == Some(step) { Err(std::io::Error::other("a crash point")) } else { Ok(()) }
    }
    fn call_ended(&self) {
        *hold(&self.armed) = None;
    }
}

/// The crash points of a handle whose store was opened on [`StepFiles`].
pub trait StopAfter {
    /// Stops the store after step `n` of the next commit. False when there is no step `n`.
    fn stop_after_step(&mut self, n: usize) -> bool;
    /// Stops the store after step `n` of the next compaction. False when there is no step `n`.
    fn stop_after_compaction_step(&mut self, n: usize) -> bool;
}

fn arm(w: &WriteHandle, step: Option<StoreStep>) -> bool {
    let Some(step) = step else { return false };
    let files: Arc<dyn std::any::Any + Send + Sync> = w.files().expect("opened on StepFiles").clone();
    *hold(&files.downcast::<StepFiles>().expect("opened on StepFiles").armed) = Some(step);
    true
}

impl StopAfter for WriteHandle {
    fn stop_after_step(&mut self, n: usize) -> bool {
        arm(self, n.checked_sub(1).and_then(|i| CommitStep::ALL.get(i)).map(|s| StoreStep::Commit(*s)))
    }
    fn stop_after_compaction_step(&mut self, n: usize) -> bool {
        arm(self, n.checked_sub(1).and_then(|i| CompactionStep::ALL.get(i)).map(|s| StoreStep::Compaction(*s)))
    }
}
