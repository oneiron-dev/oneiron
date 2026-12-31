//! The entry of `dispatch.seat.run`: one try OPENS a step or SENDS its request, never both (a wait is a park, never
//! a poll: LOOP-I6).
//!
//! The order of a step (old `engine_executor/repl.rs`, `repl/turn.rs`, `driver.rs`): read the run's kept steps; a
//! step that ended the run answers as it ended (a closed step is not run again, LOOP-I3); a job's wake at or past its
//! wrap time ends landed. With no step open, the try reads the row the step is written from and commits the step's
//! opened part (the request's digest and the try that sends it): the journal of the request, in an act of its own.
//! The next try builds and sends the full request and commits the closed part with the
//! reply. ONE RULE: A REQUEST THAT MAY HAVE LEFT IS NEVER SENT AGAIN BY THE LOOP (old `models/media/calls.rs`, FIX
//! 2245): only a word of model-routing's that says nothing left parks; every other end closes the step.
//! Once kept, a healed reply waits for Code Mode or Talk. A held nested call can then
//! re-enter its try without repeating either the model request or a finished program.

use super::program;
use super::talk::{self, ResolvedBranch};
use super::window::{self, Built, LocalToolSource, Rode};
use super::{decode, encode};
use crate::forms::*;
use crate::reply_heal::heal_reply;
use crate::steps::{Half, KeptStep, kept_steps, step_key};
use crate::{kinds, keys, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{TABLE_MESSAGE, TABLE_TURN};
use core_pack_api::rows::memory::{EntityBody, EntityId, RecordBody, TABLE_ENTITY, TABLE_RECORD, WriteContext, Writer, WriterClass};
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, HeldAct, InnerCall};

/// The teaching of the wire the model reads in its system prompt and its turn's instruction (the pack's file says
/// the same to a reader).
pub const WIRE_TEACHING: &str = "Send the program bare: no fences, no tags. Use finish(text) to \
    return output to the next step. To rest, send rest() on its own line followed by any speech \
    for the room. Never write a console block: only the sandbox writes the console. Granted verbs \
    are dotted async functions: await verb.name(args). await help() lists them, \
    await help(\"branch\") one branch, await help(\"verb.name\") gives a signature, \
    await help({ search: \"words\" }) searches. Answers use short model IDs (no1, pr1), valid as \
    inputs.";

/// The row a step is written FROM, by agent-dispatch's own rule for its wake (NAMES[agent-dispatch], CHANGED-5): a
/// child's prompt; else the row the first wake's cause gives: for a cause of kind `tasks.fact` (a plain table) the
/// task's entity, whose id is the first 33 bytes of the fact's key (NAMES[tasks]); for any other cause the cause row
/// itself. Its readers read the step, and its erase takes the step with the reply it kept.
pub fn source_of(run: &SeatRun) -> Option<RowKey> {
    if let Some(child) = &run.child {
        return Some(child.prompt.clone());
    }
    let cause = &run.wakes.first()?.cause;
    if cause.kind == outside::TASKS_FACT {
        let task = Id::from_stored(cause.row.key.get(..33)?)?;
        return Some(RowKey::by_id(TABLE_ENTITY, task));
    }
    if (cause.kind == TABLE_TURN || cause.kind == TABLE_MESSAGE) && cause.row.table != cause.kind {
        return None;
    }
    Some(cause.row.clone())
}

/// Validated cause words together with every kept row key they depend on and, for a Talk wake,
/// the validated branch ending at the waking turn.
pub(crate) struct ShownCause {
    pub text: String,
    pub primary: RowKey,
    pub sources: Vec<RowKey>,
    pub talk: Option<ResolvedBranch>,
}

