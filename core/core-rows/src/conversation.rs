//! Need G50: the four kinds of a person's conversation: the conversation, its sessions, its turns and a turn's
//! later messages. The CORE declares them in Memory's band (`core_memory::kinds`); ONE installed pack writes them,
//! the pack that fills [`PORT_CONVERSATION_KEEPER`] (the keeper, admitted by its pin through
//! [`crate::store::KindDecl::keeper_port`]), and only by [`OPERATION_CREATE_ONCE`]: each row is born once and never
//! rewritten. Erase and receive stay the core's.
//!
//! Each row is stored in the stored form with names ([`crate::form`], version 1: `Draft::in_form`,
//! `Row::read_in_form`), so a form grows by a defaulted field and not by a new version. Every form carries the band
//! its keeper stamped (`level`, as a record's), and the Gate's view reads it ([`level_of_kept`]); the commit takes a
//! put only when its body reads as its kind's form at the key that form names ([`fits_its_form`]), and a row that
//! does not read is SEALED. The four tables are Memory content tables, so a row written from turns (a fold's stub,
//! an epoch, a summary, a claim) names them as its sources, at their bands, and goes with their erase.
//!
//! The keys hang on the conversation's ([`conversation_key`], [`session_key`], [`turn_key`], [`message_key`]): the
//! core's erase of a conversation takes its sessions, turns and messages, and the erase of a turn its messages
//! (`KindDecl::erased_with`, by key prefix).
//!
//! The shape (the conversation's thread of turns): a turn stores its own text and the turn it follows; a fork is a
//! second turn that follows the same turn; nothing copies a prefix. The keeper's own fields (an end, a once-for, an
//! ask-again) travel in `kept`, its own stored form, which the core never reads.

use crate::scope::Moment;
use crate::store::RowKey;
use core_base::fingerprint::Id;
use core_base::register::Name;
use serde::{Deserialize, Serialize};

core_base::typed_id!(
    /// The id of a conversation: one person's one conversation, with its forks.
    pub ConversationId, "memory.conversation"
);
core_base::typed_id!(
    /// The id of a session of a conversation.
    pub SessionId, "memory.session"
);
core_base::typed_id!(
    /// The id of a turn.
    pub TurnId, "memory.turn"
);
core_base::typed_id!(
    /// The id of a later message of a turn.
    pub MessageId, "memory.message"
);

/// The port whose one filler is the keeper of the four kinds.
pub const PORT_CONVERSATION_KEEPER: Name = Name::new("memory.conversation_keeper");
/// The one operation the keeper is admitted for: a row born once (expected absent), never rewritten, never deleted.
pub const OPERATION_CREATE_ONCE: Name = Name::new("memory.conversation_keeper.create_once");

/// The tables, one kind each (the kind's name is its table's).
pub const TABLE_CONVERSATION: Name = Name::new("memory.conversation");
pub const TABLE_SESSION: Name = Name::new("memory.session");
pub const TABLE_TURN: Name = Name::new("memory.turn");
pub const TABLE_MESSAGE: Name = Name::new("memory.message");
/// The four tables of the keeper's kinds.
pub const KEPT_TABLES: [Name; 4] = [TABLE_CONVERSATION, TABLE_SESSION, TABLE_TURN, TABLE_MESSAGE];

/// A conversation: one person's thread of turns, with its forks.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ConversationBody {
    /// The person it is of.
    pub person: Id,
    pub at: Moment,
    /// The band its keeper stamped (see `crate::scope::level`).
    pub level: u8,
    /// The room or private thread whose roster reads it, and through it each of its sessions, turns and messages
    /// ([`within_of`]); `None`: a person's own conversation at their home, judged by place and band. A row of a
    /// conversation that names a roster no machine has folded yet is given to the Owner alone (`core_memory::
    /// kept_readers`). Rows written before this field read `None`; no pack filled the keeper port before it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub within: Option<Within>,
    /// The keeper's own fields, in its own stored form; the core reads none of them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<u8>,
}

/// The roster a conversation belongs to: a room's or a private thread's, by the id its row is keyed by
/// (`core_scope::TABLE_ROOM`, `core_scope::TABLE_THREAD`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Within {
    Room(Id),
    Thread(Id),
}

/// A session of a conversation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SessionBody {
    pub conversation: ConversationId,
    pub at: Moment,
    /// The turn a child run spawned this sub-session at; `None` for an ordinary session.
    pub anchor: Option<TurnId>,
    /// The route the person answers on in this session and the first turn that route has seen (the design of a
    /// person's window, sections a and c). `None` when written; no judge reads it yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub seated: Option<Seated>,
    pub level: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<u8>,
}

/// Where a session is seated: the route the person answers on, and the first turn that route has seen.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Seated {
    pub route: Name,
    pub from: TurnId,
}

