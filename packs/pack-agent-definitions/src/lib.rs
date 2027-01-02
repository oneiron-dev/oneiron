//! The **agent-definitions** pack (`agentdef`): a definition is a saved recipe for an agent: its skills, the name of
//! its persona hole, the models it may use, values for dials other packs declare, the seat that runs it, and its
//! bound. It hides one decision: what a saved agent is made of, and what an agent made from it is given. The Gate
//! reads no row of it: the bound becomes a Grant at an admit and a run's narrowing at a spawn (ADEF-Q1 A).
//!
//! What it declares (every name is a constant below; the forms are in [`forms`] and [`definition_forms`]):
//! - kinds: [`kinds::DOCUMENT`], one document for each definition, laid out as a tree of blocks: all that its versions
//!   say, once, and each version is a cut of it;
//!   [`kinds::MODEL_LABELS`], beside it: what a save calls each of its models, and when to pick it;
//!   [`kinds::DEFINITION`], the entity that stands for one version, its name the label: what an erase of the version
//!   names. A version saved before its definition had a document says in it all that it says;
//!   [`kinds::FORM`], beside it and gone with its erase: who saved the version, and the cut;
//!   [`kinds::VERSION`], one row per save (ids, cuts and states only), which outlives the erase;
//!   [`kinds::STATE`], one row per definition (on or off, retired, the newest version: ids and states only);
//!   [`kinds::MADE`], one row per resident or child run made from a version, written once;
//!   [`kinds::FACET`], one row per facet of an agent, and [`kinds::FACET_TOMBSTONE`], what is left of one that is no
//!   more ([`facets`]);
//! - verbs: save, fork, set_off, set_on, retire, admit, bind, get, list, resolve, made_from, seat_of, and those of
//!   a facet: facet.save, list, get, resolve, set_state, erase_person ([`verbs`]), under the powers in [`powers`];
//! - Setting key: the default seat ([`keys`]); a field a caller writes has one ceiling in code ([`rules`]);
//! - the port it fills: `hubs.taker`, for the kind "agent definition" ([`HUB_TAKER`]).

mod body;
mod declaration;
pub mod definition_forms;
pub mod facets;
pub mod forms;
pub mod portable;
pub mod rules;

#[cfg(test)]
mod tests;

pub use body::AgentDefinitionsBody;
/// The keys of a definition's rows, for a caller that names them in `ActInput::binds` (the core's landings 61 and
/// 70): the state row (on or off, retired, the newest version), its document, a version's entity and a version's form
/// row.
pub use body::{admitted_agent_id, agent_name, document_key, form_key, state_key, version_key};
pub use declaration::{DEFAULT_SEAT, VERSION, declaration};

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("agentdef");

