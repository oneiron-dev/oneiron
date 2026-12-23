//! The writes (port of `commitment/write.rs`, `commitment_lifecycle.rs`, `commitment/instance_state.rs` and the
//! rules of `commitment/types.rs`): make, open, replace, keep, release, link. Each answers ids and states.

use super::jobs::task_seen;
use super::{
    CommitmentsBody, FIELD_PROMISE, FIELD_PROPOSAL, Held, derived, encode, kept, occurrence_key,
    occurrences_of, promise_key, read_promise, state_draft, writer,
};
use crate::forms::{
    BirthKind, KeepArgs, LinkArgs, Made, MakeArgs, Moved, OccurrenceRow, PartyKind, Promise,
    PromiseRef, ReleaseArgs, ReplaceArgs, Replaced, Settled, StateRow, Stated, Strength,
};
use crate::schedule::{self, ScheduleFault};
use crate::{FIELD_RELEASES, jobs, keys, kinds, receipts, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::grant::HolderKind;
use core_pack_api::rows::memory::{
    NewRecord, RecordBody, RecordId, Source, TABLE_RECORD, WriterClass,
};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, Row, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// One act as an entry is handed it: its context, its view and the core's calls.
pub(crate) struct Act<'a> {
    pub cx: &'a ActContext,
    pub view: &'a dyn View,
    pub core: &'a dyn CoreCalls,
}

/// What opening a promise's slots adds to an answer: the rows, the armings, the first occurrence.
pub(crate) struct Opened {
    pub batch: Batch,
    pub arms: Vec<(Name, RowKey, Moment)>,
    pub first: Option<Id>,
    pub next_slot: u64,
    /// The occurrence rows this pass put: a slot whose row stood, and a week jumped over, are not counted.
    pub put: u64,
}

impl CommitmentsBody {
    /// The old rules of a promise's form (`types.rs` `validate`, `payload.rs` `validate_schedule`), each bound a
    /// Setting with today's number; a refusal names the key that would let it through. Nothing is rewritten.
    fn check(&self, cx: &ActContext, promise: &Promise) -> Result<(), Refusal> {
        let unreadable = |why: &str| Refusal::new(words::INPUT_UNREADABLE, why);
        let text_max = self.bound(cx, &keys::TEXT_MAX);
        let reference_max = self.bound(cx, &keys::REFERENCE_MAX);
        if promise.content.text.is_empty() {
            return Err(unreadable("a promise's text must not be empty"));
        }
        if promise.content.text.len() > text_max {
            return Err(Refusal::new(
                words::TEXT_TOO_LONG,
                format!(
                    "the text is longer than {} ({text_max} bytes)",
                    keys::TEXT_MAX
                ),
            ));
        }
        for (reference, what) in [
            (promise.content.payload_ref.as_deref(), "payload reference"),
            (Some(promise.birth.reference.as_str()), "birth reference"),
        ] {
            match reference {
                Some("") => return Err(unreadable(&format!("a {what} must not be empty"))),
                Some(r) if r.len() > reference_max => {
                    return Err(Refusal::new(
                        words::REFERENCE_TOO_LONG,
                        format!(
                            "the {what} is longer than {} ({reference_max} bytes)",
                            keys::REFERENCE_MAX
                        ),
                    ));
                }
                _ => {}
            }
        }
        // The old `validate`: "commitment schedule payload must be present".
        let Some(s) = &promise.schedule else {
            return Err(unreadable("a promise's schedule must be present"));
        };
        schedule::check(s, self.bound(cx, &keys::SCHEDULE_TEXT_MAX)).map_err(|fault| match fault {
            ScheduleFault::Invalid(why) => unreadable(why),
            ScheduleFault::TooLong => Refusal::new(words::REFERENCE_TOO_LONG, format!("a schedule's text is longer than {}", keys::SCHEDULE_TEXT_MAX)),
            ScheduleFault::NotBuilt => Refusal::new(words::CALENDAR_RULE_NOT_BUILT, "a calendar rule, or a week outside UTC: the core has no one place for dates that expands it"),
        })?;
        // A promise is born not yet open or open; it is kept, released or replaced only by evidence or a move.
        if !matches!(promise.stated, Stated::NotYetOpen | Stated::Open) {
            return Err(unreadable("a promise is made not yet open or open"));
        }
        // The old `validate`: "agent-owed commitments must have commitment strength".
        if promise.obligor.kind == PartyKind::Agent && promise.strength != Strength::Commitment {
            return Err(unreadable(
                "what an agent owes must have the strength of a commitment",
            ));
        }
        Ok(())
    }

