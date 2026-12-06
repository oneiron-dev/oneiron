// PORTED FROM crates/oneiron/src/dreamer_promotion/resolved_outputs.rs @ fc850abbb26
// (the decision of `close_resolved_outputs` and `close_answer`, lines 155 to 285; the close itself is
// Memory's move, made by the spine)
//! A conflict a retried try answered closes the open marker its first try left (FIX 7325; intent #9059): once
//! a later try resolves the set and every output answering it stands. A replay that meets only some of those
//! outputs again closes it too (FIX 7380): one stood in this write, none was held, pended or refused there,
//! and every one still stands. A refused or unstanding close leaves the marker open; the outputs stand either
//! way. A marker that is gone, closed or refused, or that a standing answer already names, closes nothing.

use core_pack_api::rows::memory::{ClaimId, EntityId};
use std::collections::{BTreeMap, BTreeSet};

/// Ceiling of the outputs of one answer, and of the evidence a close cites.
pub const OUTPUTS_AT_MOST: usize = 1_024;
pub const EVIDENCE_AT_MOST: usize = 65_536;

/// One answer a retried try gave: the marker its first try opened, the outputs that answer it, its resolution.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RetriedAnswer {
    pub marker: ClaimId,
    pub outputs: Vec<ClaimId>,
    pub resolution: String,
}

/// What the plan reads of the marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MarkerStanding {
    /// An open-conflict marker, live, not refused.
    pub open: bool,
    /// A standing resolved answer already names it.
    pub already_answered: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MarkerClosePlan {
    /// No output stood in this write, or one was held, pended or refused in it: not tried.
    NotThisWrite,
    /// An output does not stand (gone, closed, refused): the marker stays open.
    OutputNotStanding,
    /// The marker is gone, not open, or already answered.
    NothingToClose,
    /// Close it: the answer names the outputs as its replacements, the resolution as retried, and cites this
    /// evidence (sorted, each once).
    Close { superseded_by: Vec<ClaimId>, retried: String, evidence: Vec<EntityId> },
    /// More outputs or evidence than the ceilings.
    TooLarge,
}

/// The plan for one answer. `stood`: the outputs that stood in this write, with the evidence their candidates
/// cited; `unmet`: the outputs this write held, pended or refused; `standing`: for each output that still
/// stands, the turn evidence its stored claim cites (an output missing here does not stand).
pub fn plan_retried_close(
    answer: &RetriedAnswer,
    stood: &BTreeMap<ClaimId, Vec<EntityId>>,
    unmet: &BTreeSet<ClaimId>,
    standing: &BTreeMap<ClaimId, Vec<EntityId>>,
    marker: Option<MarkerStanding>,
) -> MarkerClosePlan {
    if answer.outputs.len() > OUTPUTS_AT_MOST {
        return MarkerClosePlan::TooLarge;
    }
    let met = answer.outputs.iter().any(|o| stood.contains_key(o));
    let blocked = answer.outputs.iter().any(|o| !stood.contains_key(o) && unmet.contains(o));
    if !met || blocked {
        return MarkerClosePlan::NotThisWrite;
    }
    let mut evidence = Vec::new();
    for output in &answer.outputs {
        let Some(stored) = standing.get(output) else { return MarkerClosePlan::OutputNotStanding };
        evidence.extend_from_slice(stood.get(output).unwrap_or(stored));
        if evidence.len() > EVIDENCE_AT_MOST {
            return MarkerClosePlan::TooLarge;
        }
    }
    evidence.sort_unstable();
    evidence.dedup();
    match marker {
        Some(MarkerStanding { open: true, already_answered: false }) => {
            MarkerClosePlan::Close { superseded_by: answer.outputs.clone(), retried: answer.resolution.clone(), evidence }
        }
        _ => MarkerClosePlan::NothingToClose,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(b: &[u8]) -> ClaimId {
        ClaimId::of(&[b])
    }
    fn e(b: &[u8]) -> EntityId {
        EntityId::of(&[b])
    }
    fn answer() -> RetriedAnswer {
        RetriedAnswer { marker: c(b"m"), outputs: vec![c(b"o1"), c(b"o2")], resolution: "merge".into() }
    }
    const OPEN: Option<MarkerStanding> = Some(MarkerStanding { open: true, already_answered: false });

    /// FIX 7380: a replay that meets one output again closes the marker when the others still stand; the
    /// close cites what this write cited and, for the rest, what their stored claims cite.
    #[test]
    fn fix_7380_a_partial_replay_closes_when_every_output_stands() {
        let stood = BTreeMap::from([(c(b"o1"), vec![e(b"t2"), e(b"t1")])]);
        let standing = BTreeMap::from([(c(b"o1"), vec![e(b"old")]), (c(b"o2"), vec![e(b"t1"), e(b"t3")])]);
        let mut cited = vec![e(b"t1"), e(b"t2"), e(b"t3")];
        cited.sort();
        let plan = plan_retried_close(&answer(), &stood, &BTreeSet::new(), &standing, OPEN);
        assert_eq!(plan, MarkerClosePlan::Close { superseded_by: vec![c(b"o1"), c(b"o2")], retried: "merge".into(), evidence: cited });
    }

    /// Intent #9059: only once every member's output stands; a held one, or one met by no output, is no try.
    #[test]
    fn intent_9059_the_marker_stays_open_until_every_output_stands() {
        let stood = BTreeMap::from([(c(b"o1"), vec![])]);
        let one_standing = BTreeMap::from([(c(b"o1"), vec![])]);
        assert_eq!(plan_retried_close(&answer(), &stood, &BTreeSet::new(), &one_standing, OPEN), MarkerClosePlan::OutputNotStanding);
        let both = BTreeMap::from([(c(b"o1"), vec![]), (c(b"o2"), vec![])]);
        assert_eq!(plan_retried_close(&answer(), &stood, &BTreeSet::from([c(b"o2")]), &both, OPEN), MarkerClosePlan::NotThisWrite);
        assert_eq!(plan_retried_close(&answer(), &BTreeMap::new(), &BTreeSet::new(), &both, OPEN), MarkerClosePlan::NotThisWrite);
    }

    /// A replay closes nothing twice: an answered, closed or gone marker is left as it is.
    #[test]
    fn an_answered_or_gone_marker_closes_nothing() {
        let stood = BTreeMap::from([(c(b"o1"), vec![]), (c(b"o2"), vec![])]);
        let answered = Some(MarkerStanding { open: true, already_answered: true });
        assert_eq!(plan_retried_close(&answer(), &stood, &BTreeSet::new(), &stood, answered), MarkerClosePlan::NothingToClose);
        assert_eq!(plan_retried_close(&answer(), &stood, &BTreeSet::new(), &stood, None), MarkerClosePlan::NothingToClose);
    }
}
