//! Tuning: one order at `gpu-jobs` a run, the settle of its end into a candidate with held-out numbers, and the
//! teacher's labels of new clips.

use super::slot::Runtime;
use super::{AsrBody, adapters_of, answer, draft, in_force, person, row_of, rows_of};
use core_pack_api::rows::scope::Place;
use crate::body::adapters::{compared_with, put_in_force};
use crate::forms::{DecodeAsked, Decoded, JobDone, RunRef, RunSeen, TuneAsked};
use crate::gpu_forms::{self, Limits, OrderClass, OrderOutcome, OrderRef, OrderSeenHead, OrderState, OutputAsk, OutputsSeen, PlaceArgs, Wait, Wishes};
use crate::rows::{self, AdapterRow, AdapterState, ClipRow, LabelBy, LabelRow, Numbers, RunEnd, RunRow, Split};
use crate::scoring::{self, Pair};
use crate::slot_forms::{AttemptAnsweredHead, AttemptAsked, Bind, CallAsked, CallKind, Locality, Message, OfferAble, OffersAsked, OffersShownHead, Part, Role, SlotAnswer};
use crate::{keys, kinds, other, ports, verbs, words};
use base64::Engine;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::rows::store::{Batch, ByteRange, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeldAct, InnerCall};
use std::collections::{BTreeMap, BTreeSet};

/// What a nested call came to.
enum Inner {
    Done(Vec<u8>),
    Held(HeldAct),
    Not(Refusal),
}

fn inner(core: &dyn CoreCalls, verb: &Name, input: ActInput) -> Inner {
    match core.call_verb(verb, &input.encode()) {
        InnerCall::Done(bytes) => Inner::Done(bytes),
        InnerCall::Held(held) => Inner::Held(held),
        InnerCall::Refused(refusal) => Inner::Not(refusal),
        _ => Inner::Not(Refusal::new(words::RUN_WAITS, "the inner act was applied before and its answer is not at hand: ask again")),
    }
}

fn args_of<T: serde::Serialize>(value: &T) -> ActInput {
    ActInput { args: postcard::to_allocvec(value).expect("plain data"), ..ActInput::default() }
}

/// The workload's id from the text of `asr.tune.workload`: the hex of its stored form, in either case.
fn workload_of(text: &str) -> Option<Id> {
    Id::from_stored(&core_pack_api::base::hex::decode_vec_any_case(text)?)
}

/// A run's end from its order's state.
fn end_of(state: &OrderState) -> RunEnd {
    match state {
        OrderState::Open { blocked, .. } => RunEnd::Waits { blocked: blocked.iter().map(|b| b.word.as_str().to_string()).collect() },
        OrderState::Placed { .. } | OrderState::Done => RunEnd::Runs,
        OrderState::GivenUp { why } => RunEnd::Failed { word: why.as_str().to_string() },
        OrderState::Cancelled => RunEnd::Failed { word: "gpu.cancelled".to_string() },
    }
}

/// The milliseconds of the person's training split that THEY corrected or confirmed: a teacher's label may train,
/// but its minutes make no run due.
fn train_ms(clips: &[(RowKey, Place, ClipRow)], labels: &BTreeMap<Id, LabelRow>) -> u64 {
    let by_person = |clip: &Id| labels.get(clip).is_some_and(|l| l.by == LabelBy::Person);
    clips.iter().filter(|(_, _, c)| c.split == Split::Train && by_person(&c.clip)).map(|(_, _, c)| c.length_ms).sum()
}

/// Every run of `person` the act's view holds, AT ANY PLACE: one person holds one run open from whatever place they
/// ask. The guard reads them only to answer its refusal word; nothing of a row outside the act's place is written
/// or answered.
fn runs_anywhere(view: &dyn View, person: Id) -> Vec<RunRow> {
    view.scan(&kinds::RUN, &rows::prefix(person, "run")).into_iter().filter_map(|(_, row)| row.read_in_form::<RunRow>().ok()).collect()
}

