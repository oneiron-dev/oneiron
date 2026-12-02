//! How this pack reads source content: a turn of talk and a note.
// NAMES[talk]: the pack `talk` has published no names. The form is the one `tagging` reads (its `src/talk.rs`):
// a turn is an entity of the kind `talk.turn` whose fields are `side` and `messages` (the keys of its messages in
// order, in hex, one space between); a message is an entity of the kind `talk.message` whose document is its text
// and whose field `turn` is its turn's key in hex. THIS FILE IS THE ONE PLACE that knows the form.
// Who spoke is read from PROOF, never from `side` alone (its writer fills it): a message's words are the person's
// own only when the message row's proved writer (its stamp) is this act's proved writer and a human, an agent's only
// when that writer is an agent, and `side` says the same (`A` the person, `B` the agent). Every other message is
// Unknown: the form gives no proof of another writer's class.
// A turn's list of messages is its writer's: a message is read through a turn only when the message itself names
// that turn and lies inside the turn's place, checked for every message shown BEFORE any text is read.
// NAMES-GAP[talk]: a message whose words carry their proved writer's class (as a note's record does).

use crate::forms::Speaker;
use crate::theirs;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::hex;
use core_pack_api::rows::memory::{EntityBody, EntityId, MemoryCalls, RecordBody, Source, TABLE_ENTITY, Writer, WriterClass};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{Row, RowKey, View};

/// One piece of text of a row of source content: the row whose text it is, its own place, who said it, and the
/// words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSeen {
    pub text_row: RowKey,
    /// The text row's own place (a message's, inside its turn's): a candidate of it names this place.
    pub place: Place,
    /// The highest sensitivity level of the row read and of its text row (a turn's and its message's).
    pub level: u8,
    /// The text row's version as read.
    pub version: Id,
    pub speaker: Speaker,
    pub text: String,
}

/// Why a row of source content gives no text.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoText {
    /// A kind the pack does not read.
    NotRead,
    /// The turn names a message that does not name that turn back, or lies outside the turn's place.
    NotOfTheTurn,
}

/// Most messages of one turn the pack reads: a turn that names more is read as none (a ceiling in code; the turn's
/// list is the writer's).
pub const TURN_MESSAGES_AT_MOST: usize = 4096;

/// The fingerprint of a text as read: what an owed row keeps of each text row it was scored from.
pub fn said_of(text: &str) -> Id {
    Id::of(core_pack_api::base::fingerprint::Purpose::new("extract.text_read"), &[text.as_bytes()])
}

/// A text row as it stands now through the view: its version and the fingerprint of its text (a note's record, a
/// message's document with every edit folded in). `None`: not shown, or not a text row of a kind the pack reads.
pub fn said_now(view: &dyn View, memory: &dyn MemoryCalls, key: &RowKey) -> Option<(Id, Id)> {
    let row = view.get(key)?;
    let text = if row.kind == theirs::NOTES_NOTE {
        row.read::<RecordBody>()?.text
    } else if row.kind == theirs::TALK_MESSAGE {
        memory.read_document(view, EntityId(Id::from_stored(&key.key)?))?
    } else {
        return None;
    };
    Some((row.version(), said_of(&text)))
}

pub fn key_of_hex(text: &str) -> Option<RowKey> {
    Some(RowKey::new(TABLE_ENTITY, hex::decode_vec_any_case(text)?))
}

/// A message's speaker: what `side` says when the message row's proved writer is `proved` and of that class.
fn proved_speaker(side: Option<&String>, message: &Row, proved: Option<Writer>) -> Speaker {
    let said = match side.map(String::as_str) {
        Some("A") => Speaker::Person,
        Some("B") => Speaker::Agent,
        _ => return Speaker::Unknown,
    };
    let class = proved.filter(|w| w.id == message.stamp.who).map(|w| w.class);
    match (said, class) {
        (Speaker::Person, Some(WriterClass::Human)) | (Speaker::Agent, Some(WriterClass::Agent)) => said,
        _ => Speaker::Unknown,
    }
}

/// A note's speaker, from its PROOF: the record's writer is its stamp's, and its recorded provenance is that
/// writer's own statement (a human's `UserStated`, an agent's `Generated`). A note an admitted writer wrote as a
/// tool's output is a tool's; one written as an import, observed or inferred names no speaker.
fn note_speaker(row: &Row, body: &RecordBody) -> Speaker {
    if body.writer.id != row.stamp.who {
        return Speaker::Unknown;
    }
    match (body.writer.class, body.source) {
        (WriterClass::Human, Source::UserStated) => Speaker::Person,
        (WriterClass::Agent, Source::Generated) => Speaker::Agent,
        (_, Source::ToolOutput) => Speaker::Tool,
        _ => Speaker::Unknown,
    }
}

/// The text pieces of a row of source content as the act's view gives them. A message the act is not shown, and one
/// with no text, is left out. `proved`: this act's proved writer.
pub fn texts_of(view: &dyn View, memory: &dyn MemoryCalls, key: &RowKey, row: &Row, proved: Option<Writer>) -> Result<Vec<TextSeen>, NoText> {
    if row.kind == theirs::NOTES_NOTE {
        let body = row.read::<RecordBody>().ok_or(NoText::NotRead)?;
        return Ok(vec![TextSeen { text_row: key.clone(), place: row.place, level: body.level, version: row.version(), speaker: note_speaker(row, &body), text: body.text }]);
    }
    if row.kind != theirs::TALK_TURN {
        return Err(NoText::NotRead);
    }
    let body = row.read::<EntityBody>().ok_or(NoText::NotRead)?;
    let named: Vec<RowKey> = body.fields.get("messages").map(|all| all.split(' ').filter_map(key_of_hex).collect()).unwrap_or_default();
    if named.len() > TURN_MESSAGES_AT_MOST {
        return Ok(Vec::new());
    }
    // Every message shown is checked first: it names this turn, and lies inside the turn's place.
    let shown: Vec<(RowKey, Row)> = named.into_iter().filter_map(|m| Some((m.clone(), view.get(&m).filter(|r| r.kind == theirs::TALK_MESSAGE)?))).collect();
    let of_the_turn = |message: &Row| {
        let names = message.read::<EntityBody>().and_then(|b| b.fields.get("turn").and_then(|t| key_of_hex(t)));
        names.as_ref() == Some(key) && message.place.is_inside(&row.place)
    };
    if !shown.iter().all(|(_, message)| of_the_turn(message)) {
        return Err(NoText::NotOfTheTurn);
    }
    Ok(shown
        .into_iter()
        .filter_map(|(key, message)| {
            let speaker = proved_speaker(body.fields.get("side"), &message, proved);
            let level = body.level.max(message.read::<EntityBody>()?.level);
            let text = memory.read_document(view, EntityId(Id::from_stored(&key.key)?))?;
            (!text.is_empty()).then_some(TextSeen { text_row: key, place: message.place, level, version: message.version(), speaker, text })
        })
        .collect())
}
