//! The **build cache** pack (`buildcache`): when a build step's output may be used again.
//!
//! It runs nothing itself (CHOICE[BCACHE-3]): a caller runs the step behind its fence and hands in what came out
//! with [`verbs::STORE`]; a later caller asks [`verbs::LOOKUP`] with the key [`verbs::KEY`] gives. Every row is
//! derived: losing one loses nothing, the step is run again.
//!
//! The key is the SHA-256 digest of a REAPI Action ([`reapi`]): an outside format, never passed off as a
//! fingerprint of the core. Its inputs are a LIST of named inputs ([`forms::NamedInput`]), so a further input (a
//! checker's image digest, a tool's own list of the files it read) is one more item and no new form.

mod body;
mod declaration;
pub mod forms;
pub mod reapi;

#[cfg(test)]
mod tests;

pub use body::BuildCacheBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("buildcache");

/// Its two kinds of row.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// What one run of one step made: a record of Memory's, written from the commit that names its inputs.
    pub const RESULT: Name = Name::new("buildcache.result");
    /// The ids of the results under one key at one place: one small row for a result, its key the place and the
    /// step's key and then the result's id; no content. Written from its record in the record's batch, it is read by
    /// the record's readers and goes with the record's delete and erase. A lookup reads the rows under its key in one
    /// read and then the records they list, never the other results of the place.
    pub const RESULT_IDS: Name = Name::new("buildcache.result_ids");
}

/// Its verbs; each is also the power a caller's Grant names.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Read: the key of a step, so that every caller computes it the same way.
    pub const KEY: Name = Name::new("buildcache.key");
    /// Read: the result for a key, narrowed by what the caller may see of its sources.
    pub const LOOKUP: Name = Name::new("buildcache.lookup");
    /// Write: keep what one run of a step made.
    pub const STORE: Name = Name::new("buildcache.store");
    /// Write: take one of the caller's own results away, one-way (a store after it makes a new result).
    pub const REMOVE: Name = Name::new("buildcache.remove");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    // `buildcache.share` (RISKY: who shares the outputs beyond one vault) is not declared while no code shares: it
    // comes back, risky, with the code that reads it (the pack `vault-federation`).
    /// Which results another caller may use. `named_commit_and_proved_fence` (the default): none until the core
    /// proves a run tree and a fence (need BCACHE-N4), so a result is used by the one whose act stored it. `any`:
    /// every result the caller is shown.
    pub const REUSE: Name = Name::new("buildcache.reuse");
}

/// The values of the Name key.
pub mod values {
    use core_pack_api::base::register::Name;
    pub const REUSE_NAMED_COMMIT_AND_PROVED_FENCE: Name = Name::new("named_commit_and_proved_fence");
    pub const REUSE_ANY: Name = Name::new("any");
}

/// The one effect its writes reach: the result rows change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("buildcache.rows");

/// The words of its receipts and refusals.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A store's receipt: the result stands.
    pub const STORED: Name = Name::new("buildcache.stored");
    /// A lookup's receipt: a result was served.
    pub const HIT: Name = Name::new("buildcache.hit");
    /// A lookup's receipt: no result the caller may use stands under the key.
    pub const MISSED: Name = Name::new("buildcache.missed");
    /// A lookup's receipt: results under the key differ and none of them is used.
    pub const DIFFERS: Name = Name::new("buildcache.differs");
    /// A remove's receipt: the result is gone.
    pub const REMOVED: Name = Name::new("buildcache.removed");
    pub const RECEIPTS: &[Name] = &[STORED, HIT, MISSED, DIFFERS, REMOVED];

    /// The result's rows are here, its output bytes are not (yet) on this machine (need G108).
    pub const BYTES_NOT_HERE: Name = Name::new("buildcache.bytes_not_here");
    /// The arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("buildcache.input_unreadable");
    /// A step that cannot be keyed: no command, an empty or repeated name (an input, an environment variable, a
    /// platform property), a bad output path, a REAPI input root beside another input.
    pub const STEP_INVALID: Name = Name::new("buildcache.step_invalid");
    /// A stored output whose path the step did not declare, or that is handed in twice.
    pub const OUTPUT_UNDECLARED: Name = Name::new("buildcache.output_undeclared");
    /// No result with that id under that key at the call's place.
    pub const NO_SUCH_RESULT: Name = Name::new("buildcache.no_such_result");
    /// A row under the key asked does not read, stands under a key that is not its own, or holds outputs out of
    /// order (the old `CorruptRecord`): it is answered, never dropped in silence; `buildcache.remove` clears it.
    pub const RESULT_CORRUPT: Name = Name::new("buildcache.result_corrupt");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("buildcache.no_such_entry");
    pub const ERRORS: &[Name] = &[BYTES_NOT_HERE, INPUT_UNREADABLE, STEP_INVALID, OUTPUT_UNDECLARED, NO_SUCH_RESULT, RESULT_CORRUPT, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> BuildCacheBody {
    BuildCacheBody::new()
}
