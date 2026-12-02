// PORTED FROM crates/oneiron/src/autoreason_campaign/judge.rs @ fc850abbb26
//! The check a campaign's taste passes before a report uses it: a score finite in `[0, 1]`, asked against an
//! external anchor named by its digest.
//!
//! The blind judge's call (the two questions, the ladder, the dial ending below a person's ask) is a nested model
//! verb: the spine's. The usefulness reading is audit-only and never read by a verdict, so it is not checked here.

use crate::campaign_verdict::CampaignVerdictRefusal;

/// Refuses a taste whose score is NaN, infinite or outside `[0, 1]`, then one with no external anchor digest, in
/// that order.
pub fn validate_taste(
    score: f64,
    external_anchor_digest: &str,
) -> Result<(), CampaignVerdictRefusal> {
    if !(score.is_finite() && (0.0..=1.0).contains(&score)) {
        return Err(CampaignVerdictRefusal::TasteScoreOutsideUnit);
    }
    if external_anchor_digest.is_empty() {
        return Err(CampaignVerdictRefusal::TasteWithoutAnchor);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_taste_is_a_unit_score_against_a_named_anchor() {
        assert_eq!(validate_taste(0.0, "anchor-digest-0001"), Ok(()));
        assert_eq!(validate_taste(1.0, "anchor-digest-0001"), Ok(()));
        for score in [f64::NAN, f64::INFINITY, -0.01, 1.01] {
            assert_eq!(
                validate_taste(score, "anchor-digest-0001"),
                Err(CampaignVerdictRefusal::TasteScoreOutsideUnit)
            );
        }
        assert_eq!(
            validate_taste(0.5, ""),
            Err(CampaignVerdictRefusal::TasteWithoutAnchor)
        );
        assert_eq!(
            validate_taste(f64::NAN, ""),
            Err(CampaignVerdictRefusal::TasteScoreOutsideUnit),
            "the score is checked first, as the old code did"
        );
    }
}
