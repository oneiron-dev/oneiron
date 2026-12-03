// PORTED FROM crates/oneiron/src/campaign/enrollment/copy_review.rs lines 128-247, 582-658 @ fc850abbb26
//! Who reviews a campaign's copy, and whether a stored verdict lets one send go: review, then send (the owner,
//! 15 Oct 2026). The reads (the campaign, the guide's live version, the stored verdict) and the judge's call (the
//! verb of `typed-judgments`, need G9) are the spine's; these take what was read.
//!
//! The owner's Setting wins over any guide or mode the campaign names (`crm.copy_review`, on by default: the old
//! `campaign.copy_review.skip` turned the other way). A campaign that pins human review holds every send for the
//! owner. Otherwise the judge checks each body against the campaign's own voice guide, else the house guide; with
//! neither, every send holds.

/// The review a campaign names.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CopyReviewMode {
    #[default]
    Judge,
    Human,
}

/// Who reviews one campaign's copy now. `R` is a guide's row key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyReviewRule<R> {
    NotGoverned,
    Human,
    /// The judge checks each body against this guide; `None`: no guide, each send holds.
    Judge(Option<R>),
}

/// The rule from the Setting, the campaign's mode, its own guide and the house guide.
pub fn copy_review_rule<R>(copy_review_on: bool, mode: CopyReviewMode, campaign_guide: Option<R>, house_guide: Option<R>) -> CopyReviewRule<R> {
    if !copy_review_on {
        return CopyReviewRule::NotGoverned;
    }
    if mode == CopyReviewMode::Human {
        return CopyReviewRule::Human;
    }
    CopyReviewRule::Judge(campaign_guide.or(house_guide))
}

/// A stored verdict on one body, and the guide as it stood when it was given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredVerdict<R> {
    pub guide: R,
    pub guide_version: u64,
    pub guide_overrides_digest: Option<[u8; 32]>,
    pub passed: bool,
}

/// The guide as it stands now. `live_version` is `None` when its live version does not read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GuideNow<R> {
    pub guide: R,
    pub gone: bool,
    pub overrides_digest: Option<[u8; 32]>,
    pub live_version: Option<u64>,
}

/// Whether `verdict` still covers its body: given against this guide, which is not deleted or stale, whose
/// overrides are unchanged and whose live version is the one judged.
pub fn verdict_covers<R: PartialEq>(verdict: &StoredVerdict<R>, now: &GuideNow<R>) -> bool {
    verdict.guide == now.guide
        && !now.gone
        && verdict.guide_overrides_digest == now.overrides_digest
        && now.live_version == Some(verdict.guide_version)
}

/// Why a governed send holds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyReviewHold {
    /// The covering verdict says the body does not follow the guide.
    Failed,
    /// No passing verdict covers the body, no judge is seated, there is no guide, or the campaign pins a human.
    Missing,
}

impl CopyReviewHold {
    /// The receipt's word beside the hold.
    pub const fn receipt_reason(self) -> &'static str {
        match self {
            CopyReviewHold::Failed => "copy_review_failed",
            CopyReviewHold::Missing => "copy_review_missing",
        }
    }
}

/// Whether the review holds one send: `covering` is the verdict on this send's own body (never the live step's)
/// when [`verdict_covers`] holds for it. A pass lets the send go only while a judge is seated.
pub fn copy_review_hold<R>(rule: &CopyReviewRule<R>, covering_passed: Option<bool>, judge_seated: bool) -> Option<CopyReviewHold> {
    match rule {
        CopyReviewRule::NotGoverned => None,
        CopyReviewRule::Human | CopyReviewRule::Judge(None) => Some(CopyReviewHold::Missing),
        CopyReviewRule::Judge(Some(_)) => match covering_passed {
            Some(true) if judge_seated => None,
            Some(true) | None => Some(CopyReviewHold::Missing),
            Some(false) => Some(CopyReviewHold::Failed),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn the_owners_setting_wins_then_a_human_then_the_campaigns_guide_else_the_house_guide() {
        assert_eq!(copy_review_rule(false, CopyReviewMode::Human, Some(1), Some(2)), CopyReviewRule::NotGoverned);
        assert_eq!(copy_review_rule(true, CopyReviewMode::Human, Some(1), Some(2)), CopyReviewRule::Human);
        assert_eq!(copy_review_rule(true, CopyReviewMode::Judge, Some(1), Some(2)), CopyReviewRule::Judge(Some(1)));
        assert_eq!(copy_review_rule(true, CopyReviewMode::Judge, None, Some(2)), CopyReviewRule::Judge(Some(2)));
        assert_eq!(copy_review_rule::<u8>(true, CopyReviewMode::Judge, None, None), CopyReviewRule::Judge(None));
    }

    #[test]
    fn a_verdict_covers_only_the_guide_version_and_overrides_it_was_given_under() {
        let verdict = StoredVerdict { guide: 1, guide_version: 3, guide_overrides_digest: None, passed: true };
        let now = GuideNow { guide: 1, gone: false, overrides_digest: None, live_version: Some(3) };
        assert!(verdict_covers(&verdict, &now));
        assert!(!verdict_covers(&verdict, &GuideNow { live_version: Some(4), ..now.clone() }));
        assert!(!verdict_covers(&verdict, &GuideNow { live_version: None, ..now.clone() }));
        assert!(!verdict_covers(&verdict, &GuideNow { gone: true, ..now.clone() }));
        assert!(!verdict_covers(&verdict, &GuideNow { overrides_digest: Some([1; 32]), ..now.clone() }));
        assert!(!verdict_covers(&verdict, &GuideNow { guide: 2, ..now }));
    }

    #[test]
    fn a_pass_sends_only_with_a_judge_seated_and_a_fail_names_itself() {
        let judged = CopyReviewRule::Judge(Some(1));
        assert_eq!(copy_review_hold(&judged, Some(true), true), None);
        assert_eq!(copy_review_hold(&judged, Some(true), false), Some(CopyReviewHold::Missing));
        assert_eq!(copy_review_hold(&judged, None, true), Some(CopyReviewHold::Missing));
        assert_eq!(copy_review_hold(&judged, Some(false), true).map(CopyReviewHold::receipt_reason), Some("copy_review_failed"));
        assert_eq!(copy_review_hold(&CopyReviewRule::<u8>::Human, Some(true), true), Some(CopyReviewHold::Missing));
        assert_eq!(copy_review_hold(&CopyReviewRule::<u8>::Judge(None), Some(true), true), Some(CopyReviewHold::Missing));
    }

    proptest! {
        #[test]
        fn a_governed_send_goes_only_on_a_covering_pass_with_a_judge(on in any::<bool>(), human in any::<bool>(), guide in any::<bool>(), covering in proptest::option::of(any::<bool>()), seated in any::<bool>()) {
            let mode = if human { CopyReviewMode::Human } else { CopyReviewMode::Judge };
            let rule = copy_review_rule(on, mode, guide.then_some(1u8), None);
            let goes = copy_review_hold(&rule, covering, seated).is_none();
            prop_assert_eq!(goes, !on || (!human && guide && covering == Some(true) && seated));
        }
    }
}
