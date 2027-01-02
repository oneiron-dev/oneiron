//! An opening try journals the request digest and names the only try allowed to send it.
//! A later try finding no reply must assume the request left (LOOP-I3, LOOP-I6).
//! Keep the reply before running hooks, Code Mode or Talk so a held action can resume
//! without sending the model request again.

use super::note;
use super::program;
use super::talk::{self, ReplyTo};
use super::window::{self, Built, LocalToolSource, Rode};
use super::{decode, encode};
use crate::forms::*;
use crate::reply_heal::heal_reply;
use crate::steps::{Half, KeptStep, kept_steps, step_key};
use crate::{keys, kinds, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::{
    EntityBody, EntityId, RecordBody, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass,
};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeldAct, InnerCall};

pub const WIRE_TEACHING: &str = "Send the program bare: no fences, no tags. Use finish(text) to \
    return output to the next step. To rest, send rest() on its own line followed by any speech \
    for the room. Never write a console block: only the sandbox writes the console. Granted verbs \
    are dotted async functions: await verb.name(args). await help() lists them, \
    await help(\"branch\") one branch, await help(\"verb.name\") gives a signature, \
    await help({ search: \"words\" }) searches. Answers use short model IDs (no1, pr1), valid as \
    inputs.";

/// A step inherits its source's readers and erasure. Task facts begin with the 33-byte
/// entity ID, so the task itself controls the lifetime of a step made from a fact. An edit request
/// is a part of its note: the dispatcher names the note as the run's line.
pub fn source_of(run: &SeatRun) -> Option<RowKey> {
    if let Some(child) = &run.child {
        return Some(child.prompt.clone());
    }
    let cause = &run.wakes.first()?.cause;
    if cause.kind == outside::TASKS_FACT {
        let task = Id::from_stored(cause.row.key.get(..33)?)?;
        return Some(RowKey::by_id(TABLE_ENTITY, task));
    }
    if cause.kind == outside::NOTES_EDIT_DELIVERY {
        return run
            .line
            .clone()
            .filter(|line| cause.row.table == outside::NOTES_EDIT_DELIVERY && note::is_note(line));
    }
    if (cause.kind == TABLE_TURN || cause.kind == TABLE_MESSAGE) && cause.row.table != cause.kind {
        return None;
    }
    Some(cause.row.clone())
}

/// Validated cause words together with every kept row key they depend on and, for a Talk wake,
/// the validated branch ending at the waking turn.
pub(super) struct ShownCause {
    pub text: String,
    pub primary: RowKey,
    pub sources: Vec<RowKey>,
    pub talk: Option<ReplyTo>,
    /// What a program of this run is given as its `input`: the ids that are in no prose.
    pub input: Vec<u8>,
    /// The only verbs a program of this run calls, whatever its agent may do elsewhere. `None`: what its agent may.
    pub verbs: Option<&'static [Name]>,
    /// The edit request that woke the run. Only the loop itself settles it.
    pub note: Option<note::NoteTarget>,
}

/// Talk requires a complete turn, tasks a visible brief. Never send row keys or IDs.
pub fn shown_text(view: &dyn View, core: &dyn CoreCalls, source: &RowKey) -> Option<String> {
    if source.table == TABLE_TURN || source.table == TABLE_MESSAGE {
        return talk::read_cause_turn(None, view, core, source).map(|w| w.text);
    }
    let row = view.get(source)?;
    let text = if source.table == TABLE_RECORD {
        row.read::<RecordBody>()?.text
    } else if source.table == TABLE_ENTITY {
        let label = row.read::<EntityBody>()?.label;
        let brief = core
            .memory()
            .read_document(view, EntityId(Id::from_stored(&source.key)?))?;
        if brief.trim().is_empty() {
            return None;
        }
        format!("{label}\n\n{brief}")
    } else {
        return None;
    };
    (!text.trim().is_empty()).then_some(text)
}

