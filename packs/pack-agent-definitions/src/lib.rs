//! The **agent-definitions** pack (`agentdef`): a definition is a saved recipe for an agent: its skills, the name of
//! its persona hole, the models it may use, values for dials other packs declare, the seat that runs it, and its
//! bound. It hides one decision: what a saved agent is made of, and what an agent made from it is given. The Gate
//! reads no row of it: the bound becomes a Grant at an admit and a run's narrowing at a spawn (ADEF-Q1 A).
//!
//! What it declares (every name is a constant below; the forms are in [`forms`]):
//! - kinds: [`kinds::DEFINITION`], one version of a definition, an entity of Memory's with its instructions as the
//!   text document; [`kinds::FORM`], the version's structured fields, a row that goes with the version's erase;
//!   [`kinds::STATE`], one row per definition (on or off, retired, the newest version: ids and states only);
//!   [`kinds::MADE`], one row per resident or child run made from a version, written once;
//! - verbs: save, fork, set_off, set_on, retire, admit, get, list, made_from ([`verbs`]), under four powers
//!   ([`powers`]);
//! - Setting keys: the default seat and the byte bounds of a definition's fields ([`keys`]);
//! - the port it fills: `hubs.taker`, for the kind "agent definition" ([`HUB_TAKER`]).

mod body;
mod declaration;
pub mod forms;
pub mod rules;

#[cfg(test)]
mod tests;

pub use body::AgentDefinitionsBody;
pub use declaration::{VERSION, declaration};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("agentdef");

/// Its kinds of row and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One version of a definition: an entity of Memory's shape whose text document is the instructions. A newer
    /// version stands beside the old one; none is changed in place (ADEF-I4).
    pub const DEFINITION: Name = Name::new("agentdef.definition");
    /// The structured fields of one version (skills, models, bound, dials, ...). Keyed `<version's stored id>/form`,
    /// erased with it; read only by this body, cut to the call's place.
    pub const FORM: Name = Name::new("agentdef.form");
    pub const TABLE_FORM: Name = Name::new("agentdef.form");
    /// One row per definition: on or off, retired, its newest version. Ids, numbers and states only.
    pub const STATE: Name = Name::new("agentdef.state");
    pub const TABLE_STATE: Name = Name::new("agentdef.state");
    /// This resident, or this child run, was made from this version, by whom. Written once.
    pub const MADE: Name = Name::new("agentdef.made");
    pub const TABLE_MADE: Name = Name::new("agentdef.made");
}

/// Its verbs. The power each needs is in [`powers`] (several verbs share one power).
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const SAVE: Name = Name::new("agentdef.save");
    pub const FORK: Name = Name::new("agentdef.fork");
    pub const SET_OFF: Name = Name::new("agentdef.set_off");
    pub const SET_ON: Name = Name::new("agentdef.set_on");
    pub const RETIRE: Name = Name::new("agentdef.retire");
    pub const ADMIT: Name = Name::new("agentdef.admit");
    pub const GET: Name = Name::new("agentdef.get");
    pub const LIST: Name = Name::new("agentdef.list");
    pub const MADE_FROM: Name = Name::new("agentdef.made_from");
    /// The entry that fills `hubs.taker` for a fetched agent definition; only the core calls it.
    pub const TAKE_FETCHED: Name = Name::new("agentdef.take_fetched");
}

/// The four powers (ADEF-I3: saving, admitting and switching on are separate powers; reading is the fourth).
pub mod powers {
    use core_pack_api::base::register::Name;
    /// save, fork, set_off, retire.
    pub const SAVE: Name = Name::new("agentdef.save");
    /// set_on (#8850: a model list that leaves what the version before names also waits for it). The Owner holds
    /// it by his own proof; he hands it on by a Grant that names it. The brief's `agentdef.enable`: the core resolves
    /// a power only to a verb's name, so it is the verb's own.
    pub const ENABLE: Name = Name::new("agentdef.set_on");
    /// admit a resident.
    pub const ADMIT: Name = Name::new("agentdef.admit");
    /// get, list, made_from. The brief's `agentdef.read`: a power is a verb's name in the core, so it is `get`'s.
    pub const READ: Name = Name::new("agentdef.get");
}

