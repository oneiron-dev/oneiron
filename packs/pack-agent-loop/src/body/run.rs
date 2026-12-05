//! The entry of `dispatch.seat.run`: one try makes ONE step of the run (a wait is a park, never a poll: LOOP-I6).
//!
//! The order of a step (old `engine_executor/repl.rs`, `repl/turn.rs`, `driver.rs`): read the run's kept steps; a
//! step that ended the run answers as it ended (a closed step is not run again, LOOP-I3); else build what the model
//! reads, call the model, heal the reply onto the bare wire, keep the step, run its program, post its speech.
//! In this issue the program and the speech do not go out: their acts must be the AGENT's own, carried with a
//! proved caller (G34, decided B; the core builds it as c-carried-1). This pack makes none of them under its own
//! Grant, keeps no stand-in for the carried call and no caller identity of its own: the step is closed
//! `NotCarried` and the run fails with `loop.program_not_carried`.

use super::{decode, encode};
use crate::forms::*;
use crate::model_request::{self, PastStep, PastStepShown, PastTurn, RequestParts};
use crate::reply_heal::{ConsoleRegion, discard_console_blocks, heal_reply};
use crate::steps::{Half, kept_steps, step_key};
use crate::{kinds, keys, outside, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::{Name, Refusal};
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{TABLE_ENTITY, WriteContext, Writer, WriterClass};
use core_pack_api::rows::store::{Batch, Draft, Expected, KindDecl, RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, AnswerNotAtHand, CoreCalls, InnerCall};
use std::collections::BTreeMap;

/// The teaching of the wire the model reads in its system prompt and its turn's instruction (the pack's file says
/// the same to a reader).
pub const WIRE_TEACHING: &str = "Send the program bare: no fences, no tags. Speech for the room follows the program. Never write a console block: only the sandbox writes the console.";

const REQUEST_DIGEST: Purpose = Purpose::new("loop.request.digest");

/// The words of model-routing's own refusals (no offer now, an offer cooling, a provider's failure): a wait may change
/// them, so the try parks. Every other refusal fails the run with its word.
const MODEL_ROUTING_WORDS: &str = "model.";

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
    Some(cause.row.clone())
}

/// A step that ended the run answers as it ended, again, with its receipt word; None: the run goes on with a new step.
fn end_of_the_run(end: &StepEnd) -> Option<(SeatEnd, Name)> {
    match end {
        StepEnd::Rested => Some((SeatEnd::Ended, words::RESTED)),
        StepEnd::Declined => Some((SeatEnd::Ended, words::DECLINED)),
        StepEnd::NotCarried => Some((SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED }, words::STEP_CLOSED)),
        StepEnd::Ran | StepEnd::Waits { .. } | StepEnd::Cut { .. } | StepEnd::Unreadable => None,
    }
}

fn ended(end: SeatEnd) -> Answer {
    Answer { output: encode(&SeatEnded { end, undone: Vec::new(), streams: Vec::new() }), ..Answer::default() }
}

/// The wait before the next try after the model could not be reached: the `k`-th of `loop.retry_waits`, the last
/// one again after it (no count ends a try, LOOP-I5). An empty list waits nothing.
pub fn retry_wait_ms(waits: &[u64], k: usize) -> u64 {
    waits.get(k).or(waits.last()).copied().unwrap_or(0)
}

fn retry_waits(cx: &ActContext) -> Vec<u64> {
    match cx.settings.get(&keys::RETRY_WAITS) {
        Some(Value::List(values)) => values.iter().filter_map(|value| if let Value::Int(ms) = value { u64::try_from(*ms).ok() } else { None }).collect(),
        _ => crate::declaration::RETRY_WAITS_MS.iter().map(|ms| *ms as u64).collect(),
    }
}

