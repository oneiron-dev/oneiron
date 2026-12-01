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
//! `call_port` answers by the reach of the operation called (card T12): an effect outside is not
//! sent, it is collected as an [`OutsideRequest`] which the act's commit journals as its intent
//! (step 2, 4.4 item 2; `effect::journal`); a read outside is sent while the body runs
//! (`effect::read_outside`), after the short commit that records that it leaves.

use super::run_nested;
use crate::effect::{Carried, OutsideRequest};
use crate::types::{ActHeader, CallAnswer, CallId, CallReq, HeldId, Origin, Times};
use crate::Gate;
use core_decls::grant::Holder;
use core_pack_api::{BoundEnvelope, CoreCalls, HeldAct, InnerCall, PortAnswer, PortCall, Reach, RequestKey};
use core_scope::audience::Shown;
use core_scope::route::Route;
use core_base::register::{Name, Refusal};
use core_rows::scope::Place;
use core_rows::store::{Batch, BlobHash, ByteRange, Expected, RowKey, View};
use std::cell::{Cell, RefCell};

/// The most holders a call may carry on its way: the first caller, who it is for, and the packs
/// whose bodies called on.
// TRIAL[gate-g6-13]: the design sets no bound on calls inside calls; without one, two packs that call each other recurse until the stack ends. Built: a bound of eight holders on the way.
pub(crate) const MAX_CHAIN: usize = 8;

/// What the port calls of one body are judged and recorded with.
pub(crate) struct PortFacts<'g> {
    /// The act the body runs for, as its commits name it.
    pub act: ActHeader,
    /// The port operations the verb declared (`VerbDecl::ports`).
    pub declared: Vec<PortCall>,
    /// The route the act was judged on, when its verb's declared operations leave the vault.
    pub route: Option<Route>,
    /// The rows the body's view served so far.
    pub shown: Box<dyn Fn() -> Vec<Shown> + 'g>,
}

/// The Gate's `CoreCalls` for one run of one pack's body.
pub(crate) struct GateCalls<'g> {
    gate: RefCell<&'g mut Gate>,
    outer: CallId,
    chain: Vec<Holder>,
    /// The first caller's proof of the outer act was at owner grade (`judge::ProvedActor::carries_owner_grade`).
    owner_grade: bool,
    for_whom: Option<Holder>,
    place: Place,
    times: Times,
    /// The number of the next verb called from this body.
    next: Cell<u32>,
    outside: RefCell<Vec<OutsideRequest>>,
    /// The held inner act this outer act waited on, when it was dropped: the same call is refused with its word.
    dropped: Option<(HeldId, Refusal)>,
    /// The pack whose body calls.
    pack: Name,
    /// The catalogue rows the port calls of this body were admitted on, each at the version read.
    bound: RefCell<std::collections::BTreeMap<RowKey, core_base::fingerprint::Id>>,
    header: PortFacts<'g>,
    /// The number of the next read outside of this body.
    reads: Cell<u16>,
    /// The refusal the act is stopped with, whatever its body does with it: the first call of a port operation the
    /// verb did not declare, or a request that carries a login (asked by this body or by a verb it called).
    stopped: RefCell<Option<Refusal>>,
}