/// The task the model reads: the words of the row the step is written from, as the view serves them, and nothing
/// else: no row key and no internal id (old `engine_executor/repl/request.rs` sent the task's text). A message's or a
/// prompt's text; for an entity (a task) its document, its brief, under its name, read through Memory's own read
/// of a document (the view gives every edit of it or none; no power of the tasks pack's is needed); for a kept Talk
/// turn (`memory.turn`) or message (`memory.message`), the containing turn's ordered messages read and verified via
/// `talk.read.turn`. None: the view shows no such text (a task with no brief shown too), and no model is called.
pub fn shown_text(view: &dyn View, core: &dyn CoreCalls, source: &RowKey) -> Option<String> {
    if source.table == TABLE_TURN || source.table == TABLE_MESSAGE {
        return talk::read_cause_turn(None, view, core, source).map(|w| w.wake.text);
    }
    let row = view.get(source)?;
    let text = if source.table == TABLE_RECORD {
        row.read::<RecordBody>()?.text
    } else if source.table == TABLE_ENTITY {
        let label = row.read::<EntityBody>()?.label;
        let brief = core.memory().read_document(view, EntityId(Id::from_stored(&source.key)?))?;
        if brief.trim().is_empty() {
            return None;
        }
        format!("{label}\n\n{brief}")
    } else {
        return None;
    };
    (!text.trim().is_empty()).then_some(text)
}

/// Resolves and validates the waking cause under `cx.place`: for Talk turns/messages, derives the
/// new turn from `talk.read.turn`, validates its branch via `talk.read.span`, and returns every
/// backing source key (`memory.turn` + ordered `memory.message` rows); task, record, and child
/// paths stay unchanged.
pub(crate) fn shown_cause(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    source: &RowKey,
) -> Option<ShownCause> {
    if source.table == TABLE_TURN || source.table == TABLE_MESSAGE {
        let validated = talk::read_cause_turn(Some(cx.place), view, core, source)?;
        let branch = talk::resolve_branch(Some(cx.place), view, core, &validated, None)?;
        let text = branch.wake.wake.text.clone();
        let primary = branch.wake.wake.turn_key.clone();
        let sources = branch.wake.wake.source_keys();
        return Some(ShownCause {
            text,
            primary,
            sources,
            talk: Some(branch),
        });
    }
    let text = shown_text(view, core, source)?;
    Some(ShownCause {
        text,
        primary: source.clone(),
        sources: vec![source.clone()],
        talk: None,
    })
}

/// A step that ended the run answers as it ended, again, with its receipt word; None: the run goes on with a new step.
fn end_of_the_run(end: &StepEnd) -> Option<(SeatEnd, Name)> {
    match end {
        StepEnd::Rested => Some((SeatEnd::Ended, words::RESTED)),
        StepEnd::Declined => Some((SeatEnd::Ended, words::DECLINED)),
        StepEnd::NotCarried => Some((SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED }, words::STEP_CLOSED)),
        StepEnd::NotConfirmed => Some((SeatEnd::Failed { word: words::NOT_CONFIRMED }, words::STEP_CLOSED)),
        StepEnd::Failed { word } => Some((SeatEnd::Failed { word: word.clone() }, words::STEP_CLOSED)),
        StepEnd::Ran | StepEnd::Waits { .. } | StepEnd::Cut { .. } | StepEnd::Unreadable => None,
    }
}

fn ended(end: SeatEnd) -> Answer {
    Answer { output: encode(&SeatEnded { end, undone: Vec::new(), streams: Vec::new() }), ..Answer::default() }
}

/// The wait before the next try after the model could not be reached or its reply did not heal: the `k`-th of
/// `loop.retry_waits`, the last one again after it (no count ends a try, LOOP-I5; the owner's ruling of 28 Nov: no
/// limit on approved work). An empty list waits nothing.
pub fn retry_wait_ms(waits: &[u64], k: usize) -> u64 {
    waits.get(k).or(waits.last()).copied().unwrap_or(0)
}

