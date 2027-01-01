//! Gate and read-only worker adapters for the same pack interface.
//! Only the live Gate can start an effect. A worker defers calls requiring live state.

use super::*;
use crate::effect::IntentKey;

fn missing_blob(row: &RowKey) -> Refusal {
    Refusal::new(
        words::NO_SUCH_LARGE_BYTES,
        format!(
            "no row of {} that this act may read uses those large bytes",
            row.table
        ),
    )
}

impl<'g, G: CallSource> GateCalls<'g, G> {
    fn blob_reader(&self, row: &RowKey) -> Result<std::cell::Ref<'_, &'g mut G>, Refusal> {
        self.ensure_running()?;
        if !(self.header.gives)(row) {
            return Err(missing_blob(row));
        }
        self.try_gate()
    }
}

fn allowed_pattern(snap: &core_store::Snapshot, tables: &core_pack::Tables) -> Option<Name> {
    core_secret::scan::allowed_pattern_in_force(
        crate::tables::value_at_vault(
            snap,
            &tables.keys,
            &core_secret::scan::KEY_SCAN_ALLOWS_PATTERN,
        )
        .as_ref(),
    )
}

fn classify_with_gate(
    gate: &crate::Gate,
    snap: &core_store::Snapshot,
    bytes: &[u8],
) -> core_pack_api::BlobTaint {
    let allowed = allowed_pattern(snap, &gate.tables);
    let custody: Vec<core_secret::CustodyRecord> = snap
        .scan(&core_secret::custody::TABLE_CUSTODY, b"")
        .into_iter()
        .filter_map(|(_, row)| crate::core_body::part_b::secret::custody_record_of(&row))
        .collect();
    match gate
        .keystore
        .classify_blob_taint(bytes, &custody, allowed.as_ref())
    {
        core_secret::BlobTaint::Clean => core_pack_api::BlobTaint::Clean,
        core_secret::BlobTaint::TaintedLive => core_pack_api::BlobTaint::TaintedLive,
        core_secret::BlobTaint::TaintedStale => core_pack_api::BlobTaint::TaintedStale,
    }
}

impl GateCalls<'_> {
    fn take_named_outcome<T>(
        &self,
        lookup: impl FnOnce(&Gate, IntentKey, Option<&[u8]>) -> Option<T>,
    ) -> Option<T> {
        let key = IntentKey {
            call: self.outer,
            number: 0,
        };
        let held = key.awaited();
        let answer = self.handed.as_ref().filter(|(id, _)| *id == held);
        if self.named_taken.get()
            || (answer.is_none() && !self.dropped.as_ref().is_some_and(|(id, _)| *id == held))
        {
            return None;
        }
        let gate = self.gate.try_borrow().ok()?;
        let outcome = lookup(&gate, key, answer.map(|(_, h)| h.answer.as_slice()))?;
        self.named_taken.set(true);
        self.walk_stopped.set(true);
        if let Some((_, handed)) = answer {
            self.read_bytes
                .set(self.read_bytes.get() || handed.read_bytes);
            self.read_inside.borrow_mut().push(handed.inner_read());
        }
        Some(outcome)
    }
}

