//! The **resolve** pack (entity resolution): when a tagger's observation of a turn is saved, each mention in it is
//! bound to an entity the vault already knows, to a short list of candidates, or to a provisional entity of this
//! pack; a late pass settles what later talk made clear; a sender asks `resolve.need` before it acts for a person
//! named in talk. Every binding can be taken back, and a binding proves nobody.
//!
//! Every name the pack declares is a constant here; the forms are in [`forms`].

mod body;
mod declaration;
pub mod forms;
pub mod rungs;
pub mod tag_forms;

#[cfg(test)]
mod tests;

pub use body::ResolveBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("resolve");

/// Its kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One mention's binding: known, candidates or provisional; by which rung; settled or not. Ids and offsets,
    /// no word. Keyed by [`crate::forms::link_key`]; it stays on the machine that made it.
    pub const LINK: Name = Name::new("resolve.link");
    /// A provisional entity: a mention whose key named nothing. Its name and kind; it goes with its turn.
    pub const PROVISIONAL: Name = Name::new("resolve.provisional");
    /// The words of context an answered mention made useful (a record of Memory's, made from the answer's turn).
    pub const HINT: Name = Name::new("resolve.hint");
    /// The entity of Memory a "someone new" answer puts: its label is the mention's name, found by the key after.
    pub const SOMEONE: Name = Name::new("resolve.someone");
}

/// The kind of another pack this one hears: the tagger's observation of a turn (`shared/names/tagging.md`).
pub const HEARD_OBSERVATION: Name = Name::new("tag.observation");
/// The table of the observation; its key bytes are the turn's key bytes.
pub const TABLE_OBSERVATION: Name = Name::new("tag.observation");
/// The tagger's read of observations, by turn (`tag.read`, form `tag.form.read_args`).
pub const TAG_READ: Name = Name::new("tag.read");

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read links, by turn or by the entity they name, decided again for the reader.
    pub const READ: Name = Name::new("resolve.read");
    /// Before an act for a person named by a mention: the settled entity, or "asked".
    pub const NEED: Name = Name::new("resolve.need");
    /// A person's answer: this mention is that entity, is someone new, or is not that entity.
    pub const SETTLE: Name = Name::new("resolve.settle");
    /// Take a settled (or known) link back to what it was, where it still matches.
    pub const UNSETTLE: Name = Name::new("resolve.unsettle");
    /// The late pass (a job, and a verb of its name).
    pub const RECHECK: Name = Name::new("resolve.recheck");
    /// The entry that hears a saved observation (the core alone calls it).
    pub const HEAR: Name = Name::new("resolve.hear");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// Which rungs run, in order.
    pub const RUNGS: Name = Name::new("resolve.rungs");
    /// How clear the first candidate must be to be put first, in thousandths (old `linker.vector.margin`).
    pub const VECTOR_MARGIN: Name = Name::new("resolve.vector.margin");
    /// The cadence of the late pass.
    pub const RECHECK_EVERY: Name = Name::new("resolve.recheck.every");
    /// Observations one run of the late pass reads (old `dreamer.identity.scan_turns`).
    pub const RECHECK_TURNS_PER_RUN: Name = Name::new("resolve.recheck.turns_per_run");
    /// The late pass opens no new question while this many of its own are open (old `dreamer.identity.max_open_asks`).
    pub const RECHECK_OPEN_ASKS: Name = Name::new("resolve.recheck.open_asks");
    /// The wait after a failed decision, in seconds (old `dreamer.identity.retry_secs`).
    pub const RECHECK_RETRY: Name = Name::new("resolve.recheck.retry");
}

/// The effect of every write of this pack: its link rows change. Unguarded.
pub const EFFECT_LINK_ROWS: Name = Name::new("resolve.link_rows");

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("resolve.input_unreadable");
    /// No link for that mention that the caller is shown.
    pub const NO_SUCH_MENTION: Name = Name::new("resolve.no_such_mention");
    /// The chosen entity is not one the caller is shown.
    pub const NO_SUCH_ENTITY: Name = Name::new("resolve.no_such_entity");
    /// The input is larger than a ceiling of this pack's code (named in the refusal).
    pub const INPUT_TOO_LARGE: Name = Name::new("resolve.input_too_large");
    /// The body was called with a name that is not one of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("resolve.no_such_entry");
    /// The tagger's answer to `tag.read` does not read as its published form.
    pub const OBSERVATION_UNREADABLE: Name = Name::new("resolve.observation_unreadable");

    pub const ALL: &[Name] = &[INPUT_UNREADABLE, NO_SUCH_MENTION, NO_SUCH_ENTITY, INPUT_TOO_LARGE, NO_SUCH_ENTRY, OBSERVATION_UNREADABLE];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> ResolveBody {
    ResolveBody::new()
}
