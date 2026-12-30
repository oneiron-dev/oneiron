// PORTED FROM crates/oneiron/src/dreamer_consolidation/settle/preference_pair.rs @ fc850abbb26
// (with the bar and the answer rule of crates/oneiron/src/claim/observed_preference.rs, lines 15 to 112 and
// 213 to 251: the intent #7673, "three observations across two or more sessions")
//! An Observed preference stands beside the one a person stated; their disagreement opens a conflict while
//! both stay active (#7673). This module holds the bar an Observed preference must meet, whether two answers
//! agree, and when the marker of such a pair is moot (OF-023, FIX 3079).

use crate::lanes::normalize_text;
use core_pack_api::rows::memory::{EntityId, Source};
use std::collections::BTreeSet;

/// The family of preference predicates.
pub const PREFERENCE_PREDICATE_PREFIX: &str = "preference.";
/// Ceiling of evidence turns read for one preference (a caller chooses it).
pub const TURNS_AT_MOST: usize = 4_096;

pub fn is_preference_predicate(predicate: &str) -> bool {
    predicate.starts_with(PREFERENCE_PREDICATE_PREFIX)
}

pub fn is_observed_preference(source: Option<Source>, predicate: &str) -> bool {
    source == Some(Source::Observed) && is_preference_predicate(predicate)
}

/// Distinct observations, and the distinct sessions they span, that an Observed preference needs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservedPreferenceBar {
    pub observations: u64,
    pub sessions: u64,
}

impl ObservedPreferenceBar {
    /// The minting rule: three observations across two sessions (the defaults of
    /// `consolidate.observed.min_observations` and `consolidate.observed.min_sessions`).
    pub const CANON: Self = ObservedPreferenceBar { observations: 3, sessions: 2 };

    pub const fn met_by(self, observations: u64, sessions: u64) -> bool {
        observations >= self.observations && sessions >= self.sessions
    }

    /// The bar for a preference about a subject: the Owner's Settings only when the subject is a live owner of
    /// the vault; the canon bar for every other person. A count of 0 is no count: an Observed stamp always
    /// rests on an observation.
    pub fn for_subject(owners: ObservedPreferenceBar, subject_is_live_owner: bool) -> Option<ObservedPreferenceBar> {
        if owners.observations == 0 || owners.sessions == 0 {
            return None;
        }
        Some(if subject_is_live_owner { owners } else { Self::CANON })
    }
}

/// One evidence turn as the bar reads it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ObservationTurn {
    pub turn: EntityId,
    /// A live turn of the person's own, not imported.
    pub own_live_turn: bool,
    /// The live session it was witnessed into, if any.
    pub live_session: Option<EntityId>,
}

/// Whether the evidence holds enough distinct own live turns, witnessed into distinct live sessions. `None`
/// when more turns than the ceiling are handed in.
pub fn observed_preference_supported(turns: &[ObservationTurn], bar: ObservedPreferenceBar) -> Option<bool> {
    if turns.len() > TURNS_AT_MOST {
        return None;
    }
    let (mut observations, mut sessions) = (BTreeSet::new(), BTreeSet::new());
    for t in turns.iter().filter(|t| t.own_live_turn) {
        if let Some(session) = t.live_session {
            observations.insert(t.turn);
            sessions.insert(session);
        }
    }
    Some(bar.met_by(observations.len() as u64, sessions.len() as u64))
}

/// Whether an observed answer gives the stated one: text compares blind to case and spacing.
pub fn preference_texts_agree(observed: &str, stated: &str) -> bool {
    normalize_text(observed) == normalize_text(stated)
}

/// One claim of a pair, as the marker's rule reads it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PairClaim {
    pub subject: EntityId,
    pub predicate: String,
    pub source: Option<Source>,
    pub active: bool,
    pub refused: bool,
    /// The end of the time it holds, if any.
    pub holds_until_ms: Option<u64>,
}

