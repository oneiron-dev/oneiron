//! `loop.window`: the ONE builder of a person's window (the person-window design, section b). A read that writes
//! nothing; `loop.seat.run` builds the window of every model call here, and the verb answers the same window to a
//! caller who may read it. Every part comes from rows the act's view gives (or this pack's own text and Settings),
//! never from text a caller hands in, so the core sees each source.
//!
//! The design's parts: 1 the stable prefix, 2 the epoch, 3 the log, 4 the board, 5 the new turn, 6 MEMORIES, 7 the
//! opener. Today the order is 1, 5, 3, 4, 6, 7: the run's kept steps answer the new turn, then
//! comes the board's state. The opener rides only on the opening turn. Parts waiting on another
//! pack or on the core have a marked place below, never a stand-in.

mod fork;
mod offered;

pub use offered::{LocalTool, LocalToolSource};

use super::run::{WIRE_TEACHING, shown_cause, source_of};
use super::talk::ResolvedBranch;
use super::encode;
use crate::forms::*;
use crate::model_request::{self, PastStep, PastStepShown, PastTurn, RequestParts};
use crate::steps::{Half, KeptStep, step_key};
use crate::{keys, outside, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::decls::setting::Value;
use core_pack_api::base::register::Name;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, CoreCalls, InnerCall};
use std::collections::BTreeMap;

const REQUEST_DIGEST: Purpose = Purpose::new("loop.request.digest");
/// The id of the step a board frame is peeked for: the run and the step's number.
const BOARD_STEP: Purpose = Purpose::new("loop.board.step");

/// The grammar of the opener, said once in the stable prefix (old `context_board/turn_opener.rs`
/// `TURN_WAKE_GRAMMAR`, FIX 15011), without the clock: the window holds no date (the design, section b, part 7). It
/// keeps the old claim rule whole. It names only the wakes this pack opens ([`wake_line`]): review and channel join
/// when those wakes exist. NAMES[rooms]: no rooms pack has published its claim verb; the sentence keeps the old name.
pub const WAKE_GRAMMAR: &str = "A turn that an event started closes with <turn wake=\"...\" response=\"optional\"/>; wake names the event: inbox, task or room. Read the live state first. To answer in a room, take the eligible claim first (rooms.claim, or the turn an accepted offer binds). HeldBy or NotAddressed means no ordinary room reply. response=\"optional\" is about speech only: no output for the room is a valid completion.";