/// `require_open`: a model is about to be asked, so an edit request must still wait for its agent. The program of a
/// kept reply goes on without it, for its own earlier call may have settled the request.
pub(super) fn shown_cause(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    run: &SeatRun,
    source: &RowKey,
    require_open: bool,
) -> Option<ShownCause> {
    if is_of_a_note(run) {
        return note::read_request(cx, view, core, run, source, require_open);
    }
    if source.table == TABLE_TURN || source.table == TABLE_MESSAGE {
        let wake = talk::read_cause_turn(Some(cx.place), view, core, source)?;
        let target = wake.reply_to(view, core)?;
        return Some(ShownCause {
            text: wake.text,
            primary: wake.sources.first()?.clone(),
            sources: wake.sources,
            talk: Some(target),
            input: Vec::new(),
            verbs: None,
            note: None,
        });
    }
    let text = shown_text(view, core, source)?;
    Some(ShownCause {
        text,
        primary: source.clone(),
        sources: vec![source.clone()],
        talk: None,
        input: Vec::new(),
        verbs: None,
        note: None,
    })
}

fn is_of_a_note(run: &SeatRun) -> bool {
    let cause = run.wakes.first().map(|wake| &wake.cause.kind);
    run.child.is_none() && cause == Some(&outside::NOTES_EDIT_DELIVERY)
}

fn end_of_the_run(end: &StepEnd) -> Option<(SeatEnd, Name)> {
    match end {
        StepEnd::Rested => Some((SeatEnd::Ended, words::RESTED)),
        StepEnd::Declined => Some((SeatEnd::Ended, words::DECLINED)),
        StepEnd::NotCarried => Some((
            SeatEnd::Failed {
                word: words::PROGRAM_NOT_CARRIED,
            },
            words::STEP_CLOSED,
        )),
        StepEnd::NotConfirmed => Some((
            SeatEnd::Failed {
                word: words::NOT_CONFIRMED,
            },
            words::STEP_CLOSED,
        )),
        StepEnd::Failed { word } => {
            Some((SeatEnd::Failed { word: word.clone() }, words::STEP_CLOSED))
        }
        StepEnd::Ran | StepEnd::Waits { .. } | StepEnd::Cut { .. } | StepEnd::Unreadable => None,
    }
}

fn ended(end: SeatEnd) -> Answer {
    Answer {
        output: encode(&SeatEnded {
            end,
            undone: Vec::new(),
            streams: Vec::new(),
        }),
        ..Answer::default()
    }
}

/// LOOP-I5 permits unbounded retries. Reuse the last delay, or zero for an empty list.
pub fn retry_wait_ms(waits: &[u64], k: usize) -> u64 {
    waits.get(k).or(waits.last()).copied().unwrap_or(0)
}

fn retry_waits(cx: &ActContext) -> Vec<u64> {
    match cx.settings.get(&keys::RETRY_WAITS) {
        Some(Value::List(values)) => values
            .iter()
            .filter_map(|value| {
                if let Value::Int(ms) = value {
                    u64::try_from(*ms).ok()
                } else {
                    None
                }
            })
            .collect(),
        _ => crate::declaration::RETRY_WAITS_MS
            .iter()
            .map(|ms| *ms as u64)
            .collect(),
    }
}

/// What a refusal of the model call does to its step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AfterRefusal {
    /// The end is known and a wait may change it: the step closes waiting on the word, the try parks.
    Parks,
    /// No request was started and none can be before the run's wrap: the run ends landed.
    Lands,
    /// The end is known and no wait changes it: the step closes failed with the word.
    Fails,
    /// The request may have left and its end is not known: the step closes not confirmed, never sent again.
    NotConfirmed,
}

/// A timeout known to have sent nothing may retry until the run's wrap deadline.
pub fn after_refusal(refusal: &Refusal, wraps: bool) -> AfterRefusal {
    let word = refusal.word.as_str();
    let sent_nothing = word == "model.failure.timeout"
        && outside::MODEL_TIMEOUT_SENT_NOTHING
            .iter()
            .any(|sentence| refusal.why.contains(sentence));
    if sent_nothing {
        if wraps {
            AfterRefusal::Lands
        } else {
            AfterRefusal::Parks
        }
    } else if outside::MODEL_LEFT_NOTHING.contains(&word)
        || outside::MODEL_WAITED_OUT.contains(&word)
    {
        AfterRefusal::Parks
    } else if !word.starts_with("model.") || outside::MODEL_FAILED.contains(&word) {
        AfterRefusal::Fails
    } else {
        AfterRefusal::NotConfirmed
    }
}

