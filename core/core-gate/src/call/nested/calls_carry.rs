macro_rules! slot_carry_session {
    () => {
        fn carry_session(&self) -> Option<core_pack_api::CarrySessionId> {
            if self.is_dispatch_seat_fill_call() {
                return self.seat_session().ok().map(|(session, ..)| session.id);
            }
            self.live_session().ok().map(|(session, _)| session.id)
        }
    };
}
pub(super) use slot_carry_session;

macro_rules! slot_forward {
    () => {
        // Need G34: the forward of a step of a bridge's run, for the person its session binds. The session is read in
        // the store as it stands; the inner act's own judgement reads it again in its snapshot (`carry::prove_forwarded`).
        fn forward(
            &self,
            verb: &Name,
            input: &[u8],
            narrowing: &core_pack_api::Narrowing,
        ) -> InnerCall {
            if self.is_dispatch_seat_fill_call() {
                return self.seat_forward(verb, input, narrowing);
            }
            if let Some(refusal) = self.stopped.borrow().clone() {
                return InnerCall::Refused(refusal);
            }
            // Until the answer's way back is built (run 3), a step that was handed a carried answer forwards nothing
            // more, a read or a write: no later act carries the answer's bytes on.
            if let Err(refusal) = self.no_carried_answer_held() {
                return InnerCall::Refused(refusal);
            }
            let (session, work) = match self.live_session() {
                Ok(found) => found,
                Err(refusal) => return InnerCall::Refused(refusal),
            };
            if narrowing
                .verbs
                .as_ref()
                .is_some_and(|verbs| !verbs.contains(verb))
            {
                return InnerCall::Refused(Refusal::new(
                    carry::words::CARRY_NOT_THIS_TARGET,
                    format!("the step narrowed its forward to verbs other than {verb}"),
                ));
            }
            let at = narrowing.place.unwrap_or(session.place);
            if !at.is_inside(&session.place) {
                return InnerCall::Refused(Refusal::new(
                    carry::words::CARRY_OUTSIDE_PLACE,
                    "the step names a place outside its session's place",
                ));
            }
            // A forward's id is its own (the session, this step's act, the n-th call): no call of `call_verb` and no
            // later try finds it, so a forward's answer is served to this step alone (DESIGN-READING line 9).
            let n = self.next.get();
            self.next.set(n.saturating_add(1));
            let ordinal = self.take_ordinal();
            let call = CallId::of(&[
                b"gate.forward",
                &session.id.0.to_stored()[..],
                &self.outer.0.to_stored()[..],
                &n.to_le_bytes()[..],
                verb.as_str().as_bytes(),
            ]);
            let carried = crate::types::CarriedBy {
                session: session.id,
                bridge: session.bridge.clone(),
                pin: session.pin.clone(),
                step: self.outer,
                work: work.0,
            };
            // An answer, or a refusal of the target's (`inner_act` hands the Gate's word for it), is a carried answer.
            let answer = self.inner_act(
                verb,
                input.to_vec(),
                vec![session.caller],
                None,
                None,
                Some(at),
                Some((carried, call, ordinal)),
            );
            if matches!(
                answer,
                InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_)
            ) {
                self.carried_answer.set(true);
            }
            answer
        }
    };
}
pub(super) use slot_forward;