/// Its kinds of row and the tables of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    pub use forms_agentdef::facet_kinds::{FACET, FACET_TOMBSTONE};
    /// The entity that stands for one version of a definition, its name the label. A newer version stands beside the old
    /// one; none is changed in place (ADEF-I4). What the version says of the document is written from it, so its erase
    /// takes those words. One saved before its definition had a document holds the version itself: the description,
    /// voice, persona hole and the labels of its models its fields, the instructions its text.
    pub const DEFINITION: Name = Name::new("agentdef.definition");
    /// The document of one definition, by the definition's id: a tree of blocks (`Declaration::definitions`). It is
    /// what every version of it says; a version is a cut of it.
    pub const DOCUMENT: Name = Name::new("agentdef.document");
    /// What one save says of its models beside their ids: what each is called, and when to pick it. One entity for each
    /// save that says any of it, by that save's id, written from its version's entity and gone with its erase. The
    /// document holds the ids, and names the save that labels them.
    pub const MODEL_LABELS: Name = Name::new("agentdef.model_labels");
    /// One row per save: the version it made, the cut of the document, who and in which act. Ids, cuts and states
    /// only. Keyed by the definition's stored id, then `/` and an id of its own, so two saves that did not know of
    /// each other both stand though they gave one number. Never written again.
    pub const VERSION: Name = Name::new("agentdef.version");
    /// Beside a version's entity: who saved it, and the cut; of one saved before its definition had a document, its
    /// references (skills, connectors, models, seat, bound, dials). No word of its content. Keyed `<version's stored
    /// id>/form`, erased with it; read only by this body, and only when the view shows the version itself. The kind's
    /// name is its table's.
    pub const FORM: Name = Name::new("agentdef.form");
    /// One row per definition: on or off, retired, its newest version. Ids, numbers and states only.
    pub const STATE: Name = Name::new("agentdef.state");
    /// This resident, or this child run, was made from this version, by whom, and from which cuts. Written once, keyed
    /// by the definition's id first, then the agent's. `agentdef.admit` writes it for a resident; a spawn is
    /// `agent-dispatch`'s.
    pub const MADE: Name = Name::new("agentdef.made");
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
    pub const BIND: Name = Name::new("agentdef.bind");
    pub const GET: Name = Name::new("agentdef.get");
    pub const LIST: Name = Name::new("agentdef.list");
    /// What a launch runs on, expanded from its root, and any exact version (asked by `agent-dispatch`, the Gate, and
    /// whoever shows a run its context).
    pub const RESOLVE: Name = Name::new("agentdef.resolve");
    pub const MADE_FROM: Name = Name::new("agentdef.made_from");
    /// Which definition, version, state and seat an agent runs from, by the agent's id (asked by `agent-dispatch`).
    pub const SEAT_OF: Name = Name::new("agentdef.seat_of");
    /// The entry that fills `hubs.taker` for a fetched agent definition; only the core calls it.
    pub const TAKE_FETCHED: Name = Name::new("agentdef.take_fetched");
    pub const FACET_SAVE: Name = Name::new("agentdef.facet.save");
    pub const FACET_LIST: Name = Name::new("agentdef.facet.list");
    pub const FACET_GET: Name = Name::new("agentdef.facet.get");
    /// What a run of a facet is given: its definition and its own fields together.
    pub const FACET_RESOLVE: Name = Name::new("agentdef.facet.resolve");
    pub const FACET_SET_STATE: Name = Name::new("agentdef.facet.set_state");
    /// Every facet of a person, for when the person is erased: called at a place that encloses them all.
    pub const FACET_ERASE_PERSON: Name = Name::new("agentdef.facet.erase_person");
}

/// Its powers (ADEF-I3: saving, admitting and switching on are separate powers; reading is another).
pub mod powers {
    use core_pack_api::base::register::Name;
    /// save, fork, set_off, retire: a person's or an agent's alike. Who has it not and may ask is asked for: the save
    /// is made when a holder of it says yes.
    pub const SAVE: Name = Name::new("agentdef.save");
    /// set_on (#8850: a model list that leaves what the version before names also waits for it). The Owner holds
    /// it by his own proof; he hands it on by a Grant that names it. The brief's `agentdef.enable`: the core resolves
    /// a power only to a verb's name, so it is the verb's own.
    pub const ENABLE: Name = Name::new("agentdef.set_on");
    /// admit a resident.
    pub const ADMIT: Name = Name::new("agentdef.admit");
    /// bind a live resident agent to a saved version (Owner by default; no role preset).
    pub const BIND: Name = Name::new("agentdef.bind");
    /// get, list, resolve, made_from. The brief's `agentdef.read`: a power is a verb's name in the core, so it is
    /// `get`'s.
    pub const READ: Name = Name::new("agentdef.get");
    /// seat_of, under its own name (as `agent-dispatch` asks it).
    pub const SEAT_OF: Name = Name::new("agentdef.seat_of");
    /// facet.save, facet.set_state, facet.erase_person. Not in the preset of a member or of an agent: a facet's ceiling
    /// is on the agent, which could take it off itself. The reads of facets are under [`READ`].
    pub const FACET: Name = Name::new("agentdef.facet.save");
}

/// Its Setting key: the default seat (the brief, section 2, names this one key).
pub mod keys {
    use core_pack_api::base::register::Name;
    /// `seat_of` uses this default when the definition names no seat. `get` returns the saved
    /// `seat` unchanged, including `None`.
    pub const DEFAULT_SEAT: Name = Name::new("agentdef.default_seat");
    /// Recipe skill parameters: risky, NotComparable Map at the vault, keyed by exact place then skill.
    pub const SKILL_LIMITS: Name = Name::new("agentdef.skill_limits");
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
    /// The id of a save: of the version it made and its act.
    pub const VERSION: Purpose = Purpose::new("agentdef.version");
    pub const ALL: &[Name] = &[
        Name::new("agentdef.definition"),
        Name::new("agentdef.version"),
        super::kinds::FACET,
    ];
}

