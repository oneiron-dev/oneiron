// PORTED FROM crates/oneiron/src/skill_hub/verdict.rs @ fc850abbb26
//! What one scanner said of a hash (`hubs.signal`): the four axes with their pinned words, the check of a
//! receipt, the clamp of a stamp from the future, which of one scanner's records stands, when the static pass
//! scans the same bytes again, and the digest of its whole input. A signal holds no take (design choice 8,
//! `// CHOICE[hubs-8]`): nothing here refuses an act.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The longest provider name a receipt carries (the old hub text bound).
pub const PROVIDER_MAX_BYTES: usize = 4096;
/// The default of `hubs.signal.future_skew_seconds`: how far a scanner's clock may run ahead of the moment the
/// receipt is kept (ONE-1892). Five minutes is generous for drift and useless as a pin.
pub const DEFAULT_FUTURE_SKEW_SECONDS: u64 = 300;

macro_rules! pinned_words {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $word:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
        pub enum $name { $($variant),+ }
        impl $name {
            /// The pinned word of this value.
            #[must_use]
            pub const fn as_str(self) -> &'static str {
                match self { $(Self::$variant => $word),+ }
            }
            /// The value a pinned word names; `None` for any other word.
            #[must_use]
            pub fn parse(word: &str) -> Option<Self> {
                match word { $($word => Some(Self::$variant),)+ _ => None }
            }
        }
    };
}

pinned_words!(
    /// The scanner's verdict.
    ScanVerdict { Clean = "clean", Suspicious = "suspicious", Malicious = "malicious", Unknown = "unknown" }
);
pinned_words!(
    /// How complete the scan was.
    ScanCompleteness { Partial = "partial", Complete = "complete" }
);
pinned_words!(
    /// The governance axis, kept apart from the scanner's signal.
    SkillGovernance { Recommended = "recommended", Discouraged = "discouraged", Prohibited = "prohibited" }
);
pinned_words!(
    /// The risk a scanner reports, least to most severe: the derived order IS that severity order, so the
    /// sequence of the variants is a decision of the wire, not of style.
    #[derive(PartialOrd, Ord)]
    ScanRiskLevel { None = "none", Low = "low", Medium = "medium", High = "high", Critical = "critical" }
);

/// One scanner's receipt for one content hash.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignalReceipt {
    pub provider: String,
    /// The scan time a comparison uses (already clamped when kept).
    pub scanned_at: u64,
    pub verdict: ScanVerdict,
    pub risk: ScanRiskLevel,
    pub completeness: ScanCompleteness,
    pub governance: SkillGovernance,
    /// What the scanner declared when the clamp changed it: a skewed scanner is seen from the row alone.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scanned_at_declared: Option<u64>,
    /// The static pass's input digest (FIX 5995); never a provider's to declare.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub static_input_digest: Option<String>,
}

impl SignalReceipt {
    /// A receipt with a provider name that is not blank and at most [`PROVIDER_MAX_BYTES`] long.
    ///
    /// # Errors
    /// The provider name is blank or too long.
    pub fn new(
        provider: &str,
        scanned_at: u64,
        verdict: ScanVerdict,
        risk: ScanRiskLevel,
        completeness: ScanCompleteness,
        governance: SkillGovernance,
    ) -> Result<Self, &'static str> {
        check_provider(provider)?;
        Ok(Self {
            provider: provider.to_owned(),
            scanned_at,
            verdict,
            risk,
            completeness,
            governance,
            scanned_at_declared: None,
            static_input_digest: None,
        })
    }
}

/// The provider name of a receipt: not blank, at most [`PROVIDER_MAX_BYTES`].
///
/// # Errors
/// The name is blank or too long.
pub fn check_provider(provider: &str) -> Result<(), &'static str> {
    if provider.trim().is_empty() || provider.len() > PROVIDER_MAX_BYTES {
        return Err("scan provider must be non-empty");
    }
    Ok(())
}

/// The receipt as it is kept at `kept_at` (seconds): a stamp more than `future_skew_seconds` ahead of `kept_at`
/// is replaced by `kept_at`, and the declared stamp rides beside it (ONE-1892). Without the clamp one receipt
/// stamped a century out would hold the standing slot of its scanner against every later scan.
#[must_use]
pub fn receipt_for_keeping(mut receipt: SignalReceipt, kept_at: u64, future_skew_seconds: u64) -> SignalReceipt {
    if receipt.scanned_at > kept_at.saturating_add(future_skew_seconds) {
        receipt.scanned_at_declared = Some(receipt.scanned_at);
        receipt.scanned_at = kept_at;
    }
    receipt
}

/// Which record of one scanner stands for one hash after a new one is kept.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalStanding {
    /// The new record stands; every earlier record (by index into the input) is closed under it.
    NewStands { closed: Vec<usize> },
    /// An earlier record, scanned later, stands: the new record is kept and closed under it at once.
    EarlierStands { standing: usize },
}

/// Newest-wins by SCAN time, not by the order of keeping (F5, ONE-1892): `earlier_scanned_at` are the scan
/// times of the standing records of the same scanner for the same hash. A late older scan is kept and closed
/// under the newer one; a tie goes to the later call.
#[must_use]
pub fn standing_after(earlier_scanned_at: &[u64], new_scanned_at: u64) -> SignalStanding {
    let newest = earlier_scanned_at
        .iter()
        .enumerate()
        .max_by_key(|(_, scanned_at)| **scanned_at);
    match newest {
        Some((index, scanned_at)) if new_scanned_at < *scanned_at => SignalStanding::EarlierStands { standing: index },
        _ => SignalStanding::NewStands { closed: (0..earlier_scanned_at.len()).collect() },
    }
}

