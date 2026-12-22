//! Card T2 and GR22/GR23: Grant's own signed acts are judged on what their signer held at the act's
//! own parents, so the fold reaches one state whichever of two acts of one moment it meets first.

use super::*;
use crate::ends::EndCause;
use crate::role_table::powers;

/// Every Grant that stands, holder by holder, with the Grant it was given under.
fn standing(part: &GrantPart, v: &Log) -> Vec<(GrantId, Option<GrantId>)> {
    ["alice", "bob", "carol"].iter().flat_map(|n| part.standing_of(&v.holder(n)).into_iter().map(|g| (g.id, g.parent))).collect()
}

/// Folds `acts` in this order on a copy of the log's part; what each fold said, and the part after.
fn fold_in(v: &Log, acts: [&SignedAct; 2]) -> (Vec<Result<(), Name>>, GrantPart) {
    let mut part = v.part.clone();
    let said = acts
        .iter()
        .map(|act| {
            let history = v.ancestry.ancestors(&act.id());
            fold_act(&mut part, act, &v.people, &v.table, &no_chain(), &history).map_err(|r| r.word)
        })
        .collect();
    (said, part)
}
