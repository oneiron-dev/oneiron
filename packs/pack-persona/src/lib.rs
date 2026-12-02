//! The **persona** pack: it puts a subject into words for one reader. What an agent holds about itself in a
//! world (the standing block), how a person wants to be spoken to (language, register, formality, style), and a
//! card of a person that the person may hand on. It changes how an agent speaks and not what it may read; the words
//! are compiled from claims with sources, and how a claim changes is Memory's rule.
//!
//! Every name the pack declares is a constant here; the forms of its verbs are in [`forms`].

mod body;
mod declaration;
pub mod card;
pub mod expression;
pub mod forms;
pub mod standing;

#[cfg(test)]
mod tests;

pub use body::PersonaBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it. It is also the key of the board's section it fills.
pub const PACK: Name = Name::new("persona");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One thing an agent holds about itself in a world: a claim of Memory's shape about the agent.
    pub const STANDING: Name = Name::new("persona.standing");
    /// Language, register, formality or style of a person, and who said it: a claim of Memory's shape.
    pub const EXPRESSION: Name = Name::new("persona.expression");
    /// A card of one person: a record of Memory's shape, written once.
    pub const SNAPSHOT: Name = Name::new("persona.snapshot");
    /// The entity a claim of this pack is about: one for each person or agent, made from that one's id.
    pub const SUBJECT: Name = Name::new("persona.subject");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const STANDING_PROPOSE: Name = Name::new("persona.standing.propose");
    pub const STANDING_SET: Name = Name::new("persona.standing.set");
    /// A person (an Owner, an Admin) accepts a standing claim that waits.
    pub const STANDING_ACCEPT: Name = Name::new("persona.standing.accept");
    pub const STANDING_COMPILE: Name = Name::new("persona.standing.compile");
    pub const EXPRESSION_SET: Name = Name::new("persona.expression.set");
    pub const EXPRESSION_PROPOSE: Name = Name::new("persona.expression.propose");
    /// The person a proposed value is about accepts it.
    pub const EXPRESSION_ACCEPT: Name = Name::new("persona.expression.accept");
    pub const EXPRESSION_RETRACT: Name = Name::new("persona.expression.retract");
    pub const EXPRESSION_GET: Name = Name::new("persona.expression.get");
    pub const SNAPSHOT_PREVIEW: Name = Name::new("persona.snapshot.preview");
    pub const SNAPSHOT_EXPORT: Name = Name::new("persona.snapshot.export");
    /// Not declared yet: its body is not built (NOTES.md, "What is NOT done").
    pub const SNAPSHOT_EDIT: Name = Name::new("persona.snapshot.edit");
    pub const SNAPSHOT_GET: Name = Name::new("persona.snapshot.get");
    /// The entry that fills the board's section `persona`: how the people in the room want to be spoken to.
    pub const BOARD_SECTION: Name = Name::new("persona.board_section");
}

/// The port it fills, spelt as the offering pack `context-board` publishes it.
pub mod board_port {
    use core_pack_api::base::register::Name;
    pub const PORT: Name = Name::new("board.section");
    pub const FILL: Name = Name::new("board.section.fill");
    pub const SECTION_REQUEST: Name = Name::new("board.form.section_request");
    pub const SECTION_ANSWER: Name = Name::new("board.form.section_answer");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The standing block's name; empty: no block.
    pub const STANDING_NAME: Name = Name::new("persona.standing.name");
    /// The tokens kept for the standing block at the start of a session; 0: no block.
    pub const STANDING_RESERVE: Name = Name::new("persona.standing.reserve");
    /// How many claims a card starts with.
    pub const SNAPSHOT_CLAIMS: Name = Name::new("persona.snapshot.claims");
    /// How many claims of one relation a card starts with.
    pub const SNAPSHOT_PER_RELATION: Name = Name::new("persona.snapshot.per_relation");
    /// Seconds after which a card reads as old: a hint, no expiry.
    pub const SNAPSHOT_STALE_AFTER: Name = Name::new("persona.snapshot.stale_after");
    /// RISKY: claims of the restricted band about an exporting live Owner may enter a card.
    pub const SNAPSHOT_RESTRICTED: Name = Name::new("persona.snapshot.restricted");
    /// RISKY: with `persona.snapshot.restricted` also on, a claim of a band above the restricted one may enter a
    /// live Owner's card. It only narrows: a claim of an unclear band enters under no key.
    pub const SNAPSHOT_TOP_BAND: Name = Name::new("persona.snapshot.top_band");
}

/// The effects its writes reach: Memory's rows of this pack change. Unguarded.
pub const EFFECT_PERSONA_ROWS: Name = Name::new("persona.rows");

/// The words a receipt or a refusal of this pack can carry.
pub mod words {
    use core_pack_api::base::register::Name;
    /// Receipt: the claim landed as a proposal that waits for a person's accept.
    pub const PROPOSED: Name = Name::new("persona.proposed");
    /// Receipt: a card was kept as a copy handed to the caller.
    pub const EXPORTED: Name = Name::new("persona.exported");
    /// A card's stamp is not the stamp of its sources now: make a new preview.
    pub const STALE_STAMP: Name = Name::new("persona.stale_stamp");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("persona.input_unreadable");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("persona.no_such_entry");
    /// A value past the form's own bound (a language tag over 35 bytes, a style over 64, a name over 128).
    pub const VALUE_REFUSED: Name = Name::new("persona.value_refused");
    /// A preference that would hold from a moment after now: this family schedules nothing.
    pub const FROM_LATER: Name = Name::new("persona.from_later");
    /// No claim or card of this pack with that key at the call's place, or one the caller is not shown.
    pub const NO_SUCH_ROW: Name = Name::new("persona.no_such_row");
    /// A card is of a person, and the subject named is not one.
    pub const NOT_A_PERSON: Name = Name::new("persona.not_a_person");
    /// The caller is not the person or agent the row is about, and the act is theirs alone: a standing block is
    /// compiled for its own agent, a preference is stated and a proposed value accepted by the person it is about.
    pub const NOT_THE_SUBJECT: Name = Name::new("persona.not_the_subject");
    /// A card for a contact is not built: no declared read answers that contact's Scope, and a card that says it is
    /// for a contact must be narrowed by it (need CONTACT-SCOPE). Not a bad value: the same card for nobody is built.
    pub const CONTACT_CARD_NOT_BUILT: Name = Name::new("persona.contact_card_not_built");

    pub const RECEIPTS: &[Name] = &[PROPOSED, EXPORTED];
    pub const ERRORS: &[Name] = &[STALE_STAMP, INPUT_UNREADABLE, NO_SUCH_ENTRY, VALUE_REFUSED, FROM_LATER, NO_SUCH_ROW, NOT_A_PERSON, NOT_THE_SUBJECT, CONTACT_CARD_NOT_BUILT];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> PersonaBody {
    PersonaBody::new()
}
