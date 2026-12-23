//! The declaration of the discovery pack: a name, no body, two kinds of claim and six files pinned by hash. No verb,
//! no job, no hook, no key, nothing heard, no port offered or filled, no Grant asked for itself, no role preset, no
//! words of its own, no outside request. The watch waits for need G22 ([`watch_job`]).

use crate::{PACK, files, jobs, kinds};
use core_pack_api::base::register::Name;
use core_pack_api::decls::schedule::{JobDecl, When};
use core_pack_api::rows::memory::{KIND_ARCHIVE_MARK, KIND_LINEAGE, TABLE_CLAIM};
use core_pack_api::rows::store::{KindDecl, Shape};
use core_pack_api::{BodyForm, Declaration, FileDecl, Version};

/// The version of this pack's declaration.
pub const VERSION: Version = Version::new(0, 2, 0);

/// The pack's declaration.
pub fn declaration() -> Declaration {
    let mut d = Declaration::new(PACK, VERSION);
    d.body = BodyForm::None;
    d.kinds = vec![claim(kinds::ASSUMPTION).both_stand(), claim(kinds::CALL).both_stand()];
    d.files = files::ALL.iter().map(|(path, bytes)| FileDecl::of(path, bytes)).collect();
    // NEED[G22]: `d.jobs = vec![watch_job()]` the day a bodyless pack may declare a job that calls another pack's verb.
    d
}

/// A Claim of Memory's, a node of the graph walk by its subject (the project). ERASE: the erase of a row it names as a
/// source takes it in the same commit (Memory's lineage; a row derived before the erase goes with its source), and
/// the erase of the project's entity takes it (a claim is keyed by its subject); its lineage and archive mark go with
/// it. SEAL: none of the pack's own; a claim written after a source of it was erased is sealed by the core and read by
/// the Owner alone.
// CHOICE[disc-writer]: `KindDecl` can say nothing about a claim's writer today (no writer field), so neither kind says
// who writes it, and the pack builds no rule of its own. What holds today: the core's generic claim verbs refuse a
// claim of a pack's declared kind to everyone, the Owner included (`gate.row_of_a_packs_kind`), and this pack has no
// body, so nobody writes either kind until the core's writer of a bodyless pack's claim lands (CORE-WRITES-PACK-ROWS:
// `discovery.call` human-only).
fn claim(name: Name) -> KindDecl {
    let mut kind = KindDecl::new(name, TABLE_CLAIM, Shape::Claim);
    kind.indexed.graph = true;
    kind.erased_with = vec![KIND_LINEAGE, KIND_ARCHIVE_MARK];
    kind
}

/// The standing watch, ready for the day G22 lands: armed by a person who holds the power of its name, once for each
/// market with the cadence given at the arming (`When::PerArming`), on the home machine, may be taken again, late:
/// runs once and goes on from now (`Late::Run`, the default). Not `paid`: the watch itself spends nothing; the
/// searches and model calls of the woken agent hold on the armer's line, each behind its own verb's hold. When due it
/// calls [`jobs::CALLS`] with the skill [`jobs::SKILL`] and the watch's sources, for the person who armed it: the
/// target verb and "for the armer" are G22's to declare (`JobDecl` names neither today). The build refuses a bodyless
/// pack that declares it (`pack.nothing_runs_it`); the declaration does not call this.
pub fn watch_job() -> JobDecl {
    JobDecl::new(jobs::WATCH, When::PerArming).armed_under(jobs::WATCH).on_the_home_machine().may_be_taken_again()
}
