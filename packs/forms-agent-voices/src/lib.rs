//! The forms of `agentvoice.voice_for` (the voice a call to speak gets) and of the port `agentvoice.cloner`, which
//! makes a voice at a provider, looks for it and deletes it. Every other crate that sends or reads one names this
//! crate: `pack-agent-voices` is the publisher, and no other crate spells a type of it. Postcard, the fields and the
//! cases in the order written here.
//!
//! A field is added at the end of a form and a case at the end of an enum; nothing is taken out or moved. A form that
//! grew keeps its earlier bytes in `kept_bytes.tsv`, where each line is one value of one form: a line is added there and
//! none is ever changed (`tests/kept_bytes.rs`).
//!
//! The kinds of row `pack-agent-voices` keeps are in [`kinds`]: a pack that hears or reads one names the constant. To
//! name a kind loads nothing, so a pack may still hear a kind of a pack that is not installed.

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use forms_model_slot::Route;
use serde::{Deserialize, Serialize};

/// The kinds of row `agent-voices` keeps, each in a table of its own.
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

/// One reference clip: its audio, the audio's media type (`audio/wav`), and the words spoken in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub media_type: String,
    pub audio: Vec<u8>,
    pub words: String,
}

/// A pointer's state, as the provider gives it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetState {
    /// Asked; the provider's answer is not known yet.
    Making,
    /// The provider holds the voice until it is verified there (its own step, answered by the person there).
    Awaiting,
    /// The provider holds the voice and renders in it.
    Verified,
}

/// `agentvoice.voice_for`: the voice a call to speak at `provider` gets. `clip_each_call`: the offer takes the clips
/// with each call (else it renders in a voice made there). `register`: the register wanted; none, the first.
/// `include_generated`: a generated pack may be handed (never when it is the voice's only source).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceFor {
    pub voice: String,
    pub provider: Name,
    pub clip_each_call: bool,
    pub register: Option<String>,
    pub include_generated: bool,
}

/// What `agentvoice.voice_for` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceGiven {
    /// Render in the provider's copy, by its id there.
    Target { provider_voice_id: String },
    /// Send these clips with the call. `voice` is the voice they are of (the fallback's, when it stood in).
    Clips {
        voice: String,
        register: String,
        clips: Vec<Clip>,
    },
}

/// `agentvoice.cloner.make`: make a voice from clips. `act` is the make's act id: the far side finds the voice again
/// by it (a look-up after a crash).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMake {
    pub act: Id,
    pub provider: Name,
    /// The route and the login the make's input named: where the filler sends, signed in with the login named by its
    /// handle only.
    pub route: Route,
    pub name: String,
    pub language: String,
    pub clips: Vec<Clip>,
}

/// What `agentvoice.cloner.make` answers. `provider_voice_id` is none while the request has not been answered.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMade {
    pub provider_voice_id: Option<String>,
    pub state: TargetState,
}

/// `agentvoice.cloner.look`: what became of the make of act `act` at `provider`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneLook {
    pub act: Id,
    pub provider: Name,
    /// The make's own route, kept in the pointer.
    pub route: Route,
}

/// What `agentvoice.cloner.look` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloneSeen {
    /// The provider holds a voice made by that act.
    Made {
        provider_voice_id: String,
        state: TargetState,
    },
    /// The provider documents that it holds none (proof, not "a search found nothing").
    NotThere,
    /// The far side's answer does not tell: the make is left as it is.
    CannotTell,
}

/// `agentvoice.cloner.delete`: delete the provider's copy by its id there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDelete {
    pub provider: Name,
    /// The make's own route, kept in the pointer.
    pub route: Route,
    pub provider_voice_id: String,
    /// The drop's act id: the filler tells the delete's end under it (`agentvoice.cloner.told`).
    pub act: Id,
}

/// What `agentvoice.cloner.delete` answers: `true`, the provider deleted it and the filler knows it inside the act;
/// `false`, not known inside the act (its request leaves after the commit): the end comes by `agentvoice.cloner.told`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDeleted {
    pub deleted: bool,
}

/// Which request of the filler a told end is of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToldOf {
    Made,
    Deleted,
}

/// `agentvoice.cloner.told`: the end of a filler's make or delete that left after its act's commit, told from the
/// filler's own outcome entry. `act`: the make's act (`CloneMake::act`) or the drop's (`CloneDelete::act`).
/// `word`: when not done, the provider's or the core's word (a name, bounded); empty when done. No answer bytes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneTold {
    pub act: Id,
    pub what: ToldOf,
    pub done: bool,
    pub provider_voice_id: Option<String>,
    pub word: String,
}
