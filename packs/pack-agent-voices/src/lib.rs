//! The **agent-voices** pack: an agent speaks with one voice, whoever renders it. The vault keeps that voice as
//! reference clips (`agentvoice.ref`); a provider's copy of it is a pointer (`agentvoice.target`) that can be dropped
//! and made again. A call to speak asks `agentvoice.voice_for` which voice it gets: the provider's id of the copy, or
//! the clips to send with the call.
//!
//! It offers the port `agentvoice.cloner` (inside the vault): a speech wire fills it for a provider, and the pack
//! calls the ONE filler a target row names. The pack names no outside request; the filler's own wire does.
//!
//! Every name the pack declares is a constant here; the forms are in [`forms`].

mod body;
mod declaration;
pub mod forms;
mod bank;
mod intake;

#[cfg(test)]
mod tests;

pub use body::AgentVoicesBody;
pub use declaration::{UNIT_PRICE, VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("agentvoice");

/// Its kinds of row, each in a table of its own.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A pack captured from a person of the vault: read by whoever may read that person, erased with them.
    pub const REF: Name = Name::new("agentvoice.ref");
    /// A designed or generated pack: no person is its subject; read by anyone in its place.
    pub const DESIGNED_REF: Name = Name::new("agentvoice.designed_ref");
    /// The two tables of packs, in the order a voice's packs are read.
    pub const REF_TABLES: [Name; 2] = [REF, DESIGNED_REF];
    /// A pointer to a provider's copy of a voice made from a captured pack: its id there and its state. It names the
    /// persons of the packs as its sources: read by whoever may read them all, erased with each.
    pub const TARGET: Name = Name::new("agentvoice.target");
    /// A pointer to a provider's copy of a voice made from designed packs only: read by anyone in its place.
    pub const DESIGNED_TARGET: Name = Name::new("agentvoice.designed_target");
    /// The two tables of pointers.
    pub const TARGET_TABLES: [Name; 2] = [TARGET, DESIGNED_TARGET];
    /// A pointer's last drop that sent a delete, under the pointer's key: the end told of the delete.
    pub const TARGET_DROP: Name = Name::new("agentvoice.target_drop");
    /// The end a filler told of a make that left after its act's commit, under the make's act id and the teller, until
    /// the act shown the pointer settles the pointer from it: ids, a state, a moment, the word.
    pub const TOLD_MAKE: Name = Name::new("agentvoice.told_make");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Keep a pack of clips for a voice in a register.
    pub const REF_ADD: Name = Name::new("agentvoice.ref.add");
    /// Remove a voice's pack of clips in a register.
    pub const REF_REMOVE: Name = Name::new("agentvoice.ref.remove");
    /// Make a voice's copy at a provider, through the filler named in the input. Money may leave.
    pub const TARGET_MAKE: Name = Name::new("agentvoice.target.make");
    /// Ask the provider, through the pointer's filler, what became of its make, and settle the pointer by it. No money.
    pub const TARGET_LOOK: Name = Name::new("agentvoice.target.look");
    /// Drop the pointer and ask the provider, through the same filler, to delete its copy.
    pub const TARGET_DROP: Name = Name::new("agentvoice.target.drop");
    /// Which voice a call to speak gets: the provider's id of the copy, or the clips to send with the call.
    pub const VOICE_FOR: Name = Name::new("agentvoice.voice_for");
    /// The entry that fills `agentvoice.cloner.told`: only the core calls it, from a filler's own act.
    pub const TARGET_TOLD: Name = Name::new("agentvoice.target.told");
}

