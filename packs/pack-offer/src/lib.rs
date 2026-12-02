//! The **offer** pack: words and skills that help the owner set the price, the tiers, the guarantees, the trials
//! and the paywalls of his product, with its positioning, and gather them in one note. It has no body: no verb, no
//! job, no hook, no row, no Setting. What an agent writes with the skills today is an ordinary note of the `notes`
//! pack (`notes.note.put`): a temporary way until `notes` has a kind for a brief (NOTES.md, need OFFER-N1).
//!
//! A host adds it with [`declaration`] alone: a pack with no body brings no code.

mod declaration;

#[cfg(test)]
mod tests;

pub use declaration::{SKILLS, VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("offer");

/// The text for models that says what the pack is for and what the agent that uses it needs.
pub const PACK_FILE: &str = "PACK.md";
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The skills it ships, by name (`// CHOICE[OFFER-2]`: these five). Each sits at
/// `skills/<name>/SKILL.md`, the place the pack `skills` publishes for a shipped skill.
pub mod skills {
    /// Set the price and the tiers of one product.
    pub const PRICE_AND_TIERS: &str = "offer-price-and-tiers";
    /// Choose a guarantee and a trial, and say what each costs if it is used.
    pub const GUARANTEES_AND_TRIALS: &str = "offer-guarantees-and-trials";
    /// Decide what sits behind a paywall and where the paywall shows.
    pub const PAYWALL: &str = "offer-paywall";
    /// Say who the product is for, against what, and why it wins there.
    pub const POSITIONING: &str = "offer-positioning";
    /// Gather the offer of one product in one ordinary note of the `notes` pack.
    pub const BRIEF_SECTION: &str = "offer-brief-section";
}
