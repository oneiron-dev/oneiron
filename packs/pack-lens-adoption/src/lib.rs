//! The **lens-adoption** pack: for each slot (one view of one pack at one place) it keeps which version of a lens is
//! live, and it makes a new version when asked: a regenerated version is offered with a true label of what it reads,
//! and by default a person selects it. It fills `lens.live` of the pack `lens` (the one filler) and offers the port
//! `lensadopt.generator`, whose filler writes a tree. Every name it declares is here.

mod body;
mod compare;
mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use body::LensAdoptionBody;
pub use declaration::declaration;

use core_pack_api::base::register::Name;

/// The pack's own name: every name it declares sits under it.
pub const PACK: Name = Name::new("lensadopt");

pub mod kinds {
    use core_pack_api::base::register::Name;
    /// One row per selection, clear or offer of a slot, and how its lens is made: rows that are not changed and
    /// meet as a set.
    pub const SLOT: Name = Name::new("lensadopt.slot");
    /// Who proposed a version: one row for each version and proposer, written when a regeneration proposes.
    pub const PROPOSER: Name = Name::new("lensadopt.proposer");
    /// The words a slot's lens is made from: an entity of Memory's with a text document.
    pub const INTENT: Name = Name::new("lensadopt.intent");
    /// The link of a slot to its intent at a place: a row keyed under the intent, taken by its erase. Read by this
    /// pack alone; no other pack leans on it.
    pub const INTENT_LINK: Name = Name::new("lensadopt.intent_link");
}

/// Its verbs. Each is also the power a caller's Grant must name.
pub mod verbs {
    use core_pack_api::base::register::Name;
    pub const SELECT: Name = Name::new("lensadopt.select");
    pub const CLEAR: Name = Name::new("lensadopt.clear");
    pub const REGEN: Name = Name::new("lensadopt.regen");
    /// What `lensadopt.regen` does, and a layout-only version is selected in the same act when
    /// `lensadopt.adopt_layout_only` is on. A power of its own.
    pub const REGEN_AND_ADOPT: Name = Name::new("lensadopt.regenerate_and_adopt");
    /// Names the pack that fills the generator for a slot. A power of its own.
    pub const GENERATOR_SET: Name = Name::new("lensadopt.generator.set");
    pub const INTENT_SAVE: Name = Name::new("lensadopt.intent.save");
    pub const LIVE: Name = Name::new("lensadopt.live");
    pub const OFFERS: Name = Name::new("lensadopt.offers");
    pub const COMPARE: Name = Name::new("lensadopt.compare");
    /// The entry that fills `lens.live.version` (only the core calls it).
    pub const FILL_LENS_LIVE: Name = Name::new("lensadopt.fill.lens_live");
}

/// The port this pack offers: a filler writes a tree from an intent.
pub mod port {
    use core_pack_api::base::register::Name;
    pub const GENERATOR: Name = Name::new("lensadopt.generator");
    pub const GENERATE: Name = Name::new("lensadopt.generator.generate");
}

/// The names of `lens` this pack calls and fills (as `pack-lens` declares them).
pub mod lens {
    use core_pack_api::base::register::Name;
    pub const CHECK: Name = Name::new("lens.check");
    pub const PROPOSE: Name = Name::new("lens.propose");
    pub const WITHDRAW: Name = Name::new("lens.withdraw");
    pub const EXPORT: Name = Name::new("lens.export");
    pub const LIVE_PORT: Name = Name::new("lens.live");
    pub const LIVE_VERSION: Name = Name::new("lens.live.version");
}

/// Its Setting keys.
pub mod keys {
    use core_pack_api::base::register::Name;
    /// On: the proposer of a version with the same reads and actions and another layout may select it, and
    /// `lensadopt.regenerate_and_adopt` selects such a version in its own act.
    pub const ADOPT_LAYOUT_ONLY: Name = Name::new("lensadopt.adopt_layout_only");
    /// On: the proposer of a version may select it.
    pub const SELECT_OWN_PROPOSAL: Name = Name::new("lensadopt.select_own_proposal");
    /// The most bytes an intent may have (the old `LENS_INTENT_MAX_BYTES`, 16,384).
    pub const INTENT_TEXT_MAX: Name = Name::new("lensadopt.intent_text_max");
}

