//! The **search-visibility** pack: words and skills that help an owner's product be found in web search, in
//! the answers of AI assistants and in app-store listings. It has NO body: no verb, no kind, no Setting, no job,
//! no hook. What an agent finds with its skills is kept by other packs: a page by `web.keep` of the pack `web`, a
//! finding by `notes.note.put` of `notes` (CHOICE[SV-1]).
//!
//! The four skills (CHOICE[SV-2]) sit at `skills/<name>/SKILL.md` and are declared as files of this pack: the
//! install keeps each file's path, length and hash with the declaration, not its bytes.

use core_pack_api::base::register::Name;
use core_pack_api::{BodyForm, Declaration, FileDecl, Version};

/// The pack's own name.
pub const PACK: Name = Name::new("search-visibility");
/// Its version.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Every file the pack declares, path and bytes, in the order of the declaration: `PACK.md`, the text for models,
/// then the four skills, each at `skills/<name>/SKILL.md` with `<name>` the field `name` of the file.
pub const FILES: [(&str, &[u8]); 5] = [
    ("PACK.md", include_bytes!("../PACK.md")),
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
