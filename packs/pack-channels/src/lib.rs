//! The **channels** pack: the form of an exchange with people over a service the vault does not run.
//!
//! The one decision it hides: what a platform is to the vault. A platform is a pack that fills the port
//! [`port::PLATFORM`]; this pack holds what every platform shares: one vocabulary for a send that goes out
//! ([`verbs::SEND`]), one form for an event that comes in (it lands once, [`verbs::LAND`]), the row of each send with
//! its state ([`kinds::DELIVERY`]) and the reaction a platform mirrors, an entry of the one kind every reaction is of
//! ([`kinds::REACTION`]). A new platform changes no line here.
//!
//! A host adds the pack with two calls: [`declaration`] and [`body`]. The pack holds no client, no socket and no
//! login: the platform pack owns its wire, and this pack learns what became of a send from the filler's answer.
//!
//! Built so far: the binding of a thread, the send with its delivery row and the look-up of its outcome, and the
//! reads of threads and deliveries. A send leaves in its own act or is held by the Gate: nothing waits in a row of
//! this pack to be released (undo send is the core's one window, request CHAN-R2). The names of what is not built yet (the landing of
//! an event, the pull job, the reaction and their keys) stand here because other packs build against them; the
//! declaration holds only what the body does.
//!
//! Where to look: [`kinds`], [`verbs`], [`keys`], [`port`] and [`words`] are every name the pack declares;
//! `declaration.rs` is the declaration item by item; `forms.rs` is every form, the port's first; `body/` is one
//! module per group of verbs; the pure rules (a stop word, an address, the vocabulary, a reaction's chain) are
//! modules of their own.

mod body;
mod declaration;
pub mod event_check;
pub mod forms;
pub mod reaction_chain;
pub mod reaction_mirror;
pub mod reaction_read;
pub mod stop_word;
pub mod vocabulary;

#[cfg(test)]
mod tests;

pub use body::ChannelsBody;
pub use declaration::{declaration, defaults};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("channels");

/// The compiled body of the pack.
pub fn body() -> ChannelsBody {
    ChannelsBody::new()
}

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One event that came in: the platform, the platform's own id of it, the identity that received it, its sort
    /// and the turn it became. A record of Memory's.
    pub const EVENT: Name = Name::new("channels.event");
    /// One thread of an exchange with contacts outside, at a place: a record of Memory's with no words and no
    /// field. What it is bound to, and the contacts of that destination, is its [`BINDING`] row.
    pub const THREAD: Name = Name::new("channels.thread");
    /// What a thread is bound to: the platform and the platform's own id of the conversation. A row of the pack's
    /// own table under the thread's stored id (`<id>/binding`): it changes in place and goes with the thread's erase.
    pub const BINDING: Name = Name::new("channels.binding");
    /// The table of [`BINDING`].
    pub const TABLE_BINDING: Name = Name::new("channels.binding");
    /// A mark on a turn, put or taken back: one entry of the chain of a turn, a reactor and a mark. NOT this pack's:
    /// the claim kind `pack-talk` declares, whether the mark was put in the room or mirrored from a platform (one
    /// kind, one list). This pack declares none of its own beside it.
    // NAMES[talk]: the kind `talk.reaction`; its name is spelled here because no pack names another pack's crate.
    pub const REACTION: Name = Name::new("talk.reaction");
    /// One send: its turn, its thread, its identity, its state and the service's id of the message. A row of the
    /// pack's own table that names its turn as a source, so the turn's readers read it and the turn's erase takes it.
    pub const DELIVERY: Name = Name::new("channels.delivery");
    /// The table of [`DELIVERY`].
    pub const TABLE_DELIVERY: Name = Name::new("channels.delivery");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// One word of the vocabulary about one turn goes out into one thread.
    pub const SEND: Name = Name::new("channels.send");
    /// One event from outside lands, once for the platform's own id of it. Not built yet.
    // NAMES[talk]: a landed message is posted as the contact's turn with `talk.turn.post`.
    // NAMES[agent-dispatch]: and wakes the thread's agent with `dispatch.wake`, in the same batch.
    pub const LAND: Name = Name::new("channels.land");
    /// Asks the platform what became of one send whose outcome is not known, by the send's key, and writes what
    /// it answers on the delivery. A LOOK-UP JOB, declared as what it is: armed for one delivery and run under the
    /// pack's own Grant; a holder of its power may also call it by hand. It sends nothing and takes no outcome from
    /// its caller.
    pub const LOOK_UP: Name = Name::new("channels.look_up");
    /// The entry ONLY THE CORE calls, with the outcome of a send, in the commit of that outcome. NOT BUILT AND NOT
    /// DECLARED: the outcome of a request is told to the pack that owns the wire (the platform pack), and the core
    /// has no way to tell it on to the pack that offers the port (request CHAN-R7). Until then the delivery learns
    /// its outcome through [`LOOK_UP`].
    pub const SETTLE: Name = Name::new("channels.settle");
    /// Binds one outside conversation to a new thread at the place of the call; binds a thread again; unbinds it.
    pub const THREAD_BIND: Name = Name::new("channels.thread.bind");
    /// Threads, deliveries, events, the reactions of a turn, and what a platform carries.
    pub const READ: Name = Name::new("channels.read");
}