    /// The old link door's first refusal ("fulfillment source is not a task brief"): a task a promise names is one
    /// that `tasks.get` shows this act's caller.
    fn a_stored_task(&self, core: &dyn CoreCalls, task: Option<Id>) -> Result<(), Refusal> {
        match task.map(|task| task_seen(core, task, None)) {
            Some(None) => Err(Refusal::new(
                words::NOT_A_TASK,
                "the task named is no task that `tasks.get` shows the caller",
            )),
            _ => Ok(()),
        }
    }

    /// The record of a promise: its text is the record's text (found by words); its form, the text apart, is JSON
    /// in one field.
    fn put_promise(
        &self,
        cx: &ActContext,
        view: &dyn View,
        core: &dyn CoreCalls,
        promise: &Promise,
        written_from: Vec<RowKey>,
        extracted: bool,
    ) -> Result<(Id, Batch), Refusal> {
        let mut form = promise.clone();
        let text = std::mem::take(&mut form.content.text);
        let mut fields = BTreeMap::from([(
            FIELD_PROMISE.to_string(),
            serde_json::to_string(&form).expect("a promise encodes as JSON"),
        )]);
        if extracted {
            fields.insert(FIELD_PROPOSAL.to_string(), String::new());
        }
        // A witness's guess is a proposal: it is written as observed. A person's own promise is their statement;
        // what an agent promises is a model's output, never a person's word.
        let writer = writer(cx, core);
        let source = match writer.writer.class {
            WriterClass::Outside => Source::ToolOutput,
            _ if extracted => Source::Observed,
            WriterClass::Human => Source::UserStated,
            _ => Source::Generated,
        };
        let new = NewRecord {
            place: cx.place,
            text,
            fields,
            source,
            level: level::PRIVATE,
            written_from,
            origin: cx.act.to_stored().to_vec(),
            occurred: None,
        };
        let (RecordId(id), batch) =
            core.memory()
                .put_record(view, self.kind(&kinds::PROMISE), &writer, new)?;
        Ok((id, batch))
    }

    /// The rows a promise is born with beside its record, at the act's place: its state row and, when it is born
    /// open, its first slots with their deadlines.
    fn born(
        &self,
        cx: &ActContext,
        view: &dyn View,
        id: Id,
        promise: &Promise,
        mut state: StateRow,
        mut answer: Answer,
    ) -> (Option<Id>, Answer) {
        let mut first = None;
        if state.state == Stated::Open {
            let o = self.open_slots(cx, view, (id, cx.place), promise, &state, true);
            (state.next_slot, first) = (o.next_slot, o.first);
            answer.batch = std::mem::take(&mut answer.batch).and(o.batch);
            answer = arm_all(answer, o.arms);
        }
        answer.batch = std::mem::take(&mut answer.batch).put(state_draft(id, cx.place, &state));
        (first, answer)
    }

