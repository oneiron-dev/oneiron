use super::*;

struct InnerActPost {
    call: CallId,
    inner_held: HeldId,
    has_slot: bool,
    forwarded: bool,
    is_armers_program: bool,
    defer_stopped: bool,
    body_began: std::sync::Arc<std::sync::atomic::AtomicBool>,
    capture_dispatch: Option<Box<(Vec<u8>, Place, Vec<Holder>)>>,
}

pub(super) struct InnerActPrep {
    pub(super) prepared: Box<PreparedNested>,
    post: InnerActPost,
}

impl<'g, G: CallSource> GateCalls<'g, G> {
    #[inline(never)]
    pub(super) fn prepare_inner_act(
        &self,
        verb: &Name,
        input: Vec<u8>,
        caller: InnerCaller,
        at: Option<Place>,
        route: InnerRoute,
    ) -> Result<InnerActPrep, InnerCall> {
        if let Some(refusal) = view_read::refuses(self, verb) {
            return Err(InnerCall::Refused(refusal));
        }
        let is_program = matches!(&caller, InnerCaller::Program(_));
        let is_armers_program = matches!(&caller, InnerCaller::ArmersProgram(_));
        let is_chain = matches!(&caller, InnerCaller::Chain(..));
        let key = match &caller {
            InnerCaller::Chain(_, key) => *key,
            _ => None,
        };
        let (chain, of_first) = caller.with_proof(self.of_first);
        // Viewer reads disclose a refusal only after the served rows pass their disclosure checks.
        let defer_stopped = matches!(route, InnerRoute::Viewer);
        let forwarded = matches!(route, InnerRoute::Forward { .. });
        let has_slot = matches!(route, InnerRoute::Fill { .. });
        let (call_id, ordinal) = match &route {
            InnerRoute::Fill { slot, .. } | InnerRoute::Forward { slot, .. } => *slot,
            InnerRoute::Verb | InnerRoute::Viewer => {
                let call = if let Some(key) = key {
                    CallId::of(&[
                        b"gate.nested.keyed",
                        &self.slot_base(&input),
                        verb.as_str().as_bytes(),
                        &key.to_stored(),
                    ])
                } else {
                    self.inner_call(verb, &input)
                };
                (call, self.take_ordinal())
            }
        };
        let req = CallReq {
            call: call_id,
            verb: verb.clone(),
            input,
            // Not read: a nested call is proved by the outer act's holders (`judge::prove_actor`).
            presented: core_people::Presented::OneMachine,
            for_whom: if is_armers_program {
                None
            } else {
                self.for_whom
            },
            place: self.call_place(at),
        };
        let call = req.call;
        let inner_held = crate::judge::held_of(call);
        if let Some((held, refusal)) = &self.dropped
            && inner_held == *held
        {
            // The same inner act, decided: no second act is started (the seam's `InnerCall::Held`).
            let key = crate::effect::IntentKey { call, number: 0 };
            if self
                .gate
                .try_borrow()
                .is_ok_and(|g| g.stopped_walk(key, &inner_held))
            {
                self.walk_stopped.set(true);
            }
            return Err(if defer_stopped {
                InnerCall::Refused(refusal.clone())
            } else {
                self.inner_refused(refusal.clone())
            });
        }
        let gate = self.try_gate_mut().map_err(InnerCall::Refused)?;
        let body_began = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let program_opening = if is_program && !forwarded {
            self.outer_program_owner
                .map(opening::OuterProgramOwner::to_program_opening)
        } else {
            None
        };
        let from_outer = super::FromOuter {
            inside_own_work: self.header.own_work && is_chain && !forwarded,
            in_outcome: self.header.in_outcome && is_chain && !forwarded,
            cover: self.header.cover.clone(),
            by_pack: Some(self.pack.clone()),
            random: Some(self.random.0),
            run: self.run.clone(),
            work_of_try: self.work_of_try,
            made_with: self.made_with.clone(),
            body_began: body_began.clone(),
            scope: self.scope,
            run_cut: self.run_cut,
            contributors: self.contributor_ledger(),
            frozen_run_bound: (!forwarded)
                .then(|| self.frozen_run_bound.clone())
                .flatten(),
            plain_carry_work: self.plain_carry_work,
            program_opening,
            heard_rows: self.heard_rows.clone(),
            proved_destination_places: self.header.proved_destination_places.clone(),
            ..Default::default()
        };
        let capture_dispatch = (self.pack == super::run_cut::spawn::DISPATCH_PACK
            && self.header.act.verb == super::run_cut::spawn::DISPATCH_SPAWN)
            .then(|| Box::new((req.input.clone(), req.place, chain.clone())));
        let origin = self
            .nested_origin(&gate, verb, chain, route, ordinal)
            .map_err(InnerCall::Refused)?;
        drop(gate);
        Ok(InnerActPrep {
            prepared: Box::new(PreparedNested {
                req,
                origin,
                of_first,
                from_outer,
            }),
            post: InnerActPost {
                call,
                inner_held,
                has_slot,
                forwarded,
                is_armers_program,
                defer_stopped,
                body_began,
                capture_dispatch,
            },
        })
    }
}

