//! The **companion's care** pack (`care`): what a person's profile is, as data. A profile is a reading of what one
//! person is like, in one facet and one world, in three lengths, made from that person's claims; the person switches
//! it with their own key. The pack has no body: no verb, no job, no hook. The Dreamer makes the profile (its night
//! recipe writes the kind through the core's Memory verbs) and reads the six keys; this pack is their home.
//!
//! A host adds it with [`declaration`] alone: a pack with no body brings no code.

mod declaration;

#[cfg(test)]
mod tests;

pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("care");

/// Its one kind of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A person's profile: an entity of Memory's (table `memory.entity`) whose document is the long reading.
    pub const PROFILE: Name = Name::new("care.profile");
}

/// The names of the fields of a profile's entity (`NewEntity::fields`, text values). The document is the long
/// reading, a derived one (never `Source::UserStated`).
///
/// THE RULE FOR THE WRITER (proved through the base host): the writer cites the claims about the person that it read
/// in `written_from`, on the entity and on its document, at any place. Then the erase of a cited claim leaves the
/// profile read by no one, the Owner included; the erase of the person takes it, at the vault's place or at a content
/// place (the person's erase takes every claim about them as its parts, and every row derived from those claims);
/// a reader not shown one of the sources reads no profile. A profile that cites no claim about the person (the
/// `person` field alone) outlives the person's erase. Citing the person's row (Memory's entity under the person's id)
/// adds nothing to the erase, and away from the vault's place it hides the profile from every reader: the writer does
/// not cite it. No writer is switched on before G82: until then the place's readers, the Owner included, read a
/// profile whose sources they are shown.
pub mod fields {
    /// The stored id of the person the profile reads, as text.
    pub const PERSON: &str = "person";
    /// The facet the profile reads.
    pub const FACET: &str = "facet";
    /// The world the profile reads; empty for the base world.
    pub const WORLD: &str = "world";
    /// The shortest reading, cut from the document (at most `care.profile.size.compact` tokens).
    pub const COMPACT: &str = "compact";
    /// The middle reading, cut from the document (at most `care.profile.size.text` tokens).
    pub const TEXT: &str = "text";
    /// The one set of scores, in the form the Dreamer's recipe writes.
    pub const SCORES: &str = "scores";
    /// How sure the reading is: a whole number from 0 to 1000 (thousandths), as text.
    pub const SURENESS: &str = "sureness";
    /// `fresh` or `stale` ([`states`]).
    pub const STATE: &str = "state";
    /// Why a stale profile is stale, in one line; absent when fresh.
    pub const STALE_REASON: &str = "stale_reason";

    /// The values of [`STATE`].
    pub mod states {
        pub const FRESH: &str = "fresh";
        pub const STALE: &str = "stale";
    }
}

/// Its Setting keys: the person's own switch and the five values the Dreamer's recipe reads.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Whether a profile is made for a person; at that person's own place.
    pub const ON: Name = Name::new("care.profile.on");
    /// After how many milliseconds a profile whose sources moved is made again. A reader treats a value at or below 0
    /// as the default (one day): the core takes no lower bound on a pack's key.
    pub const EVERY: Name = Name::new("care.profile.every");
    /// The number of claims at which the sureness of a reading stops rising; no cap on what a reading cites. A reader
    /// treats a value at or below 0 as the default.
    pub const DENSE_AT: Name = Name::new("care.profile.dense_at");
    /// The size of the compact reading in tokens. A reader treats a value at or below 0 as the default.
    pub const SIZE_COMPACT: Name = Name::new("care.profile.size.compact");
    /// The size of the text reading in tokens. A reader treats a value at or below 0 as the default.
    pub const SIZE_TEXT: Name = Name::new("care.profile.size.text");
    /// The size of the narrative reading (the document) in tokens. A reader treats a value at or below 0 as the
    /// default.
    pub const SIZE_NARRATIVE: Name = Name::new("care.profile.size.narrative");
}
