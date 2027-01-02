//! `loop.window`: the ONE builder of a person's window (the person-window design, section b). A read that writes
//! nothing; `loop.seat.run` builds the window of every model call here, and the verb answers the same window to a
//! caller who may read it. Every part comes from rows the act's view gives (or this pack's own text and Settings),
//! never from text a caller hands in, so the core sees each source.
//!
//! The design's parts: 1 the stable prefix, 2 the epoch, 3 the log, 4 the board, 5 the new turn, 6 MEMORIES, 7 the
//! opener. Today the order is 1, 5, 3, 4, 6, 7: the run's kept steps answer the new turn, then
//! comes the board's state. The opener rides only on the opening turn. Parts waiting on another
//! pack or on the core have a marked place below, never a stand-in.

mod board_view;
mod child_view;
mod fork;
mod offered;

pub(crate) use board_view::Rode;
pub use offered::{LocalTool, LocalToolSource};

use super::run::{ShownCause, WIRE_TEACHING, shown_cause, source_of};
use super::{encode, facet};
use crate::forms::agentdef::FacetResolvedOut;
use crate::forms::*;
use crate::model_request::{self, PastStep, PastStepShown, PastTurn, RequestParts};
use crate::steps::{Half, KeptStep, step_key};
use crate::{keys, outside, words};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::carry::facet_policy::MemoryLanePolicy;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::TABLE_ENTITY;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, CoreCalls, InnerCall};
use std::collections::BTreeMap;

const REQUEST_DIGEST: Purpose = Purpose::new("loop.request.digest");

/// The grammar of the opener, said once in the stable prefix (old `context_board/turn_opener.rs`
/// `TURN_WAKE_GRAMMAR`, FIX 15011), without the clock: the window holds no date (the design, section b, part 7). It
/// keeps the old claim rule whole. It names only the wakes this pack opens ([`wake_line`]): review and channel join
/// when those wakes exist. NAMES[room-participation]: `room.claim`.
pub const WAKE_GRAMMAR: &str = "A turn that an event started closes with \
    <turn wake=\"...\" response=\"optional\"/>; wake names the event: inbox, task, room or note. \
    Read the live state first. To answer in a room, take the eligible claim first (room.claim, \
    or the turn an accepted offer binds). HeldBy or NotAddressed means no ordinary room reply. \
    response=\"optional\" is about speech only: no output for the room is a valid completion.";

/// One window built for one model call: the call as model-routing reads it, the journal of its request, what the
/// request took of the run's recorded context (None: it has none), and the window as `loop.window` answers it.
pub struct Built {
    pub call: CallAsked,
    pub made: RequestMade,
    pub context: Option<ContextMade>,
    pub window: Window,
    pub(crate) sources: Vec<RowKey>,
    /// Why the board it carries is as it is, for the try that sends it; None: no board rode.
    pub(crate) board: Option<Rode>,
    /// The edit request that woke the run.
    pub(crate) note: Option<super::note::NoteTarget>,
}

fn language(cx: &ActContext) -> String {
    match cx.settings.get(&keys::LANGUAGE) {
        Some(Value::Text(language)) => language.clone(),
        _ => crate::declaration::LANGUAGE_DEFAULT.to_owned(),
    }
}

/// The opener of a run an event started, from the wake's own class (old `engine_executor/repl/request.rs`, FIX
/// 15011; old `context_board/turn_opener.rs` names the events): a task's fact is a task wake, an edit request on a note a note wake, a digest an inbox wake,
/// any other message a room wake. A child's run was started by its asker's prompt, not by an event: none. No row
/// key and no clock read: the opener is the same bytes at the try that opens a step and at the try that sends it.
pub fn wake_line(run: &SeatRun) -> Option<String> {
    if run.child.is_some() {
        return None;
    }
    let wake = run.wakes.first()?;
    let event = if wake.cause.kind == outside::TASKS_FACT {
        "task"
    } else if wake.cause.kind == outside::NOTES_EDIT_DELIVERY {
        "note"
    } else if wake.class == MessageClass::Digest {
        "inbox"
    } else {
        "room"
    };
    Some(format!("<turn wake=\"{event}\" response=\"optional\"/>"))
}

/// What a past step sent. One of no program that the run went on after was a settlement that did not stand: it is shown
/// as it was written, so the model knows what the console is about.
fn sent(replied: &Replied) -> String {
    match (&replied.program, &replied.speech) {
        (Some(program), _) => program.clone(),
        (None, Some(speech)) => format!("rest()\n{speech}"),
        (None, None) => String::new(),
    }
}

