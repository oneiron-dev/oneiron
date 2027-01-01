//! Coordinated teardown for model slots, session caches and index mappings.
//! Owners declare the resource before its Activity field so teardown sees
//! the last reference released before it observes the count reaching zero.
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Condvar, Mutex,
};

#[derive(Default)]
struct State {
    active: usize,
    closed: bool,
}

#[derive(Default)]
pub struct ActiveTracker {
    state: Mutex<State>,
    drained: Condvar,
    cancelled: AtomicBool,
}

impl ActiveTracker {
    pub(crate) fn enter(self: &Arc<Self>) -> Option<Activity> {
        let mut state = self.state.lock().unwrap();
        if state.closed {
            return None;
        }
        state.active += 1;
        Some(Activity(Arc::clone(self)))
    }

    pub(crate) fn close(&self, cancel: bool) -> usize {
        let mut state = self.state.lock().unwrap();
        state.closed = true;
        if cancel {
            self.cancelled.store(true, Ordering::Release);
        }
        state.active
    }

    pub fn cancel(&self) -> usize {
        self.close(true)
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Acquire)
    }

    pub fn count(&self) -> usize {
        self.state.lock().unwrap().active
    }

    pub fn wait_drained(&self) {
        let mut state = self.state.lock().unwrap();
        while state.active > 0 {
            state = self.drained.wait(state).unwrap();
        }
    }
}

pub(crate) struct Activity(Arc<ActiveTracker>);

impl Activity {
    pub(crate) fn cancelled(&self) -> bool {
        self.0.is_cancelled()
    }
}

impl Drop for Activity {
    fn drop(&mut self) {
        let mut state = self.0.state.lock().unwrap();
        state.active -= 1;
        if state.active == 0 {
            self.0.drained.notify_all();
        }
    }
}
