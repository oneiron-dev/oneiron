//! `core-pack-api`: what a pack is built against. The ONLY crate of the core a pack names.
//!
//! - [`declaration`]: the pack's declaration, one type (kinds, verbs, keys, jobs, hooks, ports, words, the Grant it
//!   asks) and its pin.
//! - [`facts`]: plain facts a pack says of its own verbs and kinds, read by the core where it would otherwise have to
//!   know the pack by its name (what a verb's call may do beside the ordinary, how a kind is cited to a model).
//! - [`file_kind`]: what a pack that keeps files says of them, so the core reads a file by its declaration.
//! - [`definition`]: what a pack says of the definitions it understands (a board, a start), and the shared operations
//!   on one: read at an exact cut, edited by block id, forked, compared, and resolved over others into one plan.
//! - [`body`]: the one context a body is called with (with the reader's scope), the frame around a verb's input
//!   (with the recipients of a send), what a body answers with (`Answer`: output bytes and a `Batch`, or that it
//!   waits on an inner act), the trait a compiled body implements and what it may ask of the core while it runs
//!   (`CoreCalls`: another verb, a port operation, large bytes, Memory).
//! - [`outside`]: a request that leaves through a port (with the kept login it uses), the far side's answer, and
//!   the ways a port call answers; a port between packs is filled by ONE pack a call names (`PortCall::filled_by`),
//!   through the verb of that pack that says it fills the operation (`VerbDecl::fills`).
//! - [`runner`]: the core's runner port (need G23): a guest started, resumed and dropped step by step, each of its
//!   imports answered by the act that started it.
//! - [`reaction_chain`]: the chain of a turn, a reactor and a mark, and the one rule of which mark stands: pure, over
//!   the entries a body read. Two packs call it (Talk and Channels), so it lives with neither.
//! - [`words`]: the words the contract itself refuses with.
//! - [`base`], [`rows`], [`decls`]: the values the contract is made of, named again so that a pack needs no other
//!   crate: ids and names, the place, rows, `Batch`, `View`, Memory's record values, and the declared forms of
//!   Setting, Schedule, Secret and Grant. A pack's closed list of words derives `base::register::Words` and
//!   says where the derive finds it: `#[words(crate = "core_pack_api::base")]`.
//! - [`temporal`]: the workspace's one reader of time phrases (`last 2 weeks`, `3 days ago`), named again for the
//!   same reason.
//!
//! No crate that holds rules is below this one: a change of logic in a notion or in the Gate does not check a
//! pack again. A body never writes, never checks a permission and never asks on its own.

pub mod agents;
pub mod body;
pub mod carry;
pub mod declaration;
pub mod definition;
pub mod facts;
pub mod file_kind;
pub mod forms;
pub mod gate_facts;
pub mod leave;
pub mod notifier;
pub mod outside;
pub mod reaction_chain;
pub mod room_binding;
pub mod roster;
pub mod run_evidence;
pub mod runner;
pub mod setting_read;
pub mod tier_of;

pub use core_base as base;
pub use core_decls as decls;
pub use core_rows as rows;
/// Need G37: the handles of a text document (`document::{DocumentId, Version, OpId, TextCursor, DocumentOp}`); the calls
/// are `rows::memory::MemoryCalls::{read_at, read_many_at, edit, fork_at, import}`.
pub use core_rows::document;
/// Need G48: the declared layout of a document (`layout::{DocumentLayout, ContainerId, LayoutOp, LayoutChange, LayoutRead}`),
/// declared by `rows::store::KindDecl::document_layout`.
pub use core_rows::layout;
/// A text a pack ships, as a vault holds it (`shipped::{ShippedRef, ShippedText, ShippedBranch}`): the values of
/// `rows::memory::MemoryCalls::{shipped_text, fork_shipped, select_shipped}`.
pub use core_rows::shipped;
/// The workspace's one reader of time phrases: a phrase and the moment to read it against are handed in, an inclusive
/// range of Unix seconds or a named refusal comes out. It reads no clock.
pub use leaf_temporal as temporal;

pub use agents::{
    ADMIT_AGENT, ADMIT_AGENT_OF_ACT, AGENTS_BROUGHT, AdmitAgentArgs, AdmitOfActArgs, AgentBrought,
    AgentOnScreen,
};
pub use body::{
    ActContext, ActInput, ActRun, Amount, Answer, AnswerNotAtHand, ArmMove, ArmersProgramCall,
    ArmersProgramLanguage, AskedToRead, AttachmentEvidence, Audience, BlobTaint, BoundEnvelope,
    ChildPick, CompiledBody, CoreCalls, Cost, EnqueueWork, GrantBasis, HeardChange, HeardChanges,
    HeardHow, HeldAct, HookEnd, HookOutcome, HookPoint, InnerCall, InputRead, LineRead,
    MODELS_OF_ACTS_PAGE, MadeOn, ModelOfAct, MoneyRead, NextMove, OutcomeTold, OutsideOutcome,
    PowerRequirement, PowerSelect, READ_MODELS_OF_ACTS, ReadLogged, Recipient, RecipientRole,
    ServedLink, SettingsInForce, TestRun, TextBranch, TextInForce, ViewRead, WorkAbout, WorkTry,
    armed_about, check_outcomes, read_input,
};
pub use carry::{CarryDecl, CarryLive, CarrySessionId, Narrowing};
pub use declaration::{
    Access, ActPowerDecl, ActorClass, BodyForm, Callers, ContentHash, DECLARATION_FORMAT,
    Declaration, EffectDecl, FORM_DEPTH_LIMIT, FencePolicyDecl, FieldDecl, FileDecl, FormDecl,
    FormShape, GrantAsked, HookAt, HookDecl, HostMoment, KeyValue, MoneyOut, NameTable, NameTables,
    NameUsed, OutcomeKind, OutputPlacement, PayerLine, Phase, Pin, PlaceFrom, PortCall, PortDecl,
    PortOperation, Quote, Reach, RiskyAsked, RolePreset, SettlementDecl, ShownTo, TrustAsked, Undo,
    VerbDecl, VerbPattern, VerbSelector, Version, Words, WorkDecl, act_power_name, run_before,
    verb_of_act_power, verb_run_before,
};
pub use definition::{BlockKind, DefinitionDecl, PolicyDecl, shipped_texts};
pub use facts::{Citation, KindMark, VerbMark};
pub use file_kind::{FileKindDecl, file_version_key};
pub use forms::{FormNames, FormWalker, named_by};
pub use outside::{
    FarAnswer, LoginUse, LookUpFrame, LookUpVerdict, PortAnswer, RequestFrame, RequestKey,
};
pub use room_binding::{BoundVerbDecl, EventShape, RoomBindingDecl};
pub use roster::{READ_ROSTER, ScopeRoster, ScopeRosterMember, ScopeRosterQuery};
pub use runner::{
    GuestStep, ImportAnswer, InProgramFence, InProgramGuest, RunnerDrop, RunnerInstance,
    RunnerResume, RunnerStart, RunnerStep,
};
pub use setting_read::{DecidedAt, SettingDecided, SettingOrigin, SigningAct};

