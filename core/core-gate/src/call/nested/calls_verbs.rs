macro_rules! slot_call_as_caller {
    () => {
        fn call_as_caller(&self, verb: &Name, input: &[u8]) -> InnerCall {
            let caller = match self.program_caller(verb) {
                Ok(caller) => caller,
                Err(refusal) if refusal.word == carry::words::DIRECT_ONLY => {
                    if let Some(answer) =
                        super::setting_proposal::try_call_as_caller(self, verb, input)
                    {
                        return answer;
                    }
                    return opening::call_direct_only(self, verb, input);
                }
                Err(refusal) => return InnerCall::Refused(refusal),
            };
            let (input, at) = match self.placed(verb, input) {
                Ok(pair) => pair,
                Err(refusal) => return InnerCall::Refused(refusal),
            };
            if self.outer_program_owner.is_some()
                && !opening::is_replaying_inner(self, verb, &input)
                && self.gate.try_borrow().is_ok_and(|gate| {
                    opening::has_outstanding_hold(&gate.store.snapshot(), self.outer)
                })
            {
                return InnerCall::Refused(opening::concurrent_hold_refusal());
            }
            self.inner_act(verb, input, caller, None, None, at, None)
        }
    };
}
pub(super) use slot_call_as_caller;

macro_rules! slot_call_verb {
    () => {
        fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
            // After a port operation the verb did not declare or a request that carried a login, the act is stopped:
            // every later call of the core by this body answers that refusal and starts nothing, whatever the body did
            // with it.
            if let Some(refusal) = self.stopped.borrow().clone() {
                return InnerCall::Refused(refusal);
            }
            if let Err(refusal) = self.no_carried_answer_held() {
                return InnerCall::Refused(refusal);
            }
            if let Some(answer) = home_reads::try_read(self, verb, input) {
                return answer;
            }
            match self.placed(verb, input) {
                Ok((input, at)) => {
                    self.inner_act(verb, input, self.chain.clone(), None, None, at, None)
                }
                Err(refusal) => InnerCall::Refused(refusal),
            }
        }
    };
}
pub(super) use slot_call_verb;

macro_rules! slot_inner_outcome {
    () => {
        fn inner_outcome(&self, verb: &Name, input: &[u8]) -> Option<InnerCall> {
            self.inner_outcome_read(verb, input)
                .unwrap_or_else(|refusal| Some(InnerCall::Refused(refusal)))
        }
    };
}
pub(super) use slot_inner_outcome;

macro_rules! slot_take_waiting_outer_verb {
    () => {
        fn take_waiting_outer_verb(
            &self,
            cx: &core_pack_api::ActContext,
            verb: &Name,
            args: &[u8],
        ) -> Option<Name> {
            if self.stopped.borrow().is_some() {
                return None;
            }
            let matched = self.waiting_inner.borrow_mut().take_if(|w| {
                w.act == cx.act
                    && w.actor == cx.actor
                    && w.for_whom == cx.for_whom
                    && w.place == cx.place
                    && w.verb == *verb
                    && w.args.as_slice() == args
            })?;
            self.bound
                .borrow_mut()
                .insert(matched.row_key, matched.row_version);
            *self.waiting_outer_view.borrow_mut() = matched.outer_view;
            Some(matched.outer_verb)
        }
    };
}
pub(super) use slot_take_waiting_outer_verb;

macro_rules! slot_waiting_outer_reads_record {
    () => {
        fn waiting_outer_reads_record(&self, key: &RowKey) -> bool {
            if self.stopped.borrow().is_some() {
                return false;
            }
            let view = self.waiting_outer_view.borrow();
            let Some(outer) = view.as_ref() else {
                return false;
            };
            let memory = outer.memory();
            if outer.get(key).is_some() {
                core_rows::memory::MemoryCalls::read_row(&memory, outer, key).is_some()
            } else {
                core_rows::memory::MemoryCalls::read_archived_row(&memory, outer, key).is_some()
            }
        }
    };
}
pub(super) use slot_waiting_outer_reads_record;
