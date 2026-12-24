//! Storage tiers (objective 52, the first half of `a-program-names-the-tier-of-a-thing`): WHO NAMES THE TIER of a thing
//! of the vault. A *packing* is a codec, a level, a piece size and whether a World or a project is packed as one unit;
//! a *place* is memory or the vault's folder; a *tier* is a named list of pairs of the two, one pair a copy, kept as
//! data in ONE Setting, `storage.tiers`. A small program kept as data (JavaScript in a kept record named by
//! `storage.policy`, run through `codemode.view`) and the pins say which tier each thing is at: a pin wins over the
//! program, the narrower pin over the wider, and a pin reaches only things inside the place where it is kept.
//!
//! The pack fills the core's port `store.tier_of` with `storage.tier_for_the_core`: the core hands a page of things and
//! is told a list of pairs for each. `storage.preview` runs any policy or pin dry. Nothing here moves a copy: the move
//! is the second half, and the core tells a mover. `storage.where`, the report a Grant gives to people, is not
//! declared until the row that makes it answer: a verb that cannot answer yet is not offered.

use core_pack_api::base::fingerprint::Purpose;
use core_pack_api::base::register::Name;
use core_pack_api::{Declaration, FormWalker};

mod body;
mod declaration;
pub mod forms;
pub mod naming;
pub mod pins;
pub mod policy;
#[cfg(test)]
mod tests;
pub mod tiers;

pub use body::TiersBody;
pub use declaration::VERSION;

pub const PACK: Name = Name::new("storage");

/// The one kind: a pin.
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A pin: a thing or a category (a kind, a World, a project) and a rule. Its table
    /// holds ids, names of kinds and of tiers, and no word of content.
    pub const PIN: Name = Name::new("storage.pin");
    pub const TABLE_PIN: Name = Name::new("storage.pin");
}

pub mod verbs {
    use core_pack_api::base::register::Name;
    /// Puts a pin on a subject (one pin a subject at a place: a second replaces the first).
    pub const PIN_PUT: Name = Name::new("storage.pin.put");
    /// Takes the pin on a subject out at the call's place (a shipped one at the vault's place).
    pub const PIN_DROP: Name = Name::new("storage.pin.drop");
    /// The pins in force at the call's place, the vault's and the shipped ones among them.
    pub const PINS: Name = Name::new("storage.pins");
    /// Where each thing of a page is to be kept: the entry that fills the core's port `store.tier_of` (only the core
    /// calls it; it is never callable by name).
    pub const TIER_FOR_THE_CORE: Name = Name::new("storage.tier_for_the_core");
    /// The one dry verb: runs any policy or pin dry and tells what would move and the bytes that frees. Nothing moves.
    pub const PREVIEW: Name = Name::new("storage.preview");
}

pub mod keys {
    use core_pack_api::base::register::Name;
    /// The tiers: a list, readiest first, of a name and its pairs (`tiers::Tiers`).
    pub const TIERS: Name = Name::new("storage.tiers");
    /// The days a large file or a long body is unused before the shipped policy names it cool.
    pub const COOL_AFTER_DAYS: Name = Name::new("storage.cool_after_days");
    /// Below this many bytes the policy and a pin on a category name nothing; a pin on one thing goes below it.
    pub const SMALLEST_BYTES: Name = Name::new("storage.smallest_bytes");
    /// The share of a place's size, in percent, at which the policy runs early there.
    pub const EARLY_SHARE: Name = Name::new("storage.early_share");
    /// The policy in force: the hex id of a kept `memory.record` holding its JavaScript; empty, the shipped one
    /// (`src/policies/by_last_use.js`).
    pub const POLICY: Name = Name::new("storage.policy");
}

pub mod effects {
    use core_pack_api::base::register::Name;
    /// The pins' rows.
    pub const PIN_ROWS: Name = Name::new("storage.pin_rows");
}

pub mod purposes {
    use core_pack_api::base::fingerprint::Purpose;
    /// The key of a pin's row: a fingerprint of its place and subject.
    pub const PIN: Purpose = Purpose::new("storage.pin");
}

pub mod words {
    use core_pack_api::base::register::Name;
    pub const NO_SUCH_ENTRY: Name = Name::new("storage.no_such_entry");
    pub const INPUT_UNREADABLE: Name = Name::new("storage.input_unreadable");
    /// A pin names a tier the Setting `storage.tiers` does not hold.
    pub const NO_SUCH_TIER: Name = Name::new("storage.no_such_tier");
    /// No pin is in force on the subject.
    pub const NO_PIN: Name = Name::new("storage.no_pin");
    /// The policy failed, never ended or answered what does not read: it named nothing, and nothing moves.
    pub const POLICY_FAILED: Name = Name::new("storage.policy_failed");
    pub const ERRORS: [Name; 5] = [
        NO_SUCH_ENTRY,
        INPUT_UNREADABLE,
        NO_SUCH_TIER,
        NO_PIN,
        POLICY_FAILED,
    ];
}

/// What the pack names of another pack's: the read the policy runs through.
pub mod outside {
    use core_pack_api::base::register::Name;
    pub const CODEMODE_VIEW: Name = Name::new("codemode.view");
}

/// The shipped policy: by last use (`src/policies/by_last_use.js`), declared with the pack's files.
pub const SHIPPED_POLICY: &str = include_str!("policies/by_last_use.js");
/// The path it is declared under.
pub const SHIPPED_POLICY_FILE: &str = "src/policies/by_last_use.js";

/// The purpose of a pin's key, as its name (`d.words.purposes`).
pub fn purpose_names() -> Vec<Name> {
    let purposes: [Purpose; 1] = [purposes::PIN];
    purposes.iter().map(|p| Name::new(p.as_str())).collect()
}

pub fn declaration() -> Declaration {
    declaration::declaration()
}

pub fn body() -> TiersBody {
    TiersBody::new()
}

/// Every form of the pack's verbs, for the door.
pub fn forms<W: FormWalker>(w: &mut W) {
    forms::walk(w)
}