/// Whether a marker whose value is `marker_predicate` and whose two refs read as `observed` and `stated` is
/// an observed-versus-stated pair that no longer stands: either claim replaced, withdrawn, refused or past
/// its end. A marker of any other shape (a ref that is no claim: `None`) is not moot and is read as before.
pub fn preference_pair_moot(marker_predicate: &str, observed: Option<&PairClaim>, stated: Option<&PairClaim>, now_ms: u64) -> bool {
    let (Some(observed), Some(stated)) = (observed, stated) else { return false };
    if !is_preference_predicate(marker_predicate)
        || stated.source != Some(Source::UserStated)
        || !is_observed_preference(observed.source, &observed.predicate)
        || marker_predicate != observed.predicate
        || stated.predicate != observed.predicate
        || stated.subject != observed.subject
    {
        return false;
    }
    let stands =
        |c: &PairClaim| c.active && !c.refused && c.holds_until_ms.is_none_or(|end| end > now_ms);
    !stands(observed) || !stands(stated)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn turn(seed: &[u8], session: &[u8]) -> ObservationTurn {
        ObservationTurn { turn: EntityId::of(&[seed]), own_live_turn: true, live_session: Some(EntityId::of(&[session])) }
    }
    fn pair_claim(source: Source) -> PairClaim {
        PairClaim { subject: EntityId::of(&[b"ana"]), predicate: "preference.tea".into(), source: Some(source), active: true, refused: false, holds_until_ms: None }
    }

    /// #7673: three distinct own turns across two distinct live sessions; an imported turn or one of no live
    /// session does not count, and a turn handed twice counts once.
    #[test]
    fn intent_7673_three_observations_across_two_sessions() {
        let bar = ObservedPreferenceBar::CANON;
        let two_sessions = [turn(b"t1", b"s1"), turn(b"t2", b"s1"), turn(b"t3", b"s2")];
        assert_eq!(observed_preference_supported(&two_sessions, bar), Some(true));
        assert_eq!(observed_preference_supported(&[turn(b"t1", b"s1"), turn(b"t2", b"s1"), turn(b"t3", b"s1")], bar), Some(false));
        let imported = ObservationTurn { own_live_turn: false, ..turn(b"t3", b"s2") };
        assert_eq!(observed_preference_supported(&[turn(b"t1", b"s1"), turn(b"t2", b"s1"), imported], bar), Some(false));
        assert_eq!(observed_preference_supported(&[turn(b"t1", b"s1"), turn(b"t1", b"s1"), turn(b"t3", b"s2")], bar), Some(false));
    }

    #[test]
    fn the_owners_bar_holds_only_for_a_preference_about_an_owner() {
        let owners = ObservedPreferenceBar { observations: 5, sessions: 3 };
        assert_eq!(ObservedPreferenceBar::for_subject(owners, true), Some(owners));
        assert_eq!(ObservedPreferenceBar::for_subject(owners, false), Some(ObservedPreferenceBar::CANON));
        assert_eq!(ObservedPreferenceBar::for_subject(ObservedPreferenceBar { observations: 0, sessions: 1 }, true), None);
    }

    /// OF-023 (FIX 3079): the marker stops asking once its pair no longer stands; any other shape is no pair.
    #[test]
    fn fix_3079_a_pair_marker_is_moot_once_either_claim_no_longer_stands() {
        let (observed, stated) = (pair_claim(Source::Observed), pair_claim(Source::UserStated));
        assert!(!preference_pair_moot("preference.tea", Some(&observed), Some(&stated), 10));
        let replaced = PairClaim { active: false, ..observed.clone() };
        assert!(preference_pair_moot("preference.tea", Some(&replaced), Some(&stated), 10));
        let ended = PairClaim { holds_until_ms: Some(10), ..stated.clone() };
        assert!(preference_pair_moot("preference.tea", Some(&observed), Some(&ended), 10));
        assert!(!preference_pair_moot("preference.tea", Some(&replaced), Some(&pair_claim(Source::Generated)), 10));
        assert!(!preference_pair_moot("person.city", Some(&replaced), Some(&stated), 10));
        assert!(!preference_pair_moot("preference.tea", None, Some(&stated), 10));
        assert!(preference_texts_agree(" Green  TEA", "green tea"));
    }
}
