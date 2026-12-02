//! How this pack reads source content: a turn of talk and a note.
// NAMES[talk]: the pack `talk` has published no names. The form is the one `tagging` reads (its `src/talk.rs`):
// a turn is an entity of the kind `talk.turn` whose fields are `side` and `messages` (the keys of its messages in
// order, in hex, one space between); a message is an entity of the kind `talk.message` whose document is its text.
// THIS FILE IS THE ONE PLACE that knows the form. `side` reads `A` as the person's words, `B` as the agent's, and
// a speaker's word of `extract.speakers` as that speaker; anything else is Unknown.

use crate::forms::Speaker;
use crate::theirs;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityBody, EntityId, MemoryCalls, RecordBody, TABLE_ENTITY, WriterClass};
use core_pack_api::rows::store::{Row, RowKey, View};

/// One piece of text of a row of source content: the row whose text it is, who said it, and the words.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TextSeen {
    pub text_row: RowKey,
    pub speaker: Speaker,
    pub text: String,
}

/// Most messages of one turn the pack reads: a turn that names more is read as none (a ceiling in code; the turn's
/// list is the writer's).
pub const TURN_MESSAGES_AT_MOST: usize = 4096;

pub fn key_of_hex(hex: &str) -> Option<RowKey> {
    let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
    let hex = hex.as_bytes();
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = hex.chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect();
    Some(RowKey::new(TABLE_ENTITY, bytes?))
}

fn side(side: Option<&String>) -> Speaker {
    match side.map(String::as_str) {
        Some("A") => Speaker::Person,
        Some("B") => Speaker::Agent,
        Some(word) => Speaker::from_word(word).unwrap_or(Speaker::Unknown),
        None => Speaker::Unknown,
    }
}

/// The text pieces of a row of source content as the act's view gives them; `None`: a kind the pack does not read.
/// A message the act is not shown, and one with no text, is left out.
pub fn texts_of(view: &dyn View, memory: &dyn MemoryCalls, key: &RowKey, row: &Row) -> Option<Vec<TextSeen>> {
    if row.kind == theirs::NOTES_NOTE {
        // A note's words are its proved writer's: a human's are a person's own, an agent's an agent's, any other
        // writer's (a connector, an import, a tool) are unknown.
        let body = row.read::<RecordBody>()?;
        let speaker = match body.writer.class {
            WriterClass::Human => Speaker::Person,
            WriterClass::Agent => Speaker::Agent,
            _ => Speaker::Unknown,
        };
        return Some(vec![TextSeen { text_row: key.clone(), speaker, text: body.text }]);
    }
    if row.kind != theirs::TALK_TURN {
        return None;
    }
    let body = row.read::<EntityBody>()?;
    let speaker = side(body.fields.get("side"));
    let named: Vec<RowKey> = body.fields.get("messages").map(|all| all.split(' ').filter_map(key_of_hex).collect()).unwrap_or_default();
    if named.len() > TURN_MESSAGES_AT_MOST {
        return Some(Vec::new());
    }
    Some(
        named
            .into_iter()
            .filter_map(|message| {
                view.get(&message).filter(|m| m.kind == theirs::TALK_MESSAGE)?;
                let text = memory.read_document(view, EntityId(Id::from_stored(&message.key)?))?;
                (!text.is_empty()).then_some(TextSeen { text_row: message, speaker, text })
            })
            .collect(),
    )
}
