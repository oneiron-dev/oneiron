//! The imported turns as a pass reads them: every part of every message of a turn in its order, with the kind the
//! source gave it, the keeper's pin and the words of the keeper's record of that one part, and beside them what the
//! tagger observed in the turn.
// NAMES[talk], NAMES[tag]: this crate cannot name those packs' crates, so what is read of them is spelt here a second
// time: from Talk's `session.rs` what it keeps beside a turn (`TurnBody.kept`, JSON) and beside a message
// (`MessageBody.kept`, postcard, read as far as the pins) and the origin of the record it indexes a part by; from the
// tagger's `forms.rs` the key of a turn's observation. The form of an observation stands in the crate `forms-tag`: of
// its JSON the pass reads three members, by their names ([`Marks`]).

use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::conversation::{
    MessageBody, SessionBody, TABLE_MESSAGE, TABLE_TURN, TurnBody, session_key, turn_key,
};
use core_pack_api::rows::memory::{RecordBody, RecordId, Source, record_key};
use core_pack_api::rows::scope::{Moment, Place};
use core_pack_api::rows::store::{Row, RowKey, View};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// The kind of the record the keeper indexes one part of an imported message by.
pub const PART: Name = Name::new("memory.conversation.part");
/// The kind of the record the tagger keeps what it observed in a turn in.
const OBSERVATION: Name = Name::new("tag.observation");
/// The tagger numbers a turn's observations from 0 and only the last is shown. It reads a turn again when a message
/// joins it and seldom otherwise: how many numbers are looked at beyond one for each message. Where the owner's page
/// holds more rows (`dreamer.pass.rows_max`) it is as many as those.
const OBSERVATIONS_BESIDE_MESSAGES: usize = 256;

/// The keeper's pin of one part, as it stands beside the message (postcard) and in the part's own record (JSON).
#[derive(Clone, Debug, Deserialize)]
pub struct PartPin {
    pub session: Id,
    pub turn: RowKey,
    pub message: RowKey,
    pub part: u64,
    pub kind: String,
    pub source: Source,
}

/// The head of what the keeper keeps beside an imported message: the source's message as JSON, then a pin for each
/// of its parts. The bound payloads after them are not read: a part's record holds the whole of its words.
#[derive(Deserialize)]
struct ImportedHead {
    message: Vec<u8>,
    pins: Vec<PartPin>,
}

/// The head of what the keeper keeps beside an imported session: its source, its id there and, for a helper's, the
/// session, the message and the call that started it.
#[derive(Deserialize)]
struct SessionHead {
    _source: String,
    _native: String,
    parent: Option<(String, Option<String>, Option<String>)>,
}

/// What the source states of a turn: its word, and no proof.
#[derive(Clone, Debug, Default, Serialize)]
pub struct Stated {
    #[serde(rename = "stated_role", skip_serializing_if = "Value::is_null")]
    role: Value,
    #[serde(rename = "stated_speaker", skip_serializing_if = "Value::is_null")]
    speaker: Value,
    #[serde(rename = "stated_at", skip_serializing_if = "Value::is_null")]
    at: Value,
}

/// An imported turn, before its messages are read.
pub struct Head {
    pub key: RowKey,
    pub place: Place,
    pub level: u8,
    pub at: Moment,
    pub session: Id,
    /// True for a turn of a session that a turn of another one started.
    pub helper: bool,
    pub stated: Stated,
    /// The turn it comes after: the one it follows or, for a helper's first, the one that started the helper.
    pub after: Option<RowKey>,
    /// Its place in the conversation's order ([`in_order`]).
    pub nth: usize,
}

pub struct Turn {
    pub head: Head,
    /// True for a turn the pass is about, false for one shown because it stands near.
    pub asked: bool,
    pub messages: Vec<Message>,
    /// The highest band of the turn, its messages and the records of their parts.
    pub level: u8,
    pub marks: Option<Marks>,
}

pub struct Message {
    pub key: RowKey,
    /// The id the source gave it.
    pub id: Value,
    pub parts: Vec<Part>,
}

pub struct Part {
    /// What the request calls it.
    pub name: String,
    pub pin: PartPin,
    /// The keeper's record of this one part.
    pub record: RowKey,
    /// The part as the source gave it, a large value of it behind its binding.
    pub says: Value,
    /// Its whole words. `None`: a part without any (an image), or one whose record is not shown.
    pub words: Option<String>,
}

/// What the tagger observed in a turn, as far as the pass shows it.
// OWN FORM: a view of the tagger's `Observation` (`forms-tag`) with the members and the mentions' parts the pass shows,
// each read by its name from the JSON of the record: no field is found by its place, so none can be misread.
#[derive(Deserialize)]
pub struct Marks {
    pub mentions: Vec<Mention>,
    pub relations: Option<Vec<Relation>>,
    /// The texts it read, in their order: of an imported turn, the records of its parts.
    pub messages: Vec<RowKey>,
}

#[derive(Deserialize)]
pub struct Mention {
    pub message: usize,
    pub start: usize,
    pub end: usize,
    pub label: String,
}

