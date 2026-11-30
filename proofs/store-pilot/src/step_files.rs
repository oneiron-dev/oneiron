//! The store's files as the pilot hands them in (gate G1's boundary): the folder, and a stop
//! armed after one named step of the next call that commits or compacts, as if the process died
//! there. Armed after "part written", the write of that step lands half its bytes (a torn write).
//! The Store compiles the same for the pilot as for a vault: the pilot cuts through this value.

use core_base::register::Refusal;
use core_store::{CommitStep, CompactionStep, FolderFiles, StoreFiles, StoreStep, WriteHandle};
use std::path::Path;
use std::sync::{Arc, Mutex};

pub struct StepFiles {
    folder: FolderFiles,
    armed: Mutex<Option<StoreStep>>,
}

impl StepFiles {
    pub fn new(dir: &Path) -> StepFiles {
        StepFiles { folder: FolderFiles::new(dir), armed: Mutex::new(None) }
    }
    fn armed(&self) -> Option<StoreStep> {
        *self.armed.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
    fn arm(&self, step: Option<StoreStep>) {
        *self.armed.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = step;
    }
}

impl StoreFiles for StepFiles {
    fn read(&self, name: &str) -> std::io::Result<Option<Vec<u8>>> {
        self.folder.read(name)
    }
    fn exists(&self, name: &str) -> std::io::Result<bool> {
        self.folder.exists(name)
    }
    fn list(&self, under: &str) -> std::io::Result<Vec<String>> {
        self.folder.list(under)
    }
    fn make_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder.make_folder(under)
    }
    fn write_new(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let torn = self.armed() == Some(StoreStep::Compaction(CompactionStep::ImagePartWritten)) && name.starts_with("oneiron.image.");
        self.folder.write_new(name, if torn { &bytes[..bytes.len() / 2] } else { bytes })
    }
    fn append(&self, name: &str, bytes: &[u8]) -> std::io::Result<()> {
        let torn = self.armed() == Some(StoreStep::Commit(CommitStep::PartWritten));
        self.folder.append(name, if torn { &bytes[..bytes.len() / 2] } else { bytes })
    }
    fn flush(&self, name: &str) -> std::io::Result<()> {
        self.folder.flush(name)
    }
    fn cut(&self, name: &str, len: u64) -> std::io::Result<()> {
        self.folder.cut(name, len)
    }
    fn rename(&self, from: &str, to: &str) -> std::io::Result<()> {
        self.folder.rename(from, to)
    }
    fn remove(&self, name: &str) -> std::io::Result<()> {
        self.folder.remove(name)
    }
    fn flush_folder(&self, under: &str) -> std::io::Result<()> {
        self.folder.flush_folder(under)
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        self.folder.lock_writer()
    }
    fn folder(&self) -> Option<&Path> {
        self.folder.folder()
    }
    fn step_done(&self, step: StoreStep) -> std::io::Result<()> {
        if self.armed() == Some(step) { Err(std::io::Error::other("a crash point of the pilot")) } else { Ok(()) }
    }
    fn call_ended(&self) {
        self.arm(None);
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
    let files: Arc<dyn std::any::Any + Send + Sync> = w.files().expect("the pilot opens on StepFiles").clone();
    files.downcast::<StepFiles>().expect("the pilot opens on StepFiles").arm(Some(step));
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