/// The task line: the wakes by reference only (no text of a row the view did not serve the model).
fn task_of(run: &SeatRun) -> String {
    let mut lines: Vec<String> = run.wakes.iter().map(|wake| format!("woken by {} {}", wake.cause.kind, hex(&wake.cause.row.key))).collect();
    if let Some(child) = &run.child {
        lines.push(format!("a child run for {}: its prompt {}", child.need, hex(&child.prompt.key)));
    }
    lines.join("\n")
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

/// What the model reads for step `step`: the system prompt, the run and its task, each kept step's program,
/// console and the heal's refusal as feedback, and the turn's instruction. NAMES[context-board]: no board frame
/// rides yet (`board.frame.build` is not among the powers the dispatcher holds for its seats, DISP-N5);
/// CHOICE[cycle-context-folding]: the log is sent unfolded (`fold.window` likewise).
pub fn request_for(run: &SeatRun, kept: &[crate::steps::KeptStep], language: &str) -> (CallAsked, RequestMade) {
    let past_steps = kept
        .iter()
        .filter_map(|step| step.opened.as_ref().map(|opened| (opened, step.closed.as_ref())))
        .map(|(opened, closed)| PastStep {
            fold_tail: Vec::new(),
            shown: PastStepShown::Turn(PastTurn {
                program: opened.program.clone().unwrap_or_default(),
                console: closed.map(|closed| closed.console.clone()).unwrap_or_default(),
                console_whole: true,
                feedback: opened.heal.refusal.clone(),
                ..PastTurn::default()
            }),
        })
        .collect::<Vec<_>>();
    let earlier = if past_steps.is_empty() { EarlierLines::Cold } else { EarlierLines::RetainedLog };
    let run_hex = hex(&run.id.to_stored());
    let task = task_of(run);
    let assembled = model_request::assemble_request(RequestParts {
        system_prompt: model_request::system_prompt(&format!("{WIRE_TEACHING} Write the program in {language}."), "", "", ""),
        run_id_hex: &run_hex,
        task: &task,
        self_brief: None,
        past_steps,
        trailing_fold_tail: Vec::new(),
        bindings_brief: None,
        memory_note: None,
        continuation: None,
        turn_interrupts: None,
        wire: WIRE_TEACHING,
        wake_line: None,
    });
    let messages = assembled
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
    let call = CallAsked { bind: Bind::Role(outside::MODEL_ROLE.to_owned()), messages, tools: Vec::new(), params: BTreeMap::new(), schema: None, deadline: run.wrap_at, nobody_waits: false, voice: None };
    let made = RequestMade { digest: Id::of(REQUEST_DIGEST, &[&encode(&call)]), earlier, board_rode: false, action: if kept.is_empty() { RequestAction::First } else { RequestAction::Continue } };
    (call, made)
}

/// The reply's text parts, and whether it finished cleanly (a stop; anything else is not a whole program).
fn reply_of(head: &CallAnsweredHead) -> (bool, Vec<&str>) {
    let texts = head.parts.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect();
    (head.finish == Finish::Stop, texts)
}

/// The opened part of a step from the model's reply: the heal, the program and the speech, and the reply kept with
/// every console block the model wrote thrown away (LOOP-I4: such a block is in no row). A reply whose blocks
/// cannot be told apart is kept empty: its refusal goes back to the model, and none of its words is kept.
pub fn opened_from(reply_parts: &[&str], finished_cleanly: bool, made: RequestMade) -> StepOpened {
    let (repairs, healed) = heal_reply(finished_cleanly, reply_parts);
    let whole = reply_parts.concat();
    let reply = discard_console_blocks(&whole, ConsoleRegion::Trailing).map(|(kept, _)| kept).unwrap_or_default();
    let heal = HealSeen {
        trimmed_transport_whitespace: repairs.trimmed_transport_whitespace,
        stripped_code_fence: repairs.stripped_code_fence,
        stripped_exec_wrapper: repairs.stripped_exec_wrapper,
        discarded_console_blocks: repairs.discarded_console_blocks,
        refusal: healed.as_ref().err().map(|refusal| refusal.reason().to_owned()),
    };
    let (program, speech) = match healed {
        Ok(healed) => (Some(healed.code), healed.trailing_speak),
        Err(_) => (None, None),
    };
    StepOpened { frame: None, fold_epoch: None, model: None, request: made, reply, heal, program, speech }
}

/// How a step ends when its program cannot go out yet. NEEDS[G34]: here the program's calls run, each as an act
/// of the agent carried with its proved caller, their ids kept in `StepClosed.acts`, then the speech is posted
/// under an id made from the run and the step (a18), and the opened part commits before the first of them.
pub fn closed_after(opened: &StepOpened) -> StepClosed {
    let end = if opened.program.is_none() { StepEnd::Unreadable } else { StepEnd::NotCarried };
    StepClosed { console: String::new(), acts: Vec::new(), turn: None, end }
}

pub(super) fn run(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, kind: &KindDecl, args: &[u8]) -> Result<Answer, Refusal> {
    let run: SeatRun = decode(args, "the request of dispatch.seat.run")?;
    let Some(source) = source_of(&run) else {
        return Ok(ended(SeatEnd::Failed { word: words::NO_SOURCE }));
    };
    let kept = kept_steps(view, &run.id);
    if let Some((end, word)) = kept.last().and_then(|step| step.closed.as_ref()).and_then(|closed| end_of_the_run(&closed.end)) {
        return Ok(ended(end).ending_in(word));
    }
    let step = kept.last().map_or(0, |last| last.step + 1);
    let language = match cx.settings.get(&keys::LANGUAGE) {
        Some(Value::Text(language)) => language.clone(),
        _ => crate::declaration::LANGUAGE_DEFAULT.to_owned(),
    };
    let (call, made) = request_for(&run, &kept, &language);
    let framed = ActInput { args: encode(&call), ..ActInput::default() }.encode();
    // NEEDS[R8-LEAVE-JUDGE]: the ONE place the assembled window leaves for a model, on whatever route model-routing
    // binds (a hosted one too). A judge of what may leave is called here when the core's rule (continuity plan R8,
    // the owner's open card KIT-MAY-LEAVE-DEFAULT) is built; this pack builds no filter and no level check of its own,
    // and sends only what its view served it.
    let bytes = match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &framed) {
        InnerCall::Done(bytes) => bytes,
        // A call held for an ask: the entry waits on it, and the run's tries wait on the one ask (NAMES[agent-dispatch]
        // CHANGED-6, an inside seat); the yes runs the entry once and the run goes on with its answer.
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        // The call ran before and its answer is kept nowhere; nothing is sent again: the try ends, the run fails.
        InnerCall::DoneNotAtHand(AnswerNotAtHand::NotKept | AnswerNotAtHand::Withheld) => return Ok(ended(SeatEnd::Failed { word: words::REPLY_NOT_KEPT })),
        // A refusal that no wait can change (a missing power, an unreadable form, the hub not installed) fails the
        // run with its own word: a park would wait for ever.
        InnerCall::Refused(refusal) if !refusal.word.as_str().starts_with(MODEL_ROUTING_WORDS) => return Ok(ended(SeatEnd::Failed { word: refusal.word })),
        InnerCall::Refused(_) => {
            // No offer answered: park, the next try after the wait the key names (the pack holds the values only).
            let tries: usize = run.left.as_deref().and_then(|left| postcard::from_bytes::<u32>(left).ok()).map_or(0, |n| n as usize);
            let after_ms = retry_wait_ms(&retry_waits(cx), tries);
            let left = encode(&(tries as u32 + 1));
            return Ok(ended(SeatEnd::Parked { after_ms, left }).ending_in(words::PARKED));
        }
    };
    let (head, _) = postcard::take_from_bytes::<CallAnsweredHead>(&bytes).map_err(|_| Refusal::new(words::UNREADABLE, "the answer of model.generate.unkept does not read as its form"))?;
    let (finished_cleanly, parts) = reply_of(&head);
    let opened = opened_from(&parts, finished_cleanly, made);
    let closed = closed_after(&opened);
    let healed = opened.heal.refusal.is_none() && (opened.heal.stripped_code_fence || opened.heal.stripped_exec_wrapper || opened.heal.trimmed_transport_whitespace || opened.heal.discarded_console_blocks != 0);
    let end = closed.end.clone();
    let writer = WriteContext { writer: core.memory().writer().unwrap_or(Writer { id: cx.actor.id, class: WriterClass::Outside }), at: cx.at };
    let mut batch = Batch::new();
    for (half, part) in [(Half::Opened, StepPart::Opened(opened)), (Half::Closed, StepPart::Closed(closed))] {
        let key = step_key(&run.id, step, half);
        let row = StepRow { run: run.id, step, part };
        let draft = Draft::in_form(key.clone(), kinds::STEP, cx.place, &row).map_err(|_| Refusal::new(words::UNREADABLE, "a step does not encode in its form"))?;
        // Each part is written once: a part that stands already refuses the batch.
        batch = batch.and(core.memory().put_table_row(view, kind, &writer, draft, std::slice::from_ref(&source))?.expect(key, Expected::Absent));
    }
    let answer = match &end {
        // The refusal goes back to the model: that is the next step, at the next try.
        StepEnd::Unreadable => ended(SeatEnd::Parked { after_ms: 0, left: Vec::new() }).ending_in(words::STEP_CLOSED),
        _ => ended(SeatEnd::Failed { word: words::PROGRAM_NOT_CARRIED }).ending_in(if healed { words::HEALED } else { words::STEP_CLOSED }),
    };
    Ok(Answer { batch, ..answer })
}
