//! What a pack's body may ask of the core while it runs (`core_pack_api::CoreCalls`; DESIGN.md 4.3
//! item 11; step 2, 4.4, the third of the six things below the tables).
//!
//! `call_verb` enters `run` again with `Origin::Nested { outer, chain }`: the inner act is judged
//! under the stricter of every Grant on the way (the first caller, who it is for, and every pack
//! on the way), commits BY ITSELF and leaves its own receipt, which names the outer act.
//!
//! Interior mutability, not a queue: `CoreCalls` takes `&self`, and the body wants the inner act's
//! answer back as bytes while it runs, so the inner act must run then. The Gate is lent to the
//! body's `CoreCalls` as a `RefCell<&mut Gate>` for the length of the body; nothing else holds it
//! (the body's view is a snapshot of its own). A queue could not answer the body.
//!
//! The inner act's id is made from the outer act's id and the number of the call inside the body,
//! so when the outer act is called again (after a stale refusal), each inner call finds its first
//! answer (GA-3) and has no second effect.
//!
//! `call_port` on an outside port does not send: it collects a [`OutsideRequest`] for the act,
//! which the act's commit journals as its intent (step 2, 4.4 item 2; `effect::journal`).

use super::run;
use crate::effect::OutsideRequest;
use crate::types::{CallAnswer, CallId, CallReq, HeldId, Origin, Times};
use crate::Gate;
use core_decls::grant::Holder;
use core_pack_api::{BoundEnvelope, CoreCalls, HeldAct, InnerCall};
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_rows::store::{BlobHash, ByteRange, RowKey, View};
use std::cell::{Cell, RefCell};

/// The most holders a call may carry on its way: the first caller, who it is for, and the packs
/// whose bodies called on.
// TRIAL[gate-g6-13]: the design sets no bound on calls inside calls; without one, two packs that call each other recurse until the stack ends. Built: a bound of eight holders on the way.
pub(crate) const MAX_CHAIN: usize = 8;

/// The Gate's `CoreCalls` for one run of one pack's body.
pub(crate) struct GateCalls<'g> {
    gate: RefCell<&'g mut Gate>,
    outer: CallId,
    chain: Vec<Holder>,
    for_whom: Option<Holder>,
    place: Place,
    times: Times,
    /// The number of the next verb called from this body.
    next: Cell<u32>,
    outside: RefCell<Vec<OutsideRequest>>,
    /// The held inner act this outer act waited on, when it was dropped: the same call is refused with its word.
    dropped: Option<(HeldId, Refusal)>,
}

impl<'g> GateCalls<'g> {
    pub(crate) fn new(gate: &'g mut Gate, outer: CallId, chain: Vec<Holder>, for_whom: Option<Holder>, place: Place, times: Times, dropped: Option<(HeldId, Refusal)>) -> GateCalls<'g> {
        GateCalls { gate: RefCell::new(gate), outer, chain, for_whom, place, times, next: Cell::new(0), outside: RefCell::new(Vec::new()), dropped }
    }

    /// The requests that leave the vault, collected while the body ran.
    pub(crate) fn finish(self) -> Vec<OutsideRequest> {
        self.outside.into_inner()
    }

    fn inner_call(&self, verb: &Name) -> CallId {
        let n = self.next.get();
        self.next.set(n.saturating_add(1));
        CallId::of(&[&self.outer.0.to_stored()[..], &n.to_le_bytes()[..], verb.as_str().as_bytes()])
    }
}

impl CoreCalls for GateCalls<'_> {
    // CHOICE[T14]: a pack's body reaches Memory's rules through the contract; the Gate hands it Memory's own door.
    fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
        &core_memory::narrowed::NarrowedMemory
    }

    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        if self.chain.len() >= MAX_CHAIN {
            return InnerCall::Refused(Refusal::new(super::words::NESTED_TOO_DEEP, format!("a call of {verb} would carry more than {MAX_CHAIN} holders on its way")));
        }
        let req = CallReq {
            call: self.inner_call(verb),
            verb: verb.clone(),
            input: input.to_vec(),
            // Not read: a nested call is proved by the outer act's holders (`judge::prove_actor`).
            presented: core_people::Presented::OneMachine,
            for_whom: self.for_whom,
            place: self.place,
        };
        if let Some((held, refusal)) = &self.dropped
            && crate::judge::held_of(req.call) == *held
        {
            // The same inner act, decided: no second act is started (the seam's `InnerCall::Held`).
            return InnerCall::Refused(refusal.clone());
        }
        let Ok(mut gate) = self.gate.try_borrow_mut() else {
            return InnerCall::Refused(Refusal::new(super::words::NESTED_TOO_DEEP, "the Gate is already lent to a call of this body"));
        };
        match run(&mut gate, req, Origin::Nested { outer: self.outer, chain: self.chain.clone() }, self.times) {
            CallAnswer::Done { output, .. } => InnerCall::Done(output),
            // The body is told which act waits; the Gate keeps the outer act waiting on it (`waiting::keep`) and gives this same inner act when the body runs again.
            CallAnswer::Held { held, .. } => InnerCall::Held(HeldAct(held.0)),
            CallAnswer::Refused { refusal, .. } => InnerCall::Refused(refusal),
        }
    }

    /// Card T12: the request is journalled with the act (its intent, in the act's own commit) and sent
    /// after it; the number answered is the request's own within this act, the number of its intent.
    // TRIAL[seam-T12]: the envelope a send to people was admitted with is not compared again before the request leaves, and the verb's declared port operations (`VerbDecl.ports`) are not checked here.
    fn send_outside(&self, port: &Name, request: &[u8], _bound: Option<&BoundEnvelope>) -> Result<u32, Refusal> {
        self.call_port(port, request)?;
        Ok(self.outside.borrow().len() as u32 - 1)
    }

    // TRIAL[seam-large-bytes]: briefs 06 and 22 stage the bytes with the act and read a range through the narrowed view of the row that uses them; the trial had neither.
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, "a body cannot stage large bytes on this build"))
    }

    fn read_blob(&self, _view: &dyn View, row: &RowKey, _hash: &BlobHash, _range: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("a body cannot read the large bytes of a row of {} on this build", row.table)))
    }

    fn call_port(&self, port: &Name, input: &[u8]) -> Result<Vec<u8>, Refusal> {
        let gate = self
            .gate
            .try_borrow()
            .map_err(|_| Refusal::new(super::words::NESTED_TOO_DEEP, "the Gate is already lent to a call of this body"))?;
        // GA-10: on a copy that has not joined, no send leaves (TRIAL[gate-g3-4]: a port call is known only while the body runs).
        if !gate.copy.joined {
            return Err(Refusal::new(crate::words::COPY_NOT_JOINED, format!("this copy has not joined a live machine, so nothing leaves through {port}")));
        }
        if gate.tables.ports.get(port).is_none() || !gate.ports.outside.contains_key(port) {
            // TRIAL[gate-g6-14]: a port another pack offers is filled by that pack's body or a host; only the ports through which an effect leaves (`Ports::outside`) are built.
            return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("no port {port} through which an effect leaves is filled on this machine")));
        }
        self.outside.borrow_mut().push(OutsideRequest { port: port.clone(), request: input.to_vec() });
        // The answer of the far side is not known before the send; the body gets nothing back now.
        Ok(Vec::new())
    }
}