/// Keep only healed text. Console output belongs to the sandbox (LOOP-I4).
pub fn replied_from(reply_parts: &[&str], finished_cleanly: bool, model: String) -> Replied {
    let (repairs, healed) = heal_reply(finished_cleanly, reply_parts);
    let heal = HealSeen {
        trimmed_transport_whitespace: repairs.trimmed_transport_whitespace,
        stripped_code_fence: repairs.stripped_code_fence,
        stripped_exec_wrapper: repairs.stripped_exec_wrapper,
        discarded_console_blocks: repairs.discarded_console_blocks,
        refusal: healed
            .as_ref()
            .err()
            .map(|refusal| refusal.reason().to_owned()),
    };
    let (program, speech) = match healed {
        Ok(healed) if matches!(healed.code.as_str(), "" | "rest()" | "rest();") => {
            (None, healed.trailing_speak)
        }
        Ok(healed) => (Some(healed.code), healed.trailing_speak),
        Err(_) => (None, None),
    };
    let reply = [program.as_deref(), speech.as_deref()]
        .into_iter()
        .flatten()
        .collect::<Vec<_>>()
        .join("\n");
    Replied {
        model,
        reply,
        heal,
        program,
        speech,
    }
}

/// How many repairs the heal took: each of the three cleanings once, and each console block it threw away.
pub fn repairs_of(heal: &HealSeen) -> u32 {
    [
        heal.trimmed_transport_whitespace,
        heal.stripped_code_fence,
        heal.stripped_exec_wrapper,
    ]
    .into_iter()
    .map(u32::from)
    .sum::<u32>()
    .saturating_add(heal.discarded_console_blocks)
}

pub fn closed_after(replied: Replied) -> StepClosed {
    let end = if replied.program.is_none() {
        StepEnd::Unreadable
    } else {
        StepEnd::NotCarried
    };
    StepClosed {
        replied: Some(replied),
        console: String::new(),
        acts: Vec::new(),
        turn: None,
        end,
    }
}

fn reportable(replied: &Replied) -> Option<u32> {
    let repairs = repairs_of(&replied.heal);
    (replied.heal.refusal.is_none() && repairs != 0).then_some(repairs)
}

// Count repairs only on the try immediately after a reply passed the write-time scan.
// Model routing receives no reply text. A refused report leaves the step intact.
fn report_heal(core: &dyn CoreCalls, run: &SeatRun, last: &KeptStep) -> bool {
    let (Some(opened), Some(closed)) = (&last.opened, &last.closed) else {
        return false;
    };
    if run.landed != opened.calls_at.saturating_add(1) {
        return false;
    }
    let Some(reply) = &closed.replied else {
        return false;
    };
    let Some(repairs) = reportable(reply) else {
        return false;
    };
    let report = HealReport {
        model: reply.model.clone(),
        repairs,
    };
    let input = ActInput {
        args: encode(&report),
        ..ActInput::default()
    }
    .encode();
    matches!(
        core.call_verb(&outside::MODEL_HEAL_REPORT, &input),
        InnerCall::Done(_)
    )
}

/// One try of one run, at the place and for the act the Gate judged.
struct Try<'a> {
    cx: &'a ActContext,
    view: &'a dyn View,
    core: &'a dyn CoreCalls,
    kind: &'a KindDecl,
    run: SeatRun,
    source: RowKey,
    /// The tools the host installed beside the body.
    tools: Option<&'a dyn LocalToolSource>,
}