impl<'g> GateCalls<'g> {
    #[inline(never)]
    fn finish_inner_act(
        &self,
        gate: &mut Gate,
        verb: &Name,
        post: InnerActPost,
        ran: Box<NestedOutcome>,
        gate_cut_refused: bool,
        seq_before: u64,
    ) -> InnerCall {
        let key = crate::effect::IntentKey {
            call: post.call,
            number: 0,
        };
        let NestedOutcome {
            answer,
            not_at_hand,
            read_inside,
        } = *ran;
        if post.has_slot {
            let stop = match &answer {
                CallAnswer::Held { receipt, .. } => {
                    receipt.word.is_some()
                        || gate.has_named_attempt(key)
                        || super::held::is_policy_held_or_stopped(
                            &gate.store.snapshot(),
                            &post.inner_held,
                        )
                }
                _ => {
                    gate.attempt_stops_walk(key)
                        || super::held::is_policy_stopped(&gate.store.snapshot(), &post.inner_held)
                }
            };
            if stop {
                self.walk_stopped.set(true);
            }
        }
        // Needs BOOK-N2 and EXP-N1: when the inner act committed, this act's view reads the store as
        // that commit left it and the body is shown the rows its own inner act just wrote. Plain
        // viewer reads leave nothing (`seq` unchanged), so keep the outer view's snapshot and caches.
        if !gate.read_only_eval
            && gate.seq() != seq_before
            && matches!(answer, CallAnswer::Done { .. })
        {
            self.header
                .memory
                .act_view()
                .see_own_inner_commit(gate.store.snapshot());
        }
        match (answer, not_at_hand, read_inside) {
            (CallAnswer::Done { .. }, Some(core_pack_api::AnswerNotAtHand::NotKept), _)
                if self
                    .handed
                    .as_ref()
                    .is_some_and(|(held, _)| *held == post.inner_held) =>
            {
                let (_, handed) = self.handed.as_ref().expect("matched held id");
                let read = handed.inner_read();
                self.read_bytes
                    .set(self.read_bytes.get() || read.read_bytes);
                self.read_inside.borrow_mut().push(read);
                InnerCall::Done(handed.answer.clone())
            }
            (CallAnswer::Done { .. }, Some(core_pack_api::AnswerNotAtHand::NotKept), _)
                if post.is_armers_program
                    && self
                        .program_answer_handed
                        .as_ref()
                        .is_some_and(|(call, _)| *call == post.call) =>
            {
                let (_, handed) = self
                    .program_answer_handed
                    .as_ref()
                    .expect("matched program call");
                let read = handed.inner_read();
                self.read_bytes
                    .set(self.read_bytes.get() || read.read_bytes);
                self.read_inside.borrow_mut().push(read);
                InnerCall::Done(handed.answer.clone())
            }
            (CallAnswer::Done { .. }, Some(why), _) => InnerCall::DoneNotAtHand(why),
            (CallAnswer::Done { output, .. }, None, read) => {
                if post.is_armers_program {
                    let (served, sources, read_bytes) = match read.as_ref() {
                        Some(inner) => (inner.served.as_slice(), &inner.sources, inner.read_bytes),
                        None => (&[][..], &core_scope::reader::Sources::Unproved, false),
                    };
                    let carried = crate::call::waiting::Handed::of(
                        output.clone(),
                        &Origin::Host,
                        &gate.store.snapshot(),
                        &[],
                        served,
                        sources,
                        read_bytes,
                    );
                    *self.program_answer_made.borrow_mut() = Some((post.call, carried));
                }
                if let (Some(captured), Some(inner_read)) = (post.capture_dispatch, read.as_ref()) {
                    let (cap_input, cap_place, cap_chain) = *captured;
                    self.capture_dispatch_read(
                        gate, verb, &cap_input, cap_place, &cap_chain, &output, inner_read,
                    );
                }
                self.read_bytes.set(
                    self.read_bytes.get() || read.as_ref().is_some_and(|inner| inner.read_bytes),
                );
                self.read_inside.borrow_mut().extend(read);
                InnerCall::Done(output)
            }
            (CallAnswer::Held { held, .. }, ..) => {
                gate.told_held.insert(self.outer);
                InnerCall::Held(HeldAct(held.0))
            }
            (CallAnswer::Refused { refusal, .. }, _, read)
                if post.forwarded && post.body_began.load(std::sync::atomic::Ordering::Relaxed) =>
            {
                if view_read::in_view_read() {
                    self.read_inside.borrow_mut().extend(read);
                }
                self.forwarded_body_refused(refusal, gate_cut_refused)
            }
            (
                CallAnswer::Refused {
                    refusal,
                    receipt: None,
                },
                _,
                read,
            ) if post.has_slot && refusal.word == crate::words::CALL_ID_REUSED => {
                if view_read::in_view_read() {
                    self.read_inside.borrow_mut().extend(read);
                }
                InnerCall::Refused(Refusal::new(super::words::FILL_CHANGED, refusal.why))
            }
            (CallAnswer::Refused { refusal, .. }, _, read) => {
                if view_read::in_view_read() {
                    self.read_inside.borrow_mut().extend(read);
                }
                if let Some(captured) = post.capture_dispatch {
                    let (input, ..) = *captured;
                    self.capture_unsaved_choice(gate, verb, input, &refusal);
                }
                if post.defer_stopped {
                    InnerCall::Refused(refusal)
                } else {
                    self.inner_refused(refusal)
                }
            }
        }
    }

    pub(super) fn inner_act(
        &self,
        verb: &Name,
        input: Vec<u8>,
        caller: impl Into<InnerCaller>,
        at: Option<Place>,
        route: InnerRoute,
    ) -> InnerCall {
        let prep = match self.prepare_inner_act(verb, input, caller.into(), at, route) {
            Ok(prep) => prep,
            Err(call) => return call,
        };
        let mut gate = match self.try_gate_mut() {
            Ok(gate) => gate,
            Err(refusal) => return InnerCall::Refused(refusal),
        };
        let seq_before = gate.seq();
        let cut_scope =
            super::run_cut::ForwardCutScope::enter_if(prep.post.forwarded, prep.post.call);
        let ran = run_nested_boxed(&mut gate, prep.post.call, prep.prepared, self.times);
        let gate_cut_refused = cut_scope.into_gate_cut_refused();
        self.finish_inner_act(
            &mut gate,
            verb,
            prep.post,
            ran,
            gate_cut_refused,
            seq_before,
        )
    }
}
