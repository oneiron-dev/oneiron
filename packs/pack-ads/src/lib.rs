//! The **ads** pack: what a creative is, and how its measured results and a person's edits decide the next one.
//! `// CHOICE[ADS-1]` it has no body first: words, skills, the four rules of measuring and three kinds of Memory's.
//! It writes nothing, runs nothing, publishes nothing and spends nothing. Its rows are written by others: a creative
//! by an agent or a person, a result by a platform's connector (not guarded yet: ADS-RESULT-WRITER), a reference by
//! a person (NOTES.md, "Writers"). The comparison leaves out a result whose stored writer is `Human` or `Agent`;
//! among the others today's store cannot tell the platform's connector from another pack or a machine: that guard
//! is the core's writer admission for a kind (G139), and until it lands a result is believed no further than its
//! writer's class goes.
//!
//! A host adds it with [`declaration`] alone: a pack with no body brings no code.

mod declaration;
pub mod forms;

#[cfg(test)]
mod tests;

pub use declaration::{FILES, SKILLS, VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("ads");

/// The three kinds, each a row of Memory's (forms and writers: [`forms`]).
pub mod kinds {
    use core_pack_api::base::register::Name;
    /// A claim on an artifact of `artifacts`: the brief it came from, the hook, the platform, its state.
    pub const CREATIVE: Name = Name::new("ads.creative");
    /// A record of one creative's measured numbers on one platform for one date, with the definitions they were
    /// counted under. Meant to be written by a platform's connector; nothing guards that yet (ADS-RESULT-WRITER).
    pub const RESULT: Name = Name::new("ads.result");
    /// A record of a public ad kept as an example: its address and a kept picture, and no number.
    pub const REFERENCE: Name = Name::new("ads.reference");
}

/// The text for models that says what the pack is for, what writes its rows, and what an agent needs.
pub const PACK_FILE: &str = "PACK.md";
pub const PACK_TEXT: &[u8] = include_bytes!("../PACK.md");

/// The four rules of measuring, as text (`// CHOICE[ADS-1]`; ruling (b): defaults with their reasons, they refuse nothing).
pub const RULES_FILE: &str = "rules/measuring.md";
pub const RULES_TEXT: &[u8] = include_bytes!("../rules/measuring.md");

/// The definitions of the three kinds for a writer and a reader: every field, its spelling and its writer.
pub const DEFINITIONS_FILE: &str = "definitions/kinds.md";
pub const DEFINITIONS_TEXT: &[u8] = include_bytes!("../definitions/kinds.md");

/// The skills it ships, by name. Each sits at `skills/<name>/SKILL.md`, the place `skills` publishes for a
/// shipped skill.
pub mod skills {
    /// From one brief, write several variants of a creative, each a file and a draft claim.
    pub const BRIEF_TO_VARIANTS: &str = "ads-brief-to-variants";
    /// Write the opening lines a creative starts with.
    pub const HOOKS: &str = "ads-hooks";
    /// Write the page a creative sends people to.
    pub const PAGE_COPY: &str = "ads-page-copy";
    /// Review a draft creative before a person approves it.
    pub const REVIEW: &str = "ads-review";
    /// Compare the results of creatives under the four rules of measuring.
    pub const COMPARISON: &str = "ads-comparison";
}