/// The names of the pack `identity` (the crate `pack-channel-identity`) that this pack calls: who speaks in a thread
/// is that pack's answer, never data a binder wrote.
// NAMES[channel-identity]: built against section 2 of its brief; its names file is not published yet. The real
// selector (the thread's passport first, then the rule rows) is not built; the tests answer with a stand-in.
pub mod identity {
    use core_pack_api::base::register::Name;
    /// Which address speaks here: input [`crate::forms::SelectArgs`], answer [`crate::forms::Selected`]. A read;
    /// its place is the frame's (the thread's own place).
    pub const SELECT: Name = Name::new("identity.select");
}

/// The job that asks every platform that does not push for what is new. It is also a verb of this name.
pub const JOB_PULL: Name = Name::new("channels.pull");

/// Its effects. None is guarded: the guard before a send is Check-in's class of the send verb.
pub mod effects {
    use core_pack_api::base::register::Name;
    pub const SEND: Name = Name::new("channels.send_out");
    pub const DELIVERY_ROWS: Name = Name::new("channels.delivery_rows");
    pub const EVENT_ROWS: Name = Name::new("channels.event_rows");
    pub const THREAD_ROWS: Name = Name::new("channels.thread_rows");
}

/// The port a platform pack fills, and its six operations. Every one answers inside the vault, while this pack's
/// body runs: the platform pack owns its own wire and its own table of outside requests.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const PLATFORM: Name = Name::new("channels.platform");
    /// What the platform carries: request nothing, answer [`crate::forms::Described`].
    pub const DESCRIBE: Name = Name::new("channels.platform.describe");
    /// One word, framed as the platform's own request and handed to the platform's wire: request
    /// [`crate::forms::EncodeRequest`], answer [`crate::forms::Encoded`] (what became of it, as far as it is known).
    pub const ENCODE: Name = Name::new("channels.platform.encode");
    /// The platform's own bytes read as events: request [`crate::forms::DecodeRequest`], answer
    /// [`crate::forms::Decoded`].
    pub const DECODE: Name = Name::new("channels.platform.decode");
    /// Whether pushed bytes prove their sender: request [`crate::forms::SenderCheckRequest`], answer
    /// [`crate::forms::SenderChecked`].
    pub const SENDER_CHECK: Name = Name::new("channels.platform.sender_check");
    /// What is new for one identity since a cursor: request [`crate::forms::PullRequest`], answer
    /// [`crate::forms::Pulled`].
    pub const PULL_PLAN: Name = Name::new("channels.platform.pull_plan");
    /// What became of one send, by its key: request [`crate::forms::LookupRequest`], answer
    /// [`crate::forms::LookedUp`].
    pub const LOOKUP: Name = Name::new("channels.platform.lookup");
}

/// Its Setting keys. Every number the old code held as a constant is one of these, with that number as its default.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The cadence of the pull job.
    pub const PULL_EVERY: Name = Name::new("channels.pull.every");
    /// Whether an ask pushed to a platform may be answered there. Off: it is answered on a machine of the vault.
    /// RISKY: an account at a platform proves the account, not the person.
    pub const ASK_ANSWER_OVER_PLATFORM: Name = Name::new("channels.ask.answer_over_platform");
    /// The words that, alone in a message, are an opt-out.
    pub const STOP_WORDS: Name = Name::new("channels.stop.words");
    /// The seconds a reaction's own time may run ahead of or behind the time of the act.
    pub const REACTION_CLOCK_SKEW: Name = Name::new("channels.reaction.clock_skew");
    /// The weight of a reaction as evidence, per mille.
    pub const REACTION_WEIGHT: Name = Name::new("channels.reaction.weight");
    /// The milliseconds after which a send with no known outcome is looked up at its platform.
    pub const LOOKUP_AFTER_MS: Name = Name::new("channels.lookup.after_ms");
    /// After how long a delivery that waits for a person's answer is looked up again.
    pub const LOOKUP_HELD_AFTER_MS: Name = Name::new("channels.lookup.held_after_ms");
}