/// The one effect its writes reach: the rows of slots change. Unguarded.
pub const EFFECT_ROWS: Name = Name::new("lensadopt.rows");

/// The unit a regeneration is quoted in: credit of the model the generator calls.
pub const UNIT_MODEL_CREDIT: Name = Name::new("lensadopt.unit.model_credit");

/// The words a refusal or a receipt of this pack can end in.
pub mod words {
    use core_pack_api::base::register::Name;
    /// The proposer of a version asked to select it, and `lensadopt.select_own_proposal` is off.
    pub const OWN_PROPOSAL: Name = Name::new("lensadopt.own_proposal");
    /// The input's arguments do not read as the verb's form.
    pub const INPUT_UNREADABLE: Name = Name::new("lensadopt.input_unreadable");
    /// The slot's live version is not the one the caller expected to replace.
    pub const NOT_EXPECTED: Name = Name::new("lensadopt.not_expected");
    /// The version is not a version of `lens` this caller is shown, or its fingerprint is another.
    pub const NO_SUCH_VERSION: Name = Name::new("lensadopt.no_such_version");
    /// An intent that is empty or only whitespace.
    pub const INTENT_EMPTY: Name = Name::new("lensadopt.intent_empty");
    /// An intent longer than `lensadopt.intent_text_max`.
    pub const INTENT_TOO_LONG: Name = Name::new("lensadopt.intent_too_long");
    /// No intent was saved for the slot.
    pub const NO_INTENT: Name = Name::new("lensadopt.no_intent");
    /// The slot names no pack that fills the generator: no new version is made.
    pub const NO_GENERATOR: Name = Name::new("lensadopt.no_generator");
    /// A call of another pack answered otherwise than its published form.
    pub const ANSWER_UNREADABLE: Name = Name::new("lensadopt.answer_unreadable");
    /// Two versions of another kit or contract, or whose fingerprint and reads disagree, cannot be compared.
    pub const NOT_COMPARABLE: Name = Name::new("lensadopt.not_comparable");
    /// The body was called with a name that is none of its entries.
    pub const NO_SUCH_ENTRY: Name = Name::new("lensadopt.no_such_entry");

    pub const ALL: &[Name] =
        &[OWN_PROPOSAL, INPUT_UNREADABLE, NOT_EXPECTED, NO_SUCH_VERSION, INTENT_EMPTY, INTENT_TOO_LONG, NO_INTENT, NO_GENERATOR, ANSWER_UNREADABLE, NOT_COMPARABLE, NO_SUCH_ENTRY];
}

/// The words a done write's receipt ends in.
pub mod receipts {
    use core_pack_api::base::register::Name;
    pub const SELECTED: Name = Name::new("lensadopt.selected");
    pub const CLEARED: Name = Name::new("lensadopt.cleared");
    /// A layout-only version was offered.
    pub const OFFERED: Name = Name::new("lensadopt.offered");
    /// A version that reads more or other rows was offered.
    pub const READS_MORE: Name = Name::new("lensadopt.reads_more");
    /// A version with the same reads whose controls stand for other verb calls was offered.
    pub const ACTIONS_CHANGED: Name = Name::new("lensadopt.actions_changed");
    pub const ROLLED_BACK: Name = Name::new("lensadopt.rolled_back");

    pub const ALL: &[Name] = &[SELECTED, CLEARED, OFFERED, READS_MORE, ACTIONS_CHANGED, ROLLED_BACK];
}

/// The compiled body a host adds beside [`declaration`].
pub fn body() -> LensAdoptionBody {
    LensAdoptionBody::new()
}