/// The port this pack offers, its operations and their forms. All four answer inside the vault (`Reach::Inside`).
pub mod port {
    use core_pack_api::base::register::Name;
    pub const CLONER: Name = Name::new("agentvoice.cloner");
    /// Make a voice at the provider from clips: request [`crate::forms::CloneMake`], answer [`crate::forms::CloneMade`].
    pub const MAKE: Name = Name::new("agentvoice.cloner.make");
    /// What became of a make, asked by the make's act id: request [`crate::forms::CloneLook`], answer
    /// [`crate::forms::CloneSeen`]. A read entry of the filler.
    pub const LOOK: Name = Name::new("agentvoice.cloner.look");
    /// Delete a voice at the provider by its id there: request [`crate::forms::CloneDelete`], answer
    /// [`crate::forms::CloneDeleted`].
    pub const DELETE: Name = Name::new("agentvoice.cloner.delete");
    /// The end of a make or a delete that left after its act's commit, told by the filler from its own act: request
    /// [`crate::forms::CloneTold`], no answer bytes. This pack fills it itself.
    pub const TOLD: Name = Name::new("agentvoice.cloner.told");
    pub const FORM_MAKE_REQUEST: Name = Name::new("agentvoice.form.clone_make");
    pub const FORM_MADE: Name = Name::new("agentvoice.form.clone_made");
    pub const FORM_LOOK_REQUEST: Name = Name::new("agentvoice.form.clone_look");
    pub const FORM_SEEN: Name = Name::new("agentvoice.form.clone_seen");
    pub const FORM_DELETE_REQUEST: Name = Name::new("agentvoice.form.clone_delete");
    pub const FORM_DELETED: Name = Name::new("agentvoice.form.clone_deleted");
    pub const FORM_TOLD_REQUEST: Name = Name::new("agentvoice.form.clone_told");
    pub const FORM_NOTHING: Name = Name::new("agentvoice.form.nothing");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// The six intake rows: a pack of clips past one is kept whole and the crossing is reported, not refused.
    pub const REF_INTAKE: Name = Name::new("agentvoice.ref.intake");
    /// The designed voice a call to speak gets when it has no voice it may use; empty: none, and the call is refused.
    pub const FALLBACK_VOICE: Name = Name::new("agentvoice.fallback_voice");
    /// The Owner's one confirmation for our cloud's voice rendering and cloning. RISKY. No verb of this pack reads it.
    pub const RIGHTS_CONFIRMED: Name = Name::new("agentvoice.rights_confirmed");
}

/// The effects its writes reach.
pub mod effects {
    use core_pack_api::base::register::Name;
    /// The rows of reference clips change.
    pub const REF_ROWS: Name = Name::new("agentvoice.ref_rows");
    /// A voice is made or deleted at a provider (through the filler of `agentvoice.cloner`).
    pub const VOICE_AT_PROVIDER: Name = Name::new("agentvoice.voice_at_provider");
    /// A pointer's state is settled by what the provider tells of its make.
    pub const TARGET_ROWS: Name = Name::new("agentvoice.target_rows");
}

/// The words a refusal of this pack can end in. `agentvoice.not_allowed` (the route to a provider closed) waits for
/// need G35 and is not declared until code ends in it.
pub mod words {
    use core_pack_api::base::register::Name;
    /// A call to speak has no voice it may use, and `agentvoice.fallback_voice` names none.
    pub const NO_VOICE: Name = Name::new("agentvoice.no_voice");
    /// The input, a stored row or a filler's answer does not read as its form.
    pub const UNREADABLE: Name = Name::new("agentvoice.unreadable");
    /// A pack of clips is not changed once stored: this voice and register already hold one.
    pub const REF_EXISTS: Name = Name::new("agentvoice.ref_exists");
    /// A pack of clips that is not the row it says it is (no clip, a clip with no audio, a name past the ceiling).
    pub const REF_INVALID: Name = Name::new("agentvoice.ref_invalid");
    /// No pack of clips for this voice and register at the call's place.
    pub const NO_SUCH_REF: Name = Name::new("agentvoice.no_such_ref");
    /// No pointer for this voice and provider at the call's place.
    pub const NO_SUCH_TARGET: Name = Name::new("agentvoice.no_such_target");
    /// The voice already has a pointer at this provider: look at it, or drop it first.
    pub const TARGET_EXISTS: Name = Name::new("agentvoice.target_exists");
    /// The provider's answer does not tell whether it holds a voice made by the pointer's act: the pointer stays.
    pub const CANNOT_TELL: Name = Name::new("agentvoice.cannot_tell");
    /// The filler refused, or answered that the make failed.
    pub const MAKE_FAILED: Name = Name::new("agentvoice.make_failed");
    /// A captured pack is removed only by the person it was captured from or by an Owner (data with no copy).
    pub const NOT_SUBJECT: Name = Name::new("agentvoice.not_subject");
    /// The body was called with a name that is not one of its verbs.
    pub const NO_SUCH_ENTRY: Name = Name::new("agentvoice.no_such_entry");

    pub const ERRORS: &[Name] =
        &[NO_VOICE, UNREADABLE, REF_EXISTS, REF_INVALID, NO_SUCH_REF, NO_SUCH_TARGET, TARGET_EXISTS, CANNOT_TELL, MAKE_FAILED, NOT_SUBJECT, NO_SUCH_ENTRY];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> AgentVoicesBody {
    AgentVoicesBody::new()
}
