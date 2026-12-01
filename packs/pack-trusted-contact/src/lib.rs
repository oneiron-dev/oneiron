//! The **trusted contact** pack (`trust`): a person names someone who may be told, in a crisis, that the
//! person is having a hard time, and nothing else: a few fixed words, no transcript, no quote, no topic.
//! Two people agree first (the person names, the contact accepts that exact version as an adult); a notice
//! rests only on a route to help that `egress-policy` committed about that person (the heard kind
//! `egress.help`), and goes after that person's own yes, or at once where the person gave this pack the
//! Grant "just tell" and the tier is imminent.
//!
//! Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod fixed_words;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::{TrustBody, notice_key, notice_state_of, relation_key};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("trust");

/// Its kinds, each in a table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One naming of a contact by a person, with its version and state. No address and no word of any talk.
    pub const RELATION: Name = Name::new("trust.relation");
    /// One notice: refs and a state, no text. Read by the readers of its sources (the `egress.help` row and the
    /// relation); erased with either.
    pub const NOTICE: Name = Name::new("trust.notice");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const NAME: Name = Name::new("trust.name");
    pub const ACCEPT: Name = Name::new("trust.accept");
    pub const END: Name = Name::new("trust.end");
    pub const LIST: Name = Name::new("trust.list");
    pub const PROPOSE: Name = Name::new("trust.propose");
    /// The send of one notice: a job armed for one notice row, the pack's own act; never a caller's.
    pub const NOTIFY: Name = Name::new("trust.notify");
    /// The entry that hears `egress.help`: it stages notices and arms [`NOTIFY`]; only the core calls it.
    pub const HEARD: Name = Name::new("trust.heard");
    /// A job armed for one notice whose send has no proved outcome yet: it reads the delivery again.
    pub const SETTLE: Name = Name::new("trust.settle");
}

/// Its one Setting key.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Seconds: the least wait before a notice proved not delivered is tried again (old
    /// `crates/oneiron/src/outbound/retry_edge.rs`: 60).
    pub const RETRY_AFTER: Name = Name::new("trust.retry.after");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("trust.rows");

/// The names of other packs it leans on, copied from their published names (a pack's crate names no other pack's).
pub mod others {
    use core_pack_api::base::register::Name;
    /// `egress-policy`'s plain table, heard. Key `RowKey::by_id(egress.help, <judged act>)`.
    pub const EGRESS_HELP: Name = Name::new("egress.help");
    pub const EGRESS_JUDGE: Name = Name::new("egress.judge");
    // NAMES[egress-policy]: announced by its lead (input the help row's key, output `HelpRow`), not yet published.
    pub const EGRESS_HELP_READ: Name = Name::new("egress.help.read");
    /// `channels`' read verb (`ReadArgs::Deliveries { turn }`).
    pub const CHANNELS_READ: Name = Name::new("channels.read");
    /// `channels`' send verb; `PlaceFrom::Input` (the thread's place).
    pub const CHANNELS_SEND: Name = Name::new("channels.send");
    /// `channels`' plain table of deliveries, key `RowKey::by_id(channels.delivery, <act id of the send>)`.
    pub const CHANNELS_DELIVERY: Name = Name::new("channels.delivery");
    pub const PERSONA_EXPRESSION_GET: Name = Name::new("persona.expression.get");
    // NAMES[talk]: `talk` has published no names; the verb and its power are spelt from `briefs/talk.md`, section 2.
    pub const TALK_TURN_POST: Name = Name::new("talk.turn.post");
}

/// The words a receipt of this pack ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    /// A notice is staged and its send waits for the person's yes (the Gate's ask).
    pub const ASKED: Name = Name::new("trust.asked");
    /// The channel's outcome proved the notice delivered.
    pub const NOTIFIED: Name = Name::new("trust.notified");
    /// The notice was withdrawn before it left: the relation ended or changed, or the give was taken back.
    pub const WITHDRAWN: Name = Name::new("trust.withdrawn");
    /// A route to help about a person with no live relation: nothing staged, nothing leaves.
    pub const NO_LIVE_RELATION: Name = Name::new("trust.no_live_relation");
    pub const ALL: &[Name] = &[ASKED, NOTIFIED, WITHDRAWN, NO_LIVE_RELATION];
}

/// The words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input does not decode as the verb's form, or a stored row does not read as its form.
    pub const UNREADABLE: Name = Name::new("trust.unreadable");
    /// A contact is another person than the one who names them.
    pub const NOT_ANOTHER_PERSON: Name = Name::new("trust.not_another_person");
    /// No relation by that key that the caller is a party of, at the call's place.
    pub const NO_SUCH_RELATION: Name = Name::new("trust.no_such_relation");
    /// The acceptance names another version than the one that stands, or the relation ended.
    pub const NOT_THE_NAMING_SHOWN: Name = Name::new("trust.not_the_naming_shown");
    /// A contact says they are an adult; an acceptance without it is refused.
    pub const NOT_AN_ADULT: Name = Name::new("trust.not_an_adult");
    /// `trust.notify` and `trust.settle` are the pack's own acts; a call by a person, an agent or a pack is refused.
    pub const NOT_OWN_ACT: Name = Name::new("trust.not_own_act");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("trust.no_such_entry");
    /// A nested verb answered in a form this pack cannot read.
    pub const ANSWER_UNREADABLE: Name = Name::new("trust.answer_unreadable");
    pub const ALL: &[Name] = &[UNREADABLE, NOT_ANOTHER_PERSON, NO_SUCH_RELATION, NOT_THE_NAMING_SHOWN, NOT_AN_ADULT, NOT_OWN_ACT, NO_SUCH_ENTRY, ANSWER_UNREADABLE];
}

/// The purposes of the ids the pack makes.
pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// A relation's id: the person and the contact (one relation for each pair; a new naming is its next version).
    pub const RELATION: Purpose = Purpose::new("trust.relation");
    /// A notice's id: the `egress.help` row it rests on and the relation.
    pub const NOTICE: Purpose = Purpose::new("trust.notice");
    pub const ALL: &[Purpose] = &[RELATION, NOTICE];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TrustBody {
    TrustBody::new()
}
