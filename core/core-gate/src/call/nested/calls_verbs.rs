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

macro_rules! slot_run_armers_program {
    () => {
        fn run_armers_program(&self, call: &core_pack_api::ArmersProgramCall) -> InnerCall {
            let Some(armed) = &self.armers_program else {
                return InnerCall::Refused(Refusal::new(
                    core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                    "this act is not a firing of a job declared to run its armer's program",
                ));
            };
            if let Some(refusal) = self.stopped.borrow().clone() {
                return InnerCall::Refused(refusal);
            }
            if let Err(refusal) = self.no_carried_answer_held() {
                return InnerCall::Refused(refusal);
            }
            #[derive(serde::Serialize)]
            enum CodeModeSource {
                #[allow(dead_code)]
                Vault,
                #[allow(dead_code)]
                Outside {
                    origin: String,
                },
                Record {
                    record: core_base::fingerprint::Id,
                },
                Skill {
                    skill: core_base::fingerprint::Id,
                },
            }
            #[derive(serde::Serialize)]
            struct CodeModeExecute<'a> {
                code: &'a str,
                input: &'a [u8],
                imports: &'a [Name],
                source: CodeModeSource,
                framed: &'a [Name],
                language: core_pack_api::ArmersProgramLanguage,
            }
            let (source, runner_verb) = {
                let Ok(gate) = self.gate.try_borrow() else {
                    return InnerCall::Refused(Refusal::new(
                        super::words::NESTED_TOO_DEEP,
                        "the Gate is already lent to a call of this body",
                    ));
                };
                if !gate
                    .folded
                    .people
                    .is_in(&core_people::PersonId(armed.armer))
                {
                    return InnerCall::Refused(Refusal::new(
                        core_grant::words::MISSING_POWER,
                        "the armer is no longer in the vault",
                    ));
                }
                let snap = gate.store.snapshot();
                let Some(row) = snap.get(&armed.program) else {
                    return InnerCall::Refused(Refusal::new(
                        core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                        "the watch's pinned program no longer stands",
                    ));
                };
                if row.stamp.who != armed.armer {
                    return InnerCall::Refused(Refusal::new(
                        core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                        "the watch's pinned program is no longer stamped as its armer's",
                    ));
                }
                let Some(id) = core_base::fingerprint::Id::from_stored(&armed.program.key) else {
                    return InnerCall::Refused(Refusal::new(
                        core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                        "the watch's pinned program key does not name a stored id",
                    ));
                };
                let source = if armed.program.table == core_rows::memory::TABLE_RECORD {
                    CodeModeSource::Record { record: id }
                } else if armed.program.table == core_rows::memory::TABLE_ENTITY
                    && super::arming::is_armers_program_skill(&gate, &row.kind)
                {
                    CodeModeSource::Skill { skill: id }
                } else {
                    return InnerCall::Refused(Refusal::new(
                        core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                        "the watch's pinned program is neither a Memory record nor a skill",
                    ));
                };
                let mut runners = gate.verbs.iter().filter(|row| {
                    row.entry.runs_caller_program
                        && row
                            .entry
                            .marks
                            .contains(&core_pack_api::VerbMark::RunsArmersProgram)
                });
                let runner_verb = match (runners.next(), runners.next()) {
                    (Some(row), None) => row.entry.decl.name.clone(),
                    (None, _) => {
                        return InnerCall::Refused(Refusal::new(
                            crate::words::NO_SUCH_VERB,
                            "no verb in force is declared to run an armer's program",
                        ));
                    }
                    (Some(_), Some(_)) => {
                        return InnerCall::Refused(Refusal::new(
                            core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                            "more than one verb in force claims to run an armer's program",
                        ));
                    }
                };
                (source, runner_verb)
            };
            let exec = CodeModeExecute {
                code: "",
                input: &call.input,
                imports: &call.imports,
                source,
                framed: &[],
                language: call.language,
            };
            let Ok(args) = postcard::to_allocvec(&exec) else {
                return InnerCall::Refused(Refusal::new(
                    core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                    "the watch's program call could not be encoded",
                ));
            };
            let frame = ActInput {
                args,
                ..ActInput::default()
            }
            .encode();
            self.inner_act(
                &runner_verb,
                frame,
                InnerCaller::ArmersProgram(Holder::person(armed.armer)),
                None,
                None,
                Some(self.place),
                None,
            )
        }
    };
}
pub(super) use slot_run_armers_program;

macro_rules! slot_firing_started_at {
    () => {
        fn firing_started_at(&self) -> Option<core_rows::scope::Moment> {
            self.armers_program.as_ref().and_then(|a| a.started_at)
        }
    };
}
pub(super) use slot_firing_started_at;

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
