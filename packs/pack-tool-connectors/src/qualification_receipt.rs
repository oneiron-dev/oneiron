// PORTED FROM crates/oneiron/src/connector_key/qualification/receipt.rs @ fc850abbb26
//! The receipt of one run of the probes, or of the Owner's attestation: the suite that actually ran, the hash of
//! its report, the protocol revision and the declaration hash it was made for, and its moment. It is kept at
//! activation. The trace the report hash is taken of is framed here; the hash itself is the core's fingerprint.
//! The suite names and the revision check are from the old verb-wire `qualification/receipt.rs` and the old records
//! `record/key_record.rs` (lines 125-135).

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

/// The probe suite's receipt.
pub const CONNECTOR_QUALIFICATION_SUITE: &str = "oneiron.connector.qualification.v1";
/// A built-in's checked setup connection.
pub const SETUP_CHECK_QUALIFICATION_SUITE: &str = "oneiron.connector.setup_check.v1";
/// A built-in's isolated probe.
pub const BUILTIN_PROBE_QUALIFICATION_SUITE: &str = "oneiron.connector.builtin_probe.v1";
/// The receipt the proxy's own server activates under.
pub const PROXY_ADMISSION_QUALIFICATION_SUITE: &str = "oneiron.connector.proxy_admission.v1";
/// The receipt an Owner-attested server activates under.
pub const OWNER_ATTESTED_QUALIFICATION_SUITE: &str = "oneiron.connector.owner_attested.v1";
/// The receipt a delegated-attested server activates under.
pub const DELEGATED_ATTESTED_QUALIFICATION_SUITE: &str = "oneiron.connector.delegated_attested.v1";

const INVALID_RECEIPT: &str = "invalid connector qualification receipt";

/// A protocol revision a server may pin: 1 to 128 bytes of letters, digits, `.`, `-` and `_`.
pub fn validate_protocol_revision(value: &str) -> Result<(), String> {
    if value.is_empty()
        || value.len() > 128
        || !value.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-' | b'_'))
    {
        return Err("invalid negotiated protocol revision".to_owned());
    }
    Ok(())
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct QualificationReceipt {
    pub suite: String,
    /// The report's hash as 64 hex digits.
    pub report_hash: String,
    pub protocol_revision: String,
    pub manifest_hash: [u8; 32],
    /// The moment it was made, in seconds; an argument, never read from a clock here.
    pub qualified_at: u64,
}

impl QualificationReceipt {
    fn made(suite: &str, report_hash: String, protocol_revision: String, manifest_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        let receipt = Self { suite: suite.to_owned(), report_hash, protocol_revision, manifest_hash, qualified_at };
        receipt.validate_as(suite)?;
        Ok(receipt)
    }

    /// The probe suite's receipt.
    pub fn probes(report_hash: String, protocol_revision: String, manifest_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        Self::made(CONNECTOR_QUALIFICATION_SUITE, report_hash, protocol_revision, manifest_hash, qualified_at)
    }

    /// A built-in's checked setup connection; the revision is the engine's, which built-ins version with.
    pub fn setup_check(report_hash: String, engine_revision: String, source_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        Self::made(SETUP_CHECK_QUALIFICATION_SUITE, report_hash, engine_revision, source_hash, qualified_at)
    }

    /// A built-in's isolated probe; the revision is the engine's.
    pub fn builtin_probe(report_hash: String, engine_revision: String, source_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        Self::made(BUILTIN_PROBE_QUALIFICATION_SUITE, report_hash, engine_revision, source_hash, qualified_at)
    }

    /// The proxy's own server; its digest names the actor and the slate the Owner said yes to.
    pub fn proxy_admission(report_hash: String, protocol_revision: String, manifest_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        Self::made(PROXY_ADMISSION_QUALIFICATION_SUITE, report_hash, protocol_revision, manifest_hash, qualified_at)
    }

    /// An Owner-attested server; its digest names his decision and the slate he said yes to.
    pub fn owner_attested(report_hash: String, protocol_revision: String, manifest_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        Self::made(OWNER_ATTESTED_QUALIFICATION_SUITE, report_hash, protocol_revision, manifest_hash, qualified_at)
    }

    /// A delegated-attested server; its digest names the delegated actor, the supporting act and the declaration hash.
    pub fn delegated_attested(report_hash: String, protocol_revision: String, manifest_hash: [u8; 32], qualified_at: u64) -> Result<Self, String> {
        Self::made(DELEGATED_ATTESTED_QUALIFICATION_SUITE, report_hash, protocol_revision, manifest_hash, qualified_at)
    }

    /// A server's receipt: the probe suite's, the Owner's attestation, a delegated attestation, or, on the proxy's
    /// own server (`proxy_server`, the name the spine declares for it), the proxy admission's. A caller cannot hand
    /// in a report it graded itself: any other suite is refused.
    pub fn validate_for_server(&self, server: &str, proxy_server: Option<&str>) -> Result<(), String> {
        if self.suite == PROXY_ADMISSION_QUALIFICATION_SUITE && proxy_server == Some(server) {
            return self.validate_as(PROXY_ADMISSION_QUALIFICATION_SUITE);
        }
        if self.suite == OWNER_ATTESTED_QUALIFICATION_SUITE {
            return self.validate_as(OWNER_ATTESTED_QUALIFICATION_SUITE);
        }
        if self.suite == DELEGATED_ATTESTED_QUALIFICATION_SUITE {
            return self.validate_as(DELEGATED_ATTESTED_QUALIFICATION_SUITE);
        }
        self.validate_as(CONNECTOR_QUALIFICATION_SUITE)
    }

    pub fn validate_as(&self, suite: &str) -> Result<(), String> {
        validate_protocol_revision(&self.protocol_revision)?;
        if self.suite != suite || self.report_hash.len() != 64 || !self.report_hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            return Err(INVALID_RECEIPT.to_owned());
        }
        Ok(())
    }
}

