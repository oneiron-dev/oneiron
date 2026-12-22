use super::*;

impl<'g> GateCalls<'g> {
    /// One inner act of this body: a verb it called (`fills` is `None`), or the entry of the filler of a port
    /// operation it called, with the slot that call took. `caller` sets the holders and proof.
    /// `bound`: the row a fill is bound to, at the version this act's own view gave ([`Self::bound_row`]). The inner
    /// act carries it after every row THIS act is bound to, whether it is a fill or a verb this body called.
    /// `at`: the place the body named for it ([`Self::place_named`]); none: this act's own place.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn inner_act(
        &self,
        verb: &Name,
        input: Vec<u8>,
        caller: impl Into<InnerCaller>,
        fills: Option<(PortCall, CallId)>,
        bound: Option<(RowKey, core_base::fingerprint::Id)>,
        at: Option<Place>,
        forward: Option<(crate::types::CarriedBy, CallId)>,
    ) -> InnerCall {
        if let Some(refusal) = view_read::refuses(self, verb) {
            return InnerCall::Refused(refusal);
        }
        let caller = caller.into();
        let is_program = matches!(&caller, InnerCaller::Program(_));
        let (chain, of_first) = caller.with_proof(self.of_first);
        let (fills, slot) = fills.unzip();
        let (forward, forward_call) = forward.unzip();
        let forwarded = forward.is_some();
        let req = CallReq {
            call: slot
                .or(forward_call)
                .unwrap_or_else(|| self.inner_call(verb, &input)),
            verb: verb.clone(),
            input,
            // Not read: a nested call is proved by the outer act's holders (`judge::prove_actor`).
            presented: core_people::Presented::OneMachine,
            for_whom: self.for_whom,
            place: at.unwrap_or(self.place),
        };
        let inner_held = crate::judge::held_of(req.call);
        if let Some((held, refusal)) = &self.dropped
            && inner_held == *held
        {
            // The same inner act, decided: no second act is started (the seam's `InnerCall::Held`).
            let key = crate::effect::IntentKey {
                call: req.call,
                number: 0,
            };
            if self.gate.try_borrow().is_ok_and(|g| {
                g.attempt_stops_walk(key)
                    || super::held::is_policy_stopped(&g.store.snapshot(), &inner_held)
            }) {
                self.walk_stopped.set(true);
            }
            return self.inner_refused(refusal.clone());
        }
        let Ok(mut gate) = self.gate.try_borrow_mut() else {
            return InnerCall::Refused(Refusal::new(
                super::words::NESTED_TOO_DEEP,
                "the Gate is already lent to a call of this body",
            ));
        };
        let body_began = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let from_outer = super::FromOuter {
            inside_own_work: self.header.own_work && fills.is_some(),
            cover: self.header.cover.clone(),
            by_pack: Some(self.pack.clone()),
            random: Some(self.random.0),
            run: self.run.clone(),
            work_of_try: self.work_of_try,
            made_with: self.made_with.clone(),
            body_began: body_began.clone(),
            ..Default::default()
        };
        let program_opening = if is_program && !forwarded {
            self.outer_program_owner
                .map(opening::OuterProgramOwner::to_program_opening)
        } else {
            None
        };
        let from_outer = super::FromOuter {
            scope: self.scope,
            run_cut: self.run_cut,
            frozen_run_bound: (!forwarded)
                .then(|| self.frozen_run_bound.clone())
                .flatten(),
            plain_carry_work: self.plain_carry_work,
            program_opening,
            ..from_outer
        };
        // The logical depth of a fill: it travels in the origin, also of a held fill, so a chain of fills that is held
        // at each hop (one go, one more fill) ends at the same bound as one stack of calls.
        // How deep the calling act stands: its own depth when it is a fill, else what it carries as a verb called
        // from inside one. A fill made here is one deeper; a verb called here carries the calling act's depth on.
        let capture_dispatch = (self.pack == super::run_cut::spawn::DISPATCH_PACK
            && self.header.act.verb == super::run_cut::spawn::DISPATCH_SPAWN)
            .then(|| (req.input.clone(), req.place, chain.clone()));
        let origin = match (
            self.nested_origin(&gate, verb, chain, fills, bound),
            forward,
        ) {
            (
                Ok(Origin::Nested {
                    outer,
                    chain,
                    fills,
                    in_fill,
                    audience,
                    bound,
                    read,
                    ..
                }),
                Some(carried),
            ) => Origin::Nested {
                outer,
                chain,
                fills,
                in_fill,
                audience,
                bound,
                read,
                carried: Some(carried),
            },
            (Ok(origin), _) => origin,
            (Err(refusal), _) => return InnerCall::Refused(refusal),
        };
        let cut_scope = super::run_cut::ForwardCutScope::enter_if(forwarded, req.call);
        let key = crate::effect::IntentKey {
            call: req.call,
            number: 0,
        };
        let ran = run_nested(&mut gate, req, origin, of_first, from_outer, self.times);
        if slot.is_some() {
            let stop = match &ran.0 {
                CallAnswer::Held { receipt, .. } => {
                    receipt.word.is_some()
                        || gate.has_named_attempt(key)
                        || super::held::is_policy_held_or_stopped(
                            &gate.store.snapshot(),
                            &inner_held,
                        )
                }
                _ => {
                    gate.attempt_stops_walk(key)
                        || super::held::is_policy_stopped(&gate.store.snapshot(), &inner_held)
                }
            };
            if stop {
                self.walk_stopped.set(true);
            }
        }
        let gate_cut_refused = cut_scope.into_gate_cut_refused();
        // Needs BOOK-N2 and EXP-N1: the inner act committed, so this act's view reads the store as that commit left it
        // and the body is shown the rows its own inner act just wrote, through the same narrowing.
        if matches!(ran.0, CallAnswer::Done { .. }) {
            self.header
                .memory
                .act_view()
                .see_own_inner_commit(gate.store.snapshot());
        }
        match ran {
            // The inner act this act waited on ran, and its verb keeps no answer: the answer written for this one
            // hand-over is given to this same call, in this run alone.
            // What it was made from goes to this act's bind, kept answer and later calls, as for an inner act of this run.
            (CallAnswer::Done { .. }, Some(core_pack_api::AnswerNotAtHand::NotKept), _)
                if self
                    .handed
                    .as_ref()
                    .is_some_and(|(held, _)| *held == inner_held) =>
            {
                let Some((_, handed)) = &self.handed else {
                    return InnerCall::DoneNotAtHand(core_pack_api::AnswerNotAtHand::NotKept);
                };
                let read = handed.inner_read();
                self.read_bytes
                    .set(self.read_bytes.get() || read.read_bytes);
                self.read_inside.borrow_mut().push(read);
                InnerCall::Done(handed.answer.clone())
            }
            (CallAnswer::Done { .. }, Some(why), _) => InnerCall::DoneNotAtHand(why),
            (CallAnswer::Done { output, .. }, None, read) => {
                if let (Some((cap_input, cap_place, cap_chain)), Some(inner_read)) =
                    (capture_dispatch, read.as_ref())
                {
                    self.capture_dispatch_read(
                        &gate, verb, &cap_input, cap_place, &cap_chain, &output, inner_read,
                    );
                }
                // The bytes go to the body; what they were made from goes to the outer act's bind and kept answer.
                self.read_bytes.set(
                    self.read_bytes.get() || read.as_ref().is_some_and(|inner| inner.read_bytes),
                );
                self.read_inside.borrow_mut().extend(read);
                InnerCall::Done(output)
            }
            // The body is told which act waits; the Gate keeps the outer act waiting on it (`waiting::keep`) and gives this same inner act when the body runs again.
            (CallAnswer::Held { held, .. }, ..) => {
                // Noted for the end of this act: should it end without waiting, this inner act ends with it.
                gate.told_held.insert(self.outer);
                InnerCall::Held(HeldAct(held.0))
            }
            // The door of a fill's own slot turned the call (it left no receipt): the slot is bound to another
            // filler or request. The same word that comes up from the entry's own body is handed on as it is.
            // Need G34: a forward its TARGET refused once its body began is a carried answer too. The target's word
            // stands on the caller's receipt; the step is handed the Gate's one word and text and holds a carried
            // answer from then on. A stop for a guess at a kept value stops this act with that same refusal, so no
            // word or text of the target's is kept as the stop either. A refusal of the Gate's before the body began
            // goes on below as it came.
            (CallAnswer::Refused { refusal, .. }, ..)
                if forwarded && body_began.load(std::sync::atomic::Ordering::Relaxed) =>
            {
                self.forwarded_body_refused(refusal, gate_cut_refused)
            }
            (
                CallAnswer::Refused {
                    refusal,
                    receipt: None,
                },
                ..,
            ) if slot.is_some() && refusal.word == crate::words::CALL_ID_REUSED => {
                InnerCall::Refused(Refusal::new(super::words::FILL_CHANGED, refusal.why))
            }
            (CallAnswer::Refused { refusal, .. }, ..) => {
                if let Some((input, ..)) = capture_dispatch {
                    self.capture_unsaved_choice(&gate, verb, input, &refusal);
                }
                self.inner_refused(refusal)
            }
        }
    }
}