/// The words a done act's receipt ends in (`Answer::ending_in`). The brief's `narrowed` waits for the narrowing
/// (ADEF-NEW-1, G31): no code says it yet, so it is not declared.
pub mod receipt_words {
    use core_pack_api::base::register::Name;
    pub const SAVED: Name = Name::new("agentdef.receipt.saved");
    pub const FORKED: Name = Name::new("agentdef.receipt.forked");
    pub const ON: Name = Name::new("agentdef.receipt.on");
    pub const OFF: Name = Name::new("agentdef.receipt.off");
    pub const RETIRED: Name = Name::new("agentdef.receipt.retired");
    /// A new definition that names more than its author can lend (a model choice, a tool, a seat, a place past the act's
    /// slice): saved off, a proposal no dispatch runs until the `agentdef.set_on` of somebody who holds that power (old
    /// `agent_def/doors.rs`, FIX 4472).
    pub const PROPOSED: Name = Name::new("agentdef.receipt.proposed");
    /// One agent was admitted from a version, in the caller's own act (`agentdef.admit`).
    pub const ADMITTED: Name = Name::new("agentdef.receipt.admitted");
    /// One live resident agent was bound to a saved version (`agentdef.bind`).
    pub const BOUND: Name = Name::new("agentdef.receipt.bound");
    /// A facet was made or changed, or its state was set.
    pub const FACET_SAVED: Name = Name::new("agentdef.receipt.facet_saved");
    /// A facet, or every facet of a person, was erased.
    pub const FACET_ERASED: Name = Name::new("agentdef.receipt.facet_erased");
    pub const ALL: &[Name] = &[
        SAVED,
        FORKED,
        ON,
        OFF,
        RETIRED,
        PROPOSED,
        ADMITTED,
        BOUND,
        FACET_SAVED,
        FACET_ERASED,
    ];
}

/// The words a refusal of this pack can end in. The brief's `agentdef.unknown_skill` (a check against the skills
/// pack's names) waits for the code that says it: it is not declared.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The input's arguments do not decode as the verb's input form.
    pub const INPUT_UNREADABLE: Name = Name::new("agentdef.input_unreadable");
    /// No definition (or no such version of it) at the call's place.
    pub const NO_SUCH_DEFINITION: Name = Name::new("agentdef.no_such_definition");
    /// No `made` row at the call's place names this agent, or the bind target is not a live in-roster agent.
    pub const NO_SUCH_AGENT: Name = Name::new("agentdef.no_such_agent");
    /// The target agent already has a competing `made` link at or overlapping the call's place.
    pub const ALREADY_BOUND: Name = Name::new("agentdef.already_bound");
    /// A write called at another place than the definition's own: the message names the place to call at.
    pub const NOT_AT_ITS_PLACE: Name = Name::new("agentdef.not_at_its_place");
    /// A field is over its ceiling in code (bytes or entries a caller chose); the message names the ceiling.
    pub const OVER_CEILING: Name = Name::new("agentdef.over_ceiling");
    /// A field the form requires is empty (a definition's name).
    pub const FIELD_EMPTY: Name = Name::new("agentdef.field_empty");
    /// A save names a version that is not the newest: another save came first.
    pub const NOT_THE_NEWEST: Name = Name::new("agentdef.not_the_newest");
    /// The definition is retired: nothing new is made from it and it is not saved again.
    pub const RETIRED: Name = Name::new("agentdef.retired");
    /// The definition is off: nothing is made from it until the Owner's `agentdef.set_on` (an admit here; a spawn
    /// is `agent-dispatch`'s).
    pub const OFF: Name = Name::new("agentdef.off");
    /// What an agent's save of a stored definition, and its fork, were once refused with. No act ends in it any more:
    /// the power decides, not who writes. It stays declared for the receipts that hold it.
    pub const AGENT_CREATES_ONLY: Name = Name::new("agentdef.agent_creates_only");
    /// Several definitions a launch could use have the name it gives: the message names each by its selector.
    pub const NAME_NOT_ONE: Name = Name::new("agentdef.name_not_one");
    /// The run named was started with no change of its own to keep, or before a launch recorded what it ran on.
    pub const NO_RECORDED_CHANGE: Name = Name::new("agentdef.no_recorded_change");
    /// A move the core does not offer a pack yet (a need of the core, filed by its id).
    pub const NOT_BUILT: Name = Name::new("agentdef.not_built");
    /// A stored row of the pack does not read as its form.
    pub const STORED_UNREADABLE: Name = Name::new("agentdef.stored_unreadable");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("agentdef.no_such_entry");
    /// A field of a facet is not one it can have; the message names the field.
    pub const INVALID_FACET: Name = Name::new("agentdef.invalid_facet");
    /// The person has no such facet at the call's place.
    pub const NO_SUCH_FACET: Name = Name::new("agentdef.no_such_facet");
    /// The facet is not active: nothing runs as it.
    pub const FACET_INACTIVE: Name = Name::new("agentdef.facet_inactive");
    /// A facet of this id was deleted or erased: it does not come back, and no other is given its id.
    pub const FACET_GONE: Name = Name::new("agentdef.facet_gone");
    pub const ALL: &[Name] = &[
        INPUT_UNREADABLE,
        NO_SUCH_DEFINITION,
        NO_SUCH_AGENT,
        ALREADY_BOUND,
        NOT_AT_ITS_PLACE,
        OVER_CEILING,
        FIELD_EMPTY,
        NOT_THE_NEWEST,
        RETIRED,
        OFF,
        AGENT_CREATES_ONLY,
        NAME_NOT_ONE,
        NO_RECORDED_CHANGE,
        NOT_BUILT,
        STORED_UNREADABLE,
        NO_SUCH_ENTRY,
        INVALID_FACET,
        NO_SUCH_FACET,
        FACET_INACTIVE,
        FACET_GONE,
    ];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AgentDefinitionsBody {
    AgentDefinitionsBody::new()
}

