//! The rules a push's ref moves land by, values in and values out (brief section 3: REWRITE "A push as one commit",
//! PORT "The window before a push lands"). The old landing took a coordinator lock and a compare-and-set for each
//! ref (`SH/landing.rs`); here the whole push is one batch that expects each ref row as it was read, and these
//! rules decide what that batch may hold. CHOICE[GIT-1].

use std::collections::{BTreeMap, BTreeSet};

use crate::forms::OriginRow;
use crate::push_ref_requests::{RefUpdate, parse_git_oid, unlandable_ref_reasons};

/// Why a push's ref moves cannot land.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RefLandingRefusal {
    /// The push expects an origin number the repository does not have (it moved), or no origin is set (FIX 6867, 7608:
    /// the batch expects the origin's number).
    NotOriginHere { expected: u64, number: Option<u64> },
    /// Names that cannot land, with their bounded reasons (`unlandable_ref_reasons`): outside git's grammar,
    /// proposed twice, under `refs/replace/`.
    Unlandable(Vec<String>),
    /// An id that is not a git id.
    NotAnId { name: String },
    /// The move's old id is not the ref's id now: another push moved it first.
    RefMoved { name: String },
    /// The new id is neither a ref tip of this repository nor a kept commit: its objects would come in the push's
    /// pack, which this build cannot take (NEEDS[G3]).
    ObjectNotHere { name: String },
}

/// The push's origin expectation against the repository's origin row: the numbers must be equal.
pub fn check_origin(origin: Option<&OriginRow>, expected: u64) -> Result<(), RefLandingRefusal> {
    match origin {
        Some(origin) if origin.number == expected => Ok(()),
        _ => Err(RefLandingRefusal::NotOriginHere { expected, number: origin.map(|origin| origin.number) }),
    }
}

/// The ids this repository already holds the objects of: its ref tips and its kept commits.
pub fn ids_here<'a>(tips: impl IntoIterator<Item = &'a String>, kept: impl IntoIterator<Item = &'a String>) -> BTreeSet<String> {
    tips.into_iter().chain(kept).cloned().collect()
}

/// Check every move of one push against the refs as they stand (`current`: name to id) and the ids here. The
/// names first (the hook's door decides them before any landing), then each move's ids, its old id against the
/// ref now, its new id against what is here. How many refs a push moves is never a reason. A move whose old and
/// new ids are equal moves nothing and is left out of the answer.
pub fn check_ref_moves(moves: &[RefUpdate], current: &BTreeMap<String, String>, here: &BTreeSet<String>) -> Result<Vec<RefUpdate>, RefLandingRefusal> {
    let reasons = unlandable_ref_reasons(moves);
    if !reasons.is_empty() {
        return Err(RefLandingRefusal::Unlandable(reasons));
    }
    let mut landing = Vec::with_capacity(moves.len());
    for update in moves {
        let id = |oid: &Option<String>| match oid {
            Some(oid) => parse_git_oid(oid).map(Some).map_err(|_| RefLandingRefusal::NotAnId { name: update.name.clone() }),
            None => Ok(None),
        };
        let (old, new) = (id(&update.old_oid)?, id(&update.new_oid)?);
        if current.get(&update.name) != old.as_ref() {
            return Err(RefLandingRefusal::RefMoved { name: update.name.clone() });
        }
        if new.as_ref().is_some_and(|new| !here.contains(new)) {
            return Err(RefLandingRefusal::ObjectNotHere { name: update.name.clone() });
        }
        if old != new {
            landing.push(RefUpdate { name: update.name.clone(), old_oid: old, new_oid: new });
        }
    }
    Ok(landing)
}
