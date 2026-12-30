//! The pack's turns and messages as the core's kept rows (need G50, landed): the four kinds `memory.conversation`,
//! `memory.session`, `memory.turn` and `memory.message` carry the fields the core reads; the brief's other fields
//! travel in each row's `kept`, this pack's own stored form (`TurnKept`, `MessageKept` of the crate `forms-talk`), which
//! the core never reads. Pure values: nothing here reads a row or a clock.

use crate::forms::{Message, Turn};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::conversation::{
    ConversationId, MessageBody, MessageId, SessionId, TurnBody, TurnId, conversation_key,
    message_key, turn_key,
};
use core_pack_api::rows::form::{decode, encode};
use core_pack_api::rows::scope::level;
use core_pack_api::rows::store::{Row, RowKey};
pub use forms_talk::{MessageKept, TurnKept};

/// The purpose a room's conversation id is made under: one conversation for each room, from the room's id alone.
pub const PURPOSE_CONVERSATION: Purpose = Purpose::new("talk.conversation");

/// The conversation of a room.
pub fn conversation_of(room: Id) -> ConversationId {
    ConversationId(Id::of(PURPOSE_CONVERSATION, &[room.to_stored().as_slice()]))
}

/// The prefix every kept row of a conversation starts with (avoids re-hashing `room`).
pub fn conversation_prefix_of(conversation: ConversationId) -> Vec<u8> {
    conversation.0.to_stored().to_vec()
}

/// The prefix every kept row of a room's conversation starts with (a scan of one table by it reads that room's).
pub fn conversation_prefix(room: Id) -> Vec<u8> {
    conversation_prefix_of(conversation_of(room))
}

/// The band a turn and its messages are stamped at: the author's stated band (one of the four the core names; any
/// other value is unclear and reads UNSTAMPED, the core's floor) or the place's default, PRIVATE; never below the
/// strictest band of anything the act was served (what it quotes is among that).
pub fn stamped_level(stated: Option<u8>, read: impl IntoIterator<Item = u8>) -> u8 {
    let stated = stated.map_or(level::PRIVATE, |band| {
        if band <= level::RESTRICTED {
            band
        } else {
            level::UNSTAMPED
        }
    });
    read.into_iter().fold(stated, u8::max)
}

/// The core's turn row of a planned turn, at `level`.
pub fn turn_body(turn: &Turn, text: String, level: u8) -> Result<TurnBody, String> {
    turn_body_with_participants(turn, text, level, Vec::new())
}

pub(crate) fn turn_body_with_participants(
    turn: &Turn,
    text: String,
    level: u8,
    thread_participants: Vec<Id>,
) -> Result<TurnBody, String> {
    let kept = TurnKept {
        room: turn.room,
        answers: turn.answers,
        addressed_to: turn.addressed_to.clone(),
        once_for: turn.once_for,
        regenerates: turn.regenerates,
        asks_again: turn.asks_again,
        started_session: turn.started_session,
        end: turn.end,
        mark: turn.mark,
        thread_participants,
    };
    Ok(TurnBody {
        conversation: conversation_of(turn.room),
        session: SessionId(turn.session),
        author: turn.author,
        at: turn.at,
        follows: turn.follows.map(TurnId),
        thread: turn.thread.map(TurnId),
        text,
        level,
        kept: encode(&kept).map_err(|e| e.to_string())?,
    })
}

/// The core's message row of a planned message, at `level`.
pub fn message_body(
    room: Id,
    message: &Message,
    text: String,
    level: u8,
) -> Result<MessageBody, String> {
    message_body_ended(room, message, text, level, false)
}

/// [`message_body`] of a message whose `end` is told in the host's own words, when `host_ended`
/// ([`MessageKept::host_ended`]).
pub fn message_body_ended(
    room: Id,
    message: &Message,
    text: String,
    level: u8,
    host_ended: bool,
) -> Result<MessageBody, String> {
    let kept = MessageKept {
        parent: message.parent,
        answers: message.answers,
        quote: message.quote,
        end: message.end,
        host_ended,
    };
    Ok(MessageBody {
        conversation: conversation_of(room),
        turn: TurnId(message.turn),
        order: message.order,
        text,
        level,
        kept: encode(&kept).map_err(|e| e.to_string())?,
    })
}

/// The keys of a planned turn and message, with a precomputed `ConversationId`.
pub fn turn_row_key_in(conversation: ConversationId, turn: Id) -> RowKey {
    turn_key(conversation, TurnId(turn))
}
pub fn message_row_key_in(conversation: ConversationId, turn: Id, message: Id) -> RowKey {
    message_key(conversation, TurnId(turn), MessageId(message))
}
pub fn conversation_row_key_in(conversation: ConversationId) -> RowKey {
    conversation_key(conversation)
}

