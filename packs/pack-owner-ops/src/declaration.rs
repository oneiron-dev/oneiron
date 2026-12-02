//! The declaration of owner-ops: data only. No body, so no verb, job or hook (the core refuses a body-less pack
//! that declares one); no kind (a decision an agent prepares is a note of `notes`); no Setting (a pack of files may
//! declare keys only once G194 is closed, and none is needed); no Grant asked for itself.

use crate::{PACK, PACK_FILE, skills};
use core_pack_api::{BodyForm, Declaration, FileDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 1, 0);

/// The pack's declaration: its name, no body, and its files pinned by hash.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.files.push(FileDecl::of(PACK_FILE.0, PACK_FILE.1));
    // CHOICE[OPS-2]: the five skills this pack ships, one per decision PACK.md names.
    d.files.extend(skills::ALL.iter().map(|(_, path, bytes)| FileDecl::of(path, bytes)));
    // In path order, the order the catalogue keeps them in: the declaration is its own canonical form.
    d.files.sort_by(|a, b| a.path.cmp(&b.path));
    d
}
