//! The declaration of the ads pack: a name, no body, three kinds of Memory's and its files. No verb, no Setting, no
//! job, no hook, nothing heard, no port offered or filled, no Grant asked for itself, no role preset, no words of its
//! own, no outside request, no effect reached (ADS-I3: nothing is published and nothing is spent by this pack).
//! `// CHOICE[ADS-2]` no spend cap of its own: the cap of spend is the cap of a line, and a Grant may carry a maximum.
//! `// CHOICE[ADS-3]` "a person approves each creative before it runs" is the mode of the connector's publish verb
//! at Check-in, not a key here.

use crate::{DEFINITIONS_FILE, DEFINITIONS_TEXT, PACK, PACK_FILE, PACK_TEXT, RULES_FILE, RULES_TEXT, kinds, skills};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM, TABLE_RECORD};
use core_pack_api::rows::store::{Indexed, KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, FileDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// Every file the pack ships: its declared path and its bytes. The skills sit at `skills/<name>/SKILL.md`.
pub const FILES: [(&str, &[u8]); 8] = [
    (PACK_FILE, PACK_TEXT),
    (RULES_FILE, RULES_TEXT),
    (DEFINITIONS_FILE, DEFINITIONS_TEXT),
    (concat!("skills/", "ads-brief-to-variants", "/SKILL.md"), include_bytes!("../skills/ads-brief-to-variants/SKILL.md")),
    (concat!("skills/", "ads-hooks", "/SKILL.md"), include_bytes!("../skills/ads-hooks/SKILL.md")),
    (concat!("skills/", "ads-page-copy", "/SKILL.md"), include_bytes!("../skills/ads-page-copy/SKILL.md")),
    (concat!("skills/", "ads-review", "/SKILL.md"), include_bytes!("../skills/ads-review/SKILL.md")),
    (concat!("skills/", "ads-comparison", "/SKILL.md"), include_bytes!("../skills/ads-comparison/SKILL.md")),
];

/// The skills' names in the order of [`FILES`] (each path is `skills/<name>/SKILL.md`; a test holds the two alike).
pub const SKILLS: [&str; 5] = [skills::BRIEF_TO_VARIANTS, skills::HOOKS, skills::PAGE_COPY, skills::REVIEW, skills::COMPARISON];

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.kinds = declared_kinds();
    // Until the core's G14 lets `skills` read a declared file of another pack, nothing reads these bytes in a vault.
    d.files = FILES.iter().map(|(path, bytes)| FileDecl::of(path, bytes)).collect();
    d
}

/// The three kinds. Each travels (the default). What each writer OWES, so that an erase reaches what it writes
/// (the forms and the same lines: `forms.rs`, NAMES.md):
/// - `ads.creative`: subject = the artifact's entity, `written_from = [the artifact's row key]`. The claim's key
///   starts with the artifact's id and names it as its source: the artifact's erase takes the claim.
/// - `ads.result`: `written_from = [the artifact's row key, the creative claim's key]`: an erase of either takes it.
/// - `ads.reference`: `written_from = [the kept picture's artifact row key]`: the picture's erase takes it; an erase
///   of the reference by hand takes the reference.
fn declared_kinds() -> Vec<KindDecl> {
    // Each goes with its lineage and archive mark, as Memory's own kinds do.
    let kind = |name, table, shape| KindDecl { erased_with: vec![KIND_LINEAGE, KIND_ARCHIVE_MARK], ..KindDecl::new(name, table, shape) };
    // A creative is found by its subject through the graph; no words of it are indexed. Records are indexed nowhere.
    let mut creative = kind(kinds::CREATIVE, TABLE_CLAIM, Shape::Claim).both_stand();
    creative.indexed = Indexed { words: false, vector: false, graph: true };
    vec![creative, kind(kinds::RESULT, TABLE_RECORD, Shape::Record), kind(kinds::REFERENCE, TABLE_RECORD, Shape::Record)]
}
