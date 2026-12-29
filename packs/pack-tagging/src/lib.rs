//! The **tag** pack: what a tagger observes in a turn of talk, kept as the one current observation of that
//! turn with the identity of what made it. It writes no claim, no entity and no edge, and the write of a turn
//! does not wait for it.
//!
//! A host adds the pack with [`declaration()`], [`body()`] and [`forms()`]. Every name it declares
//! is a constant of this file; the forms other packs read and call with are in [`mod@forms`].

mod body;
pub mod check;
mod declaration;
pub mod forms;
pub mod input;
pub mod slot;
pub mod talk;

#[cfg(test)]
mod tests;

pub use body::TagBody;
pub use declaration::{declaration, declaration_beside_keeper};

use core_pack_api::FormWalker;
use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("tag");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One observation of a turn: a derived Record of Memory's, in Memory's record table, so that other packs
    /// HEAR it. Its text is the observation ([`crate::forms::Observation`], as JSON); its field `turn` is the key
    /// of its turn, in hex. Read it through `tag.read`. One is CURRENT for a turn; the one it replaced is archived
    /// in the same commit.
    pub const OBSERVATION: Name = Name::new("tag.observation");
    /// Which observation is the current one of a turn: a plain row of the pack's own, keyed by the turn's key
    /// bytes. A key and, for a turn of the keeper's, how many observations it has had: that number names the
    /// next one ([`crate::forms::observation_key`]).
    pub const CURRENT: Name = Name::new("tag.current");
    /// The row an arming of `tag.pay` is about: one per turn that waits for a reading. Ids and moments only.
    pub const ARMED: Name = Name::new("tag.armed");
    /// A turn the pack's own job passes over: it was read and shows no text, or a person called `tag.forget` for
    /// it. A key and a state: it goes with its turn, and it is dropped when the turn is written again or a
    /// person's `tag.turn` saves an observation of it.
    pub const PASSED_OVER: Name = Name::new("tag.passed_over");
}

/// Its verbs. Each is also the power a caller needs.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read: the observations of the turns asked for ([`crate::forms::ReadArgs`] to [`crate::forms::ReadOutput`]).
    pub const READ: Name = Name::new("tag.read");
    /// Read: which turns are armed on this machine ([`crate::forms::StatusArgs`] to [`crate::forms::StatusOutput`]).
    pub const STATUS: Name = Name::new("tag.status");
    /// The entry that hears turns: only the core calls it.
    pub const MARK: Name = Name::new("tag.mark");
    /// The job fired for one turn; also a verb.
    pub const PAY: Name = Name::new("tag.pay");
    /// The job that arms what is missing or was made by an older tagger; also a verb.
    pub const REMARK: Name = Name::new("tag.remark");
    /// A person: tag this turn now ([`crate::forms::TurnArgs`] to [`crate::forms::TurnOutput`]).
    pub const TURN: Name = Name::new("tag.turn");
    /// A person: drop a turn's observation and disarm it.
    pub const FORGET: Name = Name::new("tag.forget");
}

/// Its Setting keys. Every one is NORMAL.
pub mod keys {
    use core_pack_api::base::register::Name;
    pub const ON: Name = Name::new("tag.on");
    pub const LABELS: Name = Name::new("tag.labels");
    pub const RELATIONS: Name = Name::new("tag.relations");
    pub const CONTEXT: Name = Name::new("tag.context");
    pub const CONTEXT_MESSAGES_PER_TURN: Name = Name::new("tag.context.messages_per_turn");
    pub const LABEL_MAX_BYTES: Name = Name::new("tag.label.max_bytes");
    pub const AGAIN_AFTER: Name = Name::new("tag.again_after");
    pub const REMARK_EVERY: Name = Name::new("tag.remark.every");
    pub const REMARK_TURNS_PER_RUN: Name = Name::new("tag.remark.turns_per_run");
}

/// The one effect its writes reach: its own rows change. Unguarded.
pub const EFFECT_OBSERVATION_ROWS: Name = Name::new("tag.observation_rows");