impl Try<'_> {
    // Deliver an optional hook only within the caller's powers. Once the hook is
    // present and authorised, a hold or a denial must reach the dispatcher.
    fn fire_moment(&self, moment: &Name, step: u64) -> Result<Option<HeldAct>, Refusal> {
        let input = ActInput {
            args: encode(&MomentAt {
                run: self.run.id,
                step,
            }),
            ..ActInput::default()
        }
        .encode();
        match self.core.call_verb(moment, &input) {
            InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
            InnerCall::Held(held) => Ok(Some(held)),
            InnerCall::Refused(refusal)
                if refusal.word == outside::MISSING_POWER
                    || refusal.word == outside::NO_SUCH_VERB
                    || refusal.word == outside::RUN_NARROWED =>
            {
                Ok(None)
            }
            InnerCall::Refused(refusal) => Err(refusal),
        }
    }

    /// When this run, which is one turn, opened its first step. An edit of the board made after it waits for the next.
    fn turn_opened(&self) -> Option<Moment> {
        let first = step_key(&self.run.id, 0, Half::Opened);
        self.view.get(&first).map(|row| row.stamp.when)
    }

    // A board record must depend on every source of the step and every board row.
    fn with_board(
        &self,
        batch: Batch,
        step: u64,
        board: Option<Rode>,
        sources: &[RowKey],
    ) -> Result<Batch, Refusal> {
        let Some(board) = board else {
            return Ok(batch);
        };
        if board.sources.iter().any(|row| self.view.get(row).is_none()) {
            return Ok(batch);
        }
        let mut from = sources.to_vec();
        for row in board.sources {
            if !from.contains(&row) {
                from.push(row);
            }
        }
        let part = StepPart::Board(board.record);
        Ok(batch.and(self.write(step, part, &from, Expected::Absent)?))
    }

    fn write(
        &self,
        step: u64,
        part: StepPart,
        sources: &[RowKey],
        expected: Expected,
    ) -> Result<Batch, Refusal> {
        let half = match &part {
            StepPart::Opened(_) | StepPart::OpenedInContext { .. } => Half::Opened,
            StepPart::Closed(_) => Half::Closed,
            StepPart::Board(_) => Half::Board,
        };
        let writer = WriteContext {
            writer: self.core.memory().writer().unwrap_or(Writer {
                id: self.cx.actor.id,
                class: WriterClass::Outside,
            }),
            at: self.cx.at,
        };
        let key = step_key(&self.run.id, step, half);
        let draft = Draft::in_form(
            key.clone(),
            kinds::STEP,
            self.cx.place,
            &StepRow {
                run: self.run.id,
                step,
                part,
            },
        )
        .map_err(|_| Refusal::new(words::UNREADABLE, "a step does not encode in its form"))?;
        Ok(self
            .core
            .memory()
            .put_table_row(self.view, self.kind, &writer, draft, sources)?
            .expect(key, expected))
    }

    fn without_reply(&self, step: u64, end: StepEnd, sources: &[RowKey]) -> Result<Batch, Refusal> {
        let closed = StepClosed {
            replied: None,
            console: String::new(),
            acts: Vec::new(),
            turn: None,
            end,
        };
        self.write(step, StepPart::Closed(closed), sources, Expected::Absent)
    }

    fn close_failed(&self, step: u64, end: StepEnd, sources: &[RowKey]) -> Result<Answer, Refusal> {
        let (seat_end, word) = end_of_the_run(&end).expect("a failed end ends the run");
        let batch = self.without_reply(step, end, sources)?;
        Ok(Answer {
            batch,
            ..ended(seat_end).ending_in(word)
        })
    }

    // Without the primary source the failed step itself may no longer be written.
    fn close_failed_unshown(&self, step: u64, end: StepEnd) -> Result<Answer, Refusal> {
        if self.view.get(&self.source).is_none() {
            let (seat_end, word) = end_of_the_run(&end).expect("a failed end ends the run");
            return Ok(ended(seat_end).ending_in(word));
        }
        self.close_failed(step, end, std::slice::from_ref(&self.source))
    }

    /// A run of a note whose earlier step settled its request (applied, suggested or answered) has nothing left to ask
    /// a model: it rests. None: some other reason keeps the window from being built.
    fn settled_by_the_run(&self, kept: &[KeptStep]) -> Option<ShownCause> {
        if kept.is_empty() || !is_of_a_note(&self.run) {
            return None;
        }
        let Try { cx, view, core, .. } = self;
        shown_cause(cx, *view, *core, &self.run, &self.source, false)
    }

    fn parks(&self) -> u32 {
        self.run
            .left
            .as_deref()
            .and_then(|left| postcard::from_bytes::<u32>(left).ok())
            .unwrap_or(0)
    }

    fn retry(&self, batch: Batch, word: Name, parks: u32) -> Answer {
        let after_ms = retry_wait_ms(&retry_waits(self.cx), parks as usize);
        Answer {
            batch,
            ..ended(SeatEnd::Parked {
                after_ms,
                left: encode(&(parks + 1)),
            })
            .ending_in(word)
        }
    }

    fn resume_now(&self, batch: Batch, word: Name) -> Answer {
        let left = self.run.left.clone().unwrap_or_default();
        Answer {
            batch,
            ..ended(SeatEnd::Parked { after_ms: 0, left }).ending_in(word)
        }
    }

    fn open(&self, step: u64, kept: &[KeptStep]) -> Result<Answer, Refusal> {
        let Try { cx, view, core, .. } = self;
        let prepared = match window::digest_only(cx, *view, *core, self.tools, &self.run, kept) {
            Ok(prepared) => prepared,
            Err(_) if self.settled_by_the_run(kept).is_some() => {
                return Ok(ended(SeatEnd::Ended).ending_in(words::RESTED));
            }
            Err(word) => return Ok(ended(SeatEnd::Failed { word })),
        };
        if let Some(held) = self.fire_moment(&verbs::MOMENT_WAKE, step)? {
            return Ok(Answer::waiting_on(held));
        }
        let opened = StepOpened {
            frame: None,
            fold_epoch: prepared.fold_epoch,
            request: prepared.request,
            calls_at: self.run.landed + 1,
        };
        let part = match prepared.context {
            Some(context) => StepPart::OpenedInContext { opened, context },
            None => StepPart::Opened(opened),
        };
        let batch = self.write(step, part, &prepared.cause.sources, Expected::Absent)?;
        Ok(self.resume_now(batch, words::STEP_OPENED))
    }

    fn send(&self, step: u64, opened: &StepOpened, kept: &[KeptStep]) -> Result<Answer, Refusal> {
        if opened.calls_at > self.run.landed {
            return Ok(self.resume_now(Batch::new(), words::STEP_OPENED));
        }
        if opened.calls_at < self.run.landed {
            let fallback =
                talk::read_cause_turn(Some(self.cx.place), self.view, self.core, &self.source)
                    .map(|w| w.sources)
                    .unwrap_or_else(|| vec![self.source.clone()]);
            return self.close_failed(step, StepEnd::NotConfirmed, &fallback);
        }
        let Built {
            call,
            made,
            sources,
            board,
            note,
            ..
        } = match window::build(
            self.cx,
            self.view,
            self.core,
            self.tools,
            &self.run,
            kept,
            self.turn_opened(),
        ) {
            Ok(built) => built,
            Err(word) => {
                return match self.settled_by_the_run(kept) {
                    Some(cause) => self.close_failed(step, StepEnd::Rested, &cause.sources),
                    None => self.close_failed_unshown(step, StepEnd::Failed { word }),
                };
            }
        };
        // Redaction or erasure after opening invalidates the request before it leaves.
        if made.digest != opened.request.digest {
            let end = StepEnd::Waits {
                on: words::REQUEST_CHANGED,
            };
            let batch = self.without_reply(step, end, &sources)?;
            return Ok(self.resume_now(batch, words::STEP_CLOSED));
        }
        if let Some(held) = self.fire_moment(&verbs::MOMENT_GENERATE, step)? {
            return Ok(Answer::waiting_on(held));
        }
        let framed = ActInput {
            args: encode(&call),
            ..ActInput::default()
        }
        .encode();
        // NEEDS[R8-LEAVE-JUDGE]: model routing may bind a hosted route here.
        let bytes = match self
            .core
            .call_verb(&outside::MODEL_GENERATE_UNKEPT, &framed)
        {
            InnerCall::Done(bytes) => bytes,
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            InnerCall::DoneNotAtHand(_) => {
                return self.close_failed(step, StepEnd::NotConfirmed, &sources);
            }
            InnerCall::Refused(refusal) => {
                let action = after_refusal(&refusal, self.run.wrap_at.is_some());
                let word = refusal.word;
                return match action {
                    AfterRefusal::Parks | AfterRefusal::Lands => {
                        let batch =
                            self.without_reply(step, StepEnd::Waits { on: word }, &sources)?;
                        if action == AfterRefusal::Parks {
                            Ok(self.retry(batch, words::PARKED, self.parks()))
                        } else {
                            Ok(Answer {
                                batch,
                                ..ended(SeatEnd::Ended).ending_in(words::LANDED)
                            })
                        }
                    }
                    AfterRefusal::Fails => {
                        self.close_failed(step, StepEnd::Failed { word }, &sources)
                    }
                    AfterRefusal::NotConfirmed => {
                        self.close_failed(step, StepEnd::NotConfirmed, &sources)
                    }
                };
            }
        };
        let Ok((answered, _)) = postcard::take_from_bytes::<CallAnswered>(&bytes) else {
            return self.close_failed(
                step,
                StepEnd::Failed {
                    word: words::UNREADABLE,
                },
                &sources,
            );
        };
        let texts: Vec<&str> = answered
            .parts
            .iter()
            .filter_map(|part| match part {
                Part::Text { text, .. } => Some(text.as_str()),
                _ => None,
            })
            .collect();
        let finished = answered.finish == Finish::Stop;
        let replied = replied_from(&texts, finished, answered.served.model);
        let mut closed = closed_after(replied);
        if program::moment_callable(self.core, &verbs::MOMENT_REPLY) {
            closed.end = StepEnd::Waits {
                on: verbs::MOMENT_REPLY,
            };
            let batch = self.write(step, StepPart::Closed(closed), &sources, Expected::Absent)?;
            let batch = self.with_board(batch, step, board, &sources)?;
            return Ok(self.resume_now(batch, words::STEP_CLOSED));
        }
        self.prepare_reply(
            step,
            closed,
            &sources,
            Expected::Absent,
            board,
            note.as_ref(),
        )
    }

    fn before_rest(&self, closed: &mut StepClosed) {
        if matches!(closed.end, StepEnd::Rested | StepEnd::Declined)
            && program::moment_callable(self.core, &verbs::MOMENT_REST)
        {
            closed.end = StepEnd::Waits {
                on: verbs::MOMENT_REST,
            };
        }
    }

    fn prepare_reply(
        &self,
        step: u64,
        mut closed: StepClosed,
        sources: &[RowKey],
        expected: Expected,
        board: Option<Rode>,
        note: Option<&note::NoteTarget>,
    ) -> Result<Answer, Refusal> {
        // A saved reply has already had its one chance to report repairs.
        let report =
            expected == Expected::Absent && closed.replied.as_ref().and_then(reportable).is_some();
        let room = self.source.table == TABLE_TURN || self.source.table == TABLE_MESSAGE;
        let left = program::prepare(self.cx, self.core, &self.run, &mut closed, room, note);
        self.before_rest(&mut closed);
        let end = closed.end.clone();
        let batch = self.write(step, StepPart::Closed(closed), sources, expected)?;
        let batch = self.with_board(batch, step, board, sources)?;
        if end == StepEnd::Unreadable {
            return Ok(self.retry(batch, words::STEP_CLOSED, self.parks()));
        }
        Ok(self.after_reply(batch, &end, left, report))
    }

    fn after_reply(&self, batch: Batch, end: &StepEnd, left: Vec<u8>, report: bool) -> Answer {
        if !report && let Some((seat, word)) = end_of_the_run(end) {
            return Answer {
                batch,
                ..ended(seat).ending_in(word)
            };
        }
        let next = SeatEnd::Parked { after_ms: 0, left };
        Answer {
            batch,
            ..ended(next).ending_in(words::STEP_CLOSED)
        }
    }

    // Resume the journal named by the stored row, conditional on that exact version.
    fn carry(
        &self,
        step: u64,
        prior: &StepClosed,
        action: program::Pending<'_>,
        last_posted: Option<Id>,
    ) -> Result<Answer, Refusal> {
        let key = step_key(&self.run.id, step, Half::Closed);
        let row = self
            .view
            .get(&key)
            .ok_or_else(|| Refusal::new(words::UNREADABLE, "the waiting step is not shown"))?;
        let run = &self.run;
        let Some(cause) = shown_cause(self.cx, self.view, self.core, run, &self.source, false)
        else {
            return Ok(ended(SeatEnd::Failed {
                word: words::CAUSE_NOT_SHOWN,
            }));
        };
        let expected = Expected::Version(row.version());
        let mut closed = prior.clone();
        let executing = matches!(
            action,
            program::Pending::Program(program::Action::Execute(..))
        );
        match action {
            program::Pending::MomentReply => {
                if let Some(held) = self.fire_moment(&verbs::MOMENT_REPLY, step)? {
                    return Ok(Answer::waiting_on(held));
                }
                let (sources, note) = (&cause.sources, cause.note.as_ref());
                return self.prepare_reply(step, closed, sources, expected, None, note);
            }
            program::Pending::MomentRest => {
                if let Some(held) = self.fire_moment(&verbs::MOMENT_REST, step)? {
                    return Ok(Answer::waiting_on(held));
                }
                closed.end = StepEnd::Rested;
            }
            program::Pending::Program(action) => {
                let room = cause
                    .talk
                    .as_ref()
                    .map(|turn| program::RoomTarget { turn, last_posted });
                let action = action.with_input(&cause.input);
                let kept_to = cause.verbs;
                if let Some(only) = kept_to
                    && !action.keeps_to(only, self.view, self.core)
                {
                    closed.end = StepEnd::NotCarried;
                } else if let Err(held) = action.advance(
                    self.cx,
                    self.core,
                    &self.run,
                    step,
                    room,
                    kept_to,
                    cause.note.as_ref(),
                    &mut closed,
                ) {
                    return Ok(Answer::waiting_on(held));
                }
                self.before_rest(&mut closed);
            }
        }
        let end = closed.end.clone();
        let batch = if closed == *prior {
            Batch::new()
        } else {
            self.write(step, StepPart::Closed(closed), &cause.sources, expected)?
        };
        let at_once = [
            outside::TALK_TURN_POST,
            outside::TALK_TURN_STAMP_FACET,
            verbs::MOMENT_REST,
        ];
        if matches!(&end, StepEnd::Waits { on } if !at_once.contains(on)) {
            // Execute carries import names in `left`. Only a resume carries a retry count.
            let parks = if executing { 0 } else { self.parks() };
            return Ok(self.retry(batch, words::PARKED, parks));
        }
        Ok(self.after_reply(batch, &end, Vec::new(), false))
    }
}

