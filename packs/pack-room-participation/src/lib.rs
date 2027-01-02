//! The room pack (`room`): who answers in a room. It hears each new turn of `talk`, works out whom the turn wakes
//! and calls `dispatch.wake`; it keeps the claim line, so that agents answer one after another; and it carries the
//! offer card by which an agent asks to come into a thread. It keeps no list of who takes part, no count and no
//! cooldown; a wake, a claim or a card gives no Scope and no power.
//!
//! Design: the pack design "room-participation" (designed, read, revised); its brief, sections 2, 3 and 6.
//! THE PACK'S OWN GRANT READS EVERY TURN OF THE VAULT: it hears `memory.turn` in every room and private thread. It
//! shows nothing of them and sends nothing; the install's ask says so (`PACK.md`).
//!
//! The pure rules (ported; `PORTED.md` says from where) take plain values and give plain values:
//! [`wake_rule`], [`facet_wake`], [`host_walk`], [`speech_grounds`], [`posture`], [`claim_settle`], [`turns_awaiting_answer`],
//! [`thread_liveness`], [`one_thread`], [`claim_line`], [`card`], [`wake_plan`]. The body reads rows and hands them the
//! values.

mod body;
pub mod card;
pub mod claim_line;
pub mod claim_settle;
mod declaration;
pub mod facet_wake;
pub mod forms;
pub mod host_walk;
pub mod one_thread;
pub mod posture;
pub mod speech_grounds;
pub mod thread_liveness;
pub mod turns_awaiting_answer;
pub mod wake_plan;
pub mod wake_rule;

#[cfg(test)]
mod tests;

pub use body::{RoomBody, StampedTurn, card_id, card_key, stamped_turn};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("room");

/// Its kinds, each a plain table of its own, read by the readers of the rows it is written from.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row of the claim line of a turn: an agent takes the line, or frees it. Never changed; rows meet as a set.
    pub const CLAIM: Name = Name::new("room.claim");
    /// One offer card: an agent asks to come into a thread (or into the room).
    pub const OFFER: Name = Name::new("room.offer");
    /// One person's yes or no on one card and epoch.
    pub const OFFER_ANSWER: Name = Name::new("room.offer_answer");
    /// A member's advisory vote on a room-wide card.
    pub const VOTE: Name = Name::new("room.vote");
}

/// Its verbs. A power is a verb's name: [`verbs::CLAIM`] is the power to hold and free the line ("speak"),
/// [`verbs::OFFER_POST`] the power to post, vote on and withdraw a card, [`verbs::OFFER_ANSWER`] the power to answer
/// and reopen one, [`verbs::WHO`] the power to read (`room.who` and `room.threads`).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const CLAIM: Name = Name::new("room.claim");
    pub const RELEASE: Name = Name::new("room.release");
    pub const OFFER_POST: Name = Name::new("room.offer.post");
    pub const OFFER_ANSWER: Name = Name::new("room.offer.answer");
    pub const OFFER_VOTE: Name = Name::new("room.offer.vote");
    pub const OFFER_REOPEN: Name = Name::new("room.offer.reopen");
    pub const OFFER_WITHDRAW: Name = Name::new("room.offer.withdraw");
    pub const WHO: Name = Name::new("room.who");
    /// Read: the room's threads the caller may read, each with its state, its counts and the project it became.
    pub const THREADS: Name = Name::new("room.threads");
    /// The entry that hears `memory.turn`; only the core calls it.
    pub const HEARD: Name = Name::new("room.heard");
    /// The job armed for one card: it writes "aged out".
    pub const OFFER_AGE: Name = Name::new("room.offer.age");
}

/// Its one hook: before `talk`'s two post verbs, for agents only.
pub const HOOK_GUARD_SPEECH: Name = Name::new("room.guard_speech");

/// Its seven Setting keys, all NORMAL. Three more of the brief (`room.unnamed_wake`, `room.host`, `room.nudge_after`)
/// are declared by the run that reads them, with the roster's read: nothing is declared that no code reads.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// `chime` (default), `asked_only`, `silent`; where two values meet the stricter stands.
    pub const POSTURE: Name = Name::new("room.posture");
    /// `low`, `medium` (default), `high`; refuses nothing by default.
    pub const BAR: Name = Name::new("room.bar");
    /// Wake non-silent agents on unaddressed posts from people or agents. Off by default.
    pub const WATCH_UNNAMED: Name = Name::new("room.watch_unnamed");
    /// Seconds after which a room-wide card with no engagement ages out (default 86400).
    pub const OFFER_IDLE_AFTER: Name = Name::new("room.offer.idle_after");
    /// How many recent turns `room.who` reads for who holds the next answer (not set by default: every one asked).
    pub const WHO_TURNS_MAX: Name = Name::new("room.who.turns_max");
    /// The most threads one page of `room.threads` holds (not set by default: as many as the caller asks for).
    pub const THREADS_PAGE_MAX: Name = Name::new("room.threads.page_max");
    /// The guard of the hook. Off (the default): an agent's post is not skipped for the line.
    pub const CLAIM_BEFORE_SPEAKING: Name = Name::new("room.claim_before_speaking");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("room.rows");

