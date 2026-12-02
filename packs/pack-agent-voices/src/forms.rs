//! The pack's forms, encoded with postcard: the `args` inside the core's frame (`core_pack_api::ActInput::args`), the
//! output of each verb, the stored rows, and the forms of the port `agentvoice.cloner`. A filler spells the port's
//! forms again field by field, in this order (postcard is positional).

use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::decls::grant::Holder;
use core_pack_api::rows::scope::Moment;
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
    pub const TARGET_LOOK: Name = Name::new("agentvoice.form.target_look");
    pub const TARGET_LOOKED: Name = Name::new("agentvoice.form.target_looked");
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
    /// goes with that person's erase. No yes of the person is asked: on the Owner's own machine the Owner decides.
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

/// The ids of the kept login a filler signs in with at the provider: never a value (the form of `model-routing`'s
/// `LoginHandle`, field by field).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderLogin {
    pub login: Id,
    /// The provider account's id: the account the voice is made in.
    pub account: Id,
}

/// The route to a provider, as a `model.provider` row of `model-routing` holds it (the form of its `Route`, field by
/// field): the filler sends there and to nowhere else. Until need G35 the core does not judge it before a clip leaves.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderRoute {
    /// The provider's name in the catalogue.
    pub provider: String,
    /// The filler's protocol for the provider (its own codec name).
    pub codec: String,
    /// The bare host; none for a provider on this machine.
    pub host: Option<String>,
    /// The base path the filler's own paths follow, e.g. `/v1`.
    pub base_path: String,
    pub login: Option<ProviderLogin>,
}

impl ProviderRoute {
    pub fn is_empty(&self) -> bool {
        self == &ProviderRoute::default()
    }
}

/// `agentvoice.target.make`: make `voice` at `provider` through the pack `filler` (the filler of `agentvoice.cloner`
/// for that provider), over `route`. The price is the frame's `amount`; the payer is the line of the place.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetMake {
    pub voice: String,
    pub provider: Name,
    pub filler: Name,
    pub route: ProviderRoute,
    /// The name the voice gets at the provider.
    pub name: String,
    /// The language of the clips, as a BCP 47 tag (`en`, `ja`).
    pub language: String,
    /// Send the voice's generated packs too. A generated pack is optional, never the only source.
    pub include_generated: bool,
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

/// What `agentvoice.target.make` answers: the pointer's state, and the intake row its provider's id crossed (kept whole).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetStateSeen {
    pub state: TargetState,
    pub crossed: Vec<IntakeRow>,
}

/// `agentvoice.target.look`: the pointer whose make is asked about at the provider.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetLook {
    pub voice: String,
    pub provider: Name,
}

/// What `agentvoice.target.look` answers.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum TargetLooked {
    /// The pointer stands in this state; `crossed`: the intake row a provider's id told now crossed (kept whole).
    Stands { state: TargetState, crossed: Vec<IntakeRow> },
    /// The provider documents it holds no voice made by the pointer's act: the make failed and the pointer is gone.
    Failed,
    /// No pointer stands: its last drop, with the end told of its delete so far.
    Dropped { dropped: TargetDropped },
}

/// `agentvoice.target.drop`: the pointer to drop.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetDrop {
    pub voice: String,
    pub provider: Name,
}

/// What `agentvoice.target.drop` answers, and a look at the pointer's last drop: whether the provider's copy was asked
/// to go (a make the provider documents it holds none of leaves nothing to delete), and its end in three states:
/// `Some(true)` deleted, `Some(false)` not deleted (told, `word` says why), `None` not known yet (the delete leaves
/// after the commit and no end is told) or nothing was asked.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct TargetDropped {
    pub asked_provider: bool,
    pub deleted: Option<bool>,
    /// The provider's or the core's word when told not deleted; empty otherwise.
    pub word: String,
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
    pub route: ProviderRoute,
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
    pub route: ProviderRoute,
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
    pub route: ProviderRoute,
    pub provider_voice_id: String,
    /// The drop's act id: the filler tells the delete's end under it (`agentvoice.cloner.told`).
    pub act: Id,
}

/// What `agentvoice.cloner.delete` answers: `true`, the provider deleted it and the filler knows it inside the act;
/// `false`, not known inside the act (its request leaves after the commit): the end comes by `agentvoice.cloner.told`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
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
    /// The route every later call of the port for this pointer goes over (the make's own).
    #[serde(default, skip_serializing_if = "ProviderRoute::is_empty")]
    pub route: ProviderRoute,
    /// The fingerprint of the exact clips sent: a pointer whose clips changed or were removed is stale and not handed.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub clips_digest: Option<Id>,
    /// Whether the make sent the voice's generated packs.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub include_generated: bool,
}

/// A row of `agentvoice.target_drop`: a pointer's last drop that sent a delete, kept under the pointer's key so a
/// later look shows the end told of it. It holds no voice label and no person: the filler, the act, the end.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DropRow {
    pub filler: Name,
    pub act: Id,
    pub deleted: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub word: String,
}

/// A row of `agentvoice.told_make`: the end a filler told of a make that left after its act's commit, kept under the
/// make's act id and the teller until an act shown the pointer settles the pointer from it. No voice label, no name,
/// no address: the make's act, the teller, the end, the provider's id, the bounded word and the moment it was told.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToldMakeRow {
    pub act: Id,
    pub teller: Holder,
    pub done: bool,
    pub provider_voice_id: Option<String>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub word: String,
    pub at: Moment,
}
