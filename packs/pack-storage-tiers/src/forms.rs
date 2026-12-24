//! The pack's published forms: the arguments and the output of each verb. Every one is encoded with postcard,
//! fields in the order written here. Another pack spells these again in its own crate: do not change one.
//!
//! The entry of the core's port, `storage.tier_for_the_core`, takes and gives the core's own forms
//! (`store.tier_asked`, `store.tier_told`, declared once in `core_pack_api::tier_of`). A tier is named by the text of
//! its name in the Setting `storage.tiers`.

use core_pack_api::FormWalker;
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::store::RowKey;
use core_pack_api::tier_of::{Asked, Pair, Spot, Told};
use serde::{Deserialize, Serialize};

/// The names of the forms, as the declaration gives them.
pub mod names {
    use core_pack_api::base::register::Name;
    pub const PIN: Name = Name::new("storage.form.pin");
    pub const PIN_PUT: Name = Name::new("storage.form.pin_put");
    pub const PIN_ON: Name = Name::new("storage.form.pin_on");
    pub const PIN_DROPPED: Name = Name::new("storage.form.pin_dropped");
    pub const PINS_ASKED: Name = Name::new("storage.form.pins_asked");
    pub const PINS: Name = Name::new("storage.form.pins");
    pub const PREVIEW_ASKED: Name = Name::new("storage.form.preview_asked");
    pub const PREVIEW: Name = Name::new("storage.form.preview");
    /// The core's two forms of its port `store.tier_of`, as the core declares them.
    pub use core_pack_api::tier_of::{ASKED, TOLD};
}

/// What a pin is on: one thing, or a category of things.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum PinOn {
    Thing(RowKey),
    /// Every thing of one project.
    Project(Id),
    /// Every thing of one World.
    World(Id),
    /// Every thing of a kind, and of each kind under its name (`grant` is every `grant.*`).
    Kind(Name),
}

/// What a pin says of the tier of what it is on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Rule {
    /// At this tier.
    At(String),
    /// At this tier or a readier one.
    AtLeast(String),
    /// At any tier but this one.
    Never(String),
}

/// `storage.pin.put`: a pin; and one pin as `storage.pins` shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pin {
    pub on: PinOn,
    pub rule: Rule,
}

/// The answer of `storage.pin.put`: the rule that stood on the subject before, if one did.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinPut {
    pub replaced: Option<Rule>,
}

/// The answer of `storage.pin.drop`: the rule taken out, and whether the pack shipped it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinDropped {
    pub was: Rule,
    pub shipped: bool,
}

/// `storage.pins`: nothing to say; every pin in force at the call's place is shown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinsAsked {}

/// The answer of `storage.pins`: the pins in force, the shipped ones that were not taken out among them.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pins {
    pub pins: Vec<PinShown>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PinShown {
    pub pin: Pin,
    /// The pack ships it (a pin put on a shipped subject replaces the shipped one, and is not).
    pub shipped: bool,
}

/// `storage.preview`: a page of things as the core hands one, each place's size and fill with it, and the policy and
/// the pins to run it with, dry. `None`: those in force.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PreviewAsked {
    pub page: Asked,
    /// A policy's JavaScript.
    pub policy: Option<String>,
    pub pins: Option<Vec<Pin>>,
}

/// The answer of `storage.preview`: what would move and the bytes that frees. Nothing moved.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Preview {
    /// Each thing that would move, in the page's order.
    pub moves: Vec<Move>,
    /// Each place a copy would leave, with the bytes freed there.
    pub frees: Vec<Freed>,
    /// The policy failed or never ended, with its word: it named nothing and nothing would move.
    pub failed: Option<Name>,
}

/// One thing that would move: from the tier it is at (`None`: at none the Setting holds) to the tier it would be
/// at, and the pairs it would be kept at.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Move {
    pub key: RowKey,
    pub from: Option<String>,
    pub to: String,
    pub pairs: Vec<Pair>,
}

/// The bytes a place would have free that it has not now: those of each thing whose copy would leave it, counted
/// as the thing's bytes not packed. A copy packed again where it stands frees what only its packing tells, and is
/// not counted.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Freed {
    pub spot: Spot,
    pub bytes: u64,
}

/// Every form of the pack's verbs, for the door.
pub fn walk<W: FormWalker>(w: &mut W) {
    w.form::<Pin>(names::PIN);
    w.form::<PinPut>(names::PIN_PUT);
    w.form::<PinOn>(names::PIN_ON);
    w.form::<PinDropped>(names::PIN_DROPPED);
    w.form::<PinsAsked>(names::PINS_ASKED);
    w.form::<Pins>(names::PINS);
    w.form::<PreviewAsked>(names::PREVIEW_ASKED);
    w.form::<Preview>(names::PREVIEW);
    w.form::<Asked>(names::ASKED);
    w.form::<Told>(names::TOLD);
}
