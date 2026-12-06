// PORTED FROM crates/oneiron-server/src/models/exl3_evidence.rs (lines 1-82, the tie) @ fc850abbb26
//! THE TIE OF AN ANSWER TO ITS LAUNCH (FIX 9195, FIX 9296). An EXL3 runtime's answer keeps its claim of verified
//! artifacts only when it echoes THIS launch's manifest digest and each call it reports names THIS launch's epoch.
//! Both expected facts must be known: a missing fact never matches, so it turns a claimed verification into
//! "unknown" instead of keeping it. A claim that was not made is never raised.
//! Not kept: the JSON surgery on the answer's usage (the organ's channel hands the echoed digest and each call's
//! epoch as values), the external worker's tie (no worker outside the organ is bound).

/// What a launch's answers must echo.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EvidenceTie {
    pub manifest_sha256: Option<String>,
    pub epoch: Option<String>,
}

impl EvidenceTie {
    /// Whether one reported call's claim of verified artifacts stands: claimed, the answer echoed the expected
    /// manifest, and the call names the expected epoch.
    pub fn verified_claim_stands(&self, claimed_verified: bool, echoed_manifest: Option<&str>, call_epoch: Option<&str>) -> bool {
        let same = |expected: &Option<String>, seen: Option<&str>| matches!((expected.as_deref(), seen), (Some(expected), Some(seen)) if expected == seen);
        claimed_verified && same(&self.manifest_sha256, echoed_manifest) && same(&self.epoch, call_epoch)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn a_claim_stands_only_with_this_launchs_manifest_and_epoch() {
        let tie = EvidenceTie { manifest_sha256: Some("m".into()), epoch: Some("e".into()) };
        assert!(tie.verified_claim_stands(true, Some("m"), Some("e")));
        assert!(!tie.verified_claim_stands(true, Some("other"), Some("e")));
        assert!(!tie.verified_claim_stands(true, Some("m"), Some("other")));
        assert!(!tie.verified_claim_stands(false, Some("m"), Some("e")), "a claim not made is never raised");
    }

    proptest! {
        /// A missing fact, expected or echoed, never matches.
        #[test]
        fn a_missing_fact_never_keeps_a_claim(expect_manifest: bool, expect_epoch: bool, echo_manifest: bool, echo_epoch: bool) {
            let tie = EvidenceTie { manifest_sha256: expect_manifest.then(|| "m".to_string()), epoch: expect_epoch.then(|| "e".to_string()) };
            let stands = tie.verified_claim_stands(true, echo_manifest.then_some("m"), echo_epoch.then_some("e"));
            prop_assert_eq!(stands, expect_manifest && expect_epoch && echo_manifest && echo_epoch);
        }
    }
}