pub(super) fn run(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    tools: Option<&dyn LocalToolSource>,
    kind: &KindDecl,
    args: &[u8],
) -> Result<Answer, Refusal> {
    let run: SeatRun = decode(args, "the request of dispatch.seat.run")?;
    let Some(source) = source_of(&run) else {
        return Ok(ended(SeatEnd::Failed {
            word: words::NO_SOURCE,
        }));
    };
    let kept = kept_steps(view, &run.id);
    if let Some(last) = kept.last() {
        let reported = report_heal(core, &run, last);
        if let Some((end, word)) = last
            .closed
            .as_ref()
            .and_then(|closed| end_of_the_run(&closed.end))
        {
            let word = if reported { words::HEALED } else { word };
            return Ok(ended(end).ending_in(word));
        }
    }
    // The wrap deadline ends even an open step without sending it.
    if run.wrap_at.is_some_and(|wrap| wrap <= cx.at) {
        return Ok(ended(SeatEnd::Ended).ending_in(words::LANDED));
    }
    let this = Try {
        cx,
        view,
        core,
        kind,
        run,
        source,
        tools,
    };
    if let Some(last) = kept.last()
        && let Some(closed) = &last.closed
        && let Some(action) = program::pending(closed)
    {
        let last_posted = kept.iter().rev().find_map(|s| s.closed.as_ref()?.turn);
        return this.carry(last.step, closed, action, last_posted);
    }
    match kept.split_last() {
        Some((last, before)) if last.closed.is_none() => match &last.opened {
            Some(opened) => this.send(last.step, opened, before),
            None => Err(Refusal::new(
                words::UNREADABLE,
                "a step stands with neither part",
            )),
        },
        last => this.open(last.map_or(0, |(last, _)| last.step + 1), &kept),
    }
}
