//! Brief shares (brief 11, row "brief shares (a revocable read grant)"): a share is an ordinary Grant
//! of `read` at the brief's place, given to one recipient, taken back like any Grant. Resolving it for
//! a viewer answers which of the candidates the caller names the viewer may see: only when the viewer
//! is the recipient and the Grant stands, only candidates its reach covers, a requested narrowing only
//! narrows, and every candidate is judged under exactly this Grant (GR6, GR15). Candidates and the
//! narrowing are never evidence of authority. A Grant has no end date: a share has none.
// PORTED FROM crates/oneiron/src/share.rs (the recipient proved at every resolution, the stored maximum intersected with the request and with live read, a share taken back grants nothing; the expiry and the second store are not brought). The travel rules of crates/oneiron/src/share_travel.rs are not built here.

use crate::fold::{GrantPart, Give};
use crate::judge::judge_under;
use crate::role_table::{RoleTable, powers};
use crate::types::*;
use core_base::fingerprint::Id;
use core_base::register::Refusal;
use core_people::PeoplePart;
use core_rows::scope::{Moment, Place};
use core_scope::ParentChain;
use std::collections::BTreeSet;

/// The give of a share: `read` at the brief's place, to the recipient.
pub fn share_give(recipient: Holder, brief: Place) -> Give {
    Give::new(recipient, None, BTreeSet::from([powers::READ]), Reach::At(brief), GrantKind::Ordinary)
}

/// One thing the caller names for the brief: its id, its place, and the chain of parents of that place.
pub struct Candidate<'a> {
    pub id: Id,
    pub place: Place,
    pub chain: &'a ParentChain,
}

/// The candidates `viewer` may see under the share `share`, in the order named; `None` when the
/// share grants this viewer nothing (no such Grant, not the viewer's, taken back, or no `read`).
#[allow(clippy::too_many_arguments)]
pub fn resolve_share(
    share: GrantId,
    viewer: &Holder,
    requested: Option<&Reach>,
    candidates: &[Candidate<'_>],
    part: &GrantPart,
    table: Result<&RoleTable, &Refusal>,
    people: &PeoplePart,
    now: Moment,
) -> Option<Vec<Id>> {
    let (grant, _) = part.grant(&share)?;
    if grant.holder != *viewer || !part.standing_of(viewer).iter().any(|g| g.id == share) {
        return None;
    }
    // The share itself gives `read` at its own place now, whatever the caller names.
    if !judge_under(share, viewer, &powers::READ, &grant.reach, part, table, people, &ParentChain::default(), now).is_yes() {
        return None;
    }
    let visible = candidates
        .iter()
        .filter(|c| {
            let at = Reach::At(c.place);
            requested.is_none_or(|r| r.reaches(&at, c.chain))
                && judge_under(share, viewer, &powers::READ, &at, part, table, people, c.chain, now).is_yes()
        })
        .map(|c| c.id)
        .collect();
    Some(visible)
}