    /// The slots an open promise has from `state.next_slot` on that are made by now (the first always, when
    /// `first`), each an occurrence row armed for its first phase, and the arming of `commitments.project` for the
    /// next. A slot whose row stands is not made again: the occurrence's id comes from the promise and its window.
    pub(crate) fn open_slots(
        &self,
        cx: &ActContext,
        view: &dyn View,
        (id, place): (Id, Place),
        promise: &Promise,
        state: &StateRow,
        first: bool,
    ) -> Opened {
        let (opened_at, from_slot) = (state.opened_at, state.next_slot);
        let mut out = Opened {
            batch: Batch::new(),
            arms: Vec::new(),
            first: None,
            next_slot: from_slot,
            put: 0,
        };
        let occurrence_row = |slot: &schedule::Slot| OccurrenceRow {
            promise: id,
            ordinal: slot.ordinal,
            from: slot.from,
            to: slot.to,
            due: slot.due,
            settled: None,
            committed: Vec::new(),
        };
        let draft = |key: RowKey, row: &OccurrenceRow| {
            Draft::in_form(key, kinds::OCCURRENCE, place, row).expect("an occurrence row encodes")
        };
        let Some(s) = promise
            .schedule
            .as_ref()
            .filter(|_| schedule::comes_due(promise.schedule.as_ref(), promise.strength))
        else {
            // It comes due at no time: one occurrence with no due moment, so that it can be kept.
            if first {
                let slot = schedule::Slot {
                    ordinal: 0,
                    from: opened_at,
                    to: opened_at,
                    due: None,
                };
                let occurrence = schedule::occurrence_id(id, &slot);
                out.batch = out.batch.put(draft(
                    occurrence_key(id, occurrence),
                    &occurrence_row(&slot),
                ));
                out.first = Some(occurrence);
            }
            return out;
        };
        let lead = self.lead_ms(cx, promise);
        let per_pass = u64::try_from(self.int(cx, &keys::SLOTS_PER_PASS))
            .unwrap_or(0)
            .max(1);
        let start = if first {
            from_slot.max(schedule::first_index(s, opened_at))
        } else {
            from_slot
        };
        let mut k = schedule::not_before(s, start, opened_at, cx.at);
        let mut made = 0;
        while let Some(slot) = schedule::slot(s, k, opened_at) {
            if made >= per_pass
                || (!(first && made == 0) && schedule::made_at(s, &slot, lead) > cx.at)
            {
                break;
            }
            let occurrence = schedule::occurrence_id(id, &slot);
            let key = occurrence_key(id, occurrence);
            if view.get(&key).is_none() {
                out.batch = out.batch.put(draft(key.clone(), &occurrence_row(&slot)));
                out.put += 1;
                let due = slot.due.expect("a slot of a schedule has a due moment");
                out.arms.push((
                    jobs::PHASE,
                    key,
                    schedule::phase_at(due, slot.to, crate::forms::Phase::ComingDue, lead),
                ));
            }
            out.first = out.first.or(Some(occurrence));
            made += 1;
            k += 1;
        }
        out.next_slot = k;
        if let Some(next) = schedule::slot(s, k, opened_at) {
            out.arms.push((
                jobs::PROJECT,
                promise_key(id),
                schedule::made_at(s, &next, lead),
            ));
        }
        out
    }

    pub(super) fn select_power_for(
        &self,
        name: &Name,
        cx: &ActContext,
        view: &dyn View,
        input: &[u8],
    ) -> Result<core_pack_api::PowerRequirement, Refusal> {
        use core_pack_api::PowerRequirement;
        if name == &crate::verbs::MAKE {
            let args: MakeArgs = self.args(name, cx, input)?;
            self.check(cx, &args.promise)?;
            if args.task.is_some()
                && ![args.promise.obligor.entity, args.promise.counterpart].contains(&cx.actor.id)
                && args.promise.obligor.kind == PartyKind::Owner
            {
                return Ok(PowerRequirement::act_power());
            }
            return Ok(PowerRequirement::ordinary());
        }
        if name == &crate::verbs::LINK {
            let args: LinkArgs = self.args(name, cx, input)?;
            let held = read_promise(cx, view, args.promise)?;
            let bound = vec![(held.key.clone(), held.row.version())];
            if held.reads_as != Stated::Open {
                return Err(not_open(&held));
            }
            if ![held.promise.obligor.entity, held.promise.counterpart].contains(&cx.actor.id)
                && held.promise.obligor.kind == PartyKind::Owner
            {
                return Ok(PowerRequirement::act_power_bound(bound));
            }
            return Ok(PowerRequirement::ordinary_bound(bound));
        }
        Ok(PowerRequirement::ordinary())
    }

