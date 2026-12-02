// PORTED FROM crates/oneiron/src/campaign/claims/store.rs lines 18-35 @ fc850abbb26
//! The fold of one person's live `crm.fit` claims for one profile: a human's not-fit wins. The profile is an
//! argument, not a filter left to the caller, so one profile's rejection never reaches another's verdict.

use core_pack_api::base::Id;

/// A human's fit or not-fit for one profile.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FitVerdict {
    Fit,
    NotFit,
}

/// The value of a `crm.fit` claim.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FitValue {
    pub profile: Id,
    pub verdict: FitVerdict,
}

/// The person's verdict for `profile`: `NotFit` if any claim for it says so, `Fit` if one says fit, `None` when no
/// claim is for that profile.
pub fn resolve_fit(profile: Id, claims: &[FitValue]) -> Option<FitVerdict> {
    let mut verdicts = claims.iter().filter(|claim| claim.profile == profile).map(|claim| claim.verdict).peekable();
    verdicts.peek()?;
    Some(if verdicts.any(|verdict| verdict == FitVerdict::NotFit) { FitVerdict::NotFit } else { FitVerdict::Fit })
}

#[cfg(test)]
mod tests {
    use super::*;
    use core_pack_api::base::Purpose;
    use proptest::prelude::*;

    const TEST: Purpose = Purpose::new("crm.test");

    fn id(n: u8) -> Id {
        Id::of(TEST, &[&[n]])
    }

    proptest! {
        #[test]
        fn not_fit_wins_within_one_profile_and_never_reaches_another(rows in proptest::collection::vec((0u8..3, any::<bool>()), 0..12)) {
            let claims: Vec<FitValue> = rows.iter().map(|(p, fit)| FitValue { profile: id(*p), verdict: if *fit { FitVerdict::Fit } else { FitVerdict::NotFit } }).collect();
            for profile in 0u8..3 {
                let mine: Vec<_> = rows.iter().filter(|(p, _)| *p == profile).collect();
                let expected = if mine.is_empty() { None } else if mine.iter().any(|(_, fit)| !*fit) { Some(FitVerdict::NotFit) } else { Some(FitVerdict::Fit) };
                prop_assert_eq!(resolve_fit(id(profile), &claims), expected);
            }
        }
    }
}