macro_rules! shared_reads {
    () => {
        calls_grants::overrides!();

        fn memory(&self) -> &dyn core_rows::memory::MemoryCalls {
            &self.header.memory
        }

        fn row_writer_class(
            &self,
            _view: &dyn View,
            key: &RowKey,
        ) -> Option<core_rows::memory::WriterClass> {
            view_read::row_writer_class(self, key)
        }

        fn called_by_a_body(&self) -> bool {
            matches!(self.header.act.origin, Origin::Nested { .. })
        }

        fn calling_pack(&self) -> Option<Name> {
            self.calling.clone()
        }

        fn read_as_viewer(
            &self,
            verb: &Name,
            input: &[u8],
        ) -> Result<core_pack_api::ViewRead, Refusal> {
            view_read::read(self, verb, input)
        }

        // Sub-millisecond precision would let a body time individual reads and nested calls.
        fn act_spent_micros(&self) -> Result<u64, Refusal> {
            let now = self
                .gate
                .try_borrow()
                .ok()
                .and_then(|gate| gate.steady_micros());
            match (self.started, now) {
                (Some(started), Some(now)) => Ok(now.saturating_sub(started) / 1_000 * 1_000),
                _ => Err(Refusal::new(
                    core_pack_api::words::NO_ACT_TIME,
                    "the host handed this vault no steady clock, so the time of an act is not measured",
                )),
            }
        }

        fn reads_end_by(&self, deadline_ms: Option<u64>) -> Option<u64> {
            let ms = [deadline_ms, self.deadline_ms]
                .into_iter()
                .flatten()
                .min()?;
            let clock = self.gate.try_borrow().ok()?.step_clock()?;
            let end = self.started?.saturating_add(ms.saturating_mul(1_000));
            self.header.memory.act_view().end_reads_at(clock, end);
            Some(ms)
        }

        calls_settings::overrides!();

        calls_talk::overrides!();

        fn person_is_live_agent(&self, agent: Id) -> bool {
            self.check_live_agent(agent).unwrap_or(false)
        }

        fn agent_run(&self) -> Option<core_pack_api::body::AgentRun> {
            self.agent_run.clone()
        }

        fn actor_in_lineage_of(&self, person: Id) -> bool {
            if self.stopped.borrow().is_some() {
                return true;
            }
            if self
                .chain
                .iter()
                .any(|h| h.kind == core_decls::grant::HolderKind::Person && h.id == person)
            {
                return true;
            }
            if self.agent_run.as_ref().is_some_and(|ar| ar.agent == person) {
                return true;
            }
            if let Some(cut_ref) = &self.run_cut {
                let whole = self.header.memory.act_view().whole();
                let Some(rec) = run_cut::read_verified_record(&whole, cut_ref) else {
                    return true;
                };
                return rec.in_actor_lineage(person);
            }
            false
        }

        // The Gate scans all puts again at commit.
        fn first_secret_pattern(&self, content: &[u8]) -> Result<Option<Name>, Refusal> {
            self.ensure_running()?;
            let gate = self.try_gate()?;
            let allowed = allowed_pattern(&gate.snapshot(), &gate.tables);
            Ok(core_secret::scan::first_pattern_in_stored(
                content,
                allowed.as_ref(),
            ))
        }

        // The narrowed view records the read. Only the Gate can inspect its receipt.
        fn made_with_of_version(
            &self,
            _view: &dyn View,
            row: &RowKey,
            version: Id,
        ) -> Option<core_rows::act::MadeWith> {
            if self.stopped.borrow().is_some() {
                return None;
            }
            let shown = self
                .header
                .memory
                .act_view()
                .get(row)
                .filter(|shown| shown.version() == version)?;
            let gate = self.gate.try_borrow().ok()?;
            model_reads::made_with_of_receipt(&gate.snapshot(), shown.stamp.basis)
        }

        fn models_of_persons_acts(
            &self,
            person: Id,
            after: Option<(core_rows::scope::Moment, Id)>,
        ) -> Result<Vec<core_pack_api::ModelOfAct>, Refusal> {
            self.ensure_running()?;
            let gate = self.try_gate()?;
            model_reads::may_read_models_of(
                &gate.folded,
                &self.header.act.actor,
                &self.pack,
                self.calling.as_ref(),
                person,
                self.place,
            )?;
            Ok(model_reads::models_of_acts(&gate.snapshot(), person, after))
        }

        calls_evidence::overrides!();

        fn question_vector(&self, question: &str, within_ms: u64) -> Option<(Vec<f32>, Id)> {
            let gate = self.gate.try_borrow().ok()?;
            gate.question_vector(self.place, question, within_ms)
        }

        fn firing_started_at(&self) -> Option<core_rows::scope::Moment> {
            self.armers_program.as_ref().and_then(|a| a.started_at)
        }

        fn run_of_act(&self) -> Option<core_pack_api::ActRun> {
            self.run.clone()
        }

        // A pack can supply its own view. Only the Gate's narrowed view proves access.
        fn read_blob(
            &self,
            _view: &dyn View,
            row: &RowKey,
            hash: &BlobHash,
            range: ByteRange,
        ) -> Result<Vec<u8>, Refusal> {
            let gate = self.blob_reader(row)?;
            if !gate.row_uses(row, hash) {
                return Err(missing_blob(row));
            }
            let stretch = match gate.blobs().blob_range_checked(hash, range)? {
                core_store::BlobRangeOutcome::Missing => return Err(missing_blob(row)),
                core_store::BlobRangeOutcome::PastEnd(len) => {
                    return Err(Refusal::new(
                        words::RANGE_PAST_THE_END,
                        format!(
                            "the stretch from {} of {} bytes ends past the end of the {len} large bytes",
                            range.from, range.len
                        ),
                    ));
                }
                core_store::BlobRangeOutcome::Ready(stretch) => stretch,
            };
            // A served stretch must never outlive erasure in a kept answer.
            self.read_bytes.set(true);
            Ok(stretch)
        }
    };
}

