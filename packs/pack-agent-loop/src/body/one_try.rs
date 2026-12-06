//! ONE TRY AT THE DOOR (M2's step 6, row m2-own-seat): the agent's own call of `loop.try` is the wake. Its act reads
//! the rows it names (the task's turn, the lane's page note) through its own view, asks the model once through
//! model-routing (`model.bind`, then `model.generate.unkept`; held while the request is out, as `dreamer.pass` is),
//! reads the reply's program (one call a line) and enqueues ONE work of this pack's per call. `loop.try` is a carry
//! entry (`CarryDecl`, the core's c-carried-1): the agent's call through the door opens one session per work, and each
//! work's try forwards its one call with `carried_step` (ONE FORWARD A STEP), judged as the agent's own act. No
//! dispatcher is in the path and no CARRY-SEAT is needed: the agent itself is the proved caller.
//! The program's language (what the model is told): `NOTE <title> | <text>` writes a note (`notes.create`) and
//! `SAY <text>` posts the agent's turn in the room after the task (`talk.turn.post`).

use super::carry::CarriedCall;
use super::{decode, encode};
use crate::forms::{Bind, CallAnsweredHead, CallAsked, Message, Part, Role, TryAsked, TryDone};
use crate::{keys, outside, verbs, words};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Refusal;
use core_pack_api::decls::setting::Value;
use core_pack_api::rows::conversation::{MessageBody, TABLE_MESSAGE};
use core_pack_api::rows::memory::{ClaimBody, EntityBody, EntityId, RecordBody, Source, TABLE_CLAIM, TABLE_ENTITY, TABLE_RECORD};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{RowKey, View};
use core_pack_api::{ActContext, ActInput, Answer, CoreCalls, EnqueueWork, InnerCall};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The default of `loop.try.wrap_after_ms`: the try's one deadline, counted from the bind.
pub const WRAP_AFTER_MS: i64 = 900_000;

const SEAT_TEXT: &str = "You are an agent on our own seat, inside the vault. You act only by writing calls, one call a line, and nothing else:\nNOTE <title> | <text>    writes a note with that title and text\nSAY <text>    posts your turn in the room\nDo the task you are given with as few calls as it takes, then SAY done.";

// ---- the forms of the two verbs the program reaches, spelt as their packs write them (postcard: fields in order)
/// notes' `CreateArgs` (pack-notes `forms.rs`). The four overrides and the origin are always `None`.
#[derive(Serialize)]
struct NoteCreate {
    kind: String,
    title: String,
    text: String,
    tags: Vec<String>,
    about: Vec<Id>,
    overrides: [Option<u8>; 4],
    source: Source,
    written_from: Vec<RowKey>,
    origin: Option<Vec<u8>>,
}