/// Part 3 today: the run's own kept steps, each closed one with a reply as its program, console and the heal's
/// refusal as feedback. NEEDS[C1]: the log along HEAD from the epoch's watermark (`talk.read.span`: a stub in place of
/// each folded span, raw turns otherwise, an unfolded span appended at the end, labelled) waits on the fold join.
fn log(run: &SeatRun, kept: &[KeptStep]) -> (Vec<PastStep>, Vec<RowKey>) {
    let mut rows = Vec::new();
    let steps = kept
        .iter()
        .filter_map(|step| {
            step.closed.as_ref().and_then(|closed| {
                closed
                    .replied
                    .as_ref()
                    .map(|replied| (step.step, replied, closed))
            })
        })
        .map(|(step, replied, closed)| {
            rows.extend([
                step_key(&run.id, step, Half::Opened),
                step_key(&run.id, step, Half::Closed),
            ]);
            PastStep {
                fold_tail: Vec::new(),
                shown: PastStepShown::Turn(PastTurn {
                    program: sent(replied),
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
/// words: no key, no score, no count of rows a floor withheld and no key of a row cut (of the reply its rows alone
/// are used). A refused ask (recall not installed, a power not held) adds no part.
///
/// `lanes`: the facet's. It is asked inside its own places, and each row served is judged again by where it is KEPT: the
/// person's place holds the places of every facet of theirs.
fn memories(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    lanes: Option<&MemoryLanePolicy>,
    task: &str,
    sources: &[RowKey],
) -> (Option<String>, Vec<RowKey>) {
    let inside = lanes.map_or_else(Vec::new, |lanes| lanes.recall_scope_places(&cx.place));
    // To recall, no place named is every place: a facet with none here recalls nothing.
    if lanes.is_some() && inside.is_empty() {
        return (None, Vec::new());
    }
    let admits = |key: &RowKey| {
        lanes.is_none_or(|lanes| {
            let kept = view.get(key);
            kept.is_some_and(|row| lanes.admits_row_place(&cx.place, &row.place))
        })
    };
    // The new turn's words, and every other field at the Owner's defaults.
    let asked = RecallAsked {
        question: task.to_owned(),
        vector: None,
        vector_space: None,
        kinds: Vec::new(),
        seeds: Vec::new(),
        window: None,
        effort: None,
        rows: None,
        reader: None,
        reader_tokens: None,
        deadline_ms: None,
        form: None,
        spread_stretches: None,
        plan: None,
        inside,
        writer_classes: None,
        include_vectors: None,
        required_places: Vec::new(),
    };
    let InnerCall::Done(bytes) = core.call_verb(
        &outside::RECALL_ASK,
        &ActInput {
            place: Some(cx.place),
            args: encode(&asked),
            ..ActInput::default()
        }
        .encode(),
    ) else {
        return (None, Vec::new());
    };
    let Ok(reply) = postcard::from_bytes::<RecallReply>(&bytes) else {
        return (None, Vec::new());
    };
    let served: Vec<_> = reply
        .rows
        .into_iter()
        .filter(|row| !sources.contains(&row.key) && !row.text.trim().is_empty())
        .filter(|row| admits(&row.key))
        .collect();
    if served.is_empty() {
        return (None, Vec::new());
    }
    let lines: Vec<String> = served
        .iter()
        .map(|row| format!("- {}", row.text.trim()))
        .collect();
    (
        Some(format!("Memories:\n{}", lines.join("\n"))),
        served.into_iter().map(|row| row.key).collect(),
    )
}

/// The instructions of the version of the definition a child's run names, read by `agentdef.get` through the act's
/// view, with the key of the version's entity (agent-definitions' `version_key`, Memory's entity table). Err: the
/// view does not show that version (or agent-definitions is not installed, or a power is not held).
fn instructions(core: &dyn CoreCalls, child: &ChildStart) -> Result<(String, RowKey), Name> {
    let asked = agentdef::GetArgs {
        definition: child.definition,
        version: Some(child.version),
    };
    let InnerCall::Done(bytes) = core.call_verb(
        &outside::AGENTDEF_GET,
        &ActInput {
            args: encode(&asked),
            ..ActInput::default()
        }
        .encode(),
    ) else {
        return Err(words::DEFINITION_NOT_SHOWN);
    };
    let (seen, _) = postcard::take_from_bytes::<agentdef::DefinitionSeen>(&bytes)
        .map_err(|_| words::DEFINITION_NOT_SHOWN)?;
    Ok((
        seen.fields.instructions,
        RowKey::by_id(TABLE_ENTITY, seen.version_id),
    ))
}

/// A resident agent's bound definition instructions, resolved via `agentdef.seat_of` -> `agentdef.get`
/// (matching `pack-seat-endpoint`). Falls back to `None` cleanly when `agent-definitions` is absent,
/// a caller lacks power, or the resident has no bound definition.
fn resident_instructions(core: &dyn CoreCalls, run: &SeatRun) -> Option<(String, RowKey)> {
    let seat = core.call_verb(
        &outside::AGENTDEF_SEAT_OF,
        &ActInput {
            args: encode(&agentdef::SeatOfArgs { agent: run.agent }),
            ..ActInput::default()
        }
        .encode(),
    );
    let asked = match seat {
        InnerCall::Done(bytes) => {
            let (seat, _) = postcard::take_from_bytes::<agentdef::SeatOf>(&bytes).ok()?;
            agentdef::GetArgs {
                definition: seat.definition,
                version: Some(seat.version),
            }
        }
        InnerCall::Refused(refusal)
            if refusal.word == outside::NO_SUCH_VERB
                || refusal.word == outside::AGENTDEF_NO_SUCH_AGENT =>
        {
            agentdef::GetArgs {
                definition: run.agent,
                version: None,
            }
        }
        InnerCall::Refused(_) | InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => return None,
    };
    let InnerCall::Done(bytes) = core.call_verb(
        &outside::AGENTDEF_GET,
        &ActInput {
            args: encode(&asked),
            ..ActInput::default()
        }
        .encode(),
    ) else {
        return None;
    };
    let (seen, _) = postcard::take_from_bytes::<agentdef::DefinitionSeen>(&bytes).ok()?;
    Some((
        seen.fields.instructions,
        RowKey::by_id(TABLE_ENTITY, seen.version_id),
    ))
}

/// Part 2, the standing fold epoch from `fold.window` when `context-folding` is installed and
/// permitted for every caller on the way; otherwise `None`.
fn fold_epoch(
    core: &dyn CoreCalls,
    run: &SeatRun,
    kept: &[KeptStep],
    cause: &ShownCause,
) -> Option<RowKey> {
    let step = match kept.last() {
        Some(last) if last.closed.is_none() => last.step,
        Some(last) => last.step + 1,
        None => 0,
    };
    let mut turns: Vec<RowKey> = cause
        .sources
        .iter()
        .filter(|key| key.table != crate::kinds::STEP)
        .cloned()
        .collect();
    turns.extend(
        kept.iter()
            .filter(|step| step.closed.is_some())
            .map(|step| step_key(&run.id, step.step, Half::Closed)),
    );
    let asked = fold::WindowArgs {
        run: run.id,
        turns,
        step,
        used_tokens: 0,
        window_tokens: 0,
    };
    let InnerCall::Done(bytes) = core.call_verb(
        &outside::FOLD_WINDOW,
        &ActInput {
            args: encode(&asked),
            ..ActInput::default()
        }
        .encode(),
    ) else {
        return None;
    };
    let (head, _) = postcard::take_from_bytes::<fold::WindowHead>(&bytes).ok()?;
    head.epoch.map(|epoch| epoch.key)
}

/// What the step is about, before any board or memories are read. The opening try keeps only
/// the journal and its sources. A full build uses the very same prompt and choices it hashed.
pub(super) struct Prepared {
    pub request: RequestMade,
    pub context: Option<ContextMade>,
    pub cause: ShownCause,
    pub fold_epoch: Option<RowKey>,
    system_prompt: String,
    prefix_rows: Vec<RowKey>,
    opener: Option<String>,
    bind: Bind,
    specs: Vec<ToolSpec>,
    ambient: bool,
    facet: Option<FacetResolvedOut>,
}

/// Compute the journal without rendering the log or querying ambient state. A row arriving
/// between the opening and sending tries changes what is sent, never whether the step sends.
pub(super) fn digest_only(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    tools: Option<&dyn LocalToolSource>,
    run: &SeatRun,
    kept: &[KeptStep],
) -> Result<Prepared, Name> {
    let source = source_of(run).ok_or(words::NO_SOURCE)?;
    // Part 5, read first: with no new turn shown there is no window.
    let cause = shown_cause(cx, view, core, run, &source, true).ok_or(words::CAUSE_NOT_SHOWN)?;
    // Part 1, the stable prefix: a child's definition's instructions by `agentdef.get` LEAD it, then this pack's
    // teaching of the wire, the language Setting and the opener's grammar. NEEDS[agent-definitions]: an agent's own run names no
    // definition in `dispatch.seat.run` (its `agent` is a person id), and agent-definitions publishes no read from
    // an agent to its definition; the soul is in no published field. NEEDS[persona.kit.compile]: persona publishes
    // no kit compile yet (its names give `persona.standing.compile`). NEEDS[board grammar]: context-board publishes
    // no read of its grammar.
    // A run of a facet is led by what its facet and its definition say together, and by nothing else of its agent's.
    let facet = facet::of_run(core, run)?;
    // Lead with the recorded instructions once, as in `assemble_fork`, not a second definition.
    let context = fork::recorded(cx, core, tools, run)?;
    let declared = context.as_ref().map_or("", |context| context.declared());
    let teaching = format!("{WIRE_TEACHING} Write the program in {}.", language(cx));
    let mut system_prompt = model_request::system_prompt(&teaching, WAKE_GRAMMAR, "", declared);
    let mut prefix_rows = Vec::new();
    if let Some(context) = &context {
        system_prompt = model_request::led_by_instructions(context.rendered(), system_prompt);
        prefix_rows = context.versions();
    } else if let Some(facet) = &facet {
        system_prompt = model_request::led_by_instructions(&facet.effective_prompt, system_prompt);
        prefix_rows.push(fork::version_key(&facet.made));
    } else if let Some(child) = &run.child {
        let (text, version) = instructions(core, child)?;
        system_prompt = model_request::led_by_instructions(&text, system_prompt);
        prefix_rows.push(version);
    } else if let Some((text, version)) = resident_instructions(core, run) {
        system_prompt = model_request::led_by_instructions(&text, system_prompt);
        prefix_rows.push(version);
    }
    let opener = wake_line(run);
    let kept_closed: Vec<_> = kept
        .iter()
        .filter_map(|step| step.closed.as_ref().map(|closed| (step.step, closed)))
        .collect();
    let about = if cause.talk.is_some() {
        encode(&(
            &cause.primary,
            &cause.sources,
            &cause.text,
            &system_prompt,
            &opener,
            &kept_closed,
        ))
    } else {
        encode(&(&source, &cause.text, &system_prompt, &opener, &kept_closed))
    };
    let bind = match (&context, &facet) {
        (Some(context), _) => context.bind(),
        (None, Some(facet)) => facet::bind(run, facet)?,
        (None, None) => Bind::Role(outside::MODEL_ROLE.to_owned()),
    };
    let made = context.as_ref().map(|context| context.made(&system_prompt));
    let specs = context
        .as_ref()
        .map(|context| context.specs())
        .unwrap_or_default();
    // With a recorded context the request is about its choices too: what the opened part keeps of them is what the
    // sending try sends, or nothing is sent. So too with a facet, whose revision stands for its lane of memory and its
    // name. With neither the digest is of the bytes it always was.
    let digest = match (&made, &facet) {
        (Some(made), _) => Id::of(REQUEST_DIGEST, &[&about, &encode(&(&bind, &specs, made))]),
        (None, Some(facet)) => {
            let chosen = (&facet.stamp.facet_id, facet.revision, &bind);
            Id::of(REQUEST_DIGEST, &[&about, &encode(&chosen)])
        }
        (None, None) => Id::of(REQUEST_DIGEST, &[&about]),
    };
    let (earlier, action) = if kept_closed
        .iter()
        .any(|(_, closed)| closed.replied.is_some())
    {
        (EarlierLines::RetainedLog, RequestAction::Continue)
    } else {
        (EarlierLines::Cold, RequestAction::First)
    };
    // No board rides at open. Only a full build can say whether one actually rode.
    let request = RequestMade {
        digest,
        earlier,
        board_rode: false,
        action,
    };
    let fold_epoch = fold_epoch(core, run, kept, &cause);
    let ambient = context
        .as_ref()
        .is_none_or(|context| model_request::has_ambient(context.kind()));
    Ok(Prepared {
        request,
        context: made,
        cause,
        fold_epoch,
        system_prompt,
        prefix_rows,
        opener,
        bind,
        specs,
        ambient,
        facet,
    })
}

/// The window of the next model call of `run`, from the rows the act's view gives. Err with the pack's word: the
/// view shows no text of the row the step is written from (the new turn), or no version of a child's definition,
/// and no model is called. `tools`: what a host installed beside the body, offered to a run whose context chose it.
/// `opened`: when the turn was opened, named by the try that sends the window and by no other: the board shows it the
/// edits that were made before, which a preview leaves waiting.
pub fn build(
    cx: &ActContext,
    view: &dyn View,
    core: &dyn CoreCalls,
    tools: Option<&dyn LocalToolSource>,
    run: &SeatRun,
    kept: &[KeptStep],
    opened: Option<Moment>,
) -> Result<Built, Name> {
    let Prepared {
        mut request,
        context,
        cause,
        fold_epoch,
        system_prompt,
        prefix_rows,
        opener,
        bind,
        specs,
        ambient,
        facet,
    } = digest_only(cx, view, core, tools, run, kept)?;
    let mut parts = Vec::new();
    parts.push(WindowPart {
        part: WindowPartName::Prefix,
        rows: prefix_rows,
    });
    if let Some(epoch) = fold_epoch {
        parts.push(WindowPart {
            part: WindowPartName::Epoch,
            rows: vec![epoch],
        });
    }
    // Part 5, the new turn: Talk already supplies kept `memory.turn` and `memory.message` rows.
    // After the fold join, Talk's log along HEAD (part 3) comes before the board and the new turn
    // moves after it. Today the log is the run's own steps, which answer the new turn and follow it.
    parts.push(WindowPart {
        part: WindowPartName::NewTurn,
        rows: cause.sources.clone(),
    });
    // Part 3 today, the run's own steps.
    let (past_steps, log_rows) = log(run, kept);
    if !log_rows.is_empty() {
        parts.push(WindowPart {
            part: WindowPartName::Log,
            rows: log_rows,
        });
    }
    // Part 4, state only, and part 6, MEMORIES. Ask for neither if the context excludes them.
    let board = if ambient {
        board_view::peek(
            core,
            run,
            kept,
            &cause.primary,
            &bind,
            opened,
            facet.as_ref(),
        )
    } else {
        Default::default()
    };
    request.board_rode = board.rode();
    if request.board_rode {
        parts.push(WindowPart {
            part: WindowPartName::Board,
            rows: board.rows,
        });
    }
    let (memory_note, memory_rows) = if ambient {
        let lanes = facet.as_ref().map(facet::lanes);
        memories(cx, view, core, lanes.as_ref(), &cause.text, &cause.sources)
    } else {
        Default::default()
    };
    if !memory_rows.is_empty() {
        parts.push(WindowPart {
            part: WindowPartName::Memories,
            rows: memory_rows,
        });
    }
    if opener.is_some() && past_steps.is_empty() {
        parts.push(WindowPart {
            part: WindowPartName::Opener,
            rows: Vec::new(),
        });
    }
    let assembled = model_request::assemble_request(RequestParts {
        system_prompt,
        task: &cause.text,
        self_brief: None,
        past_steps,
        trailing_fold_tail: Vec::new(),
        bindings_brief: None,
        board_state: board.state,
        memory_note,
        continuation: None,
        turn_interrupts: None,
        wire: WIRE_TEACHING,
        wake_line: opener,
    });
    // `assemble_request` puts the board after the steps and bindings brief, before MEMORIES and
    // the turn instruction. Keep that order so changing the board preserves the cached prefix.
    let mut messages: Vec<Message> = assembled
        .messages
        .into_iter()
        .map(|message| Message {
            role: match message.role {
                model_request::Role::System => Role::System,
                model_request::Role::User => Role::User,
                model_request::Role::Assistant => Role::Assistant,
            },
            parts: message
                .parts
                .into_iter()
                .map(|text| Part::Text {
                    text,
                    signature: None,
                })
                .collect(),
        })
        .collect();
    // The board's prefix is of what stays as it is from turn to turn: it follows the system text, before the talk.
    if let Some(text) = board.prefix {
        let signature = None;
        let parts = vec![Part::Text { text, signature }];
        let system = messages
            .iter()
            .take_while(|message| matches!(message.role, Role::System));
        let after = system.count();
        messages.insert(
            after,
            Message {
                role: Role::User,
                parts,
            },
        );
    }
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
    // NEEDS[C2]: the left-out counts come with the core's leave judge.
    let window = Window {
        messages,
        parts,
        left_out: Vec::new(),
    };
    Ok(Built {
        call,
        made: request,
        context,
        window,
        sources: cause.sources,
        board: board.record,
        note: cause.note,
    })
}