/// The keys of a planned turn and message.
pub fn turn_row_key(room: Id, turn: Id) -> RowKey {
    turn_row_key_in(conversation_of(room), turn)
}
pub fn message_row_key(room: Id, turn: Id, message: Id) -> RowKey {
    message_row_key_in(conversation_of(room), turn, message)
}
pub fn conversation_row_key(room: Id) -> RowKey {
    conversation_row_key_in(conversation_of(room))
}

/// The id a kept row's key ends in (its own id, after the ids it hangs on).
pub fn own_id(key: &[u8]) -> Option<Id> {
    key.len()
        .checked_sub(33)
        .and_then(|at| Id::from_stored(&key[at..]))
}

/// A stored turn read back as the pack's `Turn`, reusing precomputed `(room, conversation)` to
/// avoid redundant BLAKE3 hashing in tight loops over one room.
pub fn turn_of_in(row: &Row, room: Id, conversation: ConversationId) -> Option<(Turn, String, u8)> {
    let body: TurnBody = row.read_in_form().ok()?;
    let kept: TurnKept = decode(&body.kept).ok()?;
    let turn = Turn {
        room: kept.room,
        session: body.session.0,
        author: body.author,
        at: body.at,
        follows: body.follows.map(|t| t.0),
        thread: body.thread.map(|t| t.0),
        answers: kept.answers,
        addressed_to: kept.addressed_to,
        once_for: kept.once_for,
        regenerates: kept.regenerates,
        asks_again: kept.asks_again,
        started_session: kept.started_session,
        end: kept.end,
        mark: kept.mark,
    };
    let matches = if turn.room == room {
        conversation == body.conversation
    } else {
        conversation_of(turn.room) == body.conversation
    };
    matches.then_some((turn, body.text, body.level))
}

/// A stored turn read back as the pack's `Turn`, with its text and band; `None` for a row that does not read.
pub fn turn_of(row: &Row) -> Option<(Turn, String, u8)> {
    let body: TurnBody = row.read_in_form().ok()?;
    let kept: TurnKept = decode(&body.kept).ok()?;
    let turn = Turn {
        room: kept.room,
        session: body.session.0,
        author: body.author,
        at: body.at,
        follows: body.follows.map(|t| t.0),
        thread: body.thread.map(|t| t.0),
        answers: kept.answers,
        addressed_to: kept.addressed_to,
        once_for: kept.once_for,
        regenerates: kept.regenerates,
        asks_again: kept.asks_again,
        started_session: kept.started_session,
        end: kept.end,
        mark: kept.mark,
    };
    (conversation_of(turn.room) == body.conversation).then_some((turn, body.text, body.level))
}

/// A stored message read back as the pack's `Message`, with its text and band.
pub fn message_of(row: &Row) -> Option<(Message, String, u8)> {
    let (message, text, _, level) = message_ended_of(row)?;
    Some((message, text, level))
}

/// [`message_of`], and before the band whether the words of the message's `end` are the host's own.
pub fn message_ended_of(row: &Row) -> Option<(Message, String, bool, u8)> {
    let body: MessageBody = row.read_in_form().ok()?;
    let kept: MessageKept = decode(&body.kept).ok()?;
    let message = Message {
        turn: body.turn.0,
        order: body.order,
        parent: kept.parent,
        answers: kept.answers,
        quote: kept.quote,
        end: kept.end,
    };
    Some((message, body.text, kept.host_ended, body.level))
}

#[cfg(test)]
mod tests {
    use super::*;

    // Section a of the person's window: a turn is never stamped below what it quotes or what its act read; an
    // unclear stated band is the core's floor.
    #[test]
    fn a_turn_is_stamped_at_its_stated_band_or_private_never_below_what_its_act_read_and_an_unclear_band_is_unstamped()
     {
        assert_eq!(stamped_level(None, []), level::PRIVATE);
        assert_eq!(stamped_level(Some(level::PUBLIC), []), level::PUBLIC);
        assert_eq!(
            stamped_level(Some(level::PUBLIC), [level::SENSITIVE, level::PRIVATE]),
            level::SENSITIVE
        );
        assert_eq!(stamped_level(Some(9), []), level::UNSTAMPED);
        assert_eq!(
            stamped_level(Some(level::RESTRICTED), [level::PUBLIC]),
            level::RESTRICTED
        );
    }
}