/// One window built for one model call: the call as model-routing reads it, the journal of its request, what the
/// request took of the run's recorded context (None: it has none), and the window as `loop.window` answers it.
pub struct Built {
    pub call: CallAsked,
    pub made: RequestMade,
    pub context: Option<ContextMade>,
    pub window: Window,
    pub(crate) sources: Vec<RowKey>,
    #[allow(dead_code)]
    pub(crate) talk: Option<ResolvedBranch>,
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

/// Part 4, the board, STATE ONLY (pins, worlds, tasks, marks; never a summary): `board.frame.peek`, the read twin of
/// `board.frame.build` that keeps no frame (the window is a read and writes nothing), for the step this window is
/// built for, at the call's place and for the reader the act is for. Its rendered state part rides with the keys of
/// the rows its lines name. A board with nothing to read (`none`), or a refused peek, adds no part.
fn board(core: &dyn CoreCalls, run: &SeatRun, kept: &[KeptStep], source: &RowKey) -> (Option<String>, Vec<RowKey>) {
    let step = match kept.last() {
        Some(last) if last.closed.is_none() => last.step,
        Some(last) => last.step + 1,
        None => 0,
    };
    let asked = BoardAsked { run: run.id, step: Id::of(BOARD_STEP, &[&run.id.to_stored(), &step.to_be_bytes()]), turn: Some(source.clone()), part: BoardPart::State, message: None, budget_tokens: None, base: None, filler: None };
    // The board acts at the call's place (its verbs refuse a place named in the frame).
    let InnerCall::Done(bytes) = core.call_verb(&outside::BOARD_FRAME_PEEK, &ActInput { args: encode(&asked), ..ActInput::default() }.encode()) else {
        return (None, Vec::new());
    };
    let Ok((frame, _)) = postcard::take_from_bytes::<BoardFrameHead>(&bytes) else {
        return (None, Vec::new());
    };
    if frame.none || frame.state_text.trim().is_empty() {
        return (None, Vec::new());
    }
    let rows = frame.sections.into_iter().filter(|section| section.part == BoardPart::State).flat_map(|section| section.lines).filter_map(|line| line.row).collect();
    (Some(frame.state_text), rows)
}

/// Part 6, MEMORIES: what `recall.ask` serves for the new turn's words at the act's place, through the act's own view (every holder on
/// the way narrows it), the row the step is written from left out. Only the rows SERVED reach the message, by their
/// words: no key, no score, no count of rows a floor withheld and no key of a row cut (the reply's fields after its
/// rows are never read). A refused ask (recall not installed, a power not held) adds no part.
fn memories(
    cx: &ActContext,
    core: &dyn CoreCalls,
    task: &str,
    sources: &[RowKey],
) -> (Option<String>, Vec<RowKey>) {
    let asked = RecallAsked { question: task.to_owned(), vector: None, vector_space: None, kinds: Vec::new(), seeds: Vec::new(), window: None, effort: None, rows: None, reader: None, reader_tokens: None, deadline_ms: None, form: None };
    let InnerCall::Done(bytes) = core.call_verb(&outside::RECALL_ASK, &ActInput { place: Some(cx.place), args: encode(&asked), ..ActInput::default() }.encode()) else {
        return (None, Vec::new());
    };
    let Ok((head, _)) = postcard::take_from_bytes::<RecallReplyHead>(&bytes) else {
        return (None, Vec::new());
    };
    let served: Vec<_> = head
        .rows
        .into_iter()
        .filter(|row| !sources.contains(&row.key) && !row.text.trim().is_empty())
        .collect();
    if served.is_empty() {
        return (None, Vec::new());
    }
    let lines: Vec<String> = served.iter().map(|row| format!("- {}", row.text.trim())).collect();
    (Some(format!("Memories:\n{}", lines.join("\n"))), served.into_iter().map(|row| row.key).collect())
}

/// The instructions of the version of the definition a child's run names, read by `agentdef.get` through the act's
/// view, with the key of the version's entity (agent-definitions' `version_key`, Memory's entity table). Err: the
/// view does not show that version (or agent-definitions is not installed, or a power is not held).
fn instructions(core: &dyn CoreCalls, child: &ChildStart) -> Result<(String, RowKey), Name> {
    let asked = DefinitionAsked { definition: child.definition, version: Some(child.version) };
    let InnerCall::Done(bytes) = core.call_verb(&outside::AGENTDEF_GET, &ActInput { args: encode(&asked), ..ActInput::default() }.encode()) else {
        return Err(words::DEFINITION_NOT_SHOWN);
    };
    let (seen, _) = postcard::take_from_bytes::<DefinitionSeenHead>(&bytes).map_err(|_| words::DEFINITION_NOT_SHOWN)?;
    Ok((seen.instructions, RowKey::by_id(TABLE_ENTITY, seen.version_id)))
}

/// The window of the next model call of `run`, from the rows the act's view gives. Err with the pack's word: the
/// view shows no text of the row the step is written from (the new turn), or no version of a child's definition,
/// and no model is called. `tools`: what a host installed beside the body, offered to a run whose context chose it.
pub fn build(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    tools: Option<&dyn LocalToolSource>,
    run: &SeatRun,
    kept: &[KeptStep],
) -> Result<Built, Name> {
    let source = source_of(run).ok_or(words::NO_SOURCE)?;
    // Part 5, read first: with no new turn shown there is no window.
    let cause = shown_cause(cx, view, core, &source).ok_or(words::CAUSE_NOT_SHOWN)?;
    let task = cause.text;
    let cause_primary = cause.primary;
    let cause_sources = cause.sources;
    let talk_branch = cause.talk;
    let mut parts = Vec::new();
    // Part 1, the stable prefix: a child's definition's instructions by `agentdef.get` LEAD it, then this pack's
    // teaching of the wire, the language Setting and the opener's grammar. NEEDS[agent-definitions]: an agent's own run names no
    // definition in `dispatch.seat.run` (its `agent` is a person id), and agent-definitions publishes no read from
    // an agent to its definition; the soul is in no published field. NEEDS[persona.kit.compile]: persona publishes
    // no kit compile yet (its names give `persona.standing.compile`). NEEDS[board grammar]: context-board publishes
    // no read of its grammar.
    // A child with a recorded context (`fork`) has THAT context's instructions, which the assembler puts before the
    // teaching (`assemble_fork`): its definition is not read beside it, and leads nothing here.
    let context = fork::recorded(cx, core, tools, run)?;
    let declared = context.as_ref().map_or("", |context| context.declared());
    let teaching = format!("{WIRE_TEACHING} Write the program in {}.", language(cx));
    let mut system_prompt = model_request::system_prompt(&teaching, WAKE_GRAMMAR, "", declared);
    let mut prefix_rows = Vec::new();
    if let Some(context) = &context {
        prefix_rows = context.versions();
    } else if let Some(child) = &run.child {
        let (text, version) = instructions(core, child)?;
        system_prompt = model_request::led_by_instructions(&text, system_prompt);
        prefix_rows.push(version);
    }
    parts.push(WindowPart { part: WindowPartName::Prefix, rows: prefix_rows });
    // Part 2, the epoch: NEEDS[C1]: `fold.window` folds talk's turns, and talk stores none before C1.
    // Part 5, the new turn. NEEDS[C1] (the marked place): when the keeper stores talk's turns and the fold join lands,
    // talk's log along HEAD (part 3) comes before the board and the new turn moves after it. Today the log is the
    // run's own steps, which ANSWER the new turn, so they follow it (old `engine_executor/repl/request.rs`'s order).
    parts.push(WindowPart { part: WindowPartName::NewTurn, rows: cause_sources.clone() });
    // Part 3 today, the run's own steps.
    let (past_steps, log_rows) = log(run, kept);
    if !log_rows.is_empty() {
        parts.push(WindowPart { part: WindowPartName::Log, rows: log_rows });
    }
    // A context whose kind is given no ambient part is not read one either: no pin and no memory is asked for.
    let ambient = context.as_ref().is_none_or(|context| model_request::has_ambient(context.kind()));
    // Part 4, state only. List the board's rows after the steps, just as in the request.
    let (board_state, board_rows) = if ambient {
        board(core, run, kept, &cause_primary)
    } else {
        Default::default()
    };
    let board_rode = board_state.is_some();
    if board_rode {
        parts.push(WindowPart {
            part: WindowPartName::Board,
            rows: board_rows,
        });
    }
    // Part 6, MEMORIES.
    let (memory_note, memory_rows) = if ambient {
        memories(cx, core, &task, &cause_sources)
    } else {
        Default::default()
    };
    if !memory_rows.is_empty() {
        parts.push(WindowPart { part: WindowPartName::Memories, rows: memory_rows });
    }
    // Part 7, the opener.
    let opener = wake_line(run);
    if opener.is_some() && past_steps.is_empty() {
        parts.push(WindowPart { part: WindowPartName::Opener, rows: Vec::new() });
    }
    // The journal's digest covers what the step is ABOUT: the row it is written from with its words, the prefix, the
    // opener and the kept steps. The parts a query reads (the board's state, MEMORIES) are not in it: a row that
    // arrives between the opening try and the sending try changes what is sent, never whether the step sends. The
    // sending try sends what it reads then. It is made below, from the system text as it was assembled.
    let kept_closed: Vec<(u64, &StepClosed)> = kept.iter().filter_map(|step| step.closed.as_ref().map(|closed| (step.step, closed))).collect();
    let request = RequestParts {
        system_prompt,
        task: &task,
        self_brief: None,
        past_steps,
        trailing_fold_tail: Vec::new(),
        bindings_brief: None,
        board_state,
        memory_note,
        continuation: None,
        turn_interrupts: None,
        wire: WIRE_TEACHING,
        wake_line: opener.clone(),
    };
    let assembled = match &context {
        Some(context) => request.assemble_fork(context.kind(), context.rendered()),
        None => model_request::assemble_request(request),
    };
    let system = system_of(&assembled);
    let about = if talk_branch.is_some() {
        encode(&(&cause_primary, &cause_sources, &task, &system, &opener, &kept_closed))
    } else {
        encode(&(&source, &task, &system, &opener, &kept_closed))
    };
    let made = context.as_ref().map(|context| context.made(&system));
    let (bind, specs) = match &context {
        Some(context) => (context.bind(), context.specs()),
        None => (Bind::Role(outside::MODEL_ROLE.to_owned()), Vec::new()),
    };
    // With a recorded context the request is about its choices too: what the opened part keeps of them is what the
    // sending try sends, or nothing is sent. With none the digest is of the bytes it always was.
    let digest = match &made {
        Some(made) => Id::of(REQUEST_DIGEST, &[&about, &encode(&(&bind, &specs, made))]),
        None => Id::of(REQUEST_DIGEST, &[&about]),
    };
    let earlier = if kept.iter().any(|step| step.closed.as_ref().is_some_and(|closed| closed.replied.is_some())) { EarlierLines::RetainedLog } else { EarlierLines::Cold };
    let action = if earlier == EarlierLines::Cold { RequestAction::First } else { RequestAction::Continue };
    // `assemble_request` puts the board after the steps and bindings brief, before MEMORIES and
    // the turn instruction. Keep that order so changing the board preserves the cached prefix.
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
    let call = CallAsked {
        bind,
        messages: messages.clone(),
        tools: specs,
        params: BTreeMap::new(),
        schema: None,
        deadline: run.wrap_at,
        nobody_waits: false,
        voice: None,
    };
    let request = RequestMade { digest, earlier, board_rode, action };
    // NEEDS[C2]: the left-out counts come with the core's leave judge.
    let window = Window { messages, parts, left_out: Vec::new() };
    Ok(Built {
        call,
        made: request,
        context: made,
        window,
        sources: cause_sources,
        talk: talk_branch,
    })
}

/// The system text of a request, as it is sent.
fn system_of(assembled: &model_request::AssembledRequest) -> String {
    let messages = assembled.messages.iter();
    let system = messages.filter(|message| message.role == model_request::Role::System);
    let parts = system.flat_map(|message| message.parts.iter());
    parts.map(String::as_str).collect()
}
