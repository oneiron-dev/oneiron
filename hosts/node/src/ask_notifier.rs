//! Only the structured notice leaves Check-in, never the input of the held act.

use core_checkin::port::{Delivery, Notice, Notifier};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

const RECENT: usize = 256;

/// A chat or other destination for the people on the notice's rung.
pub trait AskSink: Send + Sync {
    fn deliver(&self, notice: &Notice) -> Delivery;
}

/// Without a sink the local buffer is itself the destination.
#[derive(Default)]
pub struct AskNotifier {
    delivered: Mutex<VecDeque<Notice>>,
    sink: Option<Arc<dyn AskSink>>,
}

impl AskNotifier {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn with_sink(sink: Arc<dyn AskSink>) -> Self {
        Self {
            sink: Some(sink),
            ..Self::new()
        }
    }

    /// Successfully delivered notices, oldest first.
    pub fn recent(&self) -> Vec<Notice> {
        self.delivered.lock().unwrap().iter().cloned().collect()
    }

    pub fn drain(&self) -> Vec<Notice> {
        self.delivered.lock().unwrap().drain(..).collect()
    }
}

impl Notifier for AskNotifier {
    fn send(&self, notice: &Notice) -> Delivery {
        // Never hold the buffer lock across a call out. The Gate owns the retry marker.
        if let Some(sink) = &self.sink
            && sink.deliver(notice) == Delivery::NotSent
        {
            return Delivery::NotSent;
        }
        let mut delivered = self.delivered.lock().unwrap();
        if delivered.len() == RECENT {
            delivered.pop_front();
        }
        delivered.push_back(notice.clone());
        Delivery::Sent
    }
}