fn retry_waits(cx: &ActContext) -> Vec<u64> {
    match cx.settings.get(&keys::RETRY_WAITS) {
        Some(Value::List(values)) => values.iter().filter_map(|value| if let Value::Int(ms) = value { u64::try_from(*ms).ok() } else { None }).collect(),
        _ => crate::declaration::RETRY_WAITS_MS.iter().map(|ms| *ms as u64).collect(),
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

/// The rule of a refusal of `model.generate.unkept` (model-routing's words, its names `words` and `words::failure`).
/// THE STRICT RULE IS FOR AN UNKNOWN OUTCOME ONLY: a timeout that started no request ends landed when the run has a
/// wrap (the call's deadline is the wrap) and parks otherwise; an answered outage or sign-in parks.
pub fn after_refusal(refusal: &Refusal, wraps: bool) -> AfterRefusal {
    let word = refusal.word.as_str();
    let sent_nothing = word == "model.failure.timeout" && outside::MODEL_TIMEOUT_SENT_NOTHING.iter().any(|sentence| refusal.why.contains(sentence));
    if sent_nothing {
        if wraps { AfterRefusal::Lands } else { AfterRefusal::Parks }
    } else if outside::MODEL_LEFT_NOTHING.contains(&word) || outside::MODEL_WAITED_OUT.contains(&word) {
        AfterRefusal::Parks
    } else if !word.starts_with("model.") || outside::MODEL_FAILED.contains(&word) {
        // A refusal of the core's (a missing power, the hub not installed, an answer withheld) or an end
        // model-routing knows.
        AfterRefusal::Fails
    } else {
        AfterRefusal::NotConfirmed
    }
}

/// What the model said, healed onto the bare wire. The reply kept is the text the heal cleaned (the program, then
/// the speech), so the kept reply and the kept program never disagree; a console block the model wrote is in
/// neither (LOOP-I4). A reply that did not heal keeps no word: its refusal goes back to the model.
pub fn replied_from(reply_parts: &[&str], finished_cleanly: bool, model: String) -> Replied {
    let (repairs, healed) = heal_reply(finished_cleanly, reply_parts);
    let heal = HealSeen {
        trimmed_transport_whitespace: repairs.trimmed_transport_whitespace,
        stripped_code_fence: repairs.stripped_code_fence,
        stripped_exec_wrapper: repairs.stripped_exec_wrapper,
        discarded_console_blocks: repairs.discarded_console_blocks,
        refusal: healed.as_ref().err().map(|refusal| refusal.reason().to_owned()),
    };
    let (program, speech) = match healed {
        Ok(healed) if matches!(healed.code.as_str(), "" | "rest()" | "rest();") => {
            (None, healed.trailing_speak)
        }
        Ok(healed) => (Some(healed.code), healed.trailing_speak),
        Err(_) => (None, None),
    };
    let reply = [program.as_deref(), speech.as_deref()].into_iter().flatten().collect::<Vec<_>>().join("\n");
    Replied { model, reply, heal, program, speech }
}

/// How many repairs the heal took: each of the three cleanings once, and each console block it threw away.
pub fn repairs_of(heal: &HealSeen) -> u32 {
    [heal.trimmed_transport_whitespace, heal.stripped_code_fence, heal.stripped_exec_wrapper].into_iter().map(u32::from).sum::<u32>().saturating_add(heal.discarded_console_blocks)
}

/// The closed part when a program cannot be carried. A seat with a proved agent and a
/// Code Mode entry prepares its next action before writing this part.
pub fn closed_after(replied: Replied) -> StepClosed {
    let end = if replied.program.is_none() { StepEnd::Unreadable } else { StepEnd::NotCarried };
    StepClosed { replied: Some(replied), console: String::new(), acts: Vec::new(), turn: None, end }
}

/// The report of a reply the heal cleaned with at least one repair and no refusal; None for any other reply.
fn heal_to_report(replied: &Replied) -> Option<HealReport> {
    let repairs = repairs_of(&replied.heal);
    (replied.heal.refusal.is_none() && repairs != 0).then(|| HealReport { model: replied.model.clone(), repairs })
}

/// Each heal is reported against the model that wrote the reply (model-routing's `model.heal.report`, a seat's
/// power): a count and a moment, never a word of the reply. Only the try right after the one that closed the step
/// reports, so a closed part the core refused (it never stands) is not counted, and a later try does not count it
/// again. A report refused leaves the step as it is: the count is model-routing's, the step this pack's.
fn report_heal(core: &dyn CoreCalls, run: &SeatRun, last: &KeptStep) -> bool {
    let (Some(opened), Some(closed)) = (&last.opened, &last.closed) else { return false };
    let Some(report) = closed.replied.as_ref().and_then(heal_to_report) else { return false };
    if run.landed != opened.calls_at.saturating_add(1) {
        return false;
    }
    let report = ActInput { args: encode(&report), ..ActInput::default() }.encode();
    matches!(core.call_verb(&outside::MODEL_HEAL_REPORT, &report), InnerCall::Done(_))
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
    /// Invokes one of the four moment hook-point verbs (`loop.moment.{wake,generate,reply,rest}`).
    /// A Gate hold yields `Ok(Some(held))` so the try waits on approval instead of bypassing it.
    /// Missing power (e.g. an outer pack lacking `loop.moment.*`), a narrowed child run cut
    /// omitting the optional moment verb (`gate.run_narrowed`), or a missing verb is a clean
    /// best-effort no-op; any other refusal (such as a `Before`-hook refusal or Check-In denial)
    /// propagates.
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

    /// `batch`, and beside the reply in it why the board the step was sent was as it was. It is written from every row
    /// the board was made from, so nobody is shown it who is not shown them all; where this act is not shown one of them
    /// itself, nothing is kept.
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
        Ok(batch.and(self.put(step, Half::Board, part, &from)?))
    }

    /// One part of one step, written once FROM all rows the step's words depend on.
    fn put(
        &self,
        step: u64,
        half: Half,
        part: StepPart,
        sources: &[RowKey],
    ) -> Result<Batch, Refusal> {
        self.write(step, half, part, sources, Expected::Absent)
    }

    fn write(
        &self,
        step: u64,
        half: Half,
        part: StepPart,
        sources: &[RowKey],
        expected: Expected,
    ) -> Result<Batch, Refusal> {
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

    /// The step closes with no reply and the run fails (a request not confirmed, or failed for good).
    fn close_failed(&self, step: u64, end: StepEnd, sources: &[RowKey]) -> Result<Answer, Refusal> {
        let (seat_end, word) = end_of_the_run(&end).expect("a failed end ends the run");
        let closed = StepClosed {
            replied: None,
            console: String::new(),
            acts: Vec::new(),
            turn: None,
            end,
        };
        let batch = self.put(step, Half::Closed, StepPart::Closed(closed), sources)?;
        Ok(Answer {
            batch,
            ..ended(seat_end).ending_in(word)
        })
    }

    /// Closes a step when the cause itself disappeared or is no longer shown; if the primary source
    /// is gone from the view, fails the run cleanly without a model call.
    fn close_failed_unshown(&self, step: u64, end: StepEnd) -> Result<Answer, Refusal> {
        if self.view.get(&self.source).is_none() {
            let (seat_end, word) = end_of_the_run(&end).expect("a failed end ends the run");
            return Ok(ended(seat_end).ending_in(word));
        }
        self.close_failed(step, end, std::slice::from_ref(&self.source))
    }

    /// The parks this run made in a row, as the try before left them.
    fn parks(&self) -> u32 {
        self.run.left.as_deref().and_then(|left| postcard::from_bytes::<u32>(left).ok()).unwrap_or(0)
    }

    /// The try parks on `loop.retry_waits`; the next try opens the next step.
    fn parked(&self, batch: Batch, word: Name) -> Answer {
        self.parked_at(batch, word, self.parks())
    }

    fn parked_at(&self, batch: Batch, word: Name, parks: u32) -> Answer {
        let after_ms = retry_wait_ms(&retry_waits(self.cx), parks as usize);
        Answer { batch, ..ended(SeatEnd::Parked { after_ms, left: encode(&(parks + 1)) }).ending_in(word) }
    }

    /// A try with no step open commits the next step's opened part, sends nothing, and answers: go on.
    fn open(&self, step: u64, kept: &[KeptStep]) -> Result<Answer, Refusal> {
        let Try { cx, view, core, .. } = self;
        let prepared = match window::digest_only(cx, *view, *core, self.tools, &self.run, kept) {
            Ok(prepared) => prepared,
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
        let batch = self.put(step, Half::Opened, part, &prepared.cause.sources)?;
        let left = self.run.left.clone().unwrap_or_default();
        Ok(Answer { batch, ..ended(SeatEnd::Parked { after_ms: 0, left }).ending_in(words::STEP_OPENED) })
    }

    /// The try the opened part names sends its request once and commits the closed part with the reply.
    fn send(&self, step: u64, opened: &StepOpened, kept: &[KeptStep]) -> Result<Answer, Refusal> {
        // The opening try handed again (an earlier `landed` than the one named) has sent nothing: the step stays open
        // and the try parks; the try named sends. A LATER try finds the step open with no closed part: the named try
        // may have sent, so its request may have left (the lead's ruling A3).
        if opened.calls_at > self.run.landed {
            return Ok(ended(SeatEnd::Parked { after_ms: 0, left: self.run.left.clone().unwrap_or_default() }).ending_in(words::STEP_OPENED));
        }
        if opened.calls_at < self.run.landed {
            let fallback = talk::read_cause_turn(
                Some(self.cx.place),
                self.view,
                self.core,
                &self.source,
            )
            .map(|w| w.wake.source_keys())
            .unwrap_or_else(|| vec![self.source.clone()]);
            return self.close_failed(step, StepEnd::NotConfirmed, &fallback);
        }
        let built = window::build(
            self.cx,
            self.view,
            self.core,
            self.tools,
            &self.run,
            kept,
            self.turn_opened(),
        );
        let (call, made, sources, board) = match built {
            Ok(Built { call, made, sources, board, .. }) => (call, made, sources, board),
            Err(word) => return self.close_failed_unshown(step, StepEnd::Failed { word }),
        };
        if made.digest != opened.request.digest {
            // What the request is about changed since the step opened (the source row redacted, a step erased; never
            // a row a query reads): nothing was sent; the step closes waiting and the next try opens the next one
            // from the rows as they stand.
            let closed = StepClosed {
                replied: None,
                console: String::new(),
                acts: Vec::new(),
                turn: None,
                end: StepEnd::Waits {
                    on: words::REQUEST_CHANGED,
                },
            };
            let batch = self.put(step, Half::Closed, StepPart::Closed(closed), &sources)?;
            return Ok(Answer { batch, ..ended(SeatEnd::Parked { after_ms: 0, left: self.run.left.clone().unwrap_or_default() }).ending_in(words::STEP_CLOSED) });
        }
        if let Some(held) = self.fire_moment(&verbs::MOMENT_GENERATE, step)? {
            return Ok(Answer::waiting_on(held));
        }
        let framed = ActInput { args: encode(&call), ..ActInput::default() }.encode();
        // NEEDS[R8-LEAVE-JUDGE]: the ONE place the assembled window leaves for a model, on whatever route model-routing
        // binds (a hosted one too). A judge of what may leave is called here when the core's rule (continuity plan R8,
        // the owner's open card KIT-MAY-LEAVE-DEFAULT) is built; this pack builds no filter and no level check of its
        // own, and sends only what its view served it.
        let bytes = match self.core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &framed) {
            InnerCall::Done(bytes) => bytes,
            // A call held for an ask: the entry waits on it, and the run's tries wait on the one ask (NAMES[agent-dispatch]
            // CHANGED-6, an inside seat); the yes runs the entry once and the run goes on with its answer.
            InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
            // The call ran before and its answer is not at hand: whether it was served is not known.
            InnerCall::DoneNotAtHand(_) => {
                return self.close_failed(step, StepEnd::NotConfirmed, &sources);
            }
            InnerCall::Refused(refusal) => {
                return match after_refusal(&refusal, self.run.wrap_at.is_some()) {
                    AfterRefusal::Parks => {
                        let closed = StepClosed {
                            replied: None,
                            console: String::new(),
                            acts: Vec::new(),
                            turn: None,
                            end: StepEnd::Waits {
                                on: refusal.word.clone(),
                            },
                        };
                        let batch =
                            self.put(step, Half::Closed, StepPart::Closed(closed), &sources)?;
                        Ok(self.parked(batch, words::PARKED))
                    }
                    AfterRefusal::Lands => {
                        let closed = StepClosed {
                            replied: None,
                            console: String::new(),
                            acts: Vec::new(),
                            turn: None,
                            end: StepEnd::Waits {
                                on: refusal.word.clone(),
                            },
                        };
                        let batch =
                            self.put(step, Half::Closed, StepPart::Closed(closed), &sources)?;
                        Ok(Answer {
                            batch,
                            ..ended(SeatEnd::Ended).ending_in(words::LANDED)
                        })
                    }
                    AfterRefusal::Fails => self.close_failed(
                        step,
                        StepEnd::Failed {
                            word: refusal.word,
                        },
                        &sources,
                    ),
                    AfterRefusal::NotConfirmed => {
                        self.close_failed(step, StepEnd::NotConfirmed, &sources)
                    }
                };
            }
        };
        let Ok((answered, _)) = postcard::take_from_bytes::<CallAnswered>(&bytes) else {
            return self.close_failed(step, StepEnd::Failed { word: words::UNREADABLE }, &sources);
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
        let replied = replied_from(&texts, finished, answered.served.model.clone());
        if program::moment_callable(self.core, &verbs::MOMENT_REPLY) {
            let closed = StepClosed {
                replied: Some(replied),
                console: String::new(),
                acts: Vec::new(),
                turn: None,
                end: StepEnd::Waits {
                    on: verbs::MOMENT_REPLY,
                },
            };
            let batch = self.put(step, Half::Closed, StepPart::Closed(closed), &sources)?;
            let batch = self.with_board(batch, step, board, &sources)?;
            let left = self.run.left.clone().unwrap_or_default();
            return Ok(Answer {
                batch,
                ..ended(SeatEnd::Parked { after_ms: 0, left }).ending_in(words::STEP_CLOSED)
            });
        }
        let healed = heal_to_report(&replied).is_some();
        let mut closed = closed_after(replied);
        let room = self.source.table == TABLE_TURN || self.source.table == TABLE_MESSAGE;
        let left = program::prepare(self.cx, self.core, &self.run, &mut closed, room);
        if matches!(closed.end, StepEnd::Rested | StepEnd::Declined)
            && program::moment_callable(self.core, &verbs::MOMENT_REST)
        {
            closed.end = StepEnd::Waits {
                on: verbs::MOMENT_REST,
            };
        }
        let end = closed.end.clone();
        let batch = self.put(step, Half::Closed, StepPart::Closed(closed), &sources)?;
        let batch = self.with_board(batch, step, board, &sources)?;
        if end == StepEnd::Unreadable {
            return Ok(self.parked(batch, words::STEP_CLOSED));
        }
        // Only a reply that stood at the write-time scan may be counted by the next try.
        Ok(self.after_reply(batch, &end, left, healed))
    }

    fn after_reply(&self, batch: Batch, end: &StepEnd, left: Vec<u8>, report: bool) -> Answer {
        if !report && let Some((seat, word)) = end_of_the_run(end) {
            return Answer { batch, ..ended(seat).ending_in(word) };
        }
        let next = SeatEnd::Parked { after_ms: 0, left };
        Answer { batch, ..ended(next).ending_in(words::STEP_CLOSED) }
    }

    /// Advance only the waiting version. The saved run, not the model's program or the
    /// dispatcher's continuation, selects the journal to resume.
    fn carry(
        &self,
        step: u64,
        prior: &StepClosed,
        action: program::Pending<'_>,
        last_posted: Option<Id>,
    ) -> Result<Answer, Refusal> {
        let key = step_key(&self.run.id, step, Half::Closed);
        let row = self.view.get(&key).ok_or_else(|| {
            Refusal::new(words::UNREADABLE, "the waiting step is not shown")
        })?;
        let Some(cause) = shown_cause(self.cx, self.view, self.core, &self.source) else {
            return Ok(ended(SeatEnd::Failed { word: words::CAUSE_NOT_SHOWN }));
        };
        let mut closed = prior.clone();
        match action {
            program::Pending::MomentReply => {
                self.carry_moment_reply(step, row.version(), &cause.sources, closed)
            }
            program::Pending::MomentRest => {
                self.carry_moment_rest(step, row.version(), &cause.sources, closed)
            }
            action => {
                let room = cause.talk.as_ref().map(|branch| program::RoomTarget {
                    turn: &branch.wake.wake,
                    last_posted,
                });
                // Execute carries import names in `left`; only a resume has a park count there.
                let executing = matches!(action, program::Pending::Execute(_));
                if let Err(held) =
                    action.advance(self.cx, self.core, &self.run, step, room, &mut closed)
                {
                    return Ok(Answer::waiting_on(held));
                }
                if matches!(closed.end, StepEnd::Rested | StepEnd::Declined)
                    && prior.end != closed.end
                    && program::moment_callable(self.core, &verbs::MOMENT_REST)
                {
                    closed.end = StepEnd::Waits {
                        on: verbs::MOMENT_REST,
                    };
                }
                let end = closed.end.clone();
                let batch = if closed == *prior {
                    Batch::new()
                } else {
                    self.write(
                        step,
                        Half::Closed,
                        StepPart::Closed(closed),
                        &cause.sources,
                        Expected::Version(row.version()),
                    )?
                };
                if matches!(
                    &end,
                    StepEnd::Waits { on }
                        if *on != outside::TALK_TURN_POST && *on != verbs::MOMENT_REST
                ) {
                    if executing {
                        return Ok(self.parked_at(batch, words::PARKED, 0));
                    }
                    return Ok(self.parked(batch, words::PARKED));
                }
                Ok(self.after_reply(batch, &end, Vec::new(), false))
            }
        }
    }

    fn carry_moment_reply(
        &self,
        step: u64,
        version: Id,
        sources: &[RowKey],
        mut closed: StepClosed,
    ) -> Result<Answer, Refusal> {
        if let Some(held) = self.fire_moment(&verbs::MOMENT_REPLY, step)? {
            return Ok(Answer::waiting_on(held));
        }
        let room = self.source.table == TABLE_TURN || self.source.table == TABLE_MESSAGE;
        let left = program::prepare(self.cx, self.core, &self.run, &mut closed, room);
        if matches!(closed.end, StepEnd::Rested | StepEnd::Declined)
            && program::moment_callable(self.core, &verbs::MOMENT_REST)
        {
            closed.end = StepEnd::Waits {
                on: verbs::MOMENT_REST,
            };
        }
        let end = closed.end.clone();
        let batch = self.write(
            step,
            Half::Closed,
            StepPart::Closed(closed),
            sources,
            Expected::Version(version),
        )?;
        if end == StepEnd::Unreadable {
            return Ok(self.parked(batch, words::STEP_CLOSED));
        }
        Ok(self.after_reply(batch, &end, left, false))
    }

    fn carry_moment_rest(
        &self,
        step: u64,
        version: Id,
        sources: &[RowKey],
        mut closed: StepClosed,
    ) -> Result<Answer, Refusal> {
        if let Some(held) = self.fire_moment(&verbs::MOMENT_REST, step)? {
            return Ok(Answer::waiting_on(held));
        }
        closed.end = StepEnd::Rested;
        let end = closed.end.clone();
        let batch = self.write(
            step,
            Half::Closed,
            StepPart::Closed(closed),
            sources,
            Expected::Version(version),
        )?;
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
        return Ok(ended(SeatEnd::Failed { word: words::NO_SOURCE }));
    };
    let kept = kept_steps(view, &run.id);
    if let Some(last) = kept.last() {
        let reported = report_heal(core, &run, last);
        if let Some((end, word)) = last.closed.as_ref().and_then(|closed| end_of_the_run(&closed.end))
        {
            let word = if reported { words::HEALED } else { word };
            return Ok(ended(end).ending_in(word));
        }
    }
    // A job's wake at or past its wrap time: the run ends landed, with no new work and no model call (the design's
    // part 9; LOOP-I5's wrap exception). An open step stays open: no later try of this run sends it.
    if run.wrap_at.is_some_and(|wrap| wrap <= cx.at) {
        return Ok(ended(SeatEnd::Ended).ending_in(words::LANDED));
    }
    let this = Try { cx, view, core, kind, run, source, tools };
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
            None => Err(Refusal::new(words::UNREADABLE, "a step stands with neither part")),
        },
        last => this.open(last.map_or(0, |(last, _)| last.step + 1), &kept),
    }
}
