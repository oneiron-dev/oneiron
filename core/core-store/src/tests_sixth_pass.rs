//! The third run of brief 06: the second reader's lines on run 2 that hold for this crate. One
//! guard per public call, no retry of large bytes answered from a stopped store, no folder made
//! by a files value after its store closed, and the two checks of a blob's bytes and temporary file.

use crate::tests::*;
use crate::tests_fourth_pass::RefusingFiles;
use crate::*;
use core_base::register::Refusal;
use core_secret::FileKey;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// Files that keep nothing and count the calls that ended (the store in memory tells them).
#[derive(Default)]
struct CountedCalls(AtomicU64);

impl StoreFiles for CountedCalls {
    fn read(&self, _: &str) -> std::io::Result<Option<Vec<u8>>> {
        Ok(None)
    }
    fn exists(&self, _: &str) -> std::io::Result<bool> {
        Ok(false)
    }
    fn list(&self, _: &str) -> std::io::Result<Vec<String>> {
        Ok(Vec::new())
    }
    fn make_folder(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn write_new(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn append(&self, _: &str, _: &[u8]) -> std::io::Result<()> {
        Ok(())
    }
    fn flush(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn cut(&self, _: &str, _: u64) -> std::io::Result<()> {
        Ok(())
    }
    fn rename(&self, _: &str, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn remove(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn flush_folder(&self, _: &str) -> std::io::Result<()> {
        Ok(())
    }
    fn lock_writer(&self) -> Result<Box<dyn Send + Sync>, Refusal> {
        Ok(Box::new(()))
    }
    fn folder(&self) -> Option<&Path> {
        None
    }
    fn call_ended(&self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}
