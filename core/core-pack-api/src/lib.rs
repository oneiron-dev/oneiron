//! `core-pack-api`: what a pack is built against. The ONLY crate of the core a pack names.
//!
//! - [`declaration`]: the pack's declaration, one type (kinds, verbs, keys, jobs, hooks, ports, words, the Grant it
//!   asks) and its pin.
//! - [`body`]: the one context a body is called with (with the reader's scope), the frame around a verb's input
//!   (with the recipients of a send), what a body answers with (`Answer`: output bytes and a `Batch`, or that it
//!   waits on an inner act), the trait a compiled body implements (`call` for callers, `settle` for the answer to
//!   an effect that left the Store) and what it may ask of the core while it runs (`CoreCalls`: another verb, a
//!   port, a numbered send bound to its envelope, large bytes, Memory).
//! - [`words`]: the words the contract itself refuses with.
//! - [`base`], [`rows`], [`decls`]: the values the contract is made of, named again so that a pack needs no other
//!   crate: ids and names, the place, rows, `Batch`, `View`, Memory's record values, and the declared forms of
//!   Setting, Schedule, Secret and Grant. A pack's closed list of words derives `base::register::Words` and
//!   says where the derive finds it: `#[words(crate = "core_pack_api::base")]`.
//!
//! No crate that holds rules is below this one: a change of logic in a notion or in the Gate does not check a
//! pack again. A body never writes, never checks a permission and never asks on its own.

pub mod body;
pub mod declaration;

pub use core_base as base;
pub use core_decls as decls;
pub use core_rows as rows;

pub use body::{
    ActContext, ActInput, Amount, Answer, AnswerSource, AskedToRead, AttachmentEvidence, Audience, BoundEnvelope, CompiledBody, CoreCalls,
    HeldAct, HookEnd, HookOutcome, HookPoint, InnerCall, InputRead, LineRead, MoneyRead, OutcomeTold, OutsideAnswer, OutsideOutcome, Recipient,
    RecipientRole, SettingsInForce, TestRun, check_outcomes, read_input,
};
pub use declaration::{
    Access, ActorClass, AnswerOrigin, BodyForm, Callers, ContentHash, DECLARATION_FORMAT, Declaration, EffectDecl, FileDecl,
    GrantAsked, HookAt, HookDecl, HostMoment, KeyValue, LeavesStore, MoneyOut, NameTable, NameTables, NameUsed, OutcomeKind,
    PayerLine, Phase, Pin, PlaceFrom, PortCall, PortDecl, PortOperation, Quote, Reach, RolePreset, ShownTo, RiskyAsked, TrustAsked, Undo, VerbDecl,
    VerbPattern, VerbSelector, Version, Words,
};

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
    /// Every word above, for the build's check that no word is declared twice.
    pub const ALL: &[Name] = &[HOOK_OUTCOME_NOT_ALLOWED, DECLARATION_UNREADABLE, INPUT_FRAME, NO_SETTLE_ENTRY];
}
