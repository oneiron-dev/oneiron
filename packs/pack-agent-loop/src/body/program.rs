//! The seat keeps the healed reply before making any call that could wait. Only a waiting
//! step can advance here: Execute has no run yet, Resume names the one Code Mode already
//! journalled, Post and Stamp never enter Code Mode again, and SettleNote never enters it at all.

use super::note::NoteTarget;
use super::talk::ReplyTo;
use super::{encode, facet, steps};
use crate::forms::{Replied, SeatRun, StepClosed, StepEnd};
use crate::replay::{speech_id, stamp_id};
use crate::{keys, outside, verbs, words};
use core_pack_api::base::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::memory::{RecordBody, RecordId, record_key};
use core_pack_api::rows::store::View;
use core_pack_api::{
    ActContext, ActInput, ArmersProgramLanguage, CoreCalls, HeldAct, InnerCall, PlaceFrom, Version,
};
use forms_talk::{
    End, FacetStamp, PartArgs, PostArgs, Posted, ReadRoomArgs, RoomPage, TurnPlacing,
    TurnStampFacetArgs,
};
use serde::{Deserialize, Serialize};

const REVIEW_NEEDED: Name = Name::new("codemode.review_needed");
const PACK_LIST_VERBS: Name = Name::new("pack.list_verbs");
/// The kind of the record Code Mode keeps of a run, and the field of it that lists the run's imports.
const CODEMODE_RUN: Name = Name::new("codemode.run");
const RUN_IMPORTS: &str = "imports";

// The postcard fields of pack.list_verbs (VerbListed), as read by Code Mode's caller surface.
#[derive(Deserialize)]
struct Listed {
    name: Name,
    _owner: Name,
    _input: Name,
    _output: Name,
    _writes: bool,
    _power: Name,
    _effects: Vec<Name>,
    _holds_on_silence: bool,
    granted: bool,
    not_here: Option<(Option<Version>, Option<Version>, Option<Name>)>,
    opening: Option<(Name, bool)>,
    _class: Option<Name>,
    _spends: bool,
    _place: PlaceFrom,
}

/// Checks via read-only `pack.list_verbs` whether `moment` is callable by the current caller chain
/// before scheduling a separate wait try. Missing core verb (`gate.no_such_verb`) returns `false`
/// (standalone unit harnesses); any unexpected/unreadable outcome fails closed (`true`) so
/// `Try::carry` runs `fire_moment` in its own clean try and lets Gate judge.
pub(super) fn moment_callable(core: &dyn CoreCalls, moment: &Name) -> bool {
    match core.call_verb(&PACK_LIST_VERBS, &ActInput::default().encode()) {
        InnerCall::Done(bytes) => match postcard::from_bytes::<Vec<Listed>>(&bytes) {
            Ok(listed) => listed.iter().any(|v| {
                v.name == *moment && v.not_here.is_none() && (v.granted || v.opening.is_some())
            }),
            Err(_) => true,
        },
        InnerCall::Refused(r) if r.word == outside::NO_SUCH_VERB => false,
        InnerCall::Refused(_) | InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => true,
    }
}

/// The runner requires an import list. This is only a list of names; a grant may change
/// between tries and Gate judges every actual call anew. Distinguish an absent entry
/// from an installed entry whose power the agent lacks.
fn imports(core: &dyn CoreCalls) -> Result<Vec<Name>, StepEnd> {
    let bytes = match core.call_verb(&PACK_LIST_VERBS, &ActInput::default().encode()) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Refused(r) => return Err(StepEnd::Failed { word: r.word }),
        InnerCall::Held(_) | InnerCall::DoneNotAtHand(_) => return Err(StepEnd::NotConfirmed),
    };
    let listed = postcard::from_bytes::<Vec<Listed>>(&bytes).map_err(|_| StepEnd::Failed {
        word: words::UNREADABLE,
    })?;
    if !listed.iter().any(|v| v.name == outside::CODEMODE_EXECUTE) {
        return Err(StepEnd::NotCarried);
    }
    Ok(listed
        .into_iter()
        .filter(|v| v.granted && v.not_here.is_none())
        .map(|v| v.name)
        .collect())
}