#[derive(Deserialize)]
pub struct Relation {
    pub head: usize,
    pub tail: usize,
    pub label: String,
}

/// The imported turn a row is of: that turn itself, a message of it, or the keeper's record of a part of it.
pub fn turn_of(view: &dyn View, key: &RowKey) -> Option<RowKey> {
    let row = view.get(key)?;
    let turn = if row.kind == TABLE_TURN {
        key.clone()
    } else if row.kind == TABLE_MESSAGE {
        let body: MessageBody = row.read_in_form().ok()?;
        turn_key(body.conversation, body.turn)
    } else if row.kind == PART {
        pin_in(&row)?.turn
    } else {
        return None;
    };
    let named = view.get(&turn).filter(|row| row.kind == TABLE_TURN)?;
    head_of(view, turn.clone(), &named).map(|_| turn)
}

/// The pin in the keeper's record of a part.
fn pin_in(record: &Row) -> Option<PartPin> {
    let record = record
        .read::<RecordBody>()
        .filter(|_| record.kind == PART)?;
    serde_json::from_str(record.fields.get("pin")?).ok()
}

/// True when a pass over these rows is one over an import: one of them is an imported turn or a message of one.
pub fn names_an_import(view: &dyn View, rows: &[RowKey]) -> bool {
    let kept = |key: &&RowKey| key.table == TABLE_TURN || key.table == TABLE_MESSAGE;
    rows.iter()
        .filter(kept)
        .any(|key| turn_of(view, key).is_some())
}

/// The head of the turn in `row`; `None` for a live one, which keeps another form beside it.
fn head_of(view: &dyn View, key: RowKey, row: &Row) -> Option<Head> {
    let body: TurnBody = row.read_in_form().ok()?;
    let mut kept: Value = serde_json::from_slice(&body.kept).ok()?;
    if kept["imported"] != true {
        return None;
    }
    let session = view.get(&session_key(body.conversation, body.session));
    let session: Option<SessionBody> = session.and_then(|row| row.read_in_form().ok());
    let anchor = session.as_ref().and_then(|session| session.anchor);
    // A helper brought in before the session that started it hangs on no turn: what is kept beside it says so.
    let stated = session.and_then(|session| {
        let head = postcard::take_from_bytes::<SessionHead>(&session.kept);
        head.ok()?.0.parent
    });
    Some(Head {
        key,
        place: row.place,
        level: body.level,
        at: body.at,
        session: body.session.0,
        helper: anchor.is_some() || stated.is_some(),
        stated: Stated {
            role: kept["role"].take(),
            speaker: kept["speakerId"].take(),
            at: kept["occurredAt"].take(),
        },
        after: body
            .follows
            .or(anchor)
            .map(|turn| turn_key(body.conversation, turn)),
        nth: 0,
    })
}

/// Every imported turn of a conversation that is shown, in order: each after the one it follows, and a helper's turns
/// right after the turn that started it. One whose earlier turn is not shown begins an order of its own. The core gives
/// a pack's scan the rows of a conversation only from inside its place: to a pass at a wider one the turns `named` are
/// shown, each by its key, and no other.
pub fn in_order(view: &dyn View, conversation: &[u8], named: &[RowKey]) -> Vec<Head> {
    let scanned = view.scan(&TABLE_TURN, conversation).into_iter();
    let mut rows: BTreeMap<Vec<u8>, Row> = scanned.collect();
    for key in named.iter().filter(|key| key.key.starts_with(conversation)) {
        if let Some(row) = view.get(key) {
            rows.insert(key.key.clone(), row);
        }
    }
    let rows = rows.into_iter();
    let heads = rows.filter_map(|(key, row)| head_of(view, RowKey::new(TABLE_TURN, key), &row));
    let mut heads: Vec<Head> = heads.collect();
    // Walked from the end of a stack: the first of its place goes in last.
    heads.sort_by(|a, b| (!b.helper, b.at, &b.key).cmp(&(!a.helper, a.at, &a.key)));
    let shown: BTreeSet<RowKey> = heads.iter().map(|head| head.key.clone()).collect();
    let mut next: Vec<Head> = Vec::new();
    let mut after: BTreeMap<RowKey, Vec<Head>> = BTreeMap::new();
    for head in heads {
        match head.after.clone().filter(|turn| shown.contains(turn)) {
            Some(turn) => after.entry(turn).or_default().push(head),
            None => next.push(head),
        }
    }
    let mut ordered: Vec<Head> = Vec::new();
    while let Some(mut head) = next.pop() {
        next.extend(after.remove(&head.key).unwrap_or_default());
        head.nth = ordered.len();
        ordered.push(head);
    }
    ordered
}

/// The key of the record the keeper indexes the part at `part` of `message` by: this part and no other, whatever it
/// says.
fn record_of(message: &RowKey, part: u64) -> RowKey {
    let data = postcard::to_allocvec(&(message, part)).expect("plain data");
    let origin = Id::of(Purpose::new("talk.import"), &[b"part", &data]);
    record_key(RecordId::of(&[
        PART.as_str().as_bytes(),
        &origin.to_stored(),
    ]))
}

