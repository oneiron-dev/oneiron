//! The **owner-ops** pack: words and skills that help an owner make his own operating decisions (what to
//! delegate and to whom, how much authority an agent or a person holds, which guard rails stand, how long the
//! cash lasts, whom to hire). It has no body: it advises on Grants and Settings and gives none. The Owner acts
//! through the core's own verbs, which the skills name.
//!
//! What it declares: no kind, no verb, no Setting, no job, no hook, no port, no Grant for itself; the files
//! `PACK.md` and one `skills/<name>/SKILL.md` per skill ([`skills`]).

mod declaration;

#[cfg(test)]
mod tests;

pub use declaration::{VERSION, declaration};

use core_pack_api::base::register::Name;

/// The pack's own name.
pub const PACK: Name = Name::new("owner-ops");

/// The text for models that says what the pack is for. The core stores and hashes it and does not read it.
pub const PACK_FILE: (&str, &[u8]) = ("PACK.md", include_bytes!("../PACK.md"));

/// The skills it ships, each as (its name, its declared path, its bytes). The path is the form the pack `skills`
/// looks for: `skills/<name>/SKILL.md`, the name the same text as the field `name` inside the file.
pub mod skills {
    /// Prepare one delegation for the Owner as a note: which agent or person, which verbs, at which place.
    pub const DELEGATION: (&str, &str, &[u8]) =
        ("owner-delegation", "skills/owner-delegation/SKILL.md", include_bytes!("../skills/owner-delegation/SKILL.md"));
    /// Read who holds which power where, and propose a narrower or a wider Grant; the Owner gives or takes back.
    pub const AUTHORITY: (&str, &str, &[u8]) =
        ("owner-authority", "skills/owner-authority/SKILL.md", include_bytes!("../skills/owner-authority/SKILL.md"));
    /// Explain risky and normal Settings, and propose a change of one; the Owner makes it.
    pub const GUARD_RAILS: (&str, &str, &[u8]) =
        ("owner-guard-rails", "skills/owner-guard-rails/SKILL.md", include_bytes!("../skills/owner-guard-rails/SKILL.md"));
    /// Work out how long the cash lasts from the lines the Owner shows, and advise; it sets no cap.
    pub const CASH_RUNWAY: (&str, &str, &[u8]) =
        ("owner-cash-runway", "skills/owner-cash-runway/SKILL.md", include_bytes!("../skills/owner-cash-runway/SKILL.md"));
    /// Prepare a hiring decision (a person, an agent or a vendor) and say where each duty sits; it screens no one.
    pub const HIRING: (&str, &str, &[u8]) =
        ("owner-hiring", "skills/owner-hiring/SKILL.md", include_bytes!("../skills/owner-hiring/SKILL.md"));

    /// Every skill, in the order of the brief's section 2.
    pub const ALL: [(&str, &str, &[u8]); 5] = [DELEGATION, AUTHORITY, GUARD_RAILS, CASH_RUNWAY, HIRING];
}