/// Every form this pack's declaration names, once each, with its Rust type (the FormWalker seam): a host that links
/// the pack reads and writes its verbs' arguments as text at the door through it.
pub fn forms<W: core_pack_api::FormWalker>(w: &mut W) {
    use definition_forms::{ListInput, ResolveAnswer, ResolveInput, SaveInput};
    use forms::names as n;
    use forms::*;
    w.form::<SaveInput>(n::SAVE_ARGS);
    w.form::<Saved>(n::SAVED);
    w.form::<ForkArgs>(n::FORK_ARGS);
    w.form::<SwitchArgs>(n::SWITCH_ARGS);
    w.form::<Switched>(n::SWITCHED);
    w.form::<AdmitArgs>(n::ADMIT_ARGS);
    w.form::<Admitted>(n::ADMITTED);
    w.form::<BindArgs>(n::BIND_ARGS);
    w.form::<GetArgs>(n::GET_ARGS);
    w.form::<DefinitionSeen<DefinitionWithEntries>>(n::DEFINITION_SEEN);
    w.form::<ListInput>(n::LIST_ARGS);
    w.form::<Vec<DefinitionListed>>(n::LISTED);
    w.form::<ResolveInput>(n::RESOLVE_ASKED);
    w.form::<ResolveAnswer>(n::RESOLVED);
    w.form::<MadeFromArgs>(n::MADE_FROM_ARGS);
    w.form::<Vec<MadeSeen>>(n::MADE_SEEN);
    w.form::<SeatOfArgs>(n::SEAT_OF_ARGS);
    w.form::<SeatOf>(n::SEAT_OF);
    w.form::<Fetched>(n::FETCHED);
    w.form::<Taken>(n::TAKEN);
    w.form::<FacetSaveArgs>(n::FACET_SAVE_ARGS);
    w.form::<FacetRecord>(n::FACET);
    w.form::<FacetListArgs>(n::FACET_LIST_ARGS);
    w.form::<FacetListOut>(n::FACETS);
    w.form::<FacetGetArgs>(n::FACET_GET_ARGS);
    w.form::<FacetResolveArgs>(n::FACET_RESOLVE_ARGS);
    w.form::<FacetResolvedOut>(n::FACET_RESOLVED);
    w.form::<FacetStateArgs>(n::FACET_STATE_ARGS);
    w.form::<FacetStateOut>(n::FACET_STATE);
    w.form::<FacetErasePersonArgs>(n::FACET_ERASE_PERSON_ARGS);
    w.form::<FacetEraseReport>(n::FACET_ERASED);
}