    pub(crate) fn make(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: MakeArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let MakeArgs {
            promise,
            task,
            born_from,
            extracted,
        } = args;
        self.check(cx, &promise)?;
        // A make that names a task is a link, under the link's rule.
        if task.is_some() && !a_party_of(cx, core, &promise) {
            return Err(not_a_party());
        }
        self.a_stored_task(core, task)?;
        // Who states a promise is read from the ACT, never from the input's flag alone: a promise found by
        // extraction, and one that an agent or a writer from outside states about what ANOTHER owes, is a PROPOSAL.
        // Whatever it states, it lands not yet open (no occurrence, no deadline, on no ledger) and takes effect
        // when a person opens it.
        let proposal = extracted || !states_their_own(cx, core, &promise);
        // The old write door ("new commitment status must be open"): not yet open is born only as a proposal or
        // as the draft of a signing document.
        if promise.stated == Stated::NotYetOpen
            && !proposal
            && promise.birth.kind != BirthKind::EsignDocument
        {
            return Err(Refusal::new(
                words::INPUT_UNREADABLE,
                "a promise is made not yet open only as a proposal or as the draft of a signing document",
            ));
        }
        let (id, batch) = self.put_promise(cx, view, core, &promise, born_from, proposal)?;
        let state = if proposal {
            Stated::NotYetOpen
        } else {
            promise.stated
        };
        let state = StateRow {
            state,
            task,
            replaced_by: None,
            next_slot: 0,
            opened_at: cx.at,
        };
        let (first, answer) = self.born(
            cx,
            view,
            id,
            &promise,
            state,
            Answer {
                batch,
                ..Answer::default()
            },
        );
        Ok(Answer {
            output: encode(&Made {
                promise: id,
                occurrence: first,
            }),
            ..answer
        }
        .ending_in(receipts::MADE))
    }

    pub(crate) fn open(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: PromiseRef,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let moved = Moved {
            promise: held.id,
            state: Stated::Open,
            task: held.state.task,
        };
        match held.reads_as {
            // Opened before: a repeated move adds nothing.
            Stated::Open => {
                return Ok(Answer {
                    output: encode(&moved),
                    ..Answer::default()
                });
            }
            Stated::NotYetOpen => {}
            _ => return Err(not_open(&held)),
        }
        // A proposal takes effect when a PERSON accepts it: the call of an agent or of a pack opens none.
        if held.proposal && writer(cx, core).writer.class != WriterClass::Human {
            return Err(Refusal::new(
                words::NOT_OPEN,
                "a promise found by extraction is a proposal: a person opens it",
            ));
        }
        let mut state = StateRow {
            state: Stated::Open,
            next_slot: 0,
            opened_at: cx.at,
            ..held.state.clone()
        };
        let o = self.open_slots(
            cx,
            view,
            (held.id, held.row.place),
            &held.promise,
            &state,
            true,
        );
        state.next_slot = o.next_slot;
        let batch = o.batch.put(state_draft(held.id, held.row.place, &state));
        Ok(Answer {
            output: encode(&moved),
            batch,
            ..arm_all(Answer::default(), o.arms)
        }
        .ending_in(receipts::OPENED))
    }