/// The guard of a run, the verb's and the due job's alike: no run of the person open, and their training clips
/// holding `asr.tune.min_minutes` labelled minutes or more (none at all is never enough). Else no order is placed.
fn run_guard(runs: &[RunRow], have_ms: u64, min_minutes: u64) -> Result<(), Refusal> {
    if runs.iter().any(|r| matches!(r.end, RunEnd::Waits { .. } | RunEnd::Runs)) {
        return Err(Refusal::new(words::RUN_WAITS, "a run of this person is open: no other is placed until it ends"));
    }
    if have_ms == 0 || have_ms < min_minutes.saturating_mul(60_000) {
        return Err(Refusal::new(words::TOO_FEW_MINUTES, "the training clips hold fewer labelled minutes than asr.tune.min_minutes"));
    }
    Ok(())
}

/// What one firing of the settle job wrote for one person: the versions it numbered, and whether it put one in force.
#[derive(Default)]
struct Settled {
    versions: u32,
    promoted: bool,
}

impl AsrBody {
    /// The person's clips (each with its key and place) and their labels by clip.
    fn clips_and_labels(&self, view: &dyn View, person: Id, cx: &ActContext) -> (Vec<(RowKey, Place, ClipRow)>, BTreeMap<Id, LabelRow>) {
        let clips = rows_of::<ClipRow>(view, &kinds::CLIP, person, "clip", cx).into_iter().map(|(k, row, c)| (k, row.place, c)).collect();
        let labels = rows_of::<LabelRow>(view, &kinds::LABEL, person, "label", cx).into_iter().map(|(_, _, l)| (l.clip, l)).collect();
        (clips, labels)
    }

