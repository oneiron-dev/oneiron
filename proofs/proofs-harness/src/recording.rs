//! Not a harness: the two helpers that the tests of more than one crate need, each written once. A sandbox and a
//! recipient that record the bytes they are handed ([`Taken`]), and the search of a value in bytes ([`holds`]).

use core_base::register::Refusal;
use core_secret::custody::{RevealRecipient, Sandbox};
use core_secret::{LendRecord, SecretId};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

/// True when `value` (never empty) stands somewhere in `bytes`: a test asks it of a row, an answer or a file to
/// prove that a secret's bytes are there, or are not.
pub fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

/// The sandbox and the recipient of a test: the bytes each was handed, in order, whether the sandbox has seen an
/// ended lend's clean-up done, and how often it was asked. A clone shares all three: a test keeps one and fills the
/// Gate's port with the other.
#[derive(Clone, Default)]
pub struct Taken {
    bytes: Arc<Mutex<Vec<Vec<u8>>>>,
    cleaned_up: Arc<AtomicBool>,
    asked: Arc<AtomicUsize>,
}

impl Taken {
    /// The bytes handed over so far.
    pub fn bytes(&self) -> Vec<Vec<u8>> {
        self.bytes.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
    /// From now on the sandbox says that an ended lend's clean-up is seen done.
    pub fn see_cleanup_done(&self) {
        self.cleaned_up.store(true, Ordering::SeqCst);
    }
    /// How often the sandbox was asked whether a clean-up is seen done.
    pub fn asked_about_cleanup(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
    fn take(&self, bytes: &[u8]) -> Result<(), Refusal> {
        self.bytes.lock().unwrap_or_else(PoisonError::into_inner).push(bytes.to_vec());
        Ok(())
    }
}

impl Sandbox for Taken {
    fn take_lent_bytes(&mut self, _lend: &LendRecord, bytes: &[u8]) -> Result<(), Refusal> {
        self.take(bytes)
    }
    fn cleanup_seen_done(&mut self, _lend: &LendRecord) -> bool {
        self.asked.fetch_add(1, Ordering::SeqCst);
        self.cleaned_up.load(Ordering::SeqCst)
    }
}

impl RevealRecipient for Taken {
    fn take_revealed_bytes(&mut self, _secret: SecretId, _version: u32, bytes: &[u8]) -> Result<(), Refusal> {
        self.take(bytes)
    }
}