/// The words its refusals end in, and the one word a done act's receipt ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The receipt of the act that wrote a delivery `delivered` ends in this word: the platform's answer named
    /// the service's id of the message. The act of a send, or of the look-up that learned it later.
    pub const DELIVERED_TO_CHANNEL: Name = Name::new("channels.delivered_to_channel");
    /// The thread's platform is not installed or is switched off.
    pub const NO_PLATFORM: Name = Name::new("channels.no_platform");
    /// The platform does not carry the word; the refusal lists the words it carries.
    pub const WORD_NOT_CARRIED: Name = Name::new("channels.word_not_carried");
    /// No identity speaks in the thread: `identity.select` answered none, or its pack is not installed.
    pub const NO_IDENTITY: Name = Name::new("channels.no_identity");
    /// The thread named is bound to no outside conversation the caller is shown.
    pub const NOT_BOUND: Name = Name::new("channels.not_bound");
    /// The turn named is not there, or the caller is not shown it.
    pub const NO_SUCH_TURN: Name = Name::new("channels.no_such_turn");
    /// The turn named has, by Memory's rules, fewer readers than its thread's place: it is kept at a narrower place
    /// than the thread's own, or at a higher level than a row with no stamp has (restricted, sealed), or it was
    /// written from a row that is not a record at the thread's own place at such a level. A send is judged for its
    /// caller until the Gate judges the audience a send reaches (request CHAN-R4); until then such a turn is not sent.
    pub const NARROWER_TURN: Name = Name::new("channels.narrower_turn");
    /// The delivery named is not there, or the caller is not shown it.
    pub const NO_SUCH_DELIVERY: Name = Name::new("channels.no_such_delivery");
    /// A reaction dated outside `channels.reaction.clock_skew` of the act's moment. Declared with the reaction.
    pub const REACTION_OUT_OF_SKEW: Name = Name::new("channels.reaction_out_of_skew");
    /// The word is about an earlier message and names none; or it names one, or a mark, and carries none.
    pub const NO_TARGET: Name = Name::new("channels.no_target");
    /// The message a word is about was delivered under another route than the thread's binding as it reads now
    /// (the thread was bound again, or another account speaks in it): nothing is sent.
    pub const TARGET_ELSEWHERE: Name = Name::new("channels.target_elsewhere");
    /// The platform says the word costs money for each send; a send of it waits for the core's hold of a quote.
    pub const METERED_WORD: Name = Name::new("channels.metered_word");
    /// A bind to a destination the thread is not bound to now names no contact of that destination.
    pub const NO_CONTACTS: Name = Name::new("channels.no_contacts");
    /// The recipients the send's frame names are not exactly the thread's contacts.
    pub const RECIPIENTS_DIFFER: Name = Name::new("channels.recipients_differ");
    /// An input, a row or a filler's answer does not read as its form.
    pub const UNREADABLE: Name = Name::new("channels.unreadable");
    /// The pack has no verb of that name.
    pub const NO_SUCH_ENTRY: Name = Name::new("channels.no_such_entry");
    /// The words the declaration names: every one is a word some code of the body ends in.
    pub const ERROR_WORDS: &[Name] = &[NO_PLATFORM, NO_IDENTITY, WORD_NOT_CARRIED, NOT_BOUND, NO_SUCH_TURN, NARROWER_TURN, NO_SUCH_DELIVERY, NO_TARGET, TARGET_ELSEWHERE, METERED_WORD, NO_CONTACTS, RECIPIENTS_DIFFER, UNREADABLE, NO_SUCH_ENTRY];

}

/// The purposes of its fingerprints.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The key of an event: the platform and the platform's own id of the event, so a push and a pull of one
    /// event land once.
    pub const EVENT_KEY: Purpose = Purpose::new("channels.event_key");
    /// The key of a thread: the platform and the platform's own id of the conversation.
    pub const THREAD_KEY: Purpose = Purpose::new("channels.thread_key");
    /// The two fingerprints a delivery's key starts with: of its turn's key and of its thread's key.
    pub const DELIVERY_KEY: Purpose = Purpose::new("channels.delivery_key");
    /// The purposes the declaration names today: the event's key comes with the landing of events.
    pub const ALL: &[Purpose] = &[THREAD_KEY, DELIVERY_KEY];
}
