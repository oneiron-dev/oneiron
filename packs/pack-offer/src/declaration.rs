//! The declaration of the offer pack: a name, no body, and its files. Brief section 2: no kinds, no verbs, no
//! Settings, no jobs, no hooks, nothing heard, no port offered or filled, no Grant asked for itself, no role
//! presets, no words of its own, no outside requests.

use crate::{PACK, PACK_FILE, PACK_TEXT, skills};
use core_pack_api::{BodyForm, Declaration, FileDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Every skill the pack ships: its name and the bytes of its `SKILL.md`, in the order of brief section 2.
pub const SKILLS: [(&str, &[u8]); 5] = [
    (skills::PRICE_AND_TIERS, include_bytes!("../skills/offer-price-and-tiers/SKILL.md")),
    (skills::GUARANTEES_AND_TRIALS, include_bytes!("../skills/offer-guarantees-and-trials/SKILL.md")),
    (skills::PAYWALL, include_bytes!("../skills/offer-paywall/SKILL.md")),
    (skills::POSITIONING, include_bytes!("../skills/offer-positioning/SKILL.md")),
    (skills::BRIEF_SECTION, include_bytes!("../skills/offer-brief-section/SKILL.md")),
];

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    // The place `skills` publishes for a shipped skill: `skills/<name>/SKILL.md`, declared as a file of the pack.
    // Until the core's G14 lets `skills` read a declared file of another pack, nothing hands these bytes to
    // `skills.save`: a pack with no body has no entry to make that call from (NOTES.md, "Not done").
    d.files = std::iter::once(FileDecl::of(PACK_FILE, PACK_TEXT))
        .chain(SKILLS.iter().map(|(name, bytes)| FileDecl::of(&format!("skills/{name}/SKILL.md"), bytes)))
        .collect();
    d
}