impl CoreCalls for GateCalls<'_, Worker<'_>> {
    shared_reads!();

    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        if let Err(refusal) = self.ensure_running() {
            return InnerCall::Refused(refusal);
        }
        match self.placed(verb, input) {
            Ok((input, at)) => self.inner_read(verb, input, self.chain.clone().into(), at, false),
            Err(err) => InnerCall::Refused(err),
        }
    }
    fn has_embedder(&self) -> bool {
        let worker = self.gate.borrow();
        if worker.bound_index_space().is_some() {
            worker.deferred.set(true);
        }
        false
    }
    fn call_as_caller(&self, _: &Name, _: &[u8]) -> InnerCall {
        InnerCall::Refused(self.gate.borrow().defer())
    }
    fn inner_outcome(&self, _: &Name, _: &[u8]) -> Option<InnerCall> {
        Some(InnerCall::Refused(self.gate.borrow().defer()))
    }
    fn call_port(&self, _: &PortCall, _: &[u8], _: Option<&BoundEnvelope>) -> PortAnswer {
        PortAnswer::Refused(self.gate.borrow().defer())
    }
    fn fill_outcome(&self, _: &PortCall) -> Option<PortAnswer> {
        Some(PortAnswer::Refused(self.gate.borrow().defer()))
    }
    // Secret taint requires live keystore custody.
    fn bytes_taint(&self, _: &[u8]) -> Result<core_pack_api::BlobTaint, Refusal> {
        Err(self.gate.borrow().defer())
    }
    fn blob_taint(
        &self,
        _: &dyn View,
        _: &RowKey,
        _: &BlobHash,
    ) -> Result<core_pack_api::BlobTaint, Refusal> {
        Err(self.gate.borrow().defer())
    }
    fn stage_blob(&self, _: &[u8]) -> Result<BlobHash, Refusal> {
        Err(self.gate.borrow().defer())
    }
    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        Err(self.gate.borrow().defer())
    }
}