    pub(crate) fn replace(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ReplaceArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        // The old `can_transition_to`: only an open promise is superseded (one not yet open is opened or released).
        if held.reads_as != Stated::Open {
            return Err(not_open(&held));
        }
        let with = args.with;
        self.check(cx, &with)?;
        // THE ONE WHO OWES NEVER ENDS WHAT THEY OWE BY A REPLACE, in one call or in two. The replacement is in
        // force as the promise it replaces was (the old write door: "new commitment status must be open") and is
        // its writer's own statement, as a make that lands open.
        if with.stated != Stated::Open || !states_their_own(cx, core, &with) {
            return Err(Refusal::new(
                words::NOT_OPEN,
                "a replacement is made open, by a person or by the agent who owes it",
            ));
        }
        // It keeps who owes, to whom and how strongly. Any other replacement ends what the open promise owes, and
        // that rests on the word of the one it is owed to, as a release does: their own call.
        if (with.obligor, with.counterpart, with.strength)
            != (
                held.promise.obligor,
                held.promise.counterpart,
                held.promise.strength,
            )
        {
            self.word_of_the_counterpart(cx, view, &held, None)?;
        }
        // The new promise names the old as its source: an erase of what the old was born from takes both.
        let (new, batch) =
            self.put_promise(cx, view, core, &with, vec![held.key.clone()], false)?;
        let old_state = StateRow {
            state: Stated::Replaced,
            replaced_by: Some(new),
            ..held.state.clone()
        };
        let answer = disarm_all(
            Answer {
                batch: batch.put(state_draft(held.id, held.row.place, &old_state)),
                ..Answer::default()
            },
            view,
            &held,
        );
        let state = StateRow {
            state: with.stated,
            task: held.state.task,
            replaced_by: None,
            next_slot: 0,
            opened_at: cx.at,
        };
        let (first, answer) = self.born(cx, view, new, &with, state, answer);
        Ok(Answer {
            output: encode(&Replaced {
                old: held.id,
                new,
                occurrence: first,
            }),
            ..answer
        }
        .ending_in(receipts::REPLACED))
    }

    pub(crate) fn keep(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: KeepArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        // A keep needs a reference the vault holds and the call's view gives, of no KIND of this pack's own: a
        // promise (this one or another), an occurrence, a state row, a due record and an evidence prove nothing.
        let own = |row: Row| {
            self.declaration
                .kinds
                .iter()
                .any(|kind| kind.name == row.kind)
        };
        let reference = args
            .reference
            .filter(|key| view.get(key).is_some_and(|row| !own(row)))
            .ok_or_else(|| {
                Refusal::new(
                    words::NO_EVIDENCE,
                    "a keep names a row the vault holds that shows the promise kept",
                )
            })?;
        // The old rule of a witnessed fulfilment (`commitment_lifecycle.rs`, the fulfilment proposal: it "cannot
        // close the live obligation"): what an agent or a writer from outside says was kept is a witness's guess.
        // A person keeps by hand; a task's result keeps through the entry that hears.
        if writer(cx, core).writer.class != WriterClass::Human {
            return Err(Refusal::new(
                words::NO_EVIDENCE,
                "a keep by hand is a person's: what an agent says was kept closes nothing",
            ));
        }
        let held = read_promise(cx, view, args.promise)?;
        let key = occurrence_key(held.id, args.occurrence);
        let occurrence = view
            .get(&key)
            .and_then(|row| row.read_in_form::<OccurrenceRow>().ok())
            .ok_or_else(|| {
                Refusal::new(words::NO_SUCH_PROMISE, "no such occurrence of that promise")
            })?;
        let settled = Settled {
            promise: held.id,
            occurrence: Some(args.occurrence),
            evidence: None,
        };
        // A repeated close adds nothing.
        if kept(view, &occurrence) {
            return Ok(Answer {
                output: encode(&settled),
                ..Answer::default()
            });
        }
        // An occurrence whose promise was replaced or released, or is not yet open, acts no more.
        if held.reads_as != Stated::Open {
            return Err(not_open(&held));
        }
        let (evidence, answer) = self.settle(
            &Act { cx, view, core },
            &held,
            (key, occurrence),
            &reference,
            Answer::default(),
        )?;
        Ok(Answer {
            output: encode(&Settled {
                evidence: Some(evidence),
                ..settled
            }),
            ..answer
        }
        .ending_in(receipts::KEPT))
    }

    /// THE ONE PLACE an occurrence is settled as kept, for a keep by hand and for a heard result alike: the
    /// evidence is written, the occurrence names it, and the occurrence's deadlines end. Nothing is written over
    /// the promise: it reads as kept from this evidence, while the evidence stands. When the evidence goes, the
    /// entry that hears arms the deadlines again.
    pub(crate) fn settle(
        &self,
        act: &Act,
        held: &Held,
        (key, occurrence): (RowKey, OccurrenceRow),
        rests_on: &RowKey,
        mut answer: Answer,
    ) -> Result<(Id, Answer), Refusal> {
        let (evidence, batch) = self.put_evidence(act, held, Some(rests_on), "kept")?;
        let row = OccurrenceRow {
            settled: Some(evidence),
            ..occurrence
        };
        let batch = batch.put(
            Draft::in_form(key.clone(), kinds::OCCURRENCE, held.row.place, &row)
                .expect("an occurrence row encodes"),
        );
        answer.batch = std::mem::take(&mut answer.batch).and(batch);
        Ok((evidence, answer.disarming(jobs::PHASE, key)))
    }

