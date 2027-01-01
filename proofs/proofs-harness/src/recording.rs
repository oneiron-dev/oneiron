//! Recording endpoints shared by sandbox and secret-recipient tests.

use core_base::register::Refusal;
use core_secret::custody::{RevealRecipient, Sandbox};
use core_secret::{LendRecord, SecretId};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

/// Search a row, response or file for the nonempty `value`.
pub fn holds(bytes: &[u8], value: &[u8]) -> bool {
    bytes.windows(value.len()).any(|w| w == value)
}

#[derive(Default)]
struct Record {
    bytes: Vec<Vec<u8>>,
    cleaned_up: bool,
    asked: usize,
}

/// Give one clone to the Gate and inspect deliveries and cleanup checks through another.
#[derive(Clone, Default)]
pub struct Taken {
    record: Arc<Mutex<Record>>,
}

impl Taken {
    fn record(&self) -> MutexGuard<'_, Record> {
        self.record.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub fn bytes(&self) -> Vec<Vec<u8>> {
        self.record().bytes.clone()
    }

    pub fn see_cleanup_done(&self) {
        self.record().cleaned_up = true;
    }

    pub fn asked_about_cleanup(&self) -> usize {
        self.record().asked
    }

    fn take(&self, bytes: &[u8]) -> Result<(), Refusal> {
        self.record().bytes.push(bytes.to_vec());
        Ok(())
    }
}

impl Sandbox for Taken {
    fn take_lent_bytes(&mut self, _lend: &LendRecord, bytes: &[u8]) -> Result<(), Refusal> {
        self.take(bytes)
    }
    fn cleanup_seen_done(&mut self, _lend: &LendRecord) -> bool {
        let mut record = self.record();
        record.asked += 1;
        record.cleaned_up
    }
}

impl RevealRecipient for Taken {
    fn take_revealed_bytes(&mut self, _secret: SecretId, _version: u32, bytes: &[u8]) -> Result<(), Refusal> {
        self.take(bytes)
    }
}
