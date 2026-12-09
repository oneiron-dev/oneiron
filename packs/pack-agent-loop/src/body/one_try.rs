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

/// The word of a call line and what follows it. The bare form is the seat text's (`SAY done`); a model writes the
/// same call with a list mark before it (`- `, `* `, `1. `), its word in emphasis (`**SAY**`) or a colon after the
/// word (`SAY: done`), and each of these is the same call. The word is upper case, as the seat text spells it: a
/// line of speech that starts with `Note` is no call.
fn call_line(line: &str) -> Option<(&'static str, &str)> {
    let line = line.trim().trim_matches('`').trim();
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let line = if digits.len() < line.len() && (digits.starts_with(". ") || digits.starts_with(") ")) { &digits[1..] } else { line };
    let line = line.trim_start_matches(|c: char| matches!(c, '-' | '*' | '+' | '_' | '>' | '#' | '•') || c.is_whitespace());
    for word in ["NOTE", "SAY"] {
        let Some(rest) = line.strip_prefix(word) else { continue };
        let marks = rest.trim_start_matches(['*', '_', '`']);
        let after = marks.strip_prefix(':').unwrap_or(marks);
        // the word stands alone: `NOTES ...` or `SAYING ...` is no call
        if !after.starts_with(char::is_whitespace) && after.len() == marks.len() {
            continue;
        }
        let after = after.trim_start_matches(['*', '_']).trim().trim_end_matches('`').trim();
        if !after.is_empty() {
            return Some((word, after));
        }
    }
    None
}

/// The reply's program: the calls it names, in order, as the try forwards them. `place` is the try's own (the carry
/// session's): talk's post reads its place from its frame, so a `SAY` names it; a note is written at the call's place.
/// THE TRY ENDS WITH ITS TURN IN THE ROOM (row m2-step-6-try-ends-before-the-wrap): a reply whose program carries
/// calls but no `SAY` (the seat text's last call, `then SAY done`) ends with the try's own turn after them, saying
/// done; the agent's work is never left with no word in the task's thread. A reply with no call at all carries none.
pub fn program(reply: &str, asked: &TryAsked, place: Place) -> Vec<CarriedCall> {
    let reply = reply.rsplit("</think>").next().unwrap_or(reply);
    let mut calls = Vec::new();
    let mut said = false;
    for line in reply.lines() {
        let Some((word, rest)) = call_line(line) else { continue };
        if word == "NOTE" {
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
        } else {
            calls.push(turn_post(rest, asked, place));
            said = true;
        }
    }
    if !said && !calls.is_empty() {
        calls.push(turn_post("done", asked, place));
    }
    calls
}

/// The agent's turn in the task's thread, after the task: talk's post, at the try's own place.
fn turn_post(text: &str, asked: &TryAsked, place: Place) -> CarriedCall {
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
    CarriedCall { verb: outside::TALK_TURN_POST, args: encode(&args), place: Some(place) }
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

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::fingerprint::Purpose;

    fn asked() -> TryAsked {
        TryAsked { room: Id::of(Purpose::new("loop.tests"), &[b"room"]), turn: Id::of(Purpose::new("loop.tests"), &[b"turn"]), rows: Vec::new() }
    }

    fn place() -> Place {
        Place::whole_world(Id::of(Purpose::new("loop.tests"), &[b"home"]))
    }

    fn note(title: &str, text: &str) -> CarriedCall {
        let args = NoteCreate { kind: "observation".into(), title: title.into(), text: text.into(), tags: Vec::new(), about: Vec::new(), overrides: [None; 4], source: Source::Inferred, written_from: Vec::new(), origin: None };
        CarriedCall { verb: outside::NOTES_CREATE, args: encode(&args), place: None }
    }

    /// The seat text's own form, and the forms a model writes the same calls in besides: a list mark, emphasis, a
    /// colon after the word, a fence's ticks. A line of speech, a longer word and a word with nothing after it are
    /// no call.
    #[test]
    fn a_call_line_reads_in_the_forms_a_model_writes_it() {
        for line in ["SAY done", "  SAY done  ", "`SAY done`", "SAY: done", "- SAY done", "* SAY done", "1. SAY done", "2) SAY done", "**SAY** done", "**SAY:** done", "**SAY**: done", "_SAY_ done", "> SAY done", "SAY\tdone"] {
            assert_eq!(call_line(line), Some(("SAY", "done")), "{line:?}");
        }
        assert_eq!(call_line("- NOTE seat-1 | the seat ran"), Some(("NOTE", "seat-1 | the seat ran")));
        assert_eq!(call_line("NOTE: seat-1 | the seat ran"), Some(("NOTE", "seat-1 | the seat ran")));
        for line in ["Note that the title is seat-1", "Say done", "SAYING done", "NOTES seat-1 | x", "SAY", "SAY:", "**SAY**", "", "done"] {
            assert_eq!(call_line(line), None, "{line:?}");
        }
    }

    /// The seat text's program: a note, then the turn; the turn is posted at the try's own place, in the task's
    /// thread.
    #[test]
    fn a_note_then_say_done_is_the_note_then_the_turn() {
        let calls = program("NOTE seat-1 | the seat of our own ran this try\nSAY done", &asked(), place());
        assert_eq!(calls, vec![note("seat-1", "the seat of our own ran this try"), turn_post("done", &asked(), place())]);
        assert_eq!(calls[1].place, Some(place()));
        // the reasoning a model leaves in its content is not read
        let thought = program("<think>SAY not yet</think>\n- NOTE seat-1 | the seat of our own ran this try\n**SAY:** done", &asked(), place());
        assert_eq!(thought, calls);
    }

    /// THE TRY ENDS WITH ITS TURN IN THE ROOM (M2 step 6 red of 9 Dec 11:29: the program was the note ONLY, and
    /// the task's thread held no turn of the agent's): calls with no SAY end with the try's own turn saying done,
    /// after them; a SAY the model wrote is the only turn; a reply with no call carries nothing.
    #[test]
    fn a_program_with_no_say_ends_with_the_trys_own_turn_saying_done() {
        let only_the_note = program("NOTE seat-1 | the seat of our own ran this try", &asked(), place());
        assert_eq!(only_the_note, vec![note("seat-1", "the seat of our own ran this try"), turn_post("done", &asked(), place())]);
        let on_one_line = program("NOTE seat-1 | the seat of our own ran this try, then SAY done", &asked(), place());
        assert_eq!(on_one_line.len(), 2);
        assert_eq!(on_one_line[1], turn_post("done", &asked(), place()));
        let said = program("NOTE seat-1 | x\nSAY the note is written, done", &asked(), place());
        assert_eq!(said.iter().filter(|call| call.verb == outside::TALK_TURN_POST).count(), 1);
        assert_eq!(said[1], turn_post("the note is written, done", &asked(), place()));
        assert!(program("I cannot do that.", &asked(), place()).is_empty());
        assert!(program("", &asked(), place()).is_empty());
    }
}
