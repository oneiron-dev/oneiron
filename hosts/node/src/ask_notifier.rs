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

#[cfg(test)]
mod tests {
    use super::*;
    use core_checkin::{AskId, classes::REVERSIBLE_WORK};
    use core_people::PersonId;
    use proofs_host::host_account;
    use std::sync::atomic::{AtomicBool, Ordering};

    struct Chat(AtomicBool);

    impl AskSink for Chat {
        fn deliver(&self, _: &Notice) -> Delivery {
            if self.0.load(Ordering::Relaxed) {
                Delivery::Sent
            } else {
                Delivery::NotSent
            }
        }
    }

    #[test]
    fn b5_ask_notifier_sink_delivery_and_fail_closed_retry() {
        let mut notice = Notice {
            ask: AskId::of(&[b"work"]),
            to: vec![PersonId(host_account("Ann"))],
            rung: 0,
            class: REVERSIBLE_WORK,
            effect: host_account("effect"),
            held: false,
        };
        let chat = Arc::new(Chat(AtomicBool::new(false)));
        let notifier = AskNotifier::with_sink(chat.clone());
        assert_eq!(notifier.send(&notice), Delivery::NotSent);
        assert!(notifier.recent().is_empty());
        chat.0.store(true, Ordering::Relaxed);
        assert_eq!(notifier.send(&notice), Delivery::Sent);
        assert_eq!(notifier.drain(), [notice.clone()]);

        let local = AskNotifier::new();
        for rung in 0..=256 {
            notice.rung = rung;
            assert_eq!(local.send(&notice), Delivery::Sent);
        }
        let recent = local.recent();
        assert!(recent.iter().map(|n| n.rung).eq(1..=256));
        assert_eq!(local.drain(), recent);
        assert!(local.recent().is_empty());
    }
}
