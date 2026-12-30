//! Double-buffered publication of immutable store moments. The epoch selects a slot and
//! identifies its contents, even if a reader is delayed through several buffer switches.

#![deny(unsafe_code)]

use crate::engine::{hold, write_lock};
use crate::state::State;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock, TryLockError};

/// Keep a write to the inactive slot off the active slot's cache line.
#[repr(align(64))]
struct PaddedSlot {
    cell: RwLock<Option<(u64, Arc<State>)>>,
}

impl PaddedSlot {
    fn new(initial: Option<(u64, Arc<State>)>) -> Self {
        Self {
            cell: RwLock::new(initial),
        }
    }
}

pub(crate) struct PublishedState {
    epoch: AtomicU64,
    slots: [PaddedSlot; 2],
    writer_gate: Mutex<()>,
}

impl PublishedState {
    pub(crate) fn new(initial: State) -> Self {
        Self {
            epoch: AtomicU64::new(0),
            slots: [
                PaddedSlot::new(Some((0, Arc::new(initial)))),
                PaddedSlot::new(None),
            ],
            writer_gate: Mutex::new(()),
        }
    }

    pub(crate) fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// The writer only locks inactive slots. Never wait on one: if publication raced us,
    /// reload the epoch and try the now-active slot. Hold a guard only to clone the Arc.
    pub(crate) fn load_with_epoch(&self) -> (u64, Arc<State>) {
        loop {
            let epoch = self.epoch();
            let slot = &self.slots[(epoch & 1) as usize];
            let guard = match slot.cell.try_read() {
                Ok(guard) => guard,
                Err(TryLockError::Poisoned(e)) => e.into_inner(),
                Err(TryLockError::WouldBlock) => continue,
            };
            // A newer value in this slot might still be waiting for its release store.
            if let Some((tag, state)) = guard.as_ref()
                && *tag == epoch
            {
                return (epoch, Arc::clone(state));
            }
        }
    }

    pub(crate) fn load(&self) -> Arc<State> {
        self.load_with_epoch().1
    }

    /// Retire the previous moment immediately so an idle slot never keeps shared maps alive.
    /// Drop the displaced state outside both the slot locks and the publication gate.
    pub(crate) fn publish(&self, state: State) -> u64 {
        let state = Arc::new(state);
        let writer = hold(&self.writer_gate);
        let current = self.epoch.load(Ordering::Relaxed);
        let next = current + 1;
        let active = (current & 1) as usize;
        let displaced = write_lock(&self.slots[active ^ 1].cell).replace((next, state));
        self.epoch.store(next, Ordering::Release);
        let previous = write_lock(&self.slots[active].cell).take();
        drop(writer);
        drop(displaced);
        drop(previous);
        next
    }
}
