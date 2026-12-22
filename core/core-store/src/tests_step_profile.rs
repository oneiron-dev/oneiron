//! The step profile's two places in the Store (row step-profile-of-notes-find-and-create): a snapshot copy that carries
//! a call's handle times each raw read in that call's body's span, and the write path of a folder store reads where the
//! store's build begins, where the journal's append is called and the ONE sync of the journal, in that order.

use crate::tests::{JOURNAL, T, commit, key, put, stamp};
use crate::{Change, Store, View};
use core_rows::time::{Step, StepClock, StepObserver};
use core_secret::FileKey;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

/// A steady clock one microsecond on at each reading, and the count of its readings.
fn counting() -> (Arc<StepObserver>, Arc<AtomicU64>) {
    let readings = Arc::new(AtomicU64::new(0));
    let count = readings.clone();
    let clock: StepClock = Arc::new(move || count.fetch_add(1, Ordering::Relaxed) + 1);
    (Arc::new(StepObserver::new(clock)), readings)
}