/// Decide the next action at the sending try. The dispatcher carries just the import names
/// between tries, never the program or speech. Those live on the source-bound step alone.
pub(super) fn prepare(
    cx: &ActContext,
    core: &dyn CoreCalls,
    run: &SeatRun,
    closed: &mut StepClosed,
    room: bool,
    note: Option<&NoteTarget>,
) -> Vec<u8> {
    let reply = closed.replied.as_ref().expect("the model answered");
    if reply.heal.refusal.is_some() {
        closed.end = StepEnd::Unreadable;
        return Vec::new();
    }
    if reply.program.is_none() {
        match note.zip(settles_with(reply)) {
            Some((note, said)) => match note.settlement(said) {
                Ok((on, _)) => closed.end = StepEnd::Waits { on },
                Err(told) => {
                    closed.console = told;
                    closed.end = StepEnd::Ran;
                }
            },
            None => closed.end = after_success(closed, room),
        }
    } else if cx.actor.person_id() != Some(run.agent) || cx.actor != cx.for_whom {
        closed.end = StepEnd::NotCarried;
    } else {
        match imports(core) {
            Ok(names) => {
                closed.end = StepEnd::Waits {
                    on: outside::CODEMODE_EXECUTE,
                };
                return encode(&names);
            }
            Err(end) => closed.end = end,
        }
    }
    Vec::new()
}

/// What a rest settles an edit request with: its words, where they are an object. Any other word of it reaches nobody.
fn settles_with(reply: &Replied) -> Option<&str> {
    let said = reply.speech.as_deref()?.trim();
    (reply.program.is_none() && said.starts_with('{')).then_some(said)
}

fn after_success(closed: &StepClosed, room: bool) -> StepEnd {
    let reply = closed.replied.as_ref().expect("the model answered");
    if room && closed.turn.is_none() && reply.speech.as_ref().is_some_and(|s| !s.trim().is_empty())
    {
        StepEnd::Waits {
            on: outside::TALK_TURN_POST,
        }
    } else if reply.program.is_none() {
        StepEnd::Rested
    } else {
        StepEnd::Ran
    }
}

// Code Mode has no separate forms crate. Use its ExecuteInput wire and read the RunAnswer
// prefix through output (the optional type-check report follows it).
#[derive(Serialize)]
enum CodeSource {
    #[allow(dead_code)]
    Vault,
    Outside {
        origin: String,
    },
}

#[derive(Serialize)]
struct Execute<'a> {
    code: &'a str,
    input: &'a [u8],
    imports: Vec<Name>,
    source: CodeSource,
    framed: &'a [Name],
    language: ArmersProgramLanguage,
    // Last on the wire, where Code Mode reads its tag: the program's calls answer in short ids.
    model_ids: bool,
}

#[derive(Deserialize)]
struct RunAnswer {
    run: Id,
    state: RunState,
    _calls: u64,
    output: Vec<u8>,
}

#[derive(Deserialize)]
enum RunState {
    Running,
    Finished,
    Failed { word: Name },
    Cancelled,
    AwaitingReview,
    EndedOnHeld { held: Option<Id> },
    Expired,
}

pub(super) enum Pending<'a> {
    MomentReply,
    MomentRest,
    Program(Action<'a>),
}

pub(super) enum Action<'a> {
    /// The program, and what it is given as its `input`.
    Execute(&'a str, &'a [u8]),
    Resume(Id),
    Post(&'a str),
    /// This turn is posted and waits for the name of the facet that spoke it.
    Stamp(Id),
    /// What the model settles the edit request of its wake with.
    SettleNote(&'a str),
}

pub(super) fn pending(closed: &StepClosed) -> Option<Pending<'_>> {
    let StepEnd::Waits { on } = &closed.end else {
        return None;
    };
    let reply = closed.replied.as_ref()?;
    let action = match (on, closed.acts.as_slice()) {
        (name, []) if *name == verbs::MOMENT_REPLY => return Some(Pending::MomentReply),
        (name, _) if *name == verbs::MOMENT_REST => return Some(Pending::MomentRest),
        (name, []) if *name == outside::CODEMODE_EXECUTE => {
            Action::Execute(reply.program.as_deref()?, &[])
        }
        (name, [run]) if *name == REVIEW_NEEDED || *name == outside::CODEMODE_RESUME => {
            Action::Resume(*run)
        }
        (name, _) if *name == outside::TALK_TURN_POST => Action::Post(reply.speech.as_deref()?),
        (name, _) if *name == outside::TALK_TURN_STAMP_FACET => Action::Stamp(closed.turn?),
        (name, [])
            if *name == outside::NOTES_EDIT_REQUEST_APPLY
                || *name == outside::NOTES_SUGGEST
                || *name == outside::NOTES_EDIT_REQUEST_ANSWER =>
        {
            Action::SettleNote(settles_with(reply)?)
        }
        _ => return None,
    };
    Some(Pending::Program(action))
}