/// talk's `PostArgs` (pack-talk `forms.rs`): `TurnPlacing`, the parts, `End::Complete`, the level.
#[derive(Serialize)]
struct TurnPost {
    room: Id,
    thread: Option<Id>,
    head: Option<Id>,
    answers: Option<Id>,
    addressed: Vec<u8>,
    once_for: Option<u8>,
    continues: Option<Id>,
    regenerates: Option<Id>,
    started_session: Option<Id>,
    parts: Vec<(String, Option<u8>)>,
    end: u8,
    level: Option<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OffersAsked {
    bind: Bind,
    kind: u8, // CallKind::Generate is variant 0
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct BoundHead {
    at: Moment,
}

fn framed<T: Serialize>(value: &T) -> Vec<u8> {
    ActInput { args: encode(value), ..ActInput::default() }.encode()
}

fn read_one(view: &dyn View, core: &dyn CoreCalls, key: &RowKey) -> Option<String> {
    let row = view.get(key)?;
    if key.table == TABLE_ENTITY {
        let entity = row.read::<EntityBody>()?;
        let document = core.memory().read_document(view, EntityId(Id::from_stored(&key.key)?)).unwrap_or_default();
        Some(if document.trim().is_empty() { entity.label.clone() } else { format!("{}\n{}", entity.label, document) })
    } else if key.table == TABLE_CLAIM {
        let claim = row.read::<ClaimBody>()?;
        Some(format!("{}: {}", claim.predicate, claim.value))
    } else if key.table == TABLE_RECORD {
        Some(row.read::<RecordBody>()?.text)
    } else if key.table == TABLE_MESSAGE {
        Some(row.read_in_form::<MessageBody>().ok()?.text)
    } else {
        None
    }
}

/// The reply's program: the calls it names, in order, as the try forwards them. `place` is the try's own (the carry
/// session's): talk's post reads its place from its frame, so a `SAY` names it; a note is written at the call's place.
pub fn program(reply: &str, asked: &TryAsked, place: Place) -> Vec<CarriedCall> {
    let reply = reply.rsplit("</think>").next().unwrap_or(reply);
    let mut calls = Vec::new();
    for line in reply.lines() {
        let line = line.trim().trim_matches('`').trim();
        if let Some(rest) = line.strip_prefix("NOTE ") {
            let (title, text) = rest.split_once('|').unwrap_or((rest, ""));
            let args = NoteCreate {
                kind: "observation".into(),
                title: title.trim().into(),
                text: text.trim().into(),
                tags: Vec::new(),
                about: Vec::new(),
                overrides: [None; 4],
                source: Source::Inferred,
                written_from: Vec::new(),
                origin: None,
            };
            calls.push(CarriedCall { verb: outside::NOTES_CREATE, args: encode(&args), place: None });
        } else if let Some(text) = line.strip_prefix("SAY ") {
            let args = TurnPost {
                room: asked.room,
                thread: Some(asked.turn),
                head: Some(asked.turn),
                answers: None,
                addressed: Vec::new(),
                once_for: None,
                continues: None,
                regenerates: None,
                started_session: None,
                parts: vec![(text.trim().into(), None)],
                end: 0,
                level: None,
            };
            calls.push(CarriedCall { verb: outside::TALK_TURN_POST, args: encode(&args), place: Some(place) });
        }
    }
    calls
}

pub fn entry(cx: &ActContext, view: &dyn View, core: &dyn CoreCalls, args: &[u8]) -> Result<Answer, Refusal> {
    let asked: TryAsked = decode(args, "the input of loop.try")?;
    let mut lines = String::new();
    for key in &asked.rows {
        let shown = if view.get(key).is_some() { "shown but not of a form the try reads" } else { "not there or not shown to the agent" };
        let text = read_one(view, core, key).ok_or_else(|| Refusal::new(words::CAUSE_NOT_SHOWN, format!("a row named of {} is {shown}", key.table)))?;
        lines.push_str(&text);
        lines.push_str("\n\n");
    }
    let role = outside::MODEL_ROLE.to_string();
    let bound = match core.call_verb(&outside::MODEL_BIND, &framed(&OffersAsked { bind: Bind::Role(role.clone()), kind: 0 })) {
        InnerCall::Done(bytes) => postcard::take_from_bytes::<BoundHead>(&bytes).map(|(head, _)| head).map_err(|_| Refusal::new(words::UNREADABLE, "model.bind's answer does not read"))?,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "this try was bound before and its binding is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let wrap = match cx.settings.get(&keys::TRY_WRAP_AFTER_MS) {
        Some(Value::Int(ms)) => *ms,
        _ => WRAP_AFTER_MS,
    };
    let call = CallAsked {
        bind: Bind::Role(role),
        messages: vec![
            Message { role: Role::System, parts: vec![Part::Text { text: SEAT_TEXT.to_string(), signature: None }] },
            Message { role: Role::User, parts: vec![Part::Text { text: lines, signature: None }] },
        ],
        tools: Vec::new(),
        params: BTreeMap::from([("max_output_tokens".to_string(), "2048".to_string())]),
        schema: None,
        deadline: Some(Moment(bound.at.0.saturating_add(u64::try_from(wrap).unwrap_or(0)))),
        nobody_waits: false,
        voice: None,
    };
    let answered = match core.call_verb(&outside::MODEL_GENERATE_UNKEPT, &framed(&call)) {
        InnerCall::Done(bytes) => bytes,
        InnerCall::Held(held) => return Ok(Answer::waiting_on(held)),
        InnerCall::DoneNotAtHand(_) => return Err(Refusal::new(words::NOT_CONFIRMED, "the model call ran before and its answer is not at hand")),
        InnerCall::Refused(refusal) => return Err(refusal),
    };
    let (head, _) = postcard::take_from_bytes::<CallAnsweredHead>(&answered).map_err(|_| Refusal::new(words::UNREADABLE, "the model's answer does not read as its form"))?;
    let reply: String = head.parts.iter().filter_map(|part| if let Part::Text { text, .. } = part { Some(text.as_str()) } else { None }).collect::<Vec<_>>().join("");
    let calls = program(&reply, &asked, cx.place);
    let work = calls
        .iter()
        .enumerate()
        .map(|(n, call)| {
            let mut key = cx.act.to_stored().to_vec();
            key.extend_from_slice(&u32::try_from(n).unwrap_or(u32::MAX).to_be_bytes());
            EnqueueWork { kind: verbs::CARRY, key, bytes: encode(call) }
        })
        .collect();
    let done = TryDone { calls: calls.iter().map(|call| call.verb.as_str().to_string()).collect(), model: head.served_model.clone(), model_calls: 1 };
    Ok(Answer { output: encode(&done), work, ..Answer::default() }.ending_in(words::RESTED))
}