/// True when the static pass need not run again: a standing record of `provider` already holds this whole
/// input. The static pass is a pure function of its input, so a second run would only repeat it; a record or
/// capability change over the same tree changes the input digest and scans again (FIX 5995). A provider
/// without input digests (the pack pass) matches on the provider alone.
#[must_use]
pub fn static_scan_is_current<'a>(
    standing: impl IntoIterator<Item = &'a SignalReceipt>,
    provider: &str,
    input_digest: Option<&str>,
) -> bool {
    standing.into_iter().any(|receipt| {
        receipt.provider == provider && (input_digest.is_none() || receipt.static_input_digest.as_deref() == input_digest)
    })
}

/// The static pass's whole input as one lower-hex SHA-256: each part (the tree hash's hex, the encoded record,
/// the encoded capability surface) length-prefixed, so two splits of the same bytes never collide (FIX 5995).
#[must_use]
pub fn static_input_digest(parts: &[&[u8]]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update(u64::try_from(part.len()).unwrap_or(u64::MAX).to_be_bytes());
        hasher.update(part);
    }
    hasher.finalize().iter().map(|byte| format!("{byte:02x}")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn receipt(provider: &str, scanned_at: u64) -> SignalReceipt {
        SignalReceipt::new(
            provider,
            scanned_at,
            ScanVerdict::Unknown,
            ScanRiskLevel::None,
            ScanCompleteness::Complete,
            SkillGovernance::Recommended,
        )
        .unwrap()
    }

    #[test]
    fn risk_order_is_the_severity_order_and_words_are_pinned() {
        let all = [ScanRiskLevel::None, ScanRiskLevel::Low, ScanRiskLevel::Medium, ScanRiskLevel::High, ScanRiskLevel::Critical];
        assert!(all.windows(2).all(|pair| pair[0] < pair[1]));
        for level in all {
            assert_eq!(ScanRiskLevel::parse(level.as_str()), Some(level));
        }
        assert_eq!(ScanRiskLevel::parse("High"), None);
        assert_eq!(ScanVerdict::parse("clean"), Some(ScanVerdict::Clean));
    }

    #[test]
    fn a_blank_or_oversized_provider_is_refused() {
        assert!(SignalReceipt::new(" ", 1, ScanVerdict::Unknown, ScanRiskLevel::None, ScanCompleteness::Partial, SkillGovernance::Recommended).is_err());
        assert!(check_provider(&"p".repeat(PROVIDER_MAX_BYTES + 1)).is_err());
        assert!(check_provider(&"p".repeat(PROVIDER_MAX_BYTES)).is_ok());
    }

    #[test]
    fn one_1892_a_stamp_from_the_future_is_clamped_and_the_declared_stamp_kept() {
        let kept = receipt_for_keeping(receipt("s", 1_000 + 301), 1_000, DEFAULT_FUTURE_SKEW_SECONDS);
        assert_eq!((kept.scanned_at, kept.scanned_at_declared), (1_000, Some(1_301)));
        let kept = receipt_for_keeping(receipt("s", 1_300), 1_000, DEFAULT_FUTURE_SKEW_SECONDS);
        assert_eq!((kept.scanned_at, kept.scanned_at_declared), (1_300, None));
        let kept = receipt_for_keeping(receipt("s", u64::MAX), u64::MAX - 1, DEFAULT_FUTURE_SKEW_SECONDS);
        assert_eq!(kept.scanned_at, u64::MAX);
    }

    #[test]
    fn f5_newest_scan_time_stands_and_a_tie_goes_to_the_later_call() {
        assert_eq!(standing_after(&[], 5), SignalStanding::NewStands { closed: vec![] });
        assert_eq!(standing_after(&[10, 30, 20], 25), SignalStanding::EarlierStands { standing: 1 });
        assert_eq!(standing_after(&[10, 30], 30), SignalStanding::NewStands { closed: vec![0, 1] });
        assert_eq!(standing_after(&[10], 11), SignalStanding::NewStands { closed: vec![0] });
    }

    #[test]
    fn fix_5995_a_changed_input_over_the_same_tree_scans_again() {
        let mut kept = receipt("oneiron.static.v1", 1);
        kept.static_input_digest = Some(static_input_digest(&[b"tree", b"record-1", b"caps"]));
        let same = static_input_digest(&[b"tree", b"record-1", b"caps"]);
        let changed = static_input_digest(&[b"tree", b"record-2", b"caps"]);
        assert!(static_scan_is_current([&kept], "oneiron.static.v1", Some(&same)));
        assert!(!static_scan_is_current([&kept], "oneiron.static.v1", Some(&changed)));
        assert!(!static_scan_is_current([&kept], "other", Some(&same)));
        assert!(static_scan_is_current([&kept], "oneiron.static.v1", None));
    }

    #[test]
    fn fix_5995_two_splits_of_the_same_bytes_give_two_digests() {
        assert_ne!(static_input_digest(&[b"ab", b"c"]), static_input_digest(&[b"a", b"bc"]));
        assert_eq!(static_input_digest(&[b"x"]).len(), 64);
    }
}
