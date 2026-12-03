//! The **linkedin** pack: how LinkedIn is spoken to. A member's own LinkedIn account is used for direct messages: an
//! agent drafts, the member's seat presses, and the conversation is read back. The wire is a signed-in page in a box
//! (the browser-automation pack's seat), not a set of requests: this pack sends no request outside and holds no
//! credential; the member types the password and the second factor into the box in a takeover.
//!
//! It FILLS the port `channels.platform` of the channels pack: `describe` (the words it carries), `encode` (the
//! send: it reads the conversation, types the words, presses the seat's send control, and journals what it saw
//! before), `lookup` (the read-back: the send counts only when a message of this seat with these words, absent
//! before, is present after), `pull_plan` and `decode` (the inbox and a conversation as events with LinkedIn's own
//! ids). The send is the channels pack's act, the count of a day is the row this pack brings to `delivery.pace`, and
//! the press is the box's verb under the Gate's ask.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`words`] are every name the pack declares; `declaration.rs` the
//! declaration item by item; `forms.rs` every form; `body.rs` the entries; `page_text.rs`, `conversation.rs` and
//! `proof.rs` the pure rules carried from the old connector.

pub mod body;
pub mod conversation;
mod declaration;
pub mod forms;
pub mod page_text;
pub mod proof;

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_body;

pub use body::LinkedInBody;
pub use declaration::{VERSION, declaration, pace_rows};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("linkedin");

/// The compiled body of the pack.
pub fn body() -> LinkedInBody {
    LinkedInBody::new()
}

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// Which seat of the box a LinkedIn address of a member speaks through: a row of the pack's own table, keyed by
    /// the member's id then the identity's, at the place of the call that set it. It holds ids and no word. No read
    /// but this pack's body is given its rows, and the body reads only the member's own (need G95 for the declared
    /// rule `SubjectAndOwner` of a plain table). Taken back,
    /// it stays at its key UNBOUND, with the moment (a put travels to the vault's other machines).
    pub const SEAT: Name = Name::new("linkedin.seat");
    /// The journal of one send, keyed by the send's key: written before the press leaves, read by the look-up.
    /// It names the turn as its source: the turn's readers read it, the turn's erase takes it.
    pub const SEND: Name = Name::new("linkedin.send");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// A member names the seat of the box their LinkedIn address is signed in at.
    pub const SEAT_SET: Name = Name::new("linkedin.seat.set");
    /// A member takes back the seat they named for a LinkedIn address: the row is UNBOUND at its key, with the moment.
    pub const SEAT_UNSET: Name = Name::new("linkedin.seat.unset");
    /// The journal of one send, written by `encode` as an inner act of the pack's own, so that it is COMMITTED
    /// before the press is asked. In no role preset.
    pub const JOURNAL_PUT: Name = Name::new("linkedin.journal.put");
    /// The entries that fill `channels.platform`, one per operation; only the core calls them.
    pub const DESCRIBE: Name = Name::new("linkedin.describe");
    pub const ENCODE: Name = Name::new("linkedin.encode");
    pub const LOOKUP: Name = Name::new("linkedin.lookup");
    pub const PULL_PLAN: Name = Name::new("linkedin.pull_plan");
    pub const DECODE: Name = Name::new("linkedin.decode");
}

/// The port it fills and its operations (NAMES[channels]).
pub mod port {
    use core_pack_api::base::register::Name;
    pub const PLATFORM: Name = Name::new("channels.platform");
    pub const DESCRIBE: Name = Name::new("channels.platform.describe");
    pub const ENCODE: Name = Name::new("channels.platform.encode");
    pub const DECODE: Name = Name::new("channels.platform.decode");
    pub const PULL_PLAN: Name = Name::new("channels.platform.pull_plan");
    pub const LOOKUP: Name = Name::new("channels.platform.lookup");
}

/// Its Setting key, NORMAL (the brief's ruling (a)), and the key of another pack it names.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Whether one act may send to a list of people. Off: such a send is refused, naming this key.
    pub const SWEEPS: Name = Name::new("linkedin.sweeps");
    /// The key of the delivery pack this pack brings rows for (NAMES[delivery-policy]).
    pub const DELIVERY_PACE: Name = Name::new("delivery.pace");
}

/// Its words.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The member's LinkedIn session ended: they sign in again in the box.
    pub const SESSION_ENDED: Name = Name::new("linkedin.session_ended");
    /// A send to a list of people in one act, while `linkedin.sweeps` is off.
    pub const NO_SWEEPS: Name = Name::new("linkedin.no_sweeps");
    /// No seat is set for the identity a send speaks as (`linkedin.seat.set`).
    pub const NO_SEAT: Name = Name::new("linkedin.no_seat");
    /// The input does not read as its form, or a seat that the caller is not shown.
    pub const UNREADABLE: Name = Name::new("linkedin.unreadable");
    /// A verb's name this body does not run.
    pub const NO_SUCH_ENTRY: Name = Name::new("linkedin.no_such_entry");
    /// The identity a send or a pull names is not a live delegated LinkedIn address that speaks for the person the
    /// act is for, or the request speaks from another address.
    pub const NOT_THE_MEMBERS_ADDRESS: Name = Name::new("linkedin.not_the_members_address");
    /// The page does not show the member's own account signed in.
    pub const OTHER_ACCOUNT: Name = Name::new("linkedin.other_account");
    /// The approved recipients of a send are not the people the live conversation shows (or none reached the fill).
    pub const RECIPIENTS_NOT_MATCHED: Name = Name::new("linkedin.recipients_not_matched");
    /// A message's words are blank or past the bound; a request to connect that carries words.
    pub const TEXT_NOT_SENDABLE: Name = Name::new("linkedin.text_not_sendable");
    /// A journal row is written only by this pack's own send, and over no row of another act.
    pub const NOT_OWN_JOURNAL: Name = Name::new("linkedin.not_own_journal");
    /// This build sends nothing at LinkedIn: a send and a request to connect are refused before the box is called.
    /// They wait for a press the box binds to the draft's words and recipients (NAMES-GAP[browser-automation]), for
    /// the send built as work over the box's outcomes, one step a try, and for G74.
    pub const SEND_NOT_OFFERED: Name = Name::new("linkedin.send_not_offered");
    /// The look does not show which part of the page is the open conversation (its one `log` row): a pull hands on
    /// nothing, and no row of the page is a participant.
    pub const CONVERSATION_NOT_SHOWN: Name = Name::new("linkedin.conversation_not_shown");
    pub const ERROR_WORDS: &[Name] = &[SESSION_ENDED, NO_SWEEPS, NO_SEAT, UNREADABLE, NO_SUCH_ENTRY, NOT_THE_MEMBERS_ADDRESS, OTHER_ACCOUNT, RECIPIENTS_NOT_MATCHED, TEXT_NOT_SENDABLE, NOT_OWN_JOURNAL, SEND_NOT_OFFERED, CONVERSATION_NOT_SHOWN];
}

/// The purposes of the pack's fingerprints.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A message's id made from the page's text when the page shows none (the old fallback id).
    pub const PAGE_MESSAGE_ID: Purpose = Purpose::new("linkedin.page_message_id");
    /// The fingerprint of a conversation's id, of a message's id and of the words of a send, in a journal row.
    pub const JOURNAL: Purpose = Purpose::new("linkedin.journal");
    pub const ALL: &[Purpose] = &[PAGE_MESSAGE_ID, JOURNAL];
}
