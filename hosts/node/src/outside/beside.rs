//! An effect run beside the host's loop: the one piece of the host that takes a long effect off the loop.
//!
//! The host's loop is one thread: it serves the door, ticks and carries the exchange with the other machines. A port
//! whose send waits for a far side that takes minutes (a model that answers on a CPU) would hold all of that up for
//! as long. [`Beside`] wraps such a port: the Gate's send of an effect (`OutsidePort::send_beside`) starts the
//! inner port's send on a thread of its own and answers "it left"; the loop goes on, and at each tick the Gate asks
//! how that send stands (`OutsidePort::beside`). Once the far side answered, the Gate asks again under the same act
//! and is handed the answer, once, which it strips and records as the answer of any send. Nothing is kept on disk:
//! after a stop of the host, a send that had no answer is an open try of an earlier boot, as before.
//!
//! There is something beside the loop only while a loop serves: until the host's loop says it serves
//! (`Host::serve_with_seats`), a send is the inner port's, inside its caller's turn, so a host that is turned by hand
//! (a count of turns and then closed) has every answer before it closes.
//!
//! Every other request of the port (a read outside, a look-up, a login's renewal) is the inner port's, in the loop.
//!
//! A named send (`OutsidePort::start_named`) is the inner port's whether a loop serves or not: the
//! inner port starts its job beside the caller's loop and answers at once, so nothing of it is kept
//! here, and it is never sent through the inner port's `send` in its place.

use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_gate::effect::plain_read::PlainRead;
use core_gate::effect::duplex::DuplexConnection;
use core_gate::effect::{LookUp, OutsidePort, SendOutcome};
use core_gate::host::named::Job;
use core_pack_api::outside::named::Endpoint;
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use zeroize::Zeroize;

type Reply = Arc<std::sync::OnceLock<SendOutcome>>;

/// A port whose effects are sent beside the host's loop.
pub struct Beside {
    inner: Arc<dyn OutsidePort + Send + Sync>,
    /// Set by the host's loop once it serves: only then is a send run beside it.
    serving: Arc<AtomicBool>,
    /// Each worker owns its answer slot. A late callback cannot write into a retry's slot.
    sends: Arc<Mutex<BTreeMap<Id, Reply>>>,
}

