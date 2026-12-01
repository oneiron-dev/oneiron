//! The writes (port of `commitment/write.rs`, `commitment_lifecycle.rs`, `commitment/instance_state.rs` and the
//! rules of `commitment/types.rs`): make, open, replace, keep, release, link. Each answers ids and states.

use super::{CommitmentsBody, FIELD_PROMISE, FIELD_PROPOSAL, Held, encode, occurrence_key, occurrences_of, promise_key, read_promise, state_key, writer};
use crate::forms::{KeepArgs, LinkArgs, MakeArgs, Made, Moved, OccurrenceRow, PartyKind, Promise, PromiseRef, ReleaseArgs, ReplaceArgs, Replaced, Settled, Stated, Strength};
use crate::schedule::{self, ScheduleFault};
use crate::{jobs, keys, kinds, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::rows::memory::{NewRecord, RecordId, Source};
use core_pack_api::rows::scope::{Moment, Place, level};
use core_pack_api::rows::store::{Batch, Draft, RowKey, View};
use core_pack_api::{ActContext, Answer, CoreCalls};
use std::collections::BTreeMap;

/// What opening a promise's slots adds to an answer: the rows, the armings, the first occurrence.
pub(crate) struct Opened {
    pub batch: Batch,
    pub arms: Vec<(core_pack_api::base::register::Name, RowKey, Moment)>,
    pub first: Option<Id>,
    pub next_slot: u64,
}

impl CommitmentsBody {
    /// The old rules of a promise's form (`types.rs` `validate`, `payload.rs` `validate_schedule`), each bound a
    /// Setting with today's number; a refusal names the key that would let it through.
    fn check(&self, cx: &ActContext, promise: &mut Promise) -> Result<(), Refusal> {
        let text_max = self.bound(cx, &keys::TEXT_MAX);
        let reference_max = self.bound(cx, &keys::REFERENCE_MAX);
        if promise.content.text.is_empty() {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a promise's text must not be empty"));
        }
        if promise.content.text.len() > text_max {
            return Err(Refusal::new(words::TEXT_TOO_LONG, format!("the text is longer than {} ({text_max} bytes)", keys::TEXT_MAX)));
        }
        for (reference, what) in [(promise.content.payload_ref.as_deref(), "payload reference"), (Some(promise.birth.reference.as_str()), "birth reference")] {
            match reference {
                Some("") => return Err(Refusal::new(words::INPUT_UNREADABLE, format!("a {what} must not be empty"))),
                Some(r) if r.len() > reference_max => {
                    return Err(Refusal::new(words::REFERENCE_TOO_LONG, format!("the {what} is longer than {} ({reference_max} bytes)", keys::REFERENCE_MAX)));
                }
                _ => {}
            }
        }
        if let Some(s) = &promise.schedule {
            schedule::check(s, self.bound(cx, &keys::SCHEDULE_TEXT_MAX)).map_err(|fault| match fault {
                ScheduleFault::Invalid(why) => Refusal::new(words::INPUT_UNREADABLE, why),
                ScheduleFault::TooLong => Refusal::new(words::REFERENCE_TOO_LONG, format!("a schedule's text is longer than {}", keys::SCHEDULE_TEXT_MAX)),
                ScheduleFault::NotBuilt => {
                    Refusal::new(words::CALENDAR_RULE_NOT_BUILT, "a calendar rule, or a week outside UTC: the core has no one place for dates that expands it")
                }
            })?;
        }
        // A promise is born not yet open or open; it is kept, released or replaced only by evidence or a move.
        if !matches!(promise.stated, Stated::NotYetOpen | Stated::Open) {
            return Err(Refusal::new(words::INPUT_UNREADABLE, "a promise is made not yet open or open"));
        }
        // The old `CommitmentStrength::resolve`: what an agent promises is a commitment, whatever was proposed.
        if promise.obligor.kind == PartyKind::Agent {
            promise.strength = Strength::Commitment;
        }
        Ok(())
    }

    /// The record of a promise: its text is the record's text (found by words); its form, the text apart, is JSON
    /// in one field.
    fn put_promise(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, promise: &Promise, written_from: Vec<RowKey>, extracted: bool) -> Result<(Id, Batch), Refusal> {
        let mut form = promise.clone();
        let text = std::mem::take(&mut form.content.text);
        let mut fields = BTreeMap::from([(FIELD_PROMISE.to_string(), serde_json::to_string(&form).expect("a promise encodes as JSON"))]);
        if extracted {
            fields.insert(FIELD_PROPOSAL.to_string(), String::new());
        }
        // A witness's guess is a proposal: it is written as observed, not as the person's own statement.
        let source = if extracted { Source::Observed } else { Source::UserStated };
        let new = NewRecord { place: cx.place, text, fields, source, level: level::PRIVATE, written_from, origin: cx.act.to_stored().to_vec() };
        let (RecordId(id), batch) = core.memory().put_record(view, self.kind(&kinds::PROMISE), &writer(cx), new)?;
        Ok((id, batch))
    }

    /// The slots an open promise has from `next_slot` on that are made by `at` (the first always, when `first`),
    /// each an occurrence row armed for its first phase, and the arming of `commitments.project` for the next.
    /// A slot whose row stands is not made again: the occurrence's id comes from the promise and its window.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn open_slots(&self, cx: &ActContext, view: &dyn View, id: Id, place: Place, promise: &Promise, opened_at: Moment, from_slot: u64, first: bool) -> Opened {
        let mut out = Opened { batch: Batch::new(), arms: Vec::new(), first: None, next_slot: from_slot };
        let Some(s) = promise.schedule.as_ref().filter(|_| schedule::comes_due(promise.schedule.as_ref(), promise.strength)) else {
            // It comes due at no time: one occurrence with no due moment, so that it can be kept.
            if first {
                let slot = schedule::Slot { ordinal: 0, from: opened_at, to: opened_at, due: None };
                let occurrence = schedule::occurrence_id(id, &slot);
                let row = OccurrenceRow { promise: id, ordinal: 0, from: slot.from, to: slot.to, due: None, settled: None };
                out.batch = out.batch.put(Draft::in_form(occurrence_key(id, occurrence), kinds::OCCURRENCE, place, &row).expect("an occurrence row encodes"));
                out.first = Some(occurrence);
            }
            return out;
        };
        let lead = self.lead_ms(cx);
        let per_pass = u64::try_from(self.int(cx, &keys::SLOTS_PER_PASS)).unwrap_or(0).max(1);
        let mut k = if first { from_slot.max(schedule::first_index(s, opened_at)) } else { from_slot };
        let mut made = 0;
        while let Some(slot) = schedule::slot(s, k, opened_at) {
            if made >= per_pass || (!(first && made == 0) && schedule::made_at(s, &slot, lead) > cx.at) {
                break;
            }
            let occurrence = schedule::occurrence_id(id, &slot);
            let key = occurrence_key(id, occurrence);
            if view.get(&key).is_none() {
                let row = OccurrenceRow { promise: id, ordinal: slot.ordinal, from: slot.from, to: slot.to, due: slot.due, settled: None };
                out.batch = out.batch.put(Draft::in_form(key.clone(), kinds::OCCURRENCE, place, &row).expect("an occurrence row encodes"));
                let due = slot.due.expect("a slot of a schedule has a due moment");
                out.arms.push((jobs::PHASE, key, schedule::phase_at(due, slot.to, crate::forms::Phase::ComingDue, lead)));
            }
            out.first = out.first.or(Some(occurrence));
            made += 1;
            k += 1;
        }
        out.next_slot = k;
        if let Some(next) = schedule::slot(s, k, opened_at) {
            out.arms.push((jobs::PROJECT, promise_key(id), schedule::made_at(s, &next, lead)));
        }
        out
    }

    pub(crate) fn make(&self, cx: &ActContext, view: &dyn View, args: MakeArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let MakeArgs { mut promise, task, born_from, extracted } = args;
        self.check(cx, &mut promise)?;
        let (id, batch) = self.put_promise(cx, view, core, &promise, born_from, extracted)?;
        let mut state = crate::forms::StateRow { state: promise.stated, task, replaced_by: None, next_slot: 0, opened_at: cx.at };
        let opened = if promise.stated == Stated::Open { Some(self.open_slots(cx, view, id, cx.place, &promise, cx.at, 0, true)) } else { None };
        let first = opened.as_ref().and_then(|o| o.first);
        let mut answer = Answer::default();
        let mut batch = batch;
        if let Some(o) = opened {
            state.next_slot = o.next_slot;
            batch = batch.and(o.batch);
            answer = arm_all(answer, o.arms);
        }
        batch = batch.put(Draft::in_form(state_key(id), kinds::STATE, cx.place, &state).expect("a state row encodes"));
        Ok(Answer { output: encode(&Made { promise: id, occurrence: first }), batch, ..answer })
    }

    pub(crate) fn open(&self, cx: &ActContext, view: &dyn View, args: PromiseRef) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let moved = Moved { promise: held.id, state: Stated::Open, task: held.state.task };
        match held.state.state {
            // Opened before: a repeated move adds nothing.
            Stated::Open => return Ok(Answer { output: encode(&moved), ..Answer::default() }),
            Stated::NotYetOpen => {}
            _ => return Err(not_open(&held)),
        }
        let o = self.open_slots(cx, view, held.id, held.row.place, &held.promise, cx.at, 0, true);
        let state = crate::forms::StateRow { state: Stated::Open, next_slot: o.next_slot, opened_at: cx.at, ..held.state };
        let batch = o.batch.put(Draft::in_form(state_key(held.id), kinds::STATE, held.row.place, &state).expect("a state row encodes"));
        Ok(Answer { output: encode(&moved), batch, ..arm_all(Answer::default(), o.arms) })
    }

    pub(crate) fn replace(&self, cx: &ActContext, view: &dyn View, args: ReplaceArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        // The old `can_transition_to`: only an open promise is superseded (one not yet open is opened or released).
        if held.state.state != Stated::Open {
            return Err(not_open(&held));
        }
        let mut with = args.with;
        self.check(cx, &mut with)?;
        // The new promise names the old as its source: an erase of what the old was born from takes both.
        let (new, mut batch) = self.put_promise(cx, view, core, &with, vec![held.key.clone()], held.proposal)?;
        let mut answer = disarm_all(Answer::default(), view, &held);
        let old_state = crate::forms::StateRow { state: Stated::Replaced, replaced_by: Some(new), ..held.state.clone() };
        batch = batch.put(Draft::in_form(state_key(held.id), kinds::STATE, held.row.place, &old_state).expect("a state row encodes"));
        let mut state = crate::forms::StateRow { state: with.stated, task: held.state.task, replaced_by: None, next_slot: 0, opened_at: cx.at };
        let mut first = None;
        if with.stated == Stated::Open {
            let o = self.open_slots(cx, view, new, cx.place, &with, cx.at, 0, true);
            state.next_slot = o.next_slot;
            first = o.first;
            batch = batch.and(o.batch);
            answer = arm_all(answer, o.arms);
        }
        batch = batch.put(Draft::in_form(state_key(new), kinds::STATE, cx.place, &state).expect("a state row encodes"));
        Ok(Answer { output: encode(&Replaced { old: held.id, new, occurrence: first }), batch, ..answer })
    }

    pub(crate) fn keep(&self, cx: &ActContext, view: &dyn View, args: KeepArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        // A keep needs a reference the vault holds and the call's view gives: not a row of this pack's own tables
        // and not the promise itself, which would prove nothing.
        let own = [kinds::OCCURRENCE, kinds::STATE, kinds::DUE];
        let promise_row = promise_key(args.promise);
        let reference = args.reference.filter(|key| !own.contains(&key.table) && *key != promise_row && view.get(key).is_some()).ok_or_else(|| {
            Refusal::new(words::NO_EVIDENCE, "a keep names a row the vault holds that shows the promise kept")
        })?;
        let held = read_promise(cx, view, args.promise)?;
        let key = occurrence_key(held.id, args.occurrence);
        let mut occurrence = view.get(&key).and_then(|row| row.read_in_form::<OccurrenceRow>().ok()).ok_or_else(|| Refusal::new(words::NO_SUCH_PROMISE, "no such occurrence of that promise"))?;
        let settled = Settled { promise: held.id, occurrence: Some(args.occurrence), evidence: None };
        // A repeated close adds nothing.
        if occurrence.settled.is_some() {
            return Ok(Answer { output: encode(&settled), ..Answer::default() });
        }
        // An occurrence whose promise was replaced or released acts no more.
        if held.state.state != Stated::Open {
            return Err(not_open(&held));
        }
        let (evidence, batch) = self.put_evidence(cx, view, core, &held, &reference, "kept")?;
        occurrence.settled = Some(evidence);
        let mut batch = batch.put(Draft::in_form(key.clone(), kinds::OCCURRENCE, held.row.place, &occurrence).expect("an occurrence row encodes"));
        // A promise of one occurrence is kept with it.
        if !matches!(held.promise.schedule, Some(crate::forms::Schedule::Interval { .. } | crate::forms::Schedule::Quota { .. })) {
            let state = crate::forms::StateRow { state: Stated::Kept, ..held.state.clone() };
            batch = batch.put(Draft::in_form(state_key(held.id), kinds::STATE, held.row.place, &state).expect("a state row encodes"));
        }
        let answer = Answer { output: encode(&Settled { evidence: Some(evidence), ..settled }), batch, ..Answer::default() };
        Ok(answer.disarming(jobs::PHASE, key))
    }

    pub(crate) fn release(&self, cx: &ActContext, view: &dyn View, args: ReleaseArgs, core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let settled = Settled { promise: held.id, occurrence: None, evidence: None };
        match held.state.state {
            Stated::Released => return Ok(Answer { output: encode(&settled), ..Answer::default() }),
            Stated::NotYetOpen | Stated::Open => {}
            _ => return Err(not_open(&held)),
        }
        // A release rests on the word of the one it is owed to: a row the vault holds that the counterpart wrote
        // (the Gate's stamp of who acted), never the debtor's own word.
        let word = args.word.and_then(|key| view.get(&key).map(|row| (key, row))).filter(|(_, row)| row.stamp.who == held.promise.counterpart);
        let Some((word, _)) = word else {
            return Err(Refusal::new(words::NO_EVIDENCE, "a release names a row written by the one the promise is owed to"));
        };
        let (evidence, batch) = self.put_evidence(cx, view, core, &held, &word, "released")?;
        let state = crate::forms::StateRow { state: Stated::Released, ..held.state.clone() };
        let batch = batch.put(Draft::in_form(state_key(held.id), kinds::STATE, held.row.place, &state).expect("a state row encodes"));
        let answer = Answer { output: encode(&Settled { evidence: Some(evidence), ..settled }), batch, ..Answer::default() };
        Ok(disarm_all(answer, view, &held))
    }

    pub(crate) fn link(&self, cx: &ActContext, view: &dyn View, args: LinkArgs) -> Result<Answer, Refusal> {
        let held = read_promise(cx, view, args.promise)?;
        let state = crate::forms::StateRow { task: args.task, ..held.state.clone() };
        let batch = Batch::new().put(Draft::in_form(state_key(held.id), kinds::STATE, held.row.place, &state).expect("a state row encodes"));
        Ok(Answer { output: encode(&Moved { promise: held.id, state: state.state, task: args.task }), batch, ..Answer::default() })
    }

    /// The evidence: a record that names the promise and the row it rests on as its sources, so an erase of
    /// either takes it. It holds the move's word and no content.
    pub(crate) fn put_evidence(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, held: &Held, rests_on: &RowKey, word: &str) -> Result<(Id, Batch), Refusal> {
        let origin = [cx.act.to_stored().as_slice(), &held.id.to_stored(), &rests_on.key].concat();
        let new = NewRecord { place: held.row.place, text: word.to_string(), fields: BTreeMap::new(), source: Source::Inferred, level: level::PRIVATE, written_from: vec![held.key.clone(), rests_on.clone()], origin };
        let (RecordId(id), batch) = core.memory().put_record(view, self.kind(&kinds::EVIDENCE), &writer(cx), new)?;
        Ok((id, batch))
    }
}

/// Adds every arming to an answer.
pub(crate) fn arm_all(answer: Answer, arms: Vec<(core_pack_api::base::register::Name, RowKey, Moment)>) -> Answer {
    arms.into_iter().fold(answer, |answer, (job, key, at)| answer.arming(job, key, at))
}

/// Disarms the promise's projection and every phase of its occurrences: no deadline outlives what it was armed for.
fn disarm_all(answer: Answer, view: &dyn View, held: &Held) -> Answer {
    let answer = answer.disarming(jobs::PROJECT, held.key.clone());
    occurrences_of(view, held.id).into_iter().fold(answer, |answer, (key, _, _)| answer.disarming(jobs::PHASE, key))
}

fn not_open(held: &Held) -> Refusal {
    Refusal::new(words::NOT_OPEN, format!("the promise is {:?}: this move is not open to it", held.state.state))
}
