//! The **search-visibility** pack: words and skills that help an owner make his product found in web search, in
//! the answers of AI assistants and in app-store listings. It has NO body: no verb, no kind, no Setting, no job,
//! no hook (the pack brief `search-visibility`, section 2). What an agent finds with its skills is kept by other
//! packs: a page by `web.keep` of `web-access`, a finding by `notes.note.put` of `notes` (CHOICE[SV-1]).
//!
//! The four skills (CHOICE[SV-2]) sit at `skills/<name>/SKILL.md`, the form the pack `skills` publishes, and are
//! declared as files of this pack, so the core pins each by its hash with the declaration.

use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, FileDecl, Version};

/// The pack's own name.
pub const PACK: Name = Name::new("search-visibility");
/// Its version.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The text for models: what the pack is, its skills, and the powers an agent that uses them needs.
pub const PACK_FILE: &str = "PACK.md";

/// Its skills, by name: the folder `skills/<name>/` and the field `name` of the file.
pub mod skills {
    /// Audit one page of the owner's site for how a search engine reads it.
    pub const AUDIT_SITE_FOR_SEARCH: &str = "audit-site-for-search";
    /// Write or mend a page so that an AI assistant can answer from it correctly.
    pub const WRITE_FOR_AI_ANSWERS: &str = "write-for-ai-answers";
    /// Draft or review an app-store listing; nothing is sent to a store.
    pub const APP_STORE_LISTING: &str = "app-store-listing";
    /// Read where the product stands today in web search and in AI answers.
    pub const READ_SEARCH_STANDING: &str = "read-search-standing";
}

/// Every file the pack declares, path and bytes, in the order of the declaration.
pub const FILES: [(&str, &[u8]); 5] = [
    (PACK_FILE, include_bytes!("../PACK.md")),
    ("skills/audit-site-for-search/SKILL.md", include_bytes!("../skills/audit-site-for-search/SKILL.md")),
    ("skills/write-for-ai-answers/SKILL.md", include_bytes!("../skills/write-for-ai-answers/SKILL.md")),
    ("skills/app-store-listing/SKILL.md", include_bytes!("../skills/app-store-listing/SKILL.md")),
    ("skills/read-search-standing/SKILL.md", include_bytes!("../skills/read-search-standing/SKILL.md")),
];

/// The declaration: a pack with no body whose only items are its files. It asks for no power: the agent that
/// uses the skills is given `web.search`, `web.fetch`, `web.keep` and `notes.note.put` by the Owner (`PACK.md`).
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.files = FILES.iter().map(|(path, bytes)| FileDecl::of(path, bytes)).collect();
    d
}

#[cfg(test)]
mod tests;