impl Beside {
    pub fn new(inner: Arc<dyn OutsidePort + Send + Sync>, serving: Arc<AtomicBool>) -> Beside {
        Beside { inner, serving, sends: Arc::default() }
    }
    fn sends(&self) -> MutexGuard<'_, BTreeMap<Id, Reply>> {
        self.sends.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl OutsidePort for Beside {
    fn serialized_egress(&self) -> bool {
        self.inner.serialized_egress()
    }

    fn send(&self, act: Id, request: &[u8]) -> SendOutcome {
        self.inner.send(act, request)
    }
    fn look_up(&self, act: Id, request: &[u8]) -> LookUp {
        self.inner.look_up(act, request)
    }
    fn look_up_named(
        &self,
        slot: Id,
        digest: Id,
    ) -> Option<core_pack_api::outside::named::Finished> {
        self.inner.look_up_named(slot, digest)
    }
    fn send_beside(&self, act: Id, request: &[u8]) -> Option<SendOutcome> {
        let mut sends = self.sends();
        match sends.get(&act) {
            Some(reply) => {
                let answer = reply.get()?.clone();
                sends.remove(&act);
                Some(answer)
            }
            None if !self.serving.load(Ordering::SeqCst) => {
                drop(sends);
                Some(self.inner.send(act, request))
            }
            None => {
                let reply = Reply::default();
                sends.insert(act, reply.clone());
                drop(sends);
                let permit = super::http::WorkerPermit::capture();
                if let Some(grant) = core_gate::effect::SendPermit::current() {
                    let slots = Arc::downgrade(&self.sends);
                    let pending = Arc::downgrade(&reply);
                    grant.cancellation().register(move || {
                        if let (Some(slots), Some(pending)) = (slots.upgrade(), pending.upgrade()) {
                            let mut slots = slots.lock().unwrap_or_else(PoisonError::into_inner);
                            if slots.get(&act).is_some_and(|s| Arc::ptr_eq(s, &pending)) {
                                slots.remove(&act);
                            }
                        }
                    });
                }
                if !permit.live() {
                    return Some(SendOutcome::Unknown);
                }
                let (inner, mut request) = (self.inner.clone(), request.to_vec());
                std::thread::spawn(move || {
                    let outcome = permit.send(inner.as_ref(), act, &request);
                    // The request carries the login the broker placed: this copy is wiped as the broker wipes its own.
                    request.zeroize();
                    let _ = reply.set(outcome);
                });
                None
            }
        }
    }
    fn beside(&self, act: Id) -> core_gate::effect::Beside {
        match self.sends().get(&act) {
            None => core_gate::effect::Beside::No,
            Some(reply) if reply.get().is_none() => core_gate::effect::Beside::Open,
            Some(_) => core_gate::effect::Beside::Answered,
        }
    }
    /// The inner port's named send, whether a loop serves or not: none is kept among the sends
    /// beside the loop, and none reaches further than the inner port lets it.
    fn start_named(
        &self,
        endpoint: &Endpoint,
        sent_under: Id,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn Job>, Refusal> {
        self.inner.start_named(endpoint, sent_under, wire_bytes)
    }
    /// The inner port's duplex connection, whether a loop serves or not: never blocks the tick
    /// and never falls back to `send`.
    fn connect(
        &self,
        endpoint: &Endpoint,
        generation: u64,
        sent_under: Id,
        max_message_bytes: usize,
        wire_bytes: &[u8],
    ) -> Result<Box<dyn DuplexConnection>, Refusal> {
        self.inner
            .connect(endpoint, generation, sent_under, max_message_bytes, wire_bytes)
    }
    fn close_duplex(&self, generation: u64) {
        self.inner.close_duplex(generation);
    }
    /// The inner port's plain read of any host, in the loop as every read outside.
    fn send_plain_read(
        &self,
        act: Id,
        request: &[u8],
        read: &PlainRead,
    ) -> Result<SendOutcome, Refusal> {
        self.inner.send_plain_read(act, request, read)
    }
    fn on_open(&self, read: &core_gate::types::ReadState) -> Result<(), Refusal> {
        self.inner.on_open(read)
    }
    fn observes_vault(&self) -> bool {
        self.inner.observes_vault()
    }
    fn observe_vault(&self, read: &core_gate::types::ReadState) {
        self.inner.observe_vault(read)
    }
    fn on_tick(&self, read: &core_gate::types::ReadState) {
        self.inner.on_tick(read)
    }
    fn reconcile_tick(&self, gate: &mut core_gate::Gate) {
        self.inner.reconcile_tick(gate)
    }
    fn has_live_work(&self) -> bool {
        self.inner.has_live_work()
    }
    fn meters_operation(&self, operation: Option<&core_base::register::Name>) -> bool {
        self.inner.meters_operation(operation)
    }
    fn meter_quote(
        &self,
        read: &core_gate::types::ReadState,
        call: core_gate::types::CallId,
        person: Id,
        place: core_rows::scope::Place,
        operation: Option<&core_base::register::Name>,
        request: &[u8],
        now: core_rows::scope::Moment,
    ) -> Result<core_gate::meter::Quote, Refusal> {
        self.inner.meter_quote(read, call, person, place, operation, request, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_base::fingerprint::Purpose;
    use core_gate::effect::Beside as Stands;
    use std::sync::mpsc;

    /// A far side that answers when the test lets it.
    struct Held(Mutex<mpsc::Receiver<()>>);

    impl OutsidePort for Held {
        fn send(&self, _act: Id, request: &[u8]) -> SendOutcome {
            let _ = self.0.lock().unwrap().recv();
            SendOutcome::Sent { answer: request.to_vec() }
        }
        fn look_up(&self, _act: Id, _request: &[u8]) -> LookUp {
            LookUp::CannotTell
        }
    }

    /// Before a loop serves a send answers inside the call. Once one serves, a send beside the loop answers "it left"
    /// at once, is not sent a second time while it is open, and its answer is handed back once.
    #[test]
    fn a_send_beside_the_loop_leaves_at_once_and_its_answer_is_handed_back_once() {
        let (let_go, held) = mpsc::channel();
        let serving = Arc::new(AtomicBool::new(false));
        let port = Beside::new(Arc::new(Held(Mutex::new(held))), serving.clone());
        // No loop serves yet: the send is the inner port's, answered inside the call.
        let_go.send(()).unwrap();
        let before = Id::of(Purpose::new("host.beside.test"), &[b"before the loop serves"]);
        assert_eq!(port.send_beside(before, b"asked"), Some(SendOutcome::Sent { answer: b"asked".to_vec() }));
        assert_eq!(port.beside(before), Stands::No);
        serving.store(true, Ordering::SeqCst);
        let act = Id::of(Purpose::new("host.beside.test"), &[b"one"]);
        assert_eq!(port.beside(act), Stands::No);
        assert_eq!(port.send_beside(act, b"asked"), None);
        assert_eq!((port.beside(act), port.send_beside(act, b"asked")), (Stands::Open, None));
        let_go.send(()).unwrap();
        while port.beside(act) == Stands::Open {
            std::thread::yield_now();
        }
        assert_eq!(port.beside(act), Stands::Answered);
        assert_eq!(port.send_beside(act, b"asked"), Some(SendOutcome::Sent { answer: b"asked".to_vec() }));
        assert_eq!(port.beside(act), Stands::No);
    }
}
