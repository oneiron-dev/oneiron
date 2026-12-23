//! The **trusted contact** pack (`trust`): a person names someone who may be told, in a crisis, that the
//! person is having a hard time, and nothing else: a few fixed words, no transcript, no quote, no topic.
//! Two people agree first (the person names, the contact accepts that exact version as an adult). A notice would
//! rest only on a route to help that `egress-policy` committed about that person (the heard kind `egress.help`):
//! THE SEND IS CLOSED, and its code is not in this crate until every check it needs can be made (NOTES.md, "What
//! the open send must do"). What stays of it are pure rules: [`fixed_words`] and [`send_rules`].
//!
//! Every name the pack declares is a constant here.

mod body;
mod declaration;
pub mod fixed_words;
pub mod forms;
pub mod send_rules;

#[cfg(test)]
mod tests;

pub use body::{TrustBody, relation_key};
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("trust");

/// Its kind: one table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One naming of a contact by a person, with its version and state. No address and no word of any talk.
    pub const RELATION: Name = Name::new("trust.relation");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const NAME: Name = Name::new("trust.name");
    pub const ACCEPT: Name = Name::new("trust.accept");
    pub const END: Name = Name::new("trust.end");
    pub const LIST: Name = Name::new("trust.list");
    /// A READ that refuses: closed until a message can be judged by its ref alone (TRUST-N4).
    pub const PROPOSE: Name = Name::new("trust.propose");
    /// The entry that hears `egress.help` and `people.person`; only the core calls it. It ends the relations of a
    /// party put out of the vault; while the send is closed it stages nothing.
    pub const HEARD: Name = Name::new("trust.heard");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("trust.rows");

/// The names of other packs it leans on, copied from their published names (a pack's crate names no other pack's).
pub mod others {
    use core_pack_api::base::register::Name;
    /// `egress-policy`'s plain table, heard. Key `RowKey::by_id(egress.help, <judged act>)`.
    pub use forms_egress_policy::kinds::HELP as EGRESS_HELP;
    /// The core's kind of a person or an agent, and Memory's kind of a contact: a relation goes with either's erase.
    pub const PERSON: Name = Name::new("people.person");
    pub const CONTACT: Name = Name::new("memory.contact");
    /// The facts of a shown `people.person` entity (`EntityBody.fields`): its kind (`human`, `agent`) and its
    /// standing (`in`, `out`).
    pub const PERSON_KIND: &str = "kind";
    pub const PERSON_STANDING: &str = "standing";
}

/// The words a receipt of this pack ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    /// A route to help about a person with no live relation: nothing staged, nothing leaves.
    pub const NO_LIVE_RELATION: Name = Name::new("trust.no_live_relation");
    /// A route to help about a person with a live relation: the send is closed (NOTES.md, "What the open send must
    /// do"), nothing is staged and nothing leaves.
    pub const SEND_CLOSED: Name = Name::new("trust.send_closed");
    pub const ALL: &[Name] = &[NO_LIVE_RELATION, SEND_CLOSED];
}

/// The words a refusal of this pack ends in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input does not decode as the verb's form, or a stored row does not read as its form.
    pub const UNREADABLE: Name = Name::new("trust.unreadable");
    /// A contact is another person than the one who names them.
    pub const NOT_ANOTHER_PERSON: Name = Name::new("trust.not_another_person");
    /// The contact is no row the caller is shown, or none a contact can be: Memory's contact, or a human person who
    /// is in the vault. One word for both, so that a refusal does not tell which.
    pub const NO_SUCH_CONTACT: Name = Name::new("trust.no_such_contact");
    /// Naming, accepting and ending are a human party's own acts; the Gate proved another writer (an agent, a job).
    pub const NOT_A_HUMAN: Name = Name::new("trust.not_a_human");
    /// A reach was handed in, and no published read binds a `channels.thread` to the contact (NOTES.md).
    pub const REACH_NOT_CHECKED: Name = Name::new("trust.reach_not_checked");
    /// No relation by that key that the caller is a party of, at the call's place.
    pub const NO_SUCH_RELATION: Name = Name::new("trust.no_such_relation");
    /// The acceptance names another version than the one that stands, or the relation ended.
    pub const NOT_THE_NAMING_SHOWN: Name = Name::new("trust.not_the_naming_shown");
    /// A contact says they are an adult; an acceptance without it is refused.
    pub const NOT_AN_ADULT: Name = Name::new("trust.not_an_adult");
    /// Naming, accepting and ending were called by another pack's body: a person agrees by their own call only.
    pub const CALLED_BY_A_BODY: Name = Name::new("trust.called_by_a_body");
    /// A naming again would pass the last version a relation can carry.
    pub const NO_NEXT_VERSION: Name = Name::new("trust.no_next_version");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("trust.no_such_entry");
    /// `trust.propose` is closed: a message is judged by its ref, and no call hands `egress.judge` a ref today.
    pub const PROPOSE_CLOSED: Name = Name::new("trust.propose_closed");
    pub const ALL: &[Name] = &[UNREADABLE, NOT_ANOTHER_PERSON, NO_SUCH_CONTACT, NOT_A_HUMAN, REACH_NOT_CHECKED, NO_SUCH_RELATION, NOT_THE_NAMING_SHOWN, NOT_AN_ADULT, CALLED_BY_A_BODY, NO_NEXT_VERSION, NO_SUCH_ENTRY, PROPOSE_CLOSED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TrustBody {
    TrustBody::new()
}