/// The words an act of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The tagger's answer failed the check of its structure; nothing was saved.
    pub const OUTPUT_REFUSED: Name = Name::new("tag.output_refused");
    /// No tagger serves the tag slot on this machine; the turn stays armed.
    pub const NO_TAGGER_HERE: Name = Name::new("tag.no_tagger_here");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("tag.input_unreadable");
    /// No turn with that key is shown to the caller at the call's place.
    pub const NO_SUCH_TURN: Name = Name::new("tag.no_such_turn");
    /// The body was called with a name that is not one of its verbs or jobs.
    pub const NO_SUCH_ENTRY: Name = Name::new("tag.no_such_entry");

    /// `model.tag` refused for another reason (a hold on money refused, a failure of the provider): the word it
    /// gave is in the sentence; nothing was saved and the turn stays armed.
    pub const TAGGER_REFUSED: Name = Name::new("tag.tagger_refused");

    /// Held tags were not read from the text the turn shows; nothing was saved.
    pub const HELD_TEXT_UNREAD: Name = Name::new("tag.held_text_unread");

    /// Held tags land only on a turn that waits for its first reading and holds no observation of a tagger's;
    /// nothing was saved.
    pub const HELD_NOT_OWED: Name = Name::new("tag.held_not_owed");

    pub const ERRORS: &[Name] = &[OUTPUT_REFUSED, NO_TAGGER_HERE, TAGGER_REFUSED, HELD_TEXT_UNREAD, HELD_NOT_OWED, INPUT_UNREADABLE, NO_SUCH_TURN, NO_SUCH_ENTRY];

    /// The receipt of a done act that saved an observation ends in this word.
    pub const SAVED: Name = Name::new("tag.saved");
    /// The receipt of a `tag.read` that answered at least one observation as stale ends in this word.
    pub const STALE: Name = Name::new("tag.stale");

    /// The receipt of a firing of `tag.pay` whose answer is refused for good (it breaks the form, is not at hand,
    /// or was made for a text the turn no longer shows) ends DONE in this word: nothing is saved, the turn waits
    /// no more, and `tag.remark` arms it as a new act. A person's `tag.turn` is refused in [`OUTPUT_REFUSED`]
    /// for the same answer: the core lets no word end both a done act and a refused one (request TAG-N9).
    pub const READING_REFUSED: Name = Name::new("tag.reading_refused");

    pub const RECEIPTS: &[Name] = &[SAVED, STALE, READING_REFUSED];
}

/// What this pack names of other packs: spelt here once, since its crate names no other pack's crate.
pub mod theirs {
    use core_pack_api::base::register::Name;
    // NAMES[model-routing]: the verb that serves the tag slot, and the purpose this pack binds by (that pack's
    // names, part 6: the purpose `tag`, bound by default to the role `extraction_encoder`).
    pub const MODEL_TAG: Name = Name::new("model.tag");
    /// The read that says which model the tag slot would be served by now.
    pub const MODEL_OFFERS: Name = Name::new("model.offers");
    pub const TAG_PURPOSE: &str = "tag";
    /// The verbs the serving pack's `model.tag` calls inside the caller's act (it binds the walk, then tries
    /// an offer that is free or paid by use): a nested verb needs the first caller's power too, so this pack's
    /// Grant asks them beside `model.tag`. Without them every reading ends `grant.missing_power`.
    pub const MODEL_INSIDE_TAG: [Name; 3] = [Name::new("model.bind"), Name::new("model.attempt.free"), Name::new("model.attempt.paid")];
    // NAMES[talk]: older entities remain readable, but only the keeper's kinds are heard.
    pub const TURN: Name = Name::new("talk.turn");
    pub const MESSAGE: Name = Name::new("talk.message");
    /// The same two as the keeper of conversations writes them since: kinds of the core's, in tables of Memory's.
    pub const KEPT_TURN: Name = core_pack_api::rows::conversation::TABLE_TURN;
    pub const KEPT_MESSAGE: Name = core_pack_api::rows::conversation::TABLE_MESSAGE;
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> TagBody {
    TagBody::new()
}

/// The same body, for a host that adds [`declaration_beside_keeper`].
pub fn body_beside_keeper() -> TagBody {
    TagBody::beside_keeper()
}

/// Every form of the pack's verbs, for the door.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
