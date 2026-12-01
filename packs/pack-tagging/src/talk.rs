//! How this pack reads a turn of talk.
// NAMES[talk]: the pack `talk` has published no names. Built against its brief (section 2): a turn and a message
// are rows of Memory's that the view gives; a turn names the turn it follows and its messages. THIS FILE IS THE
// ONE PLACE that knows the form: a turn is an entity of the kind `talk.turn` whose fields are `follows` (the key
// of the turn before it, in hex; absent for the first), `side` (`A` the person's, `B` the companion's; may be
// absent) and `messages` (the keys of its messages in order, in hex, separated by one space); a message is an
// entity of the kind `talk.message` whose document is its text and whose field `turn` is its turn's key in hex.

use crate::theirs;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::rows::memory::{EntityBody, EntityId, MemoryCalls, TABLE_ENTITY};
use core_pack_api::rows::scope::Place;
use core_pack_api::rows::store::{RowKey, View};

/// One message of a turn, as the view of the act gives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageSeen {
    pub key: RowKey,
    pub text: String,
}

/// One turn, as the view of the act gives it. A message the act is not shown, and one with no text, is left out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnSeen {
    pub key: RowKey,
    pub place: Place,
    pub follows: Option<RowKey>,
    pub side: Option<String>,
    /// The highest sensitivity level of the turn's row and of the messages read.
    pub level: u8,
    /// How many messages the turn names, shown or not.
    pub named: usize,
    pub messages: Vec<MessageSeen>,
}

pub fn to_hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub fn key_of_hex(hex: &str) -> Option<RowKey> {
    let digit = |byte: u8| (byte as char).to_digit(16).map(|d| d as u8);
    let hex = hex.as_bytes();
    if hex.len() % 2 != 0 {
        return None;
    }
    let bytes: Option<Vec<u8>> = hex.chunks(2).map(|pair| Some(digit(pair[0])? << 4 | digit(pair[1])?)).collect();
    Some(RowKey::new(TABLE_ENTITY, bytes?))
}

fn entity(view: &dyn View, key: &RowKey, kind: &core_pack_api::base::register::Name) -> Option<(Place, EntityBody)> {
    let row = view.get(key).filter(|row| row.kind == *kind)?;
    Some((row.place, row.read::<EntityBody>()?))
}

/// The turn at `key`; `None` for a row that is gone, archived out of the view, not shown, or no turn. A turn
/// that names more than `at_most` messages is answered with none of them read: the work is bounded by what the
/// caller keeps of it, not by the turn.
pub fn read_turn(view: &dyn View, memory: &dyn MemoryCalls, key: &RowKey, at_most: usize) -> Option<TurnSeen> {
    let (place, body) = entity(view, key, &theirs::TURN)?;
    let named: Vec<RowKey> = body.fields.get("messages").map(|all| all.split(' ').filter_map(key_of_hex).collect()).unwrap_or_default();
    let mut level = body.level;
    let messages: Vec<MessageSeen> = named.iter().take(if named.len() > at_most { 0 } else { named.len() }).filter_map(|message| {
        level = level.max(entity(view, message, &theirs::MESSAGE)?.1.level);
        let text = memory.read_document(view, EntityId(Id::from_stored(&message.key)?))?;
        (!text.is_empty()).then(|| MessageSeen { key: message.clone(), text })
    }).collect();
    Some(TurnSeen {
        key: key.clone(),
        place,
        follows: body.fields.get("follows").and_then(|hex| key_of_hex(hex)),
        side: body.fields.get("side").cloned(),
        level,
        named: named.len(),
        messages,
    })
}

/// The turn a changed message belongs to.
pub fn turn_of_message(view: &dyn View, message: &RowKey) -> Option<RowKey> {
    entity(view, message, &theirs::MESSAGE)?.1.fields.get("turn").and_then(|hex| key_of_hex(hex))
}
