// PORTED FROM crates/oneiron/src/campaign/judgments.rs @ fc850abbb26
//! The rows of `crm.judgment_rows`: one lead times one message variant, for a typed judgment over the graph. The
//! membership anchors the answer; the lead, the campaign, the variant and the chosen recent signals are its
//! sources. No cohort is copied into the campaign, no fit formula is installed and nothing is sent. A row whose
//! membership is missing, hidden, not enrolled or of another campaign keeps its place as `None`, so one dropped
//! row cannot shift a later variant onto another lead. The page is `crm.judgment_rows.page_size` (256 today).

use std::collections::BTreeSet;

use core_pack_api::base::Id;

use crate::member_fold::{MemberState, MemberValue};

/// Most signals one row may name: a ceiling that keeps the process alive, no policy.
pub const SIGNALS_CEILING: usize = 4_096;

/// Whether a membership takes part in a judgment of `campaign`: of that campaign, and enrolled.
pub fn membership_takes_part(value: &MemberValue, campaign: Id) -> bool {
    value.campaign == campaign && value.state == MemberState::Enrolled
}

/// The sources of one row, in order (the lead, the campaign, the variant, then the signals), each once and never
/// the membership itself. `Err` names the ceiling.
pub fn judgment_sources(membership: Id, lead: Id, campaign: Id, variant: Id, signals: &[Id]) -> Result<Vec<Id>, &'static str> {
    if signals.len() > SIGNALS_CEILING {
        return Err("a judgment row names over the ceiling of 4096 signals");
    }
    let mut seen = BTreeSet::from([membership]);
    Ok([lead, campaign, variant].iter().chain(signals).copied().filter(|id| seen.insert(*id)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::member_fold::MemberState;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("crm.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    #[test]
    fn only_an_enrolled_membership_of_the_campaign_takes_part() {
        let value = MemberValue { campaign: id(1), state: MemberState::Enrolled, channels: vec![], derivation: None };
        assert!(membership_takes_part(&value, id(1)));
        assert!(!membership_takes_part(&value, id(2)));
        let paused = MemberValue { state: MemberState::Paused { until: None, new_trigger: Some(true) }, ..value };
        assert!(!membership_takes_part(&paused, id(1)));
    }

    #[test]
    fn the_sources_keep_their_order_name_each_once_and_never_the_membership() {
        let sources = judgment_sources(id(9), id(1), id(2), id(3), &[id(4), id(1), id(9), id(4), id(5)]).unwrap();
        assert_eq!(sources, vec![id(1), id(2), id(3), id(4), id(5)]);
        assert!(judgment_sources(id(9), id(1), id(2), id(3), &vec![id(4); SIGNALS_CEILING + 1]).is_err());
    }

    proptest! {
        #[test]
        fn no_source_repeats(signals in proptest::collection::vec(0u8..12, 0..40)) {
            let signals: Vec<Id> = signals.into_iter().map(id).collect();
            let sources = judgment_sources(id(0), id(1), id(2), id(3), &signals).unwrap();
            let distinct: BTreeSet<_> = sources.iter().collect();
            prop_assert_eq!(distinct.len(), sources.len());
            prop_assert!(!sources.contains(&id(0)));
        }
    }
}