    pub(crate) fn release(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: ReleaseArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let settled = Settled {
            promise: held.id,
            occurrence: None,
            evidence: None,
        };
        let rests_on = match held.reads_as {
            Stated::Released => {
                return Ok(Answer {
                    output: encode(&settled),
                    ..Answer::default()
                });
            }
            // The old `Inert -> Released`, and its cases only: a promise not yet open was never in force, so
            // nobody's word about it is asked, but it is not anyone's to end. The draft of a signing document is
            // released by the one who made it (a void, an expiry) or by the one it would be owed to (a decline); a
            // proposal by a PERSON, as only a person accepts one.
            Stated::NotYetOpen => {
                let theirs = match held.proposal {
                    true => writer(cx, core).writer.class == WriterClass::Human,
                    false => [held.row.stamp.who, held.promise.counterpart].contains(&cx.actor.id),
                };
                if !theirs {
                    return Err(Refusal::new(
                        words::NOT_OPEN,
                        "a promise not yet open is released by the one who made it or the one it would be owed to, a proposal by a person",
                    ));
                }
                None
            }
            Stated::Open => self.word_of_the_counterpart(cx, view, &held, args.word)?,
            _ => return Err(not_open(&held)),
        };
        let (evidence, batch) = self.put_evidence(
            &Act { cx, view, core },
            &held,
            rests_on.as_ref(),
            "released",
        )?;
        let state = StateRow {
            state: Stated::Released,
            ..held.state.clone()
        };
        let answer = Answer {
            output: encode(&Settled {
                evidence: Some(evidence),
                ..settled
            }),
            batch: batch.put(state_draft(held.id, held.row.place, &state)),
            ..Answer::default()
        };
        Ok(disarm_all(answer, view, &held).ending_in(receipts::RELEASED))
    }

    /// The rule of evidence for ending what an OPEN promise owes (a release, and a replacement that changes who
    /// owes, to whom or how strongly): it rests on the word of the one it is owed to,
    /// ABOUT THIS PROMISE. Either the Gate judged this very call as theirs (the evidence this act writes is then
    /// their row about the promise: `None`), or the call names a record they wrote whose field
    /// `commitments.releases` holds this promise's id. What a caller points at is data: a row of theirs about
    /// anything else, and any row of anyone else's, releases nothing.
    // CHOICE[release-word]: "about this promise" is a field the pack publishes; a row's sources are not readable
    // through the contract. Who wrote a row is the Gate's stamp, proved on the machine that applied the act (C-4).
    fn word_of_the_counterpart(
        &self,
        cx: &ActContext,
        view: &dyn View,
        held: &Held,
        word: Option<RowKey>,
    ) -> Result<Option<RowKey>, Refusal> {
        let counterpart = held.promise.counterpart;
        if cx.actor.kind == HolderKind::Person && cx.actor.id == counterpart {
            return Ok(None);
        }
        let about_this = |key: &RowKey| {
            let row = view
                .get(key)
                .filter(|row| key.table == TABLE_RECORD && row.stamp.who == counterpart)?;
            row.read::<RecordBody>()?
                .fields
                .get(FIELD_RELEASES)
                .filter(|named| **named == held.id.to_hex())
                .map(|_| ())
        };
        match word.filter(|key| about_this(key).is_some()) {
            Some(word) => Ok(Some(word)),
            None => Err(Refusal::new(
                words::NO_EVIDENCE,
                "what an open promise owes ends only on the word of the one it is owed to, about this promise",
            )),
        }
    }