/// Its Setting keys: the default seat, and one byte bound per field (lead's ruling on section 9; today's values are
/// those of the old store's agent record).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The seat that runs a definition that names none.
    pub const DEFAULT_SEAT: Name = Name::new("agentdef.default_seat");
    /// Bytes of a definition's name.
    pub const NAME_MAX_BYTES: Name = Name::new("agentdef.name.max_bytes");
    /// Bytes of its description.
    pub const DESCRIPTION_MAX_BYTES: Name = Name::new("agentdef.description.max_bytes");
    /// Bytes of its instructions (the document).
    pub const INSTRUCTIONS_MAX_BYTES: Name = Name::new("agentdef.instructions.max_bytes");
    /// Bytes of one model's name.
    pub const MODEL_MAX_BYTES: Name = Name::new("agentdef.model.max_bytes");
    /// Bytes of one reference: a skill's name, a connector's, the voice, the persona hole, the seat, a dial's key.
    pub const REFERENCE_MAX_BYTES: Name = Name::new("agentdef.reference.max_bytes");
    /// Bytes of a skill reference's least version.
    pub const VERSION_MAX_BYTES: Name = Name::new("agentdef.version.max_bytes");
    /// Entries of one list of a definition (skills, connectors, models, the bound's verbs and places, dials).
    pub const LIST_MAX_ENTRIES: Name = Name::new("agentdef.list.max_entries");
}

/// The one effect its writes reach: the rows of definitions change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("agentdef.rows");

// NAMES[hubs]: built against the form of the brief of `hubs`, section 2 ("`hubs.taker` (input: fetched bytes of one
// kind; output: the taker's new version and its state)"); the operation's name is not published yet.
/// The port of `hubs` this pack fills, and its operation.
pub const HUB_TAKER: Name = Name::new("hubs.taker");
pub const HUB_TAKER_TAKE: Name = Name::new("hubs.taker.take");

/// The purposes of the pack's fingerprints.
pub mod purposes {
    use super::{Name, Purpose};
    /// A definition's id: of the act that first saved it (or forked it, or took it in).
    pub const DEFINITION: Purpose = Purpose::new("agentdef.definition");
    /// A `made` row's key: of the definition, the version, and the resident or run made.
    pub const MADE: Purpose = Purpose::new("agentdef.made");
    pub const ALL: &[Name] = &[Name::new("agentdef.definition"), Name::new("agentdef.made")];
}

/// The words a receipt of its verbs ends in.
pub mod receipt_words {
    use core_pack_api::base::register::Name;
    pub const SAVED: Name = Name::new("agentdef.receipt.saved");
    pub const FORKED: Name = Name::new("agentdef.receipt.forked");
    pub const ON: Name = Name::new("agentdef.receipt.on");
    pub const OFF: Name = Name::new("agentdef.receipt.off");
    pub const RETIRED: Name = Name::new("agentdef.receipt.retired");
    pub const ADMITTED: Name = Name::new("agentdef.receipt.admitted");
    pub const NARROWED: Name = Name::new("agentdef.receipt.narrowed");
    pub const ALL: &[Name] = &[SAVED, FORKED, ON, OFF, RETIRED, ADMITTED, NARROWED];
}

/// The words a refusal of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The definition is off: nothing is made from it.
    pub const OFF: Name = Name::new("agentdef.off");
    /// A skill the definition names is not one the vault knows.
    pub const UNKNOWN_SKILL: Name = Name::new("agentdef.unknown_skill");
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("agentdef.input_unreadable");
    /// No definition (or no such version of it) at the call's place.
    pub const NO_SUCH_DEFINITION: Name = Name::new("agentdef.no_such_definition");
    /// A field is over its byte bound, or a list over its count; the message names the key that would let it through.
    pub const OVER_BOUND: Name = Name::new("agentdef.over_bound");
    /// A field the form requires is empty (a definition's name).
    pub const FIELD_EMPTY: Name = Name::new("agentdef.field_empty");
    /// A save names a version that is not the newest: another save came first.
    pub const NOT_THE_NEWEST: Name = Name::new("agentdef.not_the_newest");
    /// The definition is retired: nothing new is made from it and it is not saved again.
    pub const RETIRED: Name = Name::new("agentdef.retired");
    /// A move the core does not offer a pack yet (a need of the core, filed by its id).
    pub const NOT_BUILT: Name = Name::new("agentdef.not_built");
    /// A stored row of the pack does not read as its form.
    pub const STORED_UNREADABLE: Name = Name::new("agentdef.stored_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("agentdef.no_such_entry");
    pub const ALL: &[Name] =
        &[OFF, UNKNOWN_SKILL, INPUT_UNREADABLE, NO_SUCH_DEFINITION, OVER_BOUND, FIELD_EMPTY, NOT_THE_NEWEST, RETIRED, NOT_BUILT, STORED_UNREADABLE, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AgentDefinitionsBody {
    AgentDefinitionsBody::new()
}