impl<'g> GateCalls<'g> {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(gate: &'g mut Gate, pack: Name, outer: CallId, chain: Vec<Holder>, owner_grade: bool, for_whom: Option<Holder>, place: Place, times: Times, dropped: Option<(HeldId, Refusal)>, header: PortFacts<'g>) -> GateCalls<'g> {
        GateCalls { gate: RefCell::new(gate), outer, chain, owner_grade, for_whom, place, times, next: Cell::new(0), outside: RefCell::new(Vec::new()), dropped, pack, bound: RefCell::new(Default::default()), header, reads: Cell::new(0), stopped: RefCell::new(None) }
    }

    /// The requests that leave the vault, collected while the body ran, and what binds them: the
    /// catalogue row of every pack that took part in a port call, expected at the version its route
    /// was judged open on. The act's commit joins it, so a removal, a switch-off or a new pin that
    /// lands before the intent is journalled refuses the write whole (PK6, PK7).
    /// `Err`: the body called a port operation its verb did not declare, or a request carried a login; the act is
    /// stopped with that word.
    pub(crate) fn finish(self) -> Result<(Vec<OutsideRequest>, Batch), Refusal> {
        if let Some(refusal) = self.stopped.into_inner() {
            return Err(refusal);
        }
        let bound = self.bound.into_inner().into_iter().fold(Batch::new(), |batch, (key, version)| batch.expect(key, Expected::Version(version)));
        Ok((self.outside.into_inner(), bound))
    }

    /// PK6, PK7: a route through a port is open only while every pack that takes part (the pack
    /// that calls and the pack that declares the port) is active on the catalogue as it is NOW,
    /// with exactly the pin the tables of this call were built from (`core_pack::route_open`).
    fn route_through(&self, gate: &Gate, port: &Name) -> Result<(), Refusal> {
        let now = gate.store.snapshot();
        let declares = gate.tables.ports.declared(port).map(|d| d.owner.clone());
        for pack in [Some(self.pack.clone()), declares].into_iter().flatten().filter(|p| *p != core_pack::CORE) {
            let Some(pin) = gate.tables.pins.iter().find(|p| p.name == pack) else {
                return Err(Refusal::new(core_pack::words::ROUTE_HALTED, format!("the tables of this call were built from no pin of {pack}")));
            };
            let read = core_pack::read_row(&now, &pack)?;
            core_pack::route_open(read.as_ref().map(|(_, row)| row), pin)?;
            if let Some((row, _)) = read {
                self.bound.borrow_mut().insert(core_pack::catalogue::row_key(&pack), row.version());
            }
        }
        Ok(())
    }

    /// The refusal of an inner act, as this body is told it: now, or when this act runs again after the inner act it
    /// waited on ended. An inner act stopped for a guess at a kept value (`port_call`) would tell this body what
    /// that stop keeps from the inner one, so this act is stopped with the word too, and so is every body on the way.
    fn inner_refused(&self, refusal: Refusal) -> InnerCall {
        if refusal.word == crate::effect::words::REQUEST_CARRIES_LOGIN {
            self.stopped.borrow_mut().get_or_insert_with(|| refusal.clone());
        }
        InnerCall::Refused(refusal)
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
        // After a port operation the verb did not declare or a request that carried a login, the act is stopped:
        // every later call of the core by this body answers that refusal and starts nothing, whatever the body did
        // with it.
        if let Some(refusal) = self.stopped.borrow().clone() {
            return InnerCall::Refused(refusal);
        }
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
            return self.inner_refused(refusal.clone());
        }
        let Ok(mut gate) = self.gate.try_borrow_mut() else {
            return InnerCall::Refused(Refusal::new(super::words::NESTED_TOO_DEEP, "the Gate is already lent to a call of this body"));
        };
        match run_nested(&mut gate, req, Origin::Nested { outer: self.outer, chain: self.chain.clone() }, self.owner_grade, self.times) {
            CallAnswer::Done { output, .. } => InnerCall::Done(output),
            // The body is told which act waits; the Gate keeps the outer act waiting on it (`waiting::keep`) and gives this same inner act when the body runs again.
            CallAnswer::Held { held, .. } => InnerCall::Held(HeldAct(held.0)),
            CallAnswer::Refused { refusal, .. } => self.inner_refused(refusal),
        }
    }

    // TRIAL[seam-large-bytes]: briefs 06 and 22 stage the bytes with the act and read a range through the narrowed view of the row that uses them; the trial had neither.
    fn stage_blob(&self, _bytes: &[u8]) -> Result<BlobHash, Refusal> {
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, "a body cannot stage large bytes on this build"))
    }

    fn read_blob(&self, _view: &dyn View, row: &RowKey, _hash: &BlobHash, _range: ByteRange) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("a body cannot read the large bytes of a row of {} on this build", row.table)))
    }

    fn call_port(&self, call: &PortCall, request: &[u8], bound: Option<&BoundEnvelope>) -> PortAnswer {
        match self.port_call(call, request, bound) {
            Ok(answer) => answer,
            Err(refusal) => PortAnswer::Refused(refusal),
        }
    }
}