#[cfg(test)]
mod filler_tests;
#[cfg(test)]
mod runner_tests;
#[cfg(test)]
mod tests;

/// The words the contract itself refuses with. The runtime's own words are in `core-pack`.
pub mod words {
    use core_base::register::Name;
    /// A hook returned an outcome it did not declare, or one its phase does not allow.
    pub const HOOK_OUTCOME_NOT_ALLOWED: Name = Name::new("pack.hook_outcome_not_allowed");
    /// A declaration's bytes do not read as a declaration of this format.
    pub const DECLARATION_UNREADABLE: Name = Name::new("pack.declaration_unreadable");
    /// The frame around a verb's input does not read as its declaration says.
    pub const INPUT_FRAME: Name = Name::new("pack.input_frame");
    /// A body was handed an answer from outside at an entry where it settles nothing.
    pub const NO_SETTLE_ENTRY: Name = Name::new("pack.no_settle_entry");
    /// A port call answered in another of its three ways than the body read it as.
    pub const PORT_ANSWERED_OTHERWISE: Name = Name::new("pack.port_answered_otherwise");
    /// The core a body was handed reads no Setting at a row (a stand-in of a test; the Gate reads it).
    pub const NO_SETTING_AT_ROW: Name = Name::new("pack.no_setting_at_row");
    /// The core a body was handed tells of no Owners (a stand-in of a test; the Gate tells them).
    pub const OWNERS_NOT_TOLD: Name = Name::new("pack.owners_not_told");
    /// The core a body was handed draws no random bytes for its act (a stand-in of a test; the Gate draws them).
    pub const NO_ACT_RANDOM: Name = Name::new("pack.no_act_random");
    /// The core a body was handed measures no time of its act: no steady clock was handed in, or a stand-in.
    pub const NO_ACT_TIME: Name = Name::new("pack.no_act_time");
    /// The core a body was handed keeps no outcome of an inner call for it (a stand-in of a test; the Gate keeps them).
    pub const NO_INNER_OUTCOME: Name = Name::new("pack.no_inner_outcome");
    /// The core a body was handed reads no receipt for it (a stand-in of a test; the Gate reads them).
    pub const NO_RECEIPT_READ: Name = Name::new("pack.no_receipt_read");
    /// The models of a person's acts asked by a caller who is not that person, an Owner, or a pack the person's Grant names.
    pub const PERSONS_MODELS_NOT_SHOWN: Name = Name::new("pack.persons_models_not_shown");
    /// The core a body was handed runs no secret scan for it (a stand-in of a test; the Gate runs Secret's).
    pub const NO_SECRET_SCAN: Name = Name::new("pack.no_secret_scan");
    /// A body called `CoreCalls::forward` outside a step of a declared carry's live session (need G34): the core
    /// a body was handed forwards nothing (the default body, a stand-in of a test, any act that is no such step).
    /// The Gate's own word, declared once in its list of words (`core_gate_read::carry::words`), not in [`ALL`].
    pub const NOT_A_CARRY_ENTRY: Name = Name::new("gate.not_a_carry_entry");
    /// No declared caller program with a caller to act for. Registered by the Gate, not in `ALL`.
    pub const NOT_CALLER_PROGRAM_VERB: Name = Name::new("gate.not_caller_program_verb");
    /// Not a firing of a job declared `runs_armers_program`. Registered by the Gate, not in `ALL`.
    pub const NOT_ARMERS_PROGRAM_JOB: Name = Name::new("gate.not_armers_program_job");
    /// Every word above, for the build's check that no word is declared twice.
    pub const ALL: &[Name] = &[
        HOOK_OUTCOME_NOT_ALLOWED,
        DECLARATION_UNREADABLE,
        INPUT_FRAME,
        NO_SETTLE_ENTRY,
        PORT_ANSWERED_OTHERWISE,
        NO_SETTING_AT_ROW,
        OWNERS_NOT_TOLD,
        NO_ACT_RANDOM,
        NO_ACT_TIME,
        NO_INNER_OUTCOME,
        NO_RECEIPT_READ,
        PERSONS_MODELS_NOT_SHOWN,
        NO_SECRET_SCAN,
    ];
}