fn configured_language(cx: &ActContext) -> ArmersProgramLanguage {
    let language = match cx.settings.get(&keys::LANGUAGE) {
        Some(Value::Text(language)) => language.as_str(),
        _ => crate::declaration::LANGUAGE_DEFAULT,
    };
    match language.trim().to_ascii_lowercase().as_str() {
        "javascript" | "js" => ArmersProgramLanguage::JavaScript,
        "python" | "py" => ArmersProgramLanguage::Python,
        _ => ArmersProgramLanguage::TypeScript,
    }
}

pub(super) struct RoomTarget<'a> {
    pub turn: &'a ReplyTo,
    pub last_posted: Option<Id>,
}

impl<'a> Action<'a> {
    pub(super) fn with_input(self, input: &'a [u8]) -> Self {
        match self {
            Self::Execute(code, _) => Self::Execute(code, input),
            other => other,
        }
    }

    /// Whether the action stays within `only`. A run that Code Mode keeps calls what it was started with, so its
    /// record is looked at before it goes on: one started with more, or whose list is not shown or empty (Code Mode's
    /// word for everything granted), does not go on. What is executed anew is cut to `only` in [`Self::advance`].
    pub(super) fn keeps_to(&self, only: &[Name], view: &dyn View, core: &dyn CoreCalls) -> bool {
        match self {
            // A settlement is bound to the run's own request where it is made, in [`Self::advance`].
            Self::Execute(..) | Self::SettleNote(_) => true,
            Self::Post(_) | Self::Stamp(_) => false,
            Self::Resume(run) => core
                .memory()
                .read_row(view, &record_key(RecordId(*run)))
                .filter(|row| row.kind == CODEMODE_RUN)
                .and_then(|row| row.read::<RecordBody>())
                .and_then(|kept| kept.fields.get(RUN_IMPORTS).cloned())
                .is_some_and(|imports| {
                    let within = |import: &str| only.iter().any(|name| name.as_str() == import);
                    imports.split(',').all(within)
                }),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn advance(
        self,
        cx: &ActContext,
        core: &dyn CoreCalls,
        run: &SeatRun,
        step: u64,
        room: Option<RoomTarget<'_>>,
        only: Option<&[Name]>,
        note: Option<&NoteTarget>,
        closed: &mut StepClosed,
    ) -> Result<(), HeldAct> {
        if cx.actor.person_id() != Some(run.agent) || cx.actor != cx.for_whom {
            closed.end = StepEnd::Failed {
                word: words::PROGRAM_NOT_CARRIED,
            };
            return Ok(());
        }
        // Asked at each try: one switched off since the reply was kept runs nothing and says nothing.
        let facet = match facet::of_run(core, run) {
            Ok(facet) => facet.map(|facet| facet.stamp),
            Err(word) => {
                closed.end = StepEnd::Failed { word };
                return Ok(());
            }
        };
        let (verb, args) = match self {
            Self::Execute(code, input) => {
                let Some(mut imports) = run
                    .left
                    .as_deref()
                    .and_then(|bytes| postcard::from_bytes::<Vec<Name>>(bytes).ok())
                else {
                    closed.end = StepEnd::Failed {
                        word: words::UNREADABLE,
                    };
                    return Ok(());
                };
                if let Some(only) = only {
                    imports.retain(|name| only.contains(name));
                    // Code Mode reads an empty list as everything granted.
                    if imports.is_empty() {
                        closed.end = StepEnd::NotCarried;
                        return Ok(());
                    }
                }
                let run_id = core_pack_api::base::hex::encode(&run.id.to_stored());
                let origin = format!("loop {run_id} step {step}");
                let args = Execute {
                    code,
                    input,
                    imports,
                    source: CodeSource::Outside { origin },
                    framed: &[],
                    language: configured_language(cx),
                    model_ids: true,
                };
                (outside::CODEMODE_EXECUTE, encode(&args))
            }
            // RunNamed has just one field, the journal's run id.
            Self::Resume(id) => (outside::CODEMODE_RESUME, encode(&id)),
            Self::Post(text) => {
                let Some(target) = room else {
                    closed.end = StepEnd::Failed {
                        word: words::CAUSE_NOT_SHOWN,
                    };
                    return Ok(());
                };
                post(core, target, speech_id(&run.id, step), text, closed)?;
                // The turn is kept first and signed by the next try: a hold of the signing would have this one begun
                // again, and its post would be of another head.
                let failed = matches!(closed.end, StepEnd::Failed { .. } | StepEnd::NotConfirmed);
                if facet.is_some() && !failed {
                    closed.end = StepEnd::Waits {
                        on: outside::TALK_TURN_STAMP_FACET,
                    };
                }
                return Ok(());
            }
            Self::Stamp(posted) => {
                let (Some(target), Some(facet)) = (room, facet) else {
                    closed.end = StepEnd::Failed {
                        word: words::CAUSE_NOT_SHOWN,
                    };
                    return Ok(());
                };
                closed.end = after_success(closed, true);
                return stamp(
                    core,
                    target.turn,
                    posted,
                    stamp_id(&run.id, step),
                    facet,
                    closed,
                );
            }
            Self::SettleNote(said) => {
                let Some(target) = note else {
                    closed.end = StepEnd::Failed {
                        word: words::CAUSE_NOT_SHOWN,
                    };
                    return Ok(());
                };
                return settle_note(core, target, speech_id(&run.id, step), said, closed);
            }
        };
        let frame = ActInput {
            args,
            ..ActInput::default()
        }
        .encode();
        closed.end = match core.call_verb(&verb, &frame) {
            InnerCall::Held(held) => return Err(held),
            InnerCall::DoneNotAtHand(_) => StepEnd::NotConfirmed,
            InnerCall::Refused(r)
                if r.word == outside::NO_SUCH_VERB && verb == outside::CODEMODE_EXECUTE =>
            {
                StepEnd::NotCarried
            }
            InnerCall::Refused(r)
                if r.word == REVIEW_NEEDED && verb == outside::CODEMODE_RESUME =>
            {
                StepEnd::Waits { on: r.word }
            }
            InnerCall::Refused(r) => StepEnd::Failed { word: r.word },
            InnerCall::Done(bytes) => match postcard::take_from_bytes::<RunAnswer>(&bytes) {
                Ok((answer, _)) => settle(cx, answer, room.is_some(), closed),
                Err(_) => StepEnd::Failed {
                    word: words::UNREADABLE,
                },
            },
        };
        Ok(())
    }
}

fn settle(cx: &ActContext, answer: RunAnswer, room: bool, closed: &mut StepClosed) -> StepEnd {
    if let Some(id) = closed.acts.first() {
        if *id != answer.run {
            return StepEnd::Failed {
                word: words::UNREADABLE,
            };
        }
    } else {
        closed.acts.push(answer.run);
    }
    let most = steps::most(cx, &keys::CONSOLE_INLINE_BYTES);
    let mut text = String::from_utf8_lossy(&answer.output).into_owned();
    let end = match answer.state {
        RunState::Finished => after_success(closed, room),
        RunState::AwaitingReview => StepEnd::Waits { on: REVIEW_NEEDED },
        RunState::Running => StepEnd::Waits {
            on: outside::CODEMODE_RESUME,
        },
        RunState::EndedOnHeld { held } => {
            text = "Inner act held for Check-In approval".into();
            if let Some(id) = held {
                closed.acts.push(id);
                text.push_str(&format!(": {id}"));
            }
            StepEnd::Ran
        }
        // A guest's own failure is feedback, not a refusal of execute by the Gate.
        RunState::Failed { word } => {
            if text.is_empty() {
                text = word.to_string();
            }
            StepEnd::Ran
        }
        RunState::Expired => {
            text = "Code Mode run expired".into();
            StepEnd::Ran
        }
        RunState::Cancelled => StepEnd::Failed {
            word: Name::new("codemode.run_ended"),
        },
    };
    closed.console = crate::steps::cut_to(&text, most);
    end
}

/// Settles the request of the wake, once: what was said is read again beside the request as it stands at this try.
fn settle_note(
    core: &dyn CoreCalls,
    target: &NoteTarget,
    key: Id,
    said: &str,
    closed: &mut StepClosed,
) -> Result<(), HeldAct> {
    // Settled already, by this step's own call before its close was kept or by another: nothing is left to do.
    if !target.is_open {
        closed.end = StepEnd::Rested;
        return Ok(());
    }
    let (verb, args) = match target.settlement(said) {
        Ok(call) => call,
        Err(told) => {
            closed.console = told;
            closed.end = StepEnd::Ran;
            return Ok(());
        }
    };
    let frame = ActInput {
        args,
        ..ActInput::default()
    }
    .encode();
    closed.end = match core.call_verb_keyed(&verb, &frame, key) {
        InnerCall::Held(held) => return Err(held),
        InnerCall::DoneNotAtHand(_) => StepEnd::NotConfirmed,
        InnerCall::Done(_) => StepEnd::Rested,
        InnerCall::Refused(r) if r.word == outside::NOTES_REQUEST_SETTLED => StepEnd::Rested,
        InnerCall::Refused(r) if outside::NOTES_MAY_BE_SAID_ANEW.contains(&r.word) => {
            closed.console = r.word.to_string();
            StepEnd::Ran
        }
        InnerCall::Refused(r) => StepEnd::Failed { word: r.word },
    };
    Ok(())
}

fn live_head(core: &dyn CoreCalls, room: Id) -> Result<Option<Id>, HeldAct> {
    // Talk refuses a page of zero rows. Its head is independent of the page cursor.
    let args = ReadRoomArgs {
        room,
        after: None,
        rows: Some(1),
        order: None,
        limit: None,
    };
    let frame = ActInput {
        args: encode(&args),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb(&outside::TALK_READ_ROOM, &frame) {
        InnerCall::Held(held) => Err(held),
        InnerCall::Done(bytes) => Ok(postcard::from_bytes::<RoomPage>(&bytes)
            .ok()
            .and_then(|page| page.head)),
        InnerCall::Refused(_) | InnerCall::DoneNotAtHand(_) => Ok(None),
    }
}

fn post(
    core: &dyn CoreCalls,
    target: RoomTarget<'_>,
    key: Id,
    text: &str,
    closed: &mut StepClosed,
) -> Result<(), HeldAct> {
    let RoomTarget { turn, last_posted } = target;
    let head = if turn.thread.is_none() {
        live_head(core, turn.room)?.or(last_posted)
    } else {
        last_posted
    };
    let post = PostArgs {
        placing: TurnPlacing {
            room: turn.room,
            thread: turn.thread,
            head: Some(head.unwrap_or(turn.turn)),
            answers: None,
            addressed: Vec::new(),
            once_for: None,
            continues: None,
            regenerates: None,
            started_session: None,
        },
        parts: vec![PartArgs {
            text: text.trim().to_owned(),
            quote: None,
        }],
        end: End::Complete,
        level: None,
    };
    let frame = ActInput {
        args: encode(&post),
        place: Some(turn.place),
        ..ActInput::default()
    }
    .encode();
    closed.end = match core.call_verb_keyed(&outside::TALK_TURN_POST, &frame, key) {
        InnerCall::Held(held) => return Err(held),
        InnerCall::DoneNotAtHand(_) => StepEnd::NotConfirmed,
        InnerCall::Refused(r) => StepEnd::Failed { word: r.word },
        InnerCall::Done(bytes) => match postcard::from_bytes::<Posted>(&bytes) {
            Ok(posted) => {
                closed.turn = Some(posted.turn);
                after_success(closed, true)
            }
            Err(_) => StepEnd::Failed {
                word: words::UNREADABLE,
            },
        },
    };
    Ok(())
}

/// Names the facet that spoke the turn `posted`. The turn stands whatever comes of it; a refusal ends the step with its
/// word, for a turn of a facet's that names nobody reads as the agent's own. A talk from before facets has no such verb.
fn stamp(
    core: &dyn CoreCalls,
    turn: &ReplyTo,
    posted: Id,
    key: Id,
    facet: FacetStamp,
    closed: &mut StepClosed,
) -> Result<(), HeldAct> {
    let named = TurnStampFacetArgs {
        room: turn.room,
        turn: posted,
        author_facet: Some(facet),
        addressed_facets: Vec::new(),
    };
    let frame = ActInput {
        args: encode(&named),
        place: Some(turn.place),
        ..ActInput::default()
    }
    .encode();
    match core.call_verb_keyed(&outside::TALK_TURN_STAMP_FACET, &frame, key) {
        InnerCall::Held(held) => return Err(held),
        InnerCall::Done(_) | InnerCall::DoneNotAtHand(_) => {}
        InnerCall::Refused(r) if r.word == outside::NO_SUCH_VERB => {}
        InnerCall::Refused(r) => closed.end = StepEnd::Failed { word: r.word },
    }
    Ok(())
}