impl GateCalls<'_> {
    /// Card T12, "What a port call answers": by the reach the operation declares.
    fn port_call(&self, call: &PortCall, request: &[u8], bound: Option<&BoundEnvelope>) -> Result<PortAnswer, Refusal> {
        // The act was stopped by an earlier call of this body (an operation its verb did not declare, or a request
        // that carried a login): nothing more.
        if let Some(refusal) = self.stopped.borrow().clone() {
            return Err(refusal);
        }
        // The verb lists the port operations its body may call; a call beyond the list is stopped with a word that
        // names the missing line, and the act ends with it whatever the body does with the refusal.
        // TRIAL[gate-T12-undeclared-ask]: the builders' paragraph also opens one ask for the missing line; no ask is opened here.
        if !self.header.declared.contains(&call.line()) {
            let refusal = Refusal::new(crate::effect::words::OPERATION_NOT_DECLARED, format!("the verb {} called the operation {} of the port {}, and its declaration lists no such port operation: the missing line is `ports: {} {}`", self.header.act.verb, call.operation, call.port, call.port, call.operation));
            self.stopped.borrow_mut().get_or_insert_with(|| refusal.clone());
            return Err(refusal);
        }
        let lent = || Refusal::new(super::words::NESTED_TOO_DEEP, "the Gate is already lent to a call of this body");
        let reach = {
            let gate = self.gate.try_borrow().map_err(|_| lent())?;
            let Some(port) = gate.tables.ports.get(&call.port) else {
                return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("no port {} is declared in the tables of this call", call.port)));
            };
            // A port that lists no operations is called whole, inside the vault.
            let operation = port.operation(&call.operation);
            let reach = operation.map_or(Reach::Inside, |o| o.reach);
            if reach == Reach::Inside {
                // TRIAL[gate-g6-14]: a port another pack offers is filled by that pack's body or a host; only the ports through which a request leaves (`Ports::outside`) are built.
                return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("no port {} that answers inside the vault's machines is filled on this machine", call.port)));
            }
            // GA-10: on a copy that has not joined, nothing leaves.
            // TRIAL[gate-T12-read-on-a-copy]: the card holds a read outside on such a copy "like a queued send"; built: refused with the word, as a send is.
            if !gate.copy.joined {
                return Err(Refusal::new(crate::words::COPY_NOT_JOINED, format!("this copy has not joined a live machine, so nothing leaves through {}", call.port)));
            }
            if !gate.ports.outside.contains_key(&call.port) {
                return Err(Refusal::new(crate::words::NOT_AVAILABLE_HERE, format!("no port {} through which a request leaves is filled on this machine", call.port)));
            }
            self.route_through(&gate, &call.port)?;
            // Before it is journalled or sent: the request carries no login of its own. This refusal tells a body
            // whether bytes it chose are a value the keystore knows, so the act is stopped as for an undeclared
            // operation: it ends with the word and its receipt, whatever the body does with the refusal.
            if let Err(refusal) = crate::effect::clean_request(&gate, request) {
                self.stopped.borrow_mut().get_or_insert_with(|| refusal.clone());
                return Err(refusal);
            }
            if reach == Reach::EffectOutside {
                let mut outside = self.outside.borrow_mut();
                let number = outside.len() as u32;
                outside.push(OutsideRequest { port: call.port.clone(), request: request.to_vec(), operation: Some(call.operation.clone()), safe_to_repeat: operation.map(|o| o.safe_to_repeat), bound: bound.cloned(), look_up: operation.map(|o| o.look_up) });
                return Ok(PortAnswer::Journalled(RequestKey { act: self.outer.0, number }));
            }
            reach
        };
        debug_assert_eq!(reach, Reach::ReadOutside);
        let number = self.reads.get();
        self.reads.set(number.saturating_add(1));
        let mut gate = self.gate.try_borrow_mut().map_err(|_| lent())?;
        let carried = self.header.route.clone().map(|route| Carried::of(route, &(self.header.shown)()));
        crate::effect::read_outside(&mut gate, &self.header.act, carried.as_ref(), call, number, request, self.times).map(PortAnswer::Answered)
    }
}
