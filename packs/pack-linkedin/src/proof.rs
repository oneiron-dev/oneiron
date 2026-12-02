//! The proof of a send by reading the conversation back, and of a request to connect by reading the profile.
//!
//! PORT of old `linkedin_connector/verified_send.rs` and `verified_connect.rs`: the rule is kept, the loop of 3 to 25
//! reads with waits is gone (the read-back is the port's `lookup`, asked by the channels pack's look-up).
//! - A send counts ONLY when the conversation, read after the press, holds a message that the page attributes to this
//!   seat, with the words of the send, whose id the read before the press did not show (LI-I1: "a send_message result
//!   is never success on its own"). Exactly one such message: more than one cannot be bound to this send.
//! - Text the page does not attribute proves nothing: the recipient can write the same words, and an older turn can
//!   slide into view. A rise in the count of matching page text is evidence and no proof (FIX 12329): the counts
//!   of `page_text.rs` change no answer.
//! - A request to connect is proved by the profile read fresh: pending or connected after, connectable before. A
//!   profile that shows pending or connected BEFORE presses nothing and reports what exists; the tool's own answer
//!   and a cached state are no observation (FIX 8791).

use crate::conversation::{Connection, PageMessage};
use crate::page_text::normalize_whitespace;
use core_pack_api::base::fingerprint::Id;

/// What a read-back shows of one send.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendSeen {
    /// The one message of this seat with these words, absent before: its id at LinkedIn.
    Proved { id: String },
    /// More than one such message: none of them can be bound to this send.
    Ambiguous,
    /// No such message. Not a proof that the send did not go: the page may lag.
    NotSeen,
}

/// The fingerprint of an id or of words, as a journal row keeps it: whitespace folded.
pub fn fingerprint(text: &str) -> Id {
    Id::of(crate::purposes::JOURNAL, &[normalize_whitespace(text).as_bytes()])
}

/// The ids, as fingerprints, of every message a page shows: what the journal keeps from the read before the press.
/// Every id, whatever its sender or text: a message that was already there, even one edited to the words since, is
/// never the new send.
pub fn ids_before(messages: &[PageMessage]) -> Vec<Id> {
    let mut ids: Vec<Id> = messages.iter().map(|message| fingerprint(&message.id)).collect();
    ids.sort();
    ids.dedup();
    ids
}

/// The read-back of a send over a transcript that names each message's sender: `attributed` holds each message
/// with whether the transcript says this seat sent it; `before` the fingerprints of the ids read before the press
/// (sorted); `words` the fingerprint of the send's words. Page text names no sender: its caller hands no message,
/// and text alone proves nothing.
pub fn judge_send(attributed: &[(PageMessage, bool)], before: &[Id], words: &Id) -> SendSeen {
    let mut new = attributed.iter().filter(|(message, own)| *own && &fingerprint(&message.text) == words && before.binary_search(&fingerprint(&message.id)).is_err());
    match (new.next(), new.next()) {
        (Some((message, _)), None) => SendSeen::Proved { id: message.id.clone() },
        (Some(_), Some(_)) => SendSeen::Ambiguous,
        (None, _) => SendSeen::NotSeen,
    }
}

/// What a request to connect does, from the profile read before the press.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConnectBefore {
    /// The member is connectable: press.
    Press,
    /// The request already stands, or the members are connected: press nothing and report it.
    AlreadyStands(Connection),
    /// The profile shows no state, or two: press nothing (a missing state is never connectable).
    CannotTell,
}

pub fn connect_before(state: Option<Connection>) -> ConnectBefore {
    match state {
        Some(Connection::Connectable) => ConnectBefore::Press,
        Some(state) => ConnectBefore::AlreadyStands(state),
        None => ConnectBefore::CannotTell,
    }
}

/// The read-back of a request to connect: proved when the fresh profile shows pending or connected.
pub fn connect_proved(after: Option<Connection>) -> bool {
    matches!(after, Some(Connection::Pending | Connection::Connected))
}
