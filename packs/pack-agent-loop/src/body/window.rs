//! `loop.window`: the ONE builder of a person's window (the person-window design, section b). A read that writes
//! nothing; `loop.seat.run` builds the window of every model call here, and the verb answers the same window to a
//! caller who may read it. Every part comes from rows the act's view gives (or this pack's own text and Settings),
//! never from text a caller hands in, so the core sees each source.
//!
//! The parts in order: 1 the stable prefix, 2 the epoch, 3 the log, 4 the board, 5 the new turn, 6 MEMORIES, 7 the
//! opener. A part that waits on another pack or on the core is a marked place below, never a stand-in.

use super::run::{WIRE_TEACHING, shown_text, source_of};
use super::encode;
use crate::forms::*;
use crate::model_request::{self, PastStep, PastStepShown, PastTurn, RequestParts};
use crate::steps::{Half, KeptStep, step_key};
use crate::{keys, outside};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, CoreCalls, InnerCall};
use std::collections::BTreeMap;

const REQUEST_DIGEST: Purpose = Purpose::new("loop.request.digest");

/// The grammar of the opener, said once in the stable prefix (old `context_board/turn_opener.rs`
/// `TURN_WAKE_GRAMMAR`, FIX 15011), without the clock: the window holds no date (the design, section b, part 7).
pub const WAKE_GRAMMAR: &str = "A turn that an event started closes with <turn wake=\"...\" response=\"optional\"/>; wake names the event: inbox, task or room. Read the live state first. response=\"optional\" is about speech only: no output for the room is a valid completion.";

/// One window built for one model call: the call as model-routing reads it, the journal of its request, and the
/// window as `loop.window` answers it.
pub struct Built {
    pub call: CallAsked,
    pub made: RequestMade,
    pub window: Window,
}

fn language(cx: &ActContext) -> String {
    match cx.settings.get(&keys::LANGUAGE) {
        Some(Value::Text(language)) => language.clone(),
        _ => crate::declaration::LANGUAGE_DEFAULT.to_owned(),
    }
}

/// The opener of a run an event started, from the wake's own class (old `engine_executor/repl/request.rs`, FIX
/// 15011; old `context_board/turn_opener.rs` names the events): a task's fact is a task wake, a digest an inbox wake,
/// any other message a room wake. A child's run was started by its asker's prompt, not by an event: none. No row
/// key and no clock read: the opener is the same bytes at the try that opens a step and at the try that sends it.
pub fn wake_line(run: &SeatRun) -> Option<String> {
    if run.child.is_some() {
        return None;
    }
    let wake = run.wakes.first()?;
    let event = if wake.cause.kind == outside::TASKS_FACT {
        "task"
    } else if wake.class == MessageClass::Digest {
        "inbox"
    } else {
        "room"
    };
    Some(format!("<turn wake=\"{event}\" response=\"optional\"/>"))
}

/// Part 3 today: the run's own kept steps, each closed one with a reply as its program, console and the heal's
/// refusal as feedback. NEEDS[C1]: the log along HEAD from the epoch's watermark (`talk.read.span`: a stub in place of
/// each folded span, raw turns otherwise, an unfolded span appended at the end, labelled) waits on talk storing
/// turns and on the fold join; it is not stood in for.
fn log(run: &SeatRun, kept: &[KeptStep]) -> (Vec<PastStep>, Vec<RowKey>) {
    let mut rows = Vec::new();
    let steps = kept
        .iter()
        .filter_map(|step| step.closed.as_ref().and_then(|closed| closed.replied.as_ref().map(|replied| (step.step, replied, closed))))
        .map(|(step, replied, closed)| {
            rows.extend([step_key(&run.id, step, Half::Opened), step_key(&run.id, step, Half::Closed)]);
            PastStep {
                fold_tail: Vec::new(),
                shown: PastStepShown::Turn(PastTurn {
                    program: replied.program.clone().unwrap_or_default(),
                    console: closed.console.clone(),
                    console_whole: true,
                    feedback: replied.heal.refusal.clone(),
                    ..PastTurn::default()
                }),
            }
        })
        .collect();
    (steps, rows)
}

