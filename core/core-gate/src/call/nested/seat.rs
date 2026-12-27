//! Dispatch seat fill isolation (`dispatch.seat.run`), blind submission over `CoreCalls::forward`,
//! logical-step slot binding, and authenticated `agentdef` read capture for `dispatch.spawn`.

use super::{GateCalls, InnerCaller};
use crate::Gate;
use crate::call::run_cut::spawn::{
    AGENTDEF_GET, AGENTDEF_MADE_FROM, AGENTDEF_PACK, AGENTDEF_SEAT_OF, CapturedRead, DISPATCH_PACK,
    DISPATCH_SEAT_PORT, DISPATCH_SEAT_RUN, DISPATCH_SPAWN, DISPATCH_STEP,
};
use crate::call::run_cut::{self, RunCutRef};
use crate::call::{FromOuter, InnerRead, run_nested};
use crate::types::{CallId, CallReq, CarriedBy, Origin};
use core_base::register::{Name, Refusal};
use core_decls::grant::Holder;
use core_gate_read::carry;
use core_pack_api::{ActInput, AnswerNotAtHand, ContentHash, InnerCall, Pin, PortCall};
use core_rows::scope::Place;
use core_rows::store::View;
use core_run::WorkId;

impl GateCalls<'_> {
    /// True when this act's origin is an immediate (`depth == 1`) `dispatch.seat.run` fill
    /// invoked by `dispatch.step` outside any carried forward.
    pub(super) fn is_dispatch_seat_fill_call(&self) -> bool {
        let expected = PortCall::new(DISPATCH_SEAT_PORT, DISPATCH_SEAT_RUN);
        matches!(
            &self.header.act.origin,
            Origin::Nested {
                fills: Some(fill),
                carried: None,
                ..
            } if fill.depth == 1
                && fill.line == expected
                && fill.by_pack == DISPATCH_PACK
                && fill.by_verb == DISPATCH_STEP
        )
    }

    /// Resolves and authenticates the live carry session, work id, seat pin, and run-cut reference
    /// for the ONE immediate `dispatch.seat.run` fill of a dispatch child's work try.
    pub(super) fn seat_session(
        &self,
    ) -> Result<
        (
            carry::CarrySession,
            WorkId,
            Pin,
            RunCutRef,
            run_cut::ActiveCut,
        ),
        Refusal,
    > {
        let not_entry = || {
            Refusal::new(
                carry::words::NOT_A_CARRY_ENTRY,
                "only the immediate verified dispatch.seat.run fill of a dispatch child may forward",
            )
        };
        if !self.is_dispatch_seat_fill_call() {
            return Err(not_entry());
        }
        let work = self.work_of_try.ok_or_else(not_entry)?;
        let cut_ref = self.run_cut.ok_or_else(not_entry)?;
        if cut_ref.work != work.0 {
            return Err(not_entry());
        }
        let gate = self.gate.try_borrow().map_err(|_| {
            Refusal::new(
                super::super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            )
        })?;
        let read = gate.read_state(self.times);
        let active = run_cut::verify_ref(&read, &cut_ref).map_err(|_| {
            Refusal::new(
                carry::words::CARRY_SESSION_ENDED,
                "the dispatch child run or its cut binding is no longer live",
            )
        })?;
        let Some(seat_pin) = active.record.seat.clone() else {
            return Err(not_entry());
        };
        if seat_pin.name != self.pack || !read.tables.pins.contains(&seat_pin) {
            return Err(not_entry());
        }
        let session = carry::live_session(&read, work)?;
        if active.record.session != Some(session.id)
            || session.bridge != DISPATCH_PACK
            || session.seat.as_ref() != Some(&seat_pin)
        {
            return Err(Refusal::new(
                carry::words::CARRY_SESSION_ENDED,
                "the dispatch carry session does not match this child run or seat pin",
            ));
        }
        Ok((session, work, seat_pin, cut_ref, active))
    }

    /// Persisted logical-step digest for `work` (bound to `PackWorkRow::left`, which stays
    /// identical on redelivery of the same logical step and changes on every landed step advance).
    fn logical_step_tag(&self, work: WorkId) -> Vec<u8> {
        let left = self
            .gate
            .try_borrow()
            .ok()
            .and_then(|gate| core_run::read_pack_work(&gate.store.snapshot(), work))
            .and_then(|row| row.left().map(<[u8]>::to_vec));
        let mut tag = Vec::with_capacity(33);
        tag.push(u8::from(left.is_some()));
        let hash = ContentHash::of(left.as_deref().unwrap_or(&[]));
        tag.extend_from_slice(&hash.0);
        tag
    }

    /// Fill slot for `dispatch.step` calling `dispatch.seat.run`, bound to the child incarnation
    /// (`cut_ref.binding`) and logical step rather than raw `slot_base` alone.
    pub(super) fn dispatch_fill_slot(
        &self,
        line: &PortCall,
        request: &[u8],
        n: u32,
        cut_ref: RunCutRef,
    ) -> Option<CallId> {
        let Origin::Work { pack, work } = &self.header.act.origin else {
            return None;
        };
        let expected = PortCall::new(DISPATCH_SEAT_PORT, DISPATCH_SEAT_RUN);
        if *pack != DISPATCH_PACK
            || self.header.act.verb != DISPATCH_STEP
            || *line != expected
            || cut_ref.work != *work
        {
            return None;
        }
        let step_tag = self.logical_step_tag(WorkId(*work));
        Some(CallId::of(&[
            b"gate.dispatch.fill",
            &cut_ref.binding.to_stored()[..],
            &step_tag[..],
            line.port.as_str().as_bytes(),
            line.operation.as_str().as_bytes(),
            &n.to_le_bytes()[..],
            request,
        ]))
    }

    /// Blind submission path for a verified `dispatch.seat.run` fill: executes at most ONE
    /// forwarded call per step as the bound agent, keeps the target's real Gate answer and
    /// receipt, and returns a constant no-bytes acknowledgement (`DoneNotAtHand(Withheld)`)
    /// independent of target output, errors, or flags.
    pub(super) fn seat_forward(
        &self,
        verb: &Name,
        input: &[u8],
        narrowing: &core_pack_api::Narrowing,
    ) -> InnerCall {
        if let Some(refusal) = self.stopped.borrow().clone() {
            return InnerCall::Refused(refusal);
        }
        if self.blind_submitted.get() {
            return InnerCall::Refused(Refusal::new(
                carry::words::CARRY_ANSWER_NOT_KEPT,
                "a seat step may submit at most one forwarded call",
            ));
        }
        let (session, work, seat_pin, cut_ref, active) = match self.seat_session() {
            Ok(found) => found,
            Err(refusal) => return InnerCall::Refused(refusal),
        };
        // Mark submitted BEFORE invoking the target so a refusal still exhausts the one slot.
        self.blind_submitted.set(true);
        let (at, step_narrow_err) =
            self.blind_forward_target(verb, input, narrowing, &session, &active);
        let n = self.next.get();
        self.next.set(n.saturating_add(1));
        let ordinal = self.take_ordinal();
        let step_tag = self.logical_step_tag(work);
        let call = CallId::of(&[
            b"gate.seat.forward",
            &session.id.0.to_stored()[..],
            &cut_ref.binding.to_stored()[..],
            &step_tag[..],
        ]);
        let carried = CarriedBy {
            session: session.id,
            bridge: seat_pin.name.clone(),
            pin: seat_pin,
            step: self.outer,
            work: work.0,
        };
        self.run_blind_forward(
            verb,
            input.to_vec(),
            session.caller,
            at,
            carried,
            call,
            ordinal,
            step_narrow_err,
        );
        InnerCall::DoneNotAtHand(AnswerNotAtHand::Withheld)
    }

    fn blind_forward_target(
        &self,
        verb: &Name,
        input: &[u8],
        narrowing: &core_pack_api::Narrowing,
        session: &carry::CarrySession,
        active: &run_cut::ActiveCut,
    ) -> (Place, Option<Refusal>) {
        let (is_input_place, verb_power) = self
            .gate
            .try_borrow()
            .ok()
            .and_then(|g| {
                g.verbs.get(verb).map(|v| {
                    (
                        v.entry.decl.place == core_pack_api::PlaceFrom::Input,
                        v.entry.decl.power.clone(),
                    )
                })
            })
            .map_or((false, None), |(inp, p)| (inp, Some(p)));
        let frame_place = postcard::from_bytes::<ActInput>(input)
            .ok()
            .and_then(|f| f.place);
        let at = if is_input_place {
            frame_place.or(narrowing.place).unwrap_or(session.place)
        } else {
            narrowing.place.unwrap_or(session.place)
        };
        let cut_allows_verb = active.record.cut.allows_verb(verb)
            && active
                .record
                .powers
                .as_ref()
                .is_none_or(|ps| verb_power.as_ref().is_some_and(|vp| ps.contains(vp)));
        // Never drop a step narrowing refusal before the proved flight path: let the child's own
        // RunCut win with `gate.run_narrowed`, and otherwise deliver the step refusal through
        // `launch_cut_err` so `TABLE_RECEIPT` still records the real proved refusal receipt.
        let step_narrow_err = if narrowing
            .verbs
            .as_ref()
            .is_some_and(|verbs| !verbs.contains(verb))
            && cut_allows_verb
        {
            Some(Refusal::new(
                carry::words::CARRY_NOT_THIS_TARGET,
                format!("the step narrowed its forward to verbs other than {verb}"),
            ))
        } else if is_input_place
            && let Some(narrow_place) = narrowing.place
            && let Some(fp) = frame_place
            && !fp.is_inside(&narrow_place)
            && cut_allows_verb
            && active.record.cut.allows_place(&fp)
        {
            Some(Refusal::new(
                carry::words::CARRY_OUTSIDE_PLACE,
                "the forward frame names a place outside the step narrowing's place",
            ))
        } else {
            None
        };
        (at, step_narrow_err)
    }

    #[allow(clippy::too_many_arguments)]
    fn run_blind_forward(
        &self,
        verb: &Name,
        input: Vec<u8>,
        caller: Holder,
        at: Place,
        carried: CarriedBy,
        call: CallId,
        ordinal: u32,
        step_narrow_err: Option<Refusal>,
    ) {
        let (chain, of_first) = InnerCaller::from(vec![caller]).with_proof(self.of_first);
        let req = CallReq {
            call,
            verb: verb.clone(),
            input,
            presented: core_people::Presented::OneMachine,
            for_whom: self.for_whom,
            place: at,
        };
        let Ok(mut gate) = self.gate.try_borrow_mut() else {
            return;
        };
        let body_began = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let from_outer = FromOuter {
            cover: self.header.cover.clone(),
            by_pack: Some(self.pack.clone()),
            random: Some(self.random.0),
            run: self.run.clone(),
            work_of_try: self.work_of_try,
            made_with: self.made_with.clone(),
            body_began,
            scope: self.scope,
            run_cut: self.run_cut,
            plain_carry_work: self.plain_carry_work,
            launch_cut_err: step_narrow_err,
            ..Default::default()
        };
        let Ok(Origin::Nested {
            outer,
            chain,
            fills,
            in_fill,
            audience,
            bound,
            read,
            ordinal,
            ..
        }) = self.nested_origin(&gate, verb, chain, None, None, ordinal)
        else {
            return;
        };
        let origin = Origin::Nested {
            outer,
            chain,
            fills,
            in_fill,
            audience,
            bound,
            read,
            carried: Some(carried),
            ordinal,
        };
        // Blind submission: target keeps its real Gate disposition and receipt; neither its
        // output, errors, view commits, nor read-inside metadata reach the seat filler.
        let _ = run_nested(&mut gate, req, origin, of_first, from_outer, self.times);
    }

    /// Captures live authenticated `agentdef.{get,made_from,seat_of}` inner read answers executed
    /// by `dispatch.spawn` so `run_cut::spawn::bind_spawn` verifies them authoritatively at commit.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn capture_dispatch_read(
        &self,
        gate: &Gate,
        verb: &Name,
        input: &[u8],
        place: Place,
        chain: &[Holder],
        output: &[u8],
        inner_read: &InnerRead,
    ) {
        if self.pack != DISPATCH_PACK || self.header.act.verb != DISPATCH_SPAWN {
            return;
        }
        if ![
            AGENTDEF_GET,
            AGENTDEF_MADE_FROM,
            AGENTDEF_SEAT_OF,
            run_cut::spawn::forks::RESOLVE,
        ]
        .contains(verb)
        {
            return;
        }
        if !gate
            .verbs
            .get(verb)
            .is_some_and(|row| row.owner == AGENTDEF_PACK)
        {
            return;
        }
        let Some(agentdef_pin) = gate
            .tables
            .pins
            .iter()
            .find(|p| p.name == AGENTDEF_PACK)
            .cloned()
        else {
            return;
        };
        let snap = gate.store.snapshot();
        let mut served = Vec::with_capacity(inner_read.served.len());
        for key in &inner_read.served {
            let Some(row) = snap.get(key) else {
                return;
            };
            served.push((key.clone(), row.version()));
        }
        run_cut::spawn::record_inner_read(
            self.outer,
            CapturedRead {
                verb: verb.clone(),
                input: input.to_vec(),
                place,
                chain: chain.to_vec(),
                output: output.to_vec(),
                agentdef_pin,
                served,
            },
        );
    }

    /// Records that `agentdef` answered a choice of `dispatch.spawn` with "there is no such definition". It is the one
    /// refusal a fork goes on from, and the binder takes it from here alone: the dispatcher's word for it is no proof.
    pub(super) fn capture_unsaved_choice(
        &self,
        gate: &Gate,
        verb: &Name,
        input: Vec<u8>,
        refusal: &Refusal,
    ) {
        let own = |row: &crate::verbs::VerbRow| row.owner == AGENTDEF_PACK;
        if *verb == run_cut::spawn::forks::RESOLVE
            && refusal.word == run_cut::spawn::forks::NO_SUCH_DEFINITION
            && gate.verbs.get(verb).is_some_and(own)
        {
            run_cut::spawn::record_unsaved_choice(self.outer, input);
        }
    }
}
