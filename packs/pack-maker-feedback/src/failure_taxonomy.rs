// PORTED FROM crates/oneiron/src/failure_signals.rs @ fc850abbb26 (lines 52-155, 286-408) and the closed lists it
// re-exports from crates/oneiron-records/src/failure_signals.rs (lines 25-71)
//! Rung 1's closed taxonomy: each observed failure counts once under a named class, with the kind and surface of
//! the agent, versions and a time bucket, and no content. A new class, kind or surface is a reviewed addition to
//! these lists, never a caller's name; `Other` is graduated by a new taxonomy version, and a class once sent is
//! never read another way.

use serde::{Deserialize, Serialize};

/// The taxonomy and its version, as sent: `{"taxonomy_version":"v1","failure_class":"task_failure"}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(tag = "taxonomy_version", content = "failure_class")]
pub enum FailureTaxonomy {
    #[serde(rename = "v1")]
    V1(FailureClassV1),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FailureClassV1 {
    RefusalOverreach,
    TaskFailure,
    UserFrustration,
    MemoryMiss,
    MemoryIntrusion,
    PersonaBreak,
    LatencyAbandon,
    SilentDegradation,
    Other,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentKind {
    System,
    Custom,
    /// The observation names no affected agent (a detector's diagnostic); sent as `unattributed`, never with an
    /// agent's reference.
    Unattributed,
}

/// The closed surface vocabulary.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AgentSurface {
    Chat,
    Voice,
    Code,
    Task,
    Background,
    Other,
}

/// The name a component carries when the observation names none.
pub const UNATTRIBUTED: &str = "unattributed";

/// The detector ids that may travel in clear; any other id leaves only as the vault's opaque token of it.
pub const REGISTERED_DETECTORS: [&str; 8] = [
    "consent.denied.v1",
    "retrieval.miss.v1",
    "consolidation.error.v1",
    "dreamer.degenerate.v1",
    "conversation.silent.v1",
    "consent.storm.v1",
    "consent.queue_depth.v1",
    "predicate.drift.v1",
];

/// The registered detector id equal to `id`, or none: the caller then sends an opaque token in its place.
#[must_use]
pub fn registered_detector(id: &str) -> Option<&'static str> {
    REGISTERED_DETECTORS.into_iter().find(|registered| *registered == id)
}

/// A component's name and version are each non-empty and at most `max_bytes` long.
#[must_use]
pub fn component_in_bounds(name: &str, version: &str, max_bytes: u64) -> bool {
    [name, version].into_iter().all(|s| !s.is_empty() && u64::try_from(s.len()).is_ok_and(|n| n <= max_bytes))
}

/// Why a time bucket could not be made.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BucketRefused {
    /// The width is 0: the cadence must be positive.
    ZeroWidth,
    /// The width or the start does not fit a signed 64-bit second.
    Overflow,
}

/// The start of the UTC bucket of `bucket_seconds` that holds `observed_at` (seconds since the epoch), rounded
/// toward minus infinity, so a moment before 1970 falls in the bucket that holds it.
pub fn bucket_start(observed_at: i64, bucket_seconds: u64) -> Result<i64, BucketRefused> {
    let width = i64::try_from(bucket_seconds).map_err(|_| BucketRefused::Overflow)?;
    if width == 0 {
        return Err(BucketRefused::ZeroWidth);
    }
    observed_at.div_euclid(width).checked_mul(width).ok_or(BucketRefused::Overflow)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_taxonomy_is_sent_in_its_versioned_form() {
        let json = serde_json::to_string(&FailureTaxonomy::V1(FailureClassV1::TaskFailure)).expect("encodes");
        assert_eq!(json, r#"{"taxonomy_version":"v1","failure_class":"task_failure"}"#);
        let surface = serde_json::to_string(&(AgentSurface::Background, AgentKind::Unattributed)).expect("encodes");
        assert_eq!(surface, r#"["background","unattributed"]"#);
        assert!(serde_json::from_str::<FailureClassV1>(r#""a_new_class""#).is_err(), "the list is closed");
    }

    #[test]
    fn only_compiled_detector_ids_travel_in_clear() {
        assert_eq!(registered_detector("retrieval.miss.v1"), Some("retrieval.miss.v1"));
        assert_eq!(registered_detector("retrieval.miss.v2"), None);
        assert_eq!(registered_detector("my-private-detector"), None);
    }

    #[test]
    fn a_component_is_non_empty_and_bounded() {
        assert!(component_in_bounds("agent", "1.0", 8));
        assert!(!component_in_bounds("", "1.0", 8));
        assert!(!component_in_bounds("agent", "", 8));
        assert!(!component_in_bounds("a-long-agent-name", "1.0", 8));
    }

    #[test]
    fn a_bucket_rounds_toward_minus_infinity_and_refuses_a_zero_width() {
        assert_eq!(bucket_start(7_199, 3_600), Ok(3_600));
        assert_eq!(bucket_start(-1, 3_600), Ok(-3_600));
        assert_eq!(bucket_start(10, 0), Err(BucketRefused::ZeroWidth));
        assert_eq!(bucket_start(10, u64::MAX), Err(BucketRefused::Overflow));
        assert_eq!(bucket_start(i64::MIN, 7), Err(BucketRefused::Overflow));
    }
}