/// The trace one probe run's report hash is taken of: the suite's name, then each value framed by its length (8
/// bytes, little-endian) and its JSON, in the order the run made them; with the count of calls and the result types
/// seen. The old code fed the same frames to its hasher; here the caller hands `finish`'s bytes to the core's
/// fingerprint.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QualificationTrace {
    bytes: Vec<u8>,
    pub calls: usize,
    pub result_types: BTreeSet<String>,
}

impl QualificationTrace {
    /// A trace opened with the run's plan and the tools it probes.
    pub fn new(plan_and_tools: &impl Serialize) -> Result<Self, String> {
        let mut trace = Self { bytes: CONNECTOR_QUALIFICATION_SUITE.as_bytes().to_vec(), calls: 0, result_types: BTreeSet::new() };
        trace.append(plan_and_tools)?;
        Ok(trace)
    }

    fn append(&mut self, value: &impl Serialize) -> Result<(), String> {
        let bytes = serde_json::to_vec(value).map_err(|_| "the probe trace does not encode".to_owned())?;
        self.bytes.extend_from_slice(&(bytes.len() as u64).to_le_bytes());
        self.bytes.extend_from_slice(&bytes);
        Ok(())
    }

    /// One probe's reply, with its result type.
    pub fn record(&mut self, reply: &impl Serialize, result_type: &str) -> Result<(), String> {
        self.append(reply)?;
        self.calls += 1;
        self.result_types.insert(result_type.to_owned());
        Ok(())
    }

    /// A state the run read between probes.
    pub fn state(&mut self, state: &[u8]) -> Result<(), String> {
        self.append(&state)
    }

    /// The bytes the report hash is taken of.
    pub fn finish(self) -> Vec<u8> {
        self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HASH: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

    #[test]
    fn a_receipt_names_its_suite_and_a_caller_cannot_grade_its_own_report() {
        let probes = QualificationReceipt::probes(HASH.into(), "2025-06-18".into(), [7; 32], 1_700_000_000).unwrap();
        assert!(probes.validate_for_server("notes", None).is_ok());
        let attested = QualificationReceipt::owner_attested(HASH.into(), "2025-06-18".into(), [7; 32], 1).unwrap();
        assert!(attested.validate_for_server("notes", None).is_ok());
        let setup = QualificationReceipt::setup_check(HASH.into(), "0.1.0".into(), [7; 32], 1).unwrap();
        assert!(setup.validate_for_server("notes", None).is_err());
        let proxy = QualificationReceipt::proxy_admission(HASH.into(), "r1".into(), [7; 32], 1).unwrap();
        assert!(proxy.validate_for_server("proxy", Some("proxy")).is_ok());
        assert!(proxy.validate_for_server("notes", Some("proxy")).is_err());
        assert!(QualificationReceipt::probes("abc".into(), "r1".into(), [0; 32], 1).is_err());
        assert!(QualificationReceipt::probes(HASH.replace('a', "g"), "r1".into(), [0; 32], 1).is_err());
        assert!(QualificationReceipt::probes(HASH.into(), "r 1".into(), [0; 32], 1).is_err());
        assert!(QualificationReceipt::probes(HASH.into(), "r".repeat(129), [0; 32], 1).is_err());
        assert!(QualificationReceipt::builtin_probe(HASH.into(), String::new(), [0; 32], 1).is_err());
    }

    #[test]
    fn the_trace_frames_each_value_by_its_length_in_order() {
        let mut trace = QualificationTrace::new(&("plan", ["a"])).unwrap();
        trace.record(&"first", "text").unwrap();
        trace.record(&"second", "text").unwrap();
        trace.state(b"s").unwrap();
        assert_eq!((trace.calls, trace.result_types.len()), (2, 1));
        let bytes = trace.finish();
        let mut expected = CONNECTOR_QUALIFICATION_SUITE.as_bytes().to_vec();
        for json in [&br#"["plan",["a"]]"#[..], br#""first""#, br#""second""#, b"[115]"] {
            expected.extend_from_slice(&(json.len() as u64).to_le_bytes());
            expected.extend_from_slice(json);
        }
        assert_eq!(bytes, expected);
    }

    #[test]
    fn delegated_attestation_suite_validates_for_server_and_unknown_suites_still_fail() {
        let delegated = QualificationReceipt::delegated_attested(HASH.into(), "2025-06-18".into(), [7; 32], 1).unwrap();
        assert_eq!(delegated.suite, DELEGATED_ATTESTED_QUALIFICATION_SUITE);
        assert!(delegated.validate_for_server("notes", None).is_ok());
        let mut forged = delegated.clone();
        forged.suite = "oneiron.connector.forged.v1".into();
        assert!(forged.validate_for_server("notes", None).is_err());
    }
}