    /// Places ONE order for a run of `person` at `gpu-jobs`, local only: `rent_from: None` never rents a box, so it
    /// runs on a machine of the vault or waits. The caller's key is the run's id: placed twice, it is one order.
    fn place_run(&self, cx: &ActContext, core: &dyn CoreCalls, person: Id, base: String, workload: Id, train_ms: u64, rank: Option<u32>) -> Result<Result<RunRow, HeldAct>, Refusal> {
        let run = Id::of(rows::RUN_PURPOSE, &[&person.to_stored(), &cx.act.to_stored()]);
        let place = PlaceArgs {
            workload,
            request: None,
            cutoff_ms: None,
            limits: Limits::default(),
            wishes: Wishes::default(),
            class: OrderClass::Background,
            wait: Wait::Open,
            retry_on: Vec::new(),
            rent_from: None,
            after: None,
            output_to: Some(run),
        };
        let key = run.to_stored().to_vec();
        let outcome: OrderOutcome = match inner(core, &other::GPU_ORDER_PLACE, args_of(&(place, key))) {
            Inner::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "gpu.order.place answered another form"))?,
            Inner::Held(held) => return Ok(Err(held)),
            Inner::Not(refusal) => return Err(refusal),
        };
        Ok(Ok(RunRow { run, order: outcome.order, base, splits_version: rows::SPLITS_VERSION, train_ms, rank, end: end_of(&outcome.state), asked_at: cx.at }))
    }

    pub(super) fn tune(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::TUNE, cx, input)?;
        let person = person(cx)?;
        let base = self.text(cx, &keys::BASE);
        if base.is_empty() {
            return Err(Refusal::new(words::NO_BASE, "asr.base names no base model: set it to tune"));
        }
        let workload = workload_of(&self.text(cx, &keys::TUNE_WORKLOAD)).ok_or_else(|| Refusal::new(words::NO_WORKLOAD, "asr.tune.workload names no pinned trainer workload"))?;
        let (clips, labels) = self.clips_and_labels(view, person, cx);
        let have = train_ms(&clips, &labels);
        run_guard(&runs_anywhere(view, person), have, self.setting(cx, &keys::TUNE_MIN_MINUTES).as_int().unwrap_or(0).max(0) as u64)?;
        let rank = self.setting(cx, &keys::TUNE_RANK).as_int().and_then(|r| u32::try_from(r).ok());
        let run = match self.place_run(cx, core, person, base, workload, have, rank)? {
            Ok(run) => run,
            Err(held) => return Ok(Answer::waiting_on(held)),
        };
        let asked = TuneAsked { run: run.run, order: run.order, end: run.end.clone() };
        Ok(answer(&asked, Batch::new().put(draft(rows::run_key(person, run.run), kinds::RUN, cx.place, &run))))
    }

    pub(super) fn run_read(&self, cx: &ActContext, view: &dyn View, input: &[u8]) -> Result<Answer, Refusal> {
        let RunRef { run } = self.args(&verbs::RUN_READ, cx, input)?;
        let person = person(cx)?;
        let row: RunRow = row_of(view, &rows::run_key(person, run), cx).ok_or_else(|| Refusal::new(words::NO_SUCH_RUN, "no run of that id stands for this person here"))?;
        Ok(answer(&RunSeen { run, order: row.order, splits_version: row.splits_version, train_ms: row.train_ms, end: row.end }, Batch::new()))
    }

    /// The people with rows of `kind` inside the act's place (the job's place is the vault's).
    fn people(&self, view: &dyn View, kind: &Name, cx: &ActContext) -> BTreeSet<Id> {
        view.scan(kind, &[]).into_iter().filter(|(_, row)| row.place.is_inside(&cx.place)).filter_map(|(key, _)| rows::person_of(&key)).collect()
    }

    /// The job `asr.tune.due`: a run for each person whose labelled training minutes reach `asr.tune.min_minutes`,
    /// with more of them than their last run had, and no run of theirs open.
    pub(super) fn tune_due(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::TUNE_DUE, cx, input)?;
        let mut done = JobDone::default();
        let mut batch = Batch::new();
        let workload = workload_of(&self.text(cx, &keys::TUNE_WORKLOAD));
        for person in self.people(view, &kinds::CLIP, cx) {
            let (clips, labels) = self.clips_and_labels(view, person, cx);
            let have = train_ms(&clips, &labels);
            let min_minutes = self.person_setting(core, &keys::TUNE_MIN_MINUTES, person).as_int().unwrap_or(0).max(0) as u64;
            let runs = runs_anywhere(view, person);
            let last = runs.iter().map(|r| r.train_ms).max().unwrap_or(0);
            if run_guard(&runs, have, min_minutes).is_err() || have <= last {
                continue;
            }
            let base = self.person_setting(core, &keys::BASE, person).as_text().unwrap_or_default().to_string();
            let Some(workload) = workload.filter(|_| !base.is_empty()) else {
                done.waiting.push(if base.is_empty() { words::NO_BASE } else { words::NO_WORKLOAD }.as_str().to_string());
                continue;
            };
            let rank = self.person_setting(core, &keys::TUNE_RANK, person).as_int().and_then(|r| u32::try_from(r).ok());
            match self.place_run(cx, core, person, base, workload, have, rank)? {
                Ok(run) => {
                    // The run stands where the person's latest clip stands.
                    let at = clips.iter().max_by_key(|(_, _, c)| c.kept_at).map_or(cx.place, |(_, place, _)| *place);
                    batch = batch.put(draft(rows::run_key(person, run.run), kinds::RUN, at, &run));
                    done.written += 1;
                }
                Err(held) => return Ok(Answer { batch, ..Answer::waiting_on(held) }),
            }
        }
        Ok(answer(&done, batch))
    }

    /// The numbers of one model (an adapter's bytes or the stock base) on the person's labelled held-out clips.
    fn measure(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, base: &str, adapter: Option<core_pack_api::rows::store::BlobHash>, held_out: &[(RowKey, ClipRow, String)], vocabulary: &[String]) -> Runtime<Numbers> {
        let mut decoded = Vec::new();
        for (key, clip, _) in held_out {
            let audio = match core.read_blob(view, key, &clip.audio, ByteRange { from: 0, len: clip.bytes }) {
                Ok(bytes) => base64::engine::general_purpose::STANDARD.encode(bytes),
                Err(refusal) => return Runtime::Not(refusal.word.as_str().to_string()),
            };
            let asked = DecodeAsked { base: base.to_string(), media_type: clip.media_type.clone(), audio, adapter, hotwords: vocabulary.to_vec(), hotword_score: None };
            match self.call_runtime::<Decoded>(cx, core, ports::RUNTIME_DECODE, &postcard::to_allocvec(&asked).expect("plain data")) {
                // The measure compares words two by two: a decoded text over the label's ceiling is not measured.
                Runtime::Answered(d) if d.text.len() > crate::body::clips::LABEL_BYTES => return Runtime::Not(words::BAD_CLIP.as_str().to_string()),
                Runtime::Answered(d) => decoded.push(d.text),
                Runtime::Held(held) => return Runtime::Held(held),
                Runtime::Not(word) => return Runtime::Not(word),
            }
        }
        let pairs: Vec<Pair<'_>> = held_out.iter().zip(&decoded).map(|((_, _, reference), hypothesis)| Pair { reference, hypothesis }).collect();
        Runtime::Answered(scoring::numbers(&pairs, vocabulary))
    }

    /// The job `asr.run.settle`: reads each open run's order; at its end brings the adapter home as a candidate with
    /// its held-out numbers, beside the stock base's and those of the adapter in force, on the same clips.
    pub(super) fn run_settle(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::RUN_SETTLE, cx, input)?;
        let mut done = JobDone::default();
        let mut batch = Batch::new();
        for person in self.people(view, &kinds::RUN, cx) {
            let mut settled = Settled::default();
            for (key, row, run) in rows_of::<RunRow>(view, &kinds::RUN, person, "run", cx) {
                if !matches!(run.end, RunEnd::Waits { .. } | RunEnd::Runs) {
                    continue;
                }
                let head: OrderSeenHead = match inner(core, &other::GPU_ORDER_READ, args_of(&OrderRef { order: run.order })) {
                    Inner::Done(bytes) => match postcard::take_from_bytes(&bytes) {
                        Ok((head, _)) => head,
                        Err(_) => continue,
                    },
                    Inner::Held(held) => return Ok(Answer { batch, ..Answer::waiting_on(held) }),
                    Inner::Not(refusal) => {
                        done.waiting.push(refusal.word.as_str().to_string());
                        continue;
                    }
                };
                let end = if head.state.state == OrderState::Done {
                    match self.settle_one(cx, view, core, person, &run, row.place, &mut batch, &mut settled)? {
                        Runtime::Answered(end) => end,
                        Runtime::Held(held) => return Ok(Answer { batch, ..Answer::waiting_on(held) }),
                        Runtime::Not(word) => {
                            done.waiting.push(word);
                            continue;
                        }
                    }
                } else {
                    end_of(&head.state.state)
                };
                if end != run.end {
                    if let RunEnd::Waits { blocked } = &end {
                        done.waiting.extend(blocked.iter().cloned());
                    }
                    batch = batch.put(draft(key, kinds::RUN, row.place, &RunRow { end, ..run }));
                    done.written += 1;
                }
            }
        }
        Ok(answer(&done, batch))
    }

    /// The adapter of a run whose order is done: its bytes from the order's output, measured, written under its run
    /// as the next version after those of the view and those this firing already wrote, a candidate (promoted in the
    /// same act under `asr.promote.auto` when it is better, at most one of the person's in one firing).
    #[allow(clippy::too_many_arguments)]
    fn settle_one(&self, cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, person: Id, run: &RunRow, at: Place, batch: &mut Batch, settled: &mut Settled) -> Result<Runtime<RunEnd>, Refusal> {
        let ask = |name: Option<String>, len: u64| OutputAsk { order: run.order, n: 1, name, from: 0, len };
        let outputs: OutputsSeen = match inner(core, &other::GPU_OUTPUT_READ, args_of(&ask(None, 0))) {
            Inner::Done(bytes) => postcard::from_bytes(&bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "gpu.output.read answered another form"))?,
            Inner::Held(held) => return Ok(Runtime::Held(held)),
            Inner::Not(refusal) => return Ok(Runtime::Answered(RunEnd::Failed { word: refusal.word.as_str().to_string() })),
        };
        let Some((n, _, row)) = outputs.outputs.iter().find(|(_, name, row)| name == gpu_forms::ADAPTER_OUTPUT && row.refused.is_none()) else {
            return Ok(Runtime::Answered(RunEnd::Failed { word: "asr.no_adapter_output".to_string() }));
        };
        let bytes = match inner(core, &other::GPU_OUTPUT_READ, args_of(&OutputAsk { n: *n, ..ask(Some(gpu_forms::ADAPTER_OUTPUT.to_string()), row.bytes) })) {
            Inner::Done(bytes) => postcard::from_bytes::<OutputsSeen>(&bytes).map_err(|_| Refusal::new(words::INPUT_UNREADABLE, "gpu.output.read answered another form"))?.bytes,
            Inner::Held(held) => return Ok(Runtime::Held(held)),
            Inner::Not(refusal) => return Ok(Runtime::Answered(RunEnd::Failed { word: refusal.word.as_str().to_string() })),
        };
        let blob = core.stage_blob(&bytes)?;
        let (clips, labels) = self.clips_and_labels(view, person, cx);
        // A teacher's label may train, never judge: only held-out clips the person labelled are measured on.
        let held_out: Vec<(RowKey, ClipRow, String)> = clips
            .into_iter()
            .filter(|(_, _, c)| c.split == Split::HeldOut)
            .filter_map(|(k, _, c)| labels.get(&c.clip).filter(|l| l.by == LabelBy::Person).map(|l| (k, c.clone(), l.text.clone())))
            .collect();
        // The vocabulary of the measure is the person's own corrected words: the job's view is the vault's, so no
        // name of a row the person is not shown enters it.
        let vocabulary: Vec<String> = labels.values().filter(|l| l.by == LabelBy::Person).flat_map(|l| l.text.split_whitespace().map(str::to_string).collect::<Vec<_>>()).collect::<BTreeSet<_>>().into_iter().collect();
        let adapters = adapters_of(view, person, cx);
        let now = in_force(&adapters);
        // With none, nothing is measured and the adapter has no numbers (zero clips): it is never promoted.
        let mut measured = vec![Numbers::default(); 3];
        let models = [Some(blob), None, now.map(|a| a.blob)].into_iter().take(if now.is_some() { 3 } else { 2 });
        for (n, adapter) in models.enumerate().filter(|_| !held_out.is_empty()) {
            match self.measure(cx, view, core, &run.base, adapter, &held_out, &vocabulary) {
                Runtime::Answered(numbers) => measured[n] = numbers,
                Runtime::Held(held) => return Ok(Runtime::Held(held)),
                Runtime::Not(word) => return Ok(Runtime::Not(word)),
            }
        }
        let version = adapters.iter().map(|a| a.version).max().unwrap_or(0) + settled.versions + 1;
        let against = now.filter(|_| !held_out.is_empty()).map(|a| (a.version, measured[2]));
        let candidate = AdapterRow { version, base: run.base.clone(), run: run.run, blob, bytes: bytes.len() as u64, numbers: measured[0], stock: measured[1], state: AdapterState::Candidate, before: None, against };
        let key = rows::adapter_key(person, run.run);
        let better = compared_with(&candidate, now).and_then(|n| scoring::verdict(&candidate.numbers, &n)).is_ok();
        let promote = better && !settled.promoted && self.person_setting(core, &keys::PROMOTE_AUTO, person).as_bool().unwrap_or(false);
        settled.versions += 1;
        settled.promoted |= promote;
        let taken = std::mem::take(batch);
        let taken = if promote { put_in_force(taken, view, at, person, &candidate, now, now.map(|a| a.version)) } else { taken.put(draft(key.clone(), kinds::ADAPTER, at, &candidate)) };
        *batch = taken.use_blob(key, blob);
        Ok(Runtime::Answered(RunEnd::Candidate { version }))
    }

    /// The job `asr.label.owed`: a teacher's label for each clip with none. The teacher is the first offer of the
    /// role `asr.teacher.role` that runs on this machine (the hub's `model.offers` says where each runs), asked by a
    /// direct `model.attempt.free.unkept` at that offer and no other: the clip goes to no other route, and no kept
    /// answer holds the transcript (the teacher's filler must have said its entry keeps none). An offer that does
    /// not run here is asked only under `asr.teacher.outside`. With none, the clips wait unlabelled and the job says so.
    pub(super) fn label_owed(&self, cx: &ActContext, view: &dyn View, input: &[u8], core: &dyn CoreCalls) -> Result<Answer, Refusal> {
        let () = self.args(&verbs::LABEL_OWED, cx, input)?;
        let outside = self.flag(cx, &keys::TEACHER_OUTSIDE);
        let bind = Bind::Role(self.text(cx, &keys::TEACHER_ROLE));
        let mut done = JobDone::default();
        let able: Vec<OfferAble> = match inner(core, &other::OFFERS, args_of(&OffersAsked { bind: bind.clone(), kind: CallKind::Transcribe })) {
            Inner::Done(bytes) => postcard::take_from_bytes::<OffersShownHead>(&bytes).map(|(head, _)| head.able).unwrap_or_default(),
            Inner::Held(held) => return Ok(Answer::waiting_on(held)),
            Inner::Not(_) => Vec::new(),
        };
        let Some(teacher) = able.iter().find(|o| o.locality == Locality::OnDevice).or_else(|| able.first().filter(|_| outside)) else {
            done.waiting.push(words::NO_LOCAL_TEACHER.as_str().to_string());
            return Ok(answer(&done, Batch::new()));
        };
        let by = if teacher.locality == Locality::OnDevice { LabelBy::TeacherOnDevice } else { LabelBy::TeacherOutside };
        let mut batch = Batch::new();
        for person in self.people(view, &kinds::CLIP, cx) {
            let (clips, labels) = self.clips_and_labels(view, person, cx);
            for (key, at, clip) in clips.into_iter().filter(|(_, _, c)| !labels.contains_key(&c.clip)) {
                let audio = match core.read_blob(view, &key, &clip.audio, ByteRange { from: 0, len: clip.bytes }) {
                    Ok(bytes) => base64::engine::general_purpose::STANDARD.encode(bytes),
                    Err(_) => continue,
                };
                let call = CallAsked {
                    bind: bind.clone(),
                    messages: vec![Message { role: Role::User, parts: vec![Part::Audio { media_type: clip.media_type.clone(), data: audio }] }],
                    tools: Vec::new(),
                    params: BTreeMap::new(),
                    schema: None,
                    deadline: None,
                    nobody_waits: true,
                    voice: None,
                };
                // The attempt is bound to the offer's own row (a change of the offer during a hold ends it, nothing
                // sent); the job waits on it when it is held. It does not name the clip in `binds`: the hub's view does
                // not give a row of this pack's table, and the Gate refuses such a call (`gate.named_row_not_seen`;
                // need ASR-N4).
                let asked = AttemptAsked { offer: teacher.offer.clone(), kind: CallKind::Transcribe, call, ends_when_held: false };
                let attempt = args_of(&asked);
                let served = match inner(core, &other::ATTEMPT_FREE_UNKEPT, attempt) {
                    Inner::Done(bytes) => postcard::take_from_bytes::<AttemptAnsweredHead>(&bytes).map(|(head, _)| head).ok(),
                    Inner::Held(held) => return Ok(Answer { batch, ..Answer::waiting_on(held) }),
                    Inner::Not(refusal) => {
                        done.waiting.push(refusal.word.as_str().to_string());
                        None
                    }
                };
                let Some(AttemptAnsweredHead { answer: SlotAnswer::Served { parts, .. }, locality, .. }) = served else { continue };
                // Served elsewhere than the offer said: no label is kept from it.
                if locality != teacher.locality {
                    continue;
                }
                let text = parts.iter().filter_map(|p| if let Part::Text { text, .. } = p { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join(" ");
                if text.len() > crate::body::clips::LABEL_BYTES {
                    done.waiting.push(words::BAD_CLIP.as_str().to_string());
                    continue;
                }
                batch = batch.put(draft(rows::label_key(person, clip.clip), kinds::LABEL, at, &LabelRow { clip: clip.clip, text, by, at: cx.at }));
                done.written += 1;
            }
        }
        done.waiting.dedup();
        Ok(answer(&done, batch))
    }
}
