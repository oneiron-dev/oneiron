//! The one list of each sort for the whole notion, both halves joined (second pass, item 1): what
//! the Gate's `open` reads for Replica. Each name is declared once, in the half that carries it; a
//! list here only joins the halves' own lists.
//!
//! The live part's lists sit at the crate's root (`crate::kinds()`, `crate::words()`, ...) and the
//! copies part's in `copies`; both stay as they are, because the Gate reads them as two lists
//! today and joins them itself.
// TRIAL[replica-20]: the crate's root already holds the live part's lists under the names the crate's lists would take, and the Gate concatenates root and `copies`; making the root the joined list would declare the copies part's kinds twice in the Gate's table, so the joined lists are here.

use crate::copies;
use core_base::fingerprint::Purpose;
use core_base::register::{Invariant, Name};
use core_decls::schedule::JobDecl;
use core_rows::store::KindDecl;

/// Every kind of row of Replica: the live part's, then the copies part's.
pub fn kinds() -> Vec<KindDecl> {
    [crate::kinds(), copies::kinds()].concat()
}

/// Every word a refusal of Replica can end in.
pub fn words() -> Vec<Name> {
    [crate::words(), copies::words()].concat()
}

/// Every purpose Replica declares, for `core_base::fingerprint::check_purposes_distinct` at `open`.
pub fn purposes() -> Vec<Purpose> {
    [crate::purposes(), copies::purposes()].concat()
}

/// Every marker of owed work Replica's batches write.
pub fn work() -> Vec<Name> {
    [crate::work(), copies::work()].concat()
}

/// Replica's jobs, for the Gate's table of jobs (only the live part has one).
pub fn jobs() -> Vec<JobDecl> {
    crate::path::jobs()
}

/// The kinds of signed act whose rule Replica keeps. The live part keeps none: what arrives as a
/// signed act is the fold's (RP-5).
pub const ACT_KINDS: &[Name] = copies::ACT_KINDS;

const fn join_invariants<const N: usize>(a: &[Invariant], b: &[Invariant]) -> [Invariant; N] {
    assert!(a.len() + b.len() == N, "the joined list holds every invariant of both halves");
    let mut out = [Invariant { id: "", says: "" }; N];
    let mut i = 0;
    while i < a.len() {
        out[i] = a[i];
        i += 1;
    }
    let mut j = 0;
    while j < b.len() {
        out[a.len() + j] = b[j];
        j += 1;
    }
    out
}

/// Every invariant of step 3, 1.13 (RP-1 to RP-16): the live part's eleven, then the copies
/// part's five. Each is declared once, in the half that carries it.
pub const INVARIANTS: &[Invariant] = &join_invariants::<16>(crate::life::INVARIANTS, copies::life::INVARIANTS);

/// Which half carries an invariant, and the test of this crate named after it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Half {
    Live,
    Copies,
}

/// The half that declares the invariant `id`, or `None` when no half does.
pub fn carried_by(id: &str) -> Option<Half> {
    if crate::life::INVARIANTS.iter().any(|i| i.id == id) {
        Some(Half::Live)
    } else if copies::life::INVARIANTS.iter().any(|i| i.id == id) {
        Some(Half::Copies)
    } else {
        None
    }
}