/// Part 6, MEMORIES: what `recall.ask` serves for the new turn's words at the act's place, through the act's own view (every holder on
/// the way narrows it), the row the step is written from left out. Only the rows SERVED reach the message, by their
/// words: no key, no score, no count of rows a floor withheld and no key of a row cut (the reply's fields after its
/// rows are never read). A refused ask (recall not installed, a power not held) adds no part.
fn memories(cx: &ActContext, core: &dyn CoreCalls, task: &str, source: &RowKey) -> (Option<String>, Vec<RowKey>) {
    let asked = RecallAsked { question: task.to_owned(), vector: None, vector_space: None, kinds: Vec::new(), seeds: Vec::new(), window: None, effort: None, rows: None, reader: None, reader_tokens: None, deadline_ms: None, form: None };
    let InnerCall::Done(bytes) = core.call_verb(&outside::RECALL_ASK, &ActInput { place: Some(cx.place), args: encode(&asked), ..ActInput::default() }.encode()) else {
        return (None, Vec::new());
    };
    let Ok((head, _)) = postcard::take_from_bytes::<RecallReplyHead>(&bytes) else {
        return (None, Vec::new());
    };
    let served: Vec<_> = head.rows.into_iter().filter(|row| &row.key != source && !row.text.trim().is_empty()).collect();
    if served.is_empty() {
        return (None, Vec::new());
    }
    let lines: Vec<String> = served.iter().map(|row| format!("- {}", row.text.trim())).collect();
    (Some(format!("Memories:\n{}", lines.join("\n"))), served.into_iter().map(|row| row.key).collect())
}

/// The window of the next model call of `run`, from the rows the act's view gives. None: the view shows no text of
/// the row the step is written from (the new turn), and no model is called.
pub fn build(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, run: &SeatRun, kept: &[KeptStep]) -> Option<Built> {
    let source = source_of(run)?;
    // Part 5, read first: with no new turn shown there is no window.
    let task = shown_text(view, core, &source)?;
    let mut parts = Vec::new();
    // Part 1, the stable prefix: this pack's teaching of the wire, the language Setting, the opener's grammar.
    // NEEDS[agent-definitions]: the definition's instructions and soul by `agentdef.get` (the run names no definition
    // but a child's; an agent's own run reaches its definition through `agentdef.made_from`, not wired yet).
    // NEEDS[persona.kit.compile]: persona publishes no kit compile yet (its names give `persona.standing.compile`).
    // NEEDS[board grammar]: context-board publishes no read of its grammar.
    let system_prompt = model_request::system_prompt(&format!("{WIRE_TEACHING} Write the program in {}.", language(cx)), WAKE_GRAMMAR, "", "");
    parts.push(WindowPart { part: WindowPartName::Prefix, rows: Vec::new() });
    // Part 2, the epoch: NEEDS[C1]: `fold.window` folds talk's turns, and talk stores none before C1.
    // Part 3, the log.
    let (past_steps, log_rows) = log(run, kept);
    if !log_rows.is_empty() {
        parts.push(WindowPart { part: WindowPartName::Log, rows: log_rows });
    }
    // Part 4, the board, state only: NAMES[context-board] `board.frame.build` is among no power the dispatcher holds
    // for its seats (DISP-N5): it does not ride.
    parts.push(WindowPart { part: WindowPartName::NewTurn, rows: vec![source.clone()] });
    // Part 6, MEMORIES.
    let (memory_note, memory_rows) = memories(cx, core, &task, &source);
    if !memory_rows.is_empty() {
        parts.push(WindowPart { part: WindowPartName::Memories, rows: memory_rows });
    }
    // Part 7, the opener.
    let opener = wake_line(run);
    if opener.is_some() && past_steps.is_empty() {
        parts.push(WindowPart { part: WindowPartName::Opener, rows: Vec::new() });
    }
    let assembled = model_request::assemble_request(RequestParts {
        system_prompt,
        task: &task,
        self_brief: None,
        past_steps,
        trailing_fold_tail: Vec::new(),
        bindings_brief: None,
        memory_note,
        continuation: None,
        turn_interrupts: None,
        wire: WIRE_TEACHING,
        wake_line: opener,
    });
    let earlier = if kept.iter().any(|step| step.closed.as_ref().is_some_and(|closed| closed.replied.is_some())) { EarlierLines::RetainedLog } else { EarlierLines::Cold };
    let action = if earlier == EarlierLines::Cold { RequestAction::First } else { RequestAction::Continue };
    let messages: Vec<Message> = assembled
        .messages
        .into_iter()
        .map(|message| Message {
            role: match message.role {
                model_request::Role::System => Role::System,
                model_request::Role::User => Role::User,
                model_request::Role::Assistant => Role::Assistant,
            },
            parts: message.parts.into_iter().map(|text| Part::Text { text, signature: None }).collect(),
        })
        .collect();
    // The request names the role it is bound to; model-routing chooses the offer and names its route in its answer.
    // This pack judges no route and no level of what leaves.
    let call = CallAsked { bind: Bind::Role(outside::MODEL_ROLE.to_owned()), messages: messages.clone(), tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: run.wrap_at, nobody_waits: false, voice: None };
    let made = RequestMade { digest: Id::of(REQUEST_DIGEST, &[&encode(&call)]), earlier, board_rode: false, action };
    // NEEDS[C2]: the left-out counts come with the core's leave judge.
    Some(Built { call, made, window: Window { messages, parts, left_out: Vec::new() } })
}