impl CoreCalls for GateCalls<'_> {
    fn note_run_fact(&self, fact: core_pack_api::run_evidence::ProducerFact) {
        self.run_facts.borrow_mut().push(fact);
    }

    shared_reads!();

    fn has_embedder(&self) -> bool {
        let gate = self.gate.try_borrow();
        gate.is_ok_and(|gate| gate.has_bound_embedder_for(self.place))
    }

    fn supersede_own_claim(
        &self,
        _view: &dyn View,
        kind: &core_rows::store::KindDecl,
        cx: &core_rows::memory::WriteContext,
        old: &RowKey,
        new: core_rows::memory::NewClaim,
    ) -> Result<(core_rows::memory::ClaimId, Batch), Refusal> {
        self.header.memory.supersede_own_claim(kind, cx, old, new)
    }

    // Only the calling pack can declare its child selector.
    fn delete_own_kind_picked(
        &self,
        view: &dyn View,
        cx: &core_rows::memory::WriteContext,
        key: &RowKey,
        pick: Option<core_pack_api::ChildPick>,
    ) -> Result<Batch, Refusal> {
        let kind = self
            .header
            .memory
            .act_view()
            .whole()
            .get(key)
            .map(|row| row.kind);
        let field = {
            let gate = self.try_gate()?;
            gate.compiled
                .iter()
                .filter(|d| d.name == self.pack)
                .flat_map(|d| d.parent_fields.iter())
                .find(|(named, _)| Some(named) == kind.as_ref())
                .map(|(_, field)| field.clone())
        };
        match field {
            Some(field) => self
                .header
                .memory
                .delete_own_kind_picked(cx, key, &field, pick),
            None => {
                core_rows::memory::MemoryCalls::delete_own_kind(&self.header.memory, view, cx, key)
            }
        }
    }

    fn bind_goes_with(
        &self,
        _view: &dyn View,
        entity: &RowKey,
        rows: &[RowKey],
    ) -> Result<Batch, Refusal> {
        self.header.memory.bind_goes_with(entity, rows)
    }

    fn work_not_asked_again(&self, kind: &Name, key: &[u8]) -> Option<Name> {
        let gate = self.gate.try_borrow().ok()?;
        let here = core_run::Here {
            machine: core_machine::MachineId(gate.machine),
            copy: gate.copy,
            now: self.times.authority,
        };
        core_run::pack_work_not_asked_again(
            &gate.store.snapshot(),
            &here,
            core_run::pack_work_id(&self.pack, kind, key),
        )
    }

    fn text_in_force(
        &self,
        path: &str,
        _built_with: &'static str,
    ) -> Result<core_pack_api::TextInForce, Refusal> {
        self.ensure_running()?;
        self.header.memory.text_in_force(&self.pack, path)
    }

    fn named_outcome(&self) -> Option<core_pack_api::outside::named::Outcome> {
        self.take_named_outcome(Gate::named_answer)
    }

    fn duplex_outcome(&self) -> Option<core_pack_api::outside::duplex::Outcome> {
        self.take_named_outcome(Gate::duplex_answer)
    }

    fn carry_session(&self) -> Option<core_pack_api::CarrySessionId> {
        if self.is_dispatch_seat_fill_call() {
            return self.seat_session().ok().map(|(session, ..)| session.id);
        }
        self.live_session().ok().map(|(session, _)| session.id)
    }

    // The target rechecks the session in its own snapshot.
    fn forward(
        &self,
        verb: &Name,
        input: &[u8],
        narrowing: &core_pack_api::Narrowing,
    ) -> InnerCall {
        if self.is_dispatch_seat_fill_call() {
            return self.seat_forward(verb, input, narrowing);
        }
        if let Err(refusal) = self.ensure_running() {
            return InnerCall::Refused(refusal);
        }
        // A second forward could carry bytes from the previous target.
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
        // The answer belongs only to this step, even when the work retries.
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
        let answer = self.inner_act(
            verb,
            input.to_vec(),
            vec![session.caller],
            Some(at),
            InnerRoute::Forward {
                carried,
                slot: (call, ordinal),
            },
        );
        if matches!(
            answer,
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) | InnerCall::Held(_)
        ) {
            self.carried_answer.set(true);
        }
        answer
    }

    fn call_as_caller(&self, verb: &Name, input: &[u8]) -> InnerCall {
        let caller = match self.program_caller(verb) {
            Ok(caller) => caller,
            Err(refusal) if refusal.word == carry::words::DIRECT_ONLY => {
                if let Some(answer) =
                    crate::call::setting_proposal::try_call_as_caller(self, verb, input)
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
            && self
                .gate
                .try_borrow()
                .is_ok_and(|gate| opening::has_outstanding_hold(&gate.store.snapshot(), self.outer))
        {
            return InnerCall::Refused(opening::concurrent_hold_refusal());
        }
        self.inner_act(verb, input, caller, at, InnerRoute::Verb)
    }

    fn run_armers_program(&self, call: &core_pack_api::ArmersProgramCall) -> InnerCall {
        let Some(armed) = &self.armers_program else {
            return InnerCall::Refused(Refusal::new(
                core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                "this act is not a firing of a job declared to run its armer's program",
            ));
        };
        if let Err(refusal) = self.ensure_running() {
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
                record: Id,
            },
            Skill {
                skill: Id,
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
            let gate = match self.try_gate() {
                Ok(gate) => gate,
                Err(refusal) => return InnerCall::Refused(refusal),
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
            let Some(id) = Id::from_stored(&armed.program.key) else {
                return InnerCall::Refused(Refusal::new(
                    core_pack_api::words::NOT_ARMERS_PROGRAM_JOB,
                    "the watch's pinned program key does not name a stored id",
                ));
            };
            let source = if armed.program.table == core_rows::memory::TABLE_RECORD {
                CodeModeSource::Record { record: id }
            } else if armed.program.table == core_rows::memory::TABLE_ENTITY
                && crate::call::arming::is_armers_program_skill(&gate, &row.kind)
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
            Some(self.place),
            InnerRoute::Verb,
        )
    }

    fn call_verb(&self, verb: &Name, input: &[u8]) -> InnerCall {
        self.call_in_slot(verb, input, None)
    }

    fn call_verb_keyed(&self, verb: &Name, input: &[u8], key: Id) -> InnerCall {
        self.call_in_slot(verb, input, Some(key))
    }

    // Read verbs stage in memory. Writes hold each encrypted part until the act ends.
    fn stage_blob(&self, bytes: &[u8]) -> Result<BlobHash, Refusal> {
        self.ensure_running()?;
        self.no_carried_answer_held()?;
        use crate::tables::keys;
        let mut gate = self.try_gate_mut()?;
        let (one, act) = (
            crate::tick::bound_in_force(&gate, &keys::LARGE_BYTES_ONE_MAX)?,
            crate::tick::bound_in_force(&gate, &keys::LARGE_BYTES_ACT_MAX)?,
        );
        let size = bytes.len() as u64;
        if let Some(one) = one.filter(|one| size > *one) {
            return Err(Refusal::new(
                words::LARGE_BYTES_OVER_BOUND,
                format!(
                    "{size} bytes staged at once, and the Setting {} allows {one}",
                    keys::LARGE_BYTES_ONE_MAX
                ),
            ));
        }
        let mut staged = self.staged.borrow_mut();
        let held = self.staged_sum.get();
        let hash = BlobHash::of(bytes);
        if staged.contains_key(&hash) {
            return Ok(hash);
        }
        if let Some(act) = act.filter(|act| held.saturating_add(size) > *act) {
            return Err(Refusal::new(
                words::LARGE_BYTES_OVER_BOUND,
                format!(
                    "{size} bytes staged after {held} in this act, and the Setting {} allows {act} for one act",
                    keys::LARGE_BYTES_ACT_MAX
                ),
            ));
        }
        let is_read = gate
            .tables
            .verbs
            .get(&self.header.act.verb)
            .is_some_and(|verb| !verb.decl.is_write());
        let part = if is_read {
            StagedPart::ephemeral(bytes.to_vec())
        } else {
            let part = StagedPart::scanned(bytes);
            crate::commit::stage_blob(&mut gate, bytes)?;
            // Inner and outer acts must release their holds independently.
            gate.staged_parts.push(hash);
            part
        };
        staged.insert(hash, part);
        self.staged_sum.set(held.saturating_add(size));
        Ok(hash)
    }

    fn call_port(
        &self,
        call: &PortCall,
        request: &[u8],
        bound: Option<&BoundEnvelope>,
    ) -> PortAnswer {
        self.no_carried_answer_held()
            .and_then(|()| self.port_call(call, request, bound))
            .unwrap_or_else(PortAnswer::Refused)
    }

    fn fill_outcome(&self, call: &PortCall) -> Option<PortAnswer> {
        self.fill_outcome_read(call)
            .unwrap_or_else(|refusal| Some(PortAnswer::Refused(refusal)))
    }

    fn inner_outcome(&self, verb: &Name, input: &[u8]) -> Option<InnerCall> {
        self.inner_outcome_read(verb, input)
            .unwrap_or_else(|refusal| Some(InnerCall::Refused(refusal)))
    }

    fn act_random(&self) -> Result<[u8; 32], Refusal> {
        let (seed, next) = &self.random;
        let n = next.get();
        next.set(n.saturating_add(1));
        Ok(*Id::of(
            crate::call::PURPOSE_ACT_RANDOM,
            &[seed, self.pack.as_str().as_bytes(), &n.to_le_bytes()],
        )
        .as_bytes())
    }

    fn guest_span(&self, phase: core_rows::time::GuestPhase) -> core_rows::time::GuestSpan {
        self.gate
            .try_borrow()
            .ok()
            .and_then(|gate| {
                gate.steps_now
                    .as_ref()
                    .map(|(_, steps)| steps.guest_span(phase))
            })
            .unwrap_or_else(core_rows::time::GuestSpan::off)
    }

    fn bytes_taint(&self, content: &[u8]) -> Result<core_pack_api::BlobTaint, Refusal> {
        self.ensure_running()?;
        let gate = self.try_gate()?;
        let snap = gate.store.snapshot();
        Ok(classify_with_gate(&gate, &snap, content))
    }

    // Classification never hands the bytes to the caller or sets `read_bytes`.
    fn blob_taint(
        &self,
        _view: &dyn View,
        row: &RowKey,
        hash: &BlobHash,
    ) -> Result<core_pack_api::BlobTaint, Refusal> {
        let gate = self.blob_reader(row)?;
        let snap = gate.store.snapshot();
        if !snap.blobs_of_row(row).contains(hash) {
            return Err(missing_blob(row));
        }
        let bytes = gate
            .store
            .blob_at(&snap, hash)?
            .ok_or_else(|| missing_blob(row))?;
        Ok(classify_with_gate(&gate, &snap, &bytes))
    }

    fn fork_context(&self, child: Id) -> Result<Option<Vec<u8>>, Refusal> {
        self.recorded_fork(child)
    }
    fn settled(&self) -> bool {
        self.settled
    }

    fn child_layout(&self) -> Result<Option<core_pack_api::body::ChildLayout>, Refusal> {
        self.board_seed()
    }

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
}