/// An imported message: its body, the source's own message and the pins of its parts.
fn imported(row: &Row) -> Option<(MessageBody, Value, Vec<PartPin>)> {
    let body: MessageBody = row.read_in_form().ok()?;
    let (head, _) = postcard::take_from_bytes::<ImportedHead>(&body.kept).ok()?;
    let says: Value = serde_json::from_slice(&head.message).ok()?;
    Some((body, says, head.pins))
}

impl Turn {
    /// The turn whole, `page` being the rows a page holds. Where a scan gives none of its messages ([`in_order`]) they
    /// are those the tagger read, by key.
    pub fn read(view: &dyn View, head: Head, asked: bool, page: usize) -> Turn {
        let mut level = head.level;
        let scanned = view.scan(&TABLE_MESSAGE, &head.key.key).into_iter();
        let mut rows: BTreeMap<Vec<u8>, Row> = scanned.collect();
        let made = rows.len() + OBSERVATIONS_BESIDE_MESSAGES.max(page);
        let marks = asked.then(|| marks_of(view, &head.key, made)).flatten();
        if rows.is_empty() {
            let read = marks.iter().flat_map(|marks| &marks.messages);
            let messages = read.filter_map(|record| Some(pin_in(&view.get(record)?)?.message));
            let of_the_turn = messages.filter(|message| message.key.starts_with(&head.key.key));
            rows.extend(of_the_turn.filter_map(|key| view.get(&key).map(|row| (key.key, row))));
        }
        let rows = rows.into_iter();
        let mut rows: Vec<_> = rows
            .filter_map(|(key, row)| Some((row.stamp.when, key, imported(&row)?)))
            .collect();
        rows.sort_by(|a, b| (a.0, &a.1).cmp(&(b.0, &b.1)));
        // A source that corrected a message leaves the older revision's row under the same place and the same id of
        // its own: the newest one is read.
        let mut newest = BTreeMap::new();
        for (_, key, (body, says, pins)) in rows {
            let native = json!([says["branch"], says["branchId"], says["messageId"]]);
            level = level.max(body.level);
            newest.insert((body.order, native.to_string()), (key, says, pins));
        }
        let messages = newest.into_values().map(|(key, mut says, pins)| {
            let parts = says["parts"].as_array().cloned().unwrap_or_default();
            let parts = parts.into_iter().zip(pins);
            Message {
                key: RowKey::new(TABLE_MESSAGE, key),
                id: says["messageId"].take(),
                parts: parts
                    .map(|(says, pin)| Part::read(view, says, pin, &mut level))
                    .collect(),
            }
        });
        let messages = messages.collect();
        Turn {
            head,
            asked,
            messages,
            level,
            marks,
        }
    }

    pub fn parts(&self) -> impl Iterator<Item = &Part> {
        self.messages.iter().flat_map(|message| &message.parts)
    }

    /// The bytes of words it brings to a page.
    pub fn length(&self) -> usize {
        self.parts()
            .filter_map(|part| part.words.as_ref())
            .map(String::len)
            .sum()
    }

    /// Whether the tagger's marks were made from the turn as it stands now.
    pub fn tags(&self) -> &'static str {
        let worded = self.parts().filter(|part| part.words.is_some());
        let now: BTreeSet<&RowKey> = worded.map(|part| &part.record).collect();
        match &self.marks {
            None => "none",
            Some(marks) if marks.messages.iter().collect::<BTreeSet<_>>() == now => "current",
            Some(_) => "stale",
        }
    }

    /// The part a mention is in and the words it marks there.
    pub fn marked<'a>(&'a self, marks: &Marks, mention: &Mention) -> Option<(&'a Part, &'a str)> {
        let record = marks.messages.get(mention.message)?;
        let part = self.parts().find(|part| part.record == *record)?;
        let words = part.words.as_ref()?.get(mention.start..mention.end)?;
        Some((part, words))
    }
}

impl Part {
    fn read(view: &dyn View, says: Value, pin: PartPin, level: &mut u8) -> Part {
        let record = record_of(&pin.message, pin.part);
        let row = view.get(&record).filter(|row| row.kind == PART);
        let kept = row.and_then(|row| row.read::<RecordBody>());
        *level = kept.as_ref().map_or(*level, |kept| kept.level.max(*level));
        Part {
            name: String::new(),
            pin,
            record,
            says,
            words: kept.map(|kept| kept.text).filter(|words| !words.is_empty()),
        }
    }
}

/// The tagger's current observation of a turn: the one of its first `made` numbered records that is shown.
fn marks_of(view: &dyn View, turn: &RowKey, made: usize) -> Option<Marks> {
    (0..made as u64).find_map(|made| {
        let origin = Id::of(
            Purpose::new("tag.observation"),
            &[&turn.key, &made.to_be_bytes()],
        );
        let key = record_key(RecordId::of(&[
            OBSERVATION.as_str().as_bytes(),
            &origin.to_stored(),
        ]));
        let row = view.get(&key).filter(|row| row.kind == OBSERVATION)?;
        serde_json::from_str(&row.read::<RecordBody>()?.text).ok()
    })
}