    pub(crate) fn link(
        &self,
        cx: &ActContext,
        view: &dyn View,
        args: LinkArgs,
        core: &dyn CoreCalls,
    ) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        // The old link door: "brief fulfillment link requires an open commitment" (one not yet open was never open).
        if held.reads_as != Stated::Open {
            return Err(not_open(&held));
        }
        // A link names the task whose result will keep the promise, whoever holds and finishes it: the act of the
        // one who owes or of the one it is owed to. Anyone else's link is a witness's guess. (A replace carries the
        // task a party linked.)
        if !a_party_of(cx, core, &held.promise) {
            return Err(not_a_party());
        }
        self.a_stored_task(core, args.task)?;
        let state = StateRow {
            task: args.task,
            ..held.state.clone()
        };
        let batch = Batch::new().put(state_draft(held.id, held.row.place, &state));
        Ok(Answer {
            output: encode(&Moved {
                promise: held.id,
                state: state.state,
                task: args.task,
            }),
            batch,
            ..Answer::default()
        })
    }

    /// The evidence: a record that names the promise and the row it rests on as its sources, so an erase of
    /// either takes it. It holds the move's word and no content.
    fn put_evidence(
        &self,
        act: &Act,
        held: &Held,
        rests_on: Option<&RowKey>,
        word: &str,
    ) -> Result<(Id, Batch), Refusal> {
        let origin = [
            act.cx.act.to_stored().as_slice(),
            &held.id.to_stored(),
            rests_on.map_or(&[][..], |key| &key.key),
        ]
        .concat();
        let written_from = std::iter::once(held.key.clone())
            .chain(rests_on.cloned())
            .collect();
        let writer = writer(act.cx, act.core);
        let new = NewRecord {
            place: held.row.place,
            text: word.to_string(),
            fields: BTreeMap::new(),
            source: derived(&writer),
            level: level::PRIVATE,
            written_from,
            origin,
            occurred: None,
        };
        let (RecordId(id), batch) =
            act.core
                .memory()
                .put_record(act.view, self.kind(&kinds::EVIDENCE), &writer, new)?;
        Ok((id, batch))
    }
}

/// Adds every arming to an answer.
pub(crate) fn arm_all(answer: Answer, arms: Vec<(Name, RowKey, Moment)>) -> Answer {
    arms.into_iter()
        .fold(answer, |answer, (job, key, at)| answer.arming(job, key, at))
}

/// Disarms the promise's projection and every phase of its occurrences: no deadline outlives what it was armed for.
fn disarm_all(answer: Answer, view: &dyn View, held: &Held) -> Answer {
    let answer = answer.disarming(jobs::PROJECT, held.key.clone());
    occurrences_of(view, held.id)
        .into_iter()
        .fold(answer, |answer, (key, _, _)| {
            answer.disarming(jobs::PHASE, key)
        })
}

/// Whether the act's PROVED writer states this promise for themselves: a person's own call, or the call of the
/// agent who owes it. What an agent or a writer from outside says ANOTHER owes is a witness's guess.
fn states_their_own(cx: &ActContext, core: &dyn CoreCalls, promise: &Promise) -> bool {
    let by = writer(cx, core).writer;
    by.class == WriterClass::Human
        || (by.class == WriterClass::Agent
            && promise.obligor.kind == PartyKind::Agent
            && promise.obligor.entity == by.id)
}

/// The obligor and counterpart link in their own right. Only an Owner-kind promise
/// admits the verb's Owner opening in place of either party.
fn a_party_of(cx: &ActContext, core: &dyn CoreCalls, promise: &Promise) -> bool {
    [promise.obligor.entity, promise.counterpart].contains(&cx.actor.id)
        || (promise.obligor.kind == PartyKind::Owner && core.grant_basis().is_granted())
}

fn not_a_party() -> Refusal {
    Refusal::new(
        words::NOT_A_PARTY,
        "a link, or a make that names a task, is the act of the one who owes the promise or of the one it is owed to",
    )
}

fn not_open(held: &Held) -> Refusal {
    Refusal::new(
        words::NOT_OPEN,
        format!(
            "the promise is {:?}: this move is not open to it",
            held.reads_as
        ),
    )
}
