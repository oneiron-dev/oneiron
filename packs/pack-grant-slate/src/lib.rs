//! The **Grant slate** pack (`slate`): an actor arrives with a description of itself (a tool server with its
//! tools, a foreign agent with its card, a pack with the powers it asks, one of our own agents with its charter).
//! This pack drafts the rows that bound it from that description and from the Owner's earlier answers, keeps them
//! as one slate for one yes, and after a drift proposes again only what widened. A draft grants nothing: the
//! Grant, the mode rows, the Setting values and the lines are the core's writes under the proof of the person who
//! says yes (need G6; see `NOTES.md`).
//!
//! Pure parts: [`draft`] (the drafter by rule), [`charter`] (the grammar of a charter and its two hashes),
//! [`delta`] (the delta after a drift), [`record`] (a slate's words as plain lines). The body ([`body`]) reads and
//! writes the slate's rows.

pub mod body;
pub mod charter;
mod declaration;
pub mod delta;
pub mod draft;
pub mod forms;
pub mod record;

#[cfg(test)]
mod tests;

pub use body::SlateBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("slate");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// The words of one slate (the names of an actor's things, its powers, the reasons of the rows): a record of
    /// Memory's, which an erase reaches with this pack switched off.
    pub const DESCRIPTION: Name = Name::new("slate.description");
    /// One slate: ids, both hashes, the modes, the state, and no word. A table of its own, keyed
    /// `<the id of its description's record>/slate` and erased with that record.
    pub const SLATE: Name = Name::new("slate.slate");
    pub const TABLE_SLATE: Name = Name::new("slate.slate");
    /// The charter of one of our own agents: an Entity whose document is the text; its compiled rows and
    /// hashes sit in the table [`CHARTER_ROWS`], keyed under the entity's id (`/rows`: in force; `/staged`: a proposal),
    /// erased with it.
    pub const CHARTER: Name = Name::new("slate.charter");
    pub const CHARTER_ROWS: Name = Name::new("slate.charter_rows");
    pub const TABLE_CHARTER_ROWS: Name = Name::new("slate.charter_rows");
    /// The core's kind of a person of the vault, a human or an agent: a charter and a slate about one go with its erase.
    pub const PERSON: Name = Name::new("people.person");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const DRAFT: Name = Name::new("slate.draft");
    pub const EDIT: Name = Name::new("slate.edit");
    pub const DISCARD: Name = Name::new("slate.discard");
    pub const ACCEPT: Name = Name::new("slate.accept");
    pub const DIFF: Name = Name::new("slate.diff");
    pub const CHARTER_COMPILE: Name = Name::new("slate.charter.compile");
    pub const READ: Name = Name::new("slate.read");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The mode the drafter proposes where no rule says more. NORMAL.
    pub const DEFAULT_MODE: Name = Name::new("slate.default_mode");
    /// Whether the drafter may propose "always allow" (never ask). RISKY.
    pub const OFFER_NEVER_ASK: Name = Name::new("slate.offer_never_ask");
    /// On how many actors an earlier answer must stand before it shapes a draft. NORMAL.
    pub const RULINGS_MIN_ACTORS: Name = Name::new("slate.rulings.min_actors");
    /// The class of data a row about a private class starts at. RISKY.
    pub const PRIVATE_CLASS_CEILING: Name = Name::new("slate.private_class.ceiling");
}

/// The effect its writes reach: the slate's own rows. Unguarded.
pub const EFFECT_SLATE_ROWS: Name = Name::new("slate.slate_rows");

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input does not decode as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("slate.input_unreadable");
    /// The description or the rows named in the call are not the slate's as stored (FIX 988, FIX 9304), or the
    /// slate's words as they read now are not the ones its stored hashes bind (the slate is broken).
    pub const HASH_DIFFERS: Name = Name::new("slate.hash_differs");
    /// No slate (or charter) with that id at the call's place, or none the caller is shown.
    pub const NO_SUCH_SLATE: Name = Name::new("slate.no_such_slate");
    /// The slate is not in the state the verb needs (accept, edit and discard need `drafted`; diff needs `accepted`).
    pub const NOT_DRAFTED: Name = Name::new("slate.not_drafted");
    pub const NOT_ACCEPTED: Name = Name::new("slate.not_accepted");
    /// A diff names a base that is not the newest accepted slate of the actor at the place.
    pub const NOT_NEWEST: Name = Name::new("slate.not_newest");
    /// The verb needs the slate's words and their record is not at hand (archived, or not shown to the caller).
    pub const WORDS_NOT_AT_HAND: Name = Name::new("slate.words_not_at_hand");
    /// The caller is the actor the slate bounds, or the agent or pack that proposed it: nobody accepts a slate that
    /// widens their own reach (SLATE-I8).
    pub const OWN_REACH: Name = Name::new("slate.own_reach");
    /// A description, an edit or a charter passes a ceiling of the form (the bound is in the form's docs).
    pub const TOO_LARGE: Name = Name::new("slate.too_large");
    /// Two things of one description share a name.
    pub const DUPLICATE_THING: Name = Name::new("slate.duplicate_thing");
    /// A tool server's description names no thing.
    pub const NO_THING: Name = Name::new("slate.no_thing");
    /// An edit names a thing the slate has no row for.
    pub const NO_SUCH_ROW: Name = Name::new("slate.no_such_row");
    /// A line of a charter's text is outside the grammar.
    pub const CHARTER_UNREADABLE: Name = Name::new("slate.charter_unreadable");
    /// The body was called by a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("slate.no_such_entry");
    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        HASH_DIFFERS,
        NO_SUCH_SLATE,
        NOT_DRAFTED,
        NOT_ACCEPTED,
        NOT_NEWEST,
        WORDS_NOT_AT_HAND,
        OWN_REACH,
        TOO_LARGE,
        DUPLICATE_THING,
        NO_THING,
        NO_SUCH_ROW,
        CHARTER_UNREADABLE,
        NO_SUCH_ENTRY,
    ];
}

/// The words a done act's receipt ends in: what the act did.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const DRAFTED: Name = Name::new("slate.drafted");
    pub const EDITED: Name = Name::new("slate.edited");
    pub const ACCEPTED: Name = Name::new("slate.accepted");
    /// A diff that asks nothing again and dropped nothing: it stands under the yes already given.
    pub const CARRIED: Name = Name::new("slate.carried");
    /// A diff whose new slate waits for a yes.
    pub const ASKED_AGAIN: Name = Name::new("slate.asked_again");
    /// A diff that asks nothing again and dropped at least one thing.
    pub const DROPPED: Name = Name::new("slate.dropped");
    pub const COMPILED: Name = Name::new("slate.compiled");
    pub const ALL: &[Name] = &[DRAFTED, EDITED, ACCEPTED, CARRIED, ASKED_AGAIN, DROPPED, COMPILED];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> SlateBody {
    SlateBody::new()
}