/// A turn: its own text and the turn it follows. A fork is a second turn that follows the same turn.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TurnBody {
    pub conversation: ConversationId,
    pub session: SessionId,
    /// The person or agent who wrote it.
    pub author: Id,
    pub at: Moment,
    /// The turn it follows; `None` for the conversation's first turn.
    pub follows: Option<TurnId>,
    /// The trunk turn whose thread it sits in; `None` on the trunk.
    pub thread: Option<TurnId>,
    /// Its own text: never a copy of the turns before it.
    pub text: String,
    /// The band its keeper stamped.
    pub level: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<u8>,
}

/// A later message of a turn: one ordered part after the turn's own text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageBody {
    pub conversation: ConversationId,
    pub turn: TurnId,
    /// Its place among the turn's later messages, from 0.
    pub order: u32,
    pub text: String,
    pub level: u8,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<u8>,
}

/// The band stamped on a body of one of the four tables (a row's, or a put's: the commit holds it at or above what its
/// act read): `None` for another table; SEALED (`u8::MAX`) for a body whose form does not read. THE one read of it.
///
/// Row m3-year-old-vault-answers-in-time: every read of a room asks it for each row it gives, once in the pack's view
/// and once a reader in Memory's rule, and the strict read of the whole form is most of what a read of a room costs. The
/// band is a function of the table and the bytes alone, so each body's answer is kept on this thread, by its exact
/// bytes (never a digest of them), and asked again only for bytes not seen; the memory is let go whole past
/// [`STAMPED_LEVELS_KEPT_BYTES`]. The answer is the strict read's, every time.
pub fn stamped_level(table: &Name, body: &[u8]) -> Option<u8> {
    let at = KEPT_TABLES.iter().position(|kept| kept == table)?;
    STAMPED_LEVELS.with(|memo| {
        if let Some(level) = memo.borrow().by_table[at].get(body) {
            return Some(*level);
        }
        let level = decode_kept(table, body).map(|kept| kept.map_or(u8::MAX, |kept| kept.level()))?;
        let mut memo = memo.borrow_mut();
        if memo.bytes.saturating_add(body.len()) > STAMPED_LEVELS_KEPT_BYTES {
            *memo = StampedLevels::default();
        }
        memo.bytes += body.len();
        memo.by_table[at].insert(body.to_vec(), level);
        Some(level)
    })
}

/// The bytes of bodies [`stamped_level`] keeps on one thread before it lets them go.
pub const STAMPED_LEVELS_KEPT_BYTES: usize = 16 << 20;

/// The bands [`stamped_level`] read, a map for each of the four tables, by the body's exact bytes.
#[derive(Default)]
struct StampedLevels {
    by_table: [std::collections::HashMap<Vec<u8>, u8>; 4],
    bytes: usize,
}

thread_local! {
    static STAMPED_LEVELS: std::cell::RefCell<StampedLevels> = std::cell::RefCell::new(StampedLevels::default());
}

/// One of the four forms, read.
enum Kept {
    Conversation(ConversationBody),
    Session(SessionBody),
    Turn(TurnBody),
    Message(MessageBody),
}

impl Kept {
    fn level(&self) -> u8 {
        match self {
            Kept::Conversation(b) => b.level,
            Kept::Session(b) => b.level,
            Kept::Turn(b) => b.level,
            Kept::Message(b) => b.level,
        }
    }
}

/// `body` read as the form of `table`'s kind: `None` for another table, `Some(None)` when it does not read. The one
/// dispatch over the four tables.
fn decode_kept(table: &Name, body: &[u8]) -> Option<Option<Kept>> {
    use crate::form::decode;
    Some(if *table == TABLE_CONVERSATION {
        decode(body).ok().map(Kept::Conversation)
    } else if *table == TABLE_SESSION {
        decode(body).ok().map(Kept::Session)
    } else if *table == TABLE_TURN {
        decode(body).ok().map(Kept::Turn)
    } else if *table == TABLE_MESSAGE {
        decode(body).ok().map(Kept::Message)
    } else {
        return None;
    })
}

/// The key of the conversation a row of the four tables at `key` hangs on (its own for a conversation): the first id of
/// its key. `None` for another table or a key too short to name one.
pub fn conversation_of(key: &RowKey) -> Option<RowKey> {
    let first = key.key.get(..33).filter(|_| KEPT_TABLES.contains(&key.table))?;
    Some(RowKey::new(TABLE_CONVERSATION, first.to_vec()))
}

/// Where the conversation whose body is `body` belongs ([`ConversationBody::within`]): `None` when the body does not
/// read as a conversation's form, `Some(None)` for a person's own conversation.
pub fn within_of(body: &[u8]) -> Option<Option<Within>> {
    crate::form::decode::<ConversationBody>(body).ok().map(|c| c.within)
}