/// The words a receipt of its verbs can end in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const WOKEN: Name = Name::new("room.woken");
    pub const OPEN_GROUND: Name = Name::new("room.open_ground");
    pub const CLAIMED: Name = Name::new("room.claimed");
    pub const RELEASED: Name = Name::new("room.released");
    pub const JOINED: Name = Name::new("room.joined");
    pub const NOT_NOW: Name = Name::new("room.not_now");
    pub const AGED_OUT: Name = Name::new("room.aged_out");
    pub const ALL: &[Name] = &[WOKEN, OPEN_GROUND, CLAIMED, RELEASED, JOINED, NOT_NOW, AGED_OUT];
}

/// The words a refusal of this pack, or a skip of its hook, can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The agent is not part of the thread (or the room) it claims, offers or posts in; or the row a card is written
    /// from is not the trunk turn of the thread the card names.
    pub const NOT_IN_THREAD: Name = Name::new("room.not_in_thread");
    /// The input names another agent than the proved actor of the act: the line and a card are taken, freed, posted
    /// and withdrawn by their own agent alone.
    pub const NOT_THE_ACTOR: Name = Name::new("room.not_the_actor");
    /// The turn names others, and the agent is not named and holds no open task of its thread.
    pub const NOT_ADDRESSED: Name = Name::new("room.not_addressed");
    /// Another agent holds the line of that turn; the text names the holder (hex) after the last space.
    pub const LINE_HELD: Name = Name::new("room.line_held");
    /// The agent's posture there holds it back (`asked_only`, `silent`); the text names the key `room.posture`.
    pub const POSTURE_HOLDS: Name = Name::new("room.posture_holds");
    /// A post lacks `once_for` in the scope of its slot, or a release names a generation the agent does not hold.
    pub const SLOT_SCOPE: Name = Name::new("room.slot_scope");
    /// No card with that id is shown at this place.
    pub const NO_SUCH_CARD: Name = Name::new("room.no_such_card");
    /// The card is not open at that epoch (answered, aged out, withdrawn, or a newer epoch stands).
    pub const CARD_NOT_OPEN: Name = Name::new("room.card_not_open");
    /// A list or a number in the input is over the bound of the form or, for the rows of a page, zero; or a deadline is
    /// not a future moment on a room-wide card; the text names the bound.
    pub const OVER_BOUND: Name = Name::new("room.over_bound");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("room.input_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("room.no_such_entry");
    pub const ALL: &[Name] = &[NOT_IN_THREAD, NOT_THE_ACTOR, NOT_ADDRESSED, LINE_HELD, POSTURE_HOLDS, SLOT_SCOPE, NO_SUCH_CARD, CARD_NOT_OPEN, OVER_BOUND, INPUT_UNREADABLE, NO_SUCH_ENTRY];
}

/// The names of other packs this pack leans on, spelt again (a pack's crate names no other pack's crate).
pub mod leans_on {
    use core_pack_api::base::register::Name;
    /// `talk`'s two post verbs the hook guards. NAMES[talk]
    pub const TALK_TURN_POST: Name = Name::new("talk.turn.post");
    pub const TALK_STREAM_BEGIN: Name = Name::new("talk.stream.begin");
    /// `talk`'s read of a room's threads (links and moments, no text), and the power it is under. NAMES[talk]
    pub const TALK_READ_THREADS: Name = Name::new("talk.read.threads");
    pub const TALK_READ_ROOM: Name = Name::new("talk.read.room");
    /// `talk`'s read of the facets its turns name, under the same power. NAMES[talk]
    pub const TALK_READ_TURN_FACETS: Name = Name::new("talk.read.turn_facets");
    /// `talk`'s key of how long a thread stays fresh, read by its published name and never declared here. NAMES[talk]
    pub const TALK_THREAD_FRESH_FOR: Name = Name::new("talk.thread.fresh_for");
    /// `tasks`' read of the tasks at the call's place: who holds an open task of a thread. NAMES[tasks]
    pub const TASKS_LIST: Name = Name::new("tasks.list");
    /// `tasks`' read of the tasks made from a thread or a message, under the power `tasks.list`. NAMES[tasks]
    pub const TASKS_BY_ORIGIN: Name = Name::new("tasks.by_origin");
    /// The Gate's word for a verb that no installed pack declares. NAMES[core-gate]
    pub const NO_SUCH_VERB: Name = Name::new("gate.no_such_verb");
    /// `agent-dispatch`'s wake. NAMES[agent-dispatch]
    pub const DISPATCH_WAKE: Name = Name::new("dispatch.wake");
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> RoomBody {
    RoomBody::new()
}
