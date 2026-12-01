//! The pack's forms, encoded with postcard: the `args` inside the core's frame (`core_pack_api::ActInput::args`), the
//! output of each verb, the stored rows, and the forms of the port `agentvoice.cloner`. A filler spells the port's
//! forms again field by field, in this order (postcard is positional).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use serde::{Deserialize, Serialize};

/// The names of the forms, as the verbs' declarations give them. The port's forms are in [`crate::port`].
pub mod names {
    use core_pack_api::base::register::Name;
    pub const REF_ADD: Name = Name::new("agentvoice.form.ref_add");
    pub const REF_ADDED: Name = Name::new("agentvoice.form.ref_added");
    pub const REF_REMOVE: Name = Name::new("agentvoice.form.ref_remove");
    pub const REF_REMOVED: Name = Name::new("agentvoice.form.ref_removed");
    pub const TARGET_MAKE: Name = Name::new("agentvoice.form.target_make");
    pub const TARGET_STATE: Name = Name::new("agentvoice.form.target_state");
    pub const TARGET_DROP: Name = Name::new("agentvoice.form.target_drop");
    pub const TARGET_DROPPED: Name = Name::new("agentvoice.form.target_dropped");
    pub const VOICE_FOR: Name = Name::new("agentvoice.form.voice_for");
    pub const VOICE_GIVEN: Name = Name::new("agentvoice.form.voice_given");
}

/// One reference clip: its audio, the audio's media type (`audio/wav`), and the words spoken in it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Clip {
    pub media_type: String,
    pub audio: Vec<u8>,
    pub words: String,
}

/// Where a pack of clips came from.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Origin {
    /// Recorded from a person of the vault, by the person's id: the row is read by whoever may read that person and
    /// goes with that person's erase. No yes of the person is asked (the owner's ruling of 1 Dec 2026).
    Captured { person: Id },
    /// Samples captured from a design tool, by the tool's vendor name. Nobody's yes is needed.
    Designed { vendor: String },
    /// Audio a model made for an existing voice.
    Generated,
}

/// `agentvoice.ref.add`: a pack of clips for `voice` (a label the owner chose, e.g. `narrator`) in `register`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefAdd {
    pub voice: String,
    pub register: String,
    pub origin: Origin,
    pub clips: Vec<Clip>,
}

/// One intake row of `agentvoice.ref.intake`, by its name in the Setting's map.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum IntakeRow {
    ClipsPerPack,
    AudioBytesPerPack,
    RegisterBytes,
    WordsBytes,
    VendorBytes,
    ProviderVoiceIdBytes,
}

/// What `agentvoice.ref.add` answers: counts, and the intake rows the pack crossed (kept whole, reported).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefAdded {
    pub clips: u32,
    pub audio_bytes: u64,
    pub crossed: Vec<IntakeRow>,
}

/// `agentvoice.ref.remove`: the voice and register whose pack of clips goes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefRemove {
    pub voice: String,
    pub register: String,
}

/// What `agentvoice.ref.remove` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefRemoved {
    pub clips: u32,
}

/// `agentvoice.target.make`: make `voice` at `provider` through the pack `filler` (the filler of `agentvoice.cloner`
/// for that provider). The price is the frame's `amount`; the payer is the line of the place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetMake {
    pub voice: String,
    pub provider: Name,
    pub filler: Name,
    /// The name the voice gets at the provider.
    pub name: String,
    /// The language of the clips, as a BCP 47 tag (`en`, `ja`).
    pub language: String,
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

/// What `agentvoice.target.make` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetStateSeen {
    pub state: TargetState,
}

/// `agentvoice.target.drop`: the pointer to drop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetDrop {
    pub voice: String,
    pub provider: Name,
}

/// What `agentvoice.target.drop` answers: whether the provider's copy was asked to go (a pointer still making has
/// no id there to delete).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetDropped {
    pub asked_provider: bool,
}

/// `agentvoice.voice_for`: the voice a call to speak at `provider` gets. `clip_each_call`: the offer takes the clips
/// with each call (else it renders in a voice made there). `register`: the register wanted; none, the first.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VoiceFor {
    pub voice: String,
    pub provider: Name,
    pub clip_each_call: bool,
    pub register: Option<String>,
}

/// What `agentvoice.voice_for` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum VoiceGiven {
    /// Render in the provider's copy, by its id there.
    Target { provider_voice_id: String },
    /// Send these clips with the call. `voice` is the voice they are of (the fallback's, when it stood in).
    Clips { voice: String, register: String, clips: Vec<Clip> },
}

// ---------------------------------------------------------------------------------------------
// The port `agentvoice.cloner`
// ---------------------------------------------------------------------------------------------

/// `agentvoice.cloner.make`: make a voice from clips. `act` is the make's act id: the far side finds the voice again
/// by it (a look-up after a crash).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneMake {
    pub act: Id,
    pub provider: Name,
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
}

/// What `agentvoice.cloner.look` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CloneSeen {
    /// The provider holds a voice made by that act.
    Made { provider_voice_id: String, state: TargetState },
    /// The provider documents that it holds none (proof, not "a search found nothing").
    NotThere,
    /// The far side's answer does not tell: the make is left as it is.
    CannotTell,
}

/// `agentvoice.cloner.delete`: delete the provider's copy by its id there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDelete {
    pub provider: Name,
    pub provider_voice_id: String,
}

/// What `agentvoice.cloner.delete` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CloneDeleted {
    pub deleted: bool,
}

// ---------------------------------------------------------------------------------------------
// Stored rows (written in form by name, read with the strict reader)
// ---------------------------------------------------------------------------------------------

/// A row of `agentvoice.ref`: the pack of clips as it was added. Not changed once stored (AVOICE-I1).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct RefRow {
    pub voice: String,
    pub register: String,
    pub origin: Origin,
    pub clips: Vec<Clip>,
}

/// A row of `agentvoice.target`: the pointer at one provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetRow {
    pub voice: String,
    pub provider: Name,
    /// The pack that fills `agentvoice.cloner` for this provider: every later call of the port names it.
    pub filler: Name,
    /// The act that asked for the make: the far side finds the voice again by it.
    pub made_by_act: Id,
    pub provider_voice_id: Option<String>,
    pub state: TargetState,
    /// The persons whose captured clips were sent in the make: the pointer names their rows as its sources, so it is
    /// read only by whoever reads them all and goes with the erase of each, whatever becomes of the packs later.
    pub persons: Vec<Id>,
}