/// The key of a conversation.
pub fn conversation_key(conversation: ConversationId) -> RowKey {
    RowKey::by_id(TABLE_CONVERSATION, conversation.0)
}

/// The key of a session: it hangs on its conversation's.
pub fn session_key(conversation: ConversationId, session: SessionId) -> RowKey {
    RowKey::new(TABLE_SESSION, [conversation.0.to_stored(), session.0.to_stored()].concat())
}

/// The key of a turn: it hangs on its conversation's.
pub fn turn_key(conversation: ConversationId, turn: TurnId) -> RowKey {
    RowKey::new(TABLE_TURN, [conversation.0.to_stored(), turn.0.to_stored()].concat())
}

/// The key of a later message: it hangs on its turn's (and so on its conversation's).
pub fn message_key(conversation: ConversationId, turn: TurnId, message: MessageId) -> RowKey {
    RowKey::new(TABLE_MESSAGE, [conversation.0.to_stored(), turn.0.to_stored(), message.0.to_stored()].concat())
}

/// True when `body` reads as the stored form of the kind of `key`'s table, one of the four, and `key` is the key
/// that form names: its own id after the ids its form says it hangs on (false for another table).
pub fn fits_its_form(key: &RowKey, body: &[u8]) -> bool {
    let own = |n: usize| key.key.len() == 33 * n && Id::from_stored(&key.key[33 * (n - 1)..]).is_some();
    let starts = |ids: &[Id]| key.key.starts_with(&ids.iter().flat_map(|id| id.to_stored()).collect::<Vec<u8>>());
    match decode_kept(&key.table, body).flatten() {
        Some(Kept::Conversation(_)) => own(1),
        Some(Kept::Session(b)) => own(2) && starts(&[b.conversation.0]),
        Some(Kept::Turn(b)) => own(2) && starts(&[b.conversation.0]),
        Some(Kept::Message(b)) => own(3) && starts(&[b.conversation.0, b.turn.0]),
        None => false,
    }
}

/// The keys a row of the four kinds names beside its own, each under the same conversation: a session's
/// conversation, the turn it is anchored at and the turn its seat starts from; a turn's conversation, its session,
/// the turn it follows and the trunk turn of its thread; a message's turn. The commit asks that each stands or is put
/// in the same batch, so no row hangs on a session or turn of another conversation or of none.
pub fn names_under_its_conversation(key: &RowKey, body: &[u8]) -> Vec<RowKey> {
    match decode_kept(&key.table, body).flatten() {
        Some(Kept::Session(b)) => {
            let turns = b.anchor.into_iter().chain(b.seated.map(|seat| seat.from));
            std::iter::once(conversation_key(b.conversation)).chain(turns.map(|t| turn_key(b.conversation, t))).collect()
        }
        Some(Kept::Turn(b)) => {
            let turns = b.follows.into_iter().chain(b.thread);
            [conversation_key(b.conversation), session_key(b.conversation, b.session)].into_iter().chain(turns.map(|t| turn_key(b.conversation, t))).collect()
        }
        Some(Kept::Message(b)) => vec![turn_key(b.conversation, b.turn)],
        _ => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The low of the Opus reading of c-keeper-2: a session's anchor and the turn its seat starts from, and a turn's
    /// trunk, are named under the same conversation, so the commit refuses one that does not stand there.
    #[test]
    fn g50_a_sessions_anchor_and_seat_and_a_turns_trunk_stand_under_its_conversation() {
        let c = ConversationId::of(&[b"c"]);
        let (anchor, from, trunk) = (TurnId::of(&[b"anchor"]), TurnId::of(&[b"from"]), TurnId::of(&[b"trunk"]));
        let seated = Some(Seated { route: Name::new("test.route"), from });
        let session = SessionBody { conversation: c, at: Moment(1), anchor: Some(anchor), seated, level: 1, kept: Vec::new() };
        let key = session_key(c, SessionId::of(&[b"s"]));
        let named = names_under_its_conversation(&key, &crate::form::encode(&session).expect("a form encodes"));
        assert_eq!(named, vec![conversation_key(c), turn_key(c, anchor), turn_key(c, from)]);
        let turn = TurnBody { conversation: c, session: SessionId::of(&[b"s"]), author: Id::of(core_base::fingerprint::Purpose::new("test.rows"), &[b"a"]), at: Moment(2), follows: None, thread: Some(trunk), text: "t".into(), level: 1, kept: Vec::new() };
        let key = turn_key(c, TurnId::of(&[b"t"]));
        let named = names_under_its_conversation(&key, &crate::form::encode(&turn).expect("a form encodes"));
        assert_eq!(named, vec![conversation_key(c), session_key(c, SessionId::of(&[b"s"])), turn_key(c, trunk)]);
    }
}
