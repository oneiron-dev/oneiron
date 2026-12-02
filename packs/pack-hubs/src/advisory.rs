// PORTED FROM crates/oneiron/src/skill_hub/osv.rs @ fc850abbb26
//! The advisory lookup, the second filler of `hubs.scanner` (design choice 8, `// CHOICE[hubs-8]`): the
//! dependency coordinates of fetched bytes (names and versions only, never a file or a row), the bodies of
//! `POST https://api.osv.dev/v1/querybatch`, the reading of its answer, and the signal that answer makes.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use crate::signal::{ScanCompleteness, ScanRisk, ScanVerdict, SignalReceipt, ScanGovernance};

/// The provider of the advisory signal.
pub const ADVISORY_PROVIDER: &str = "oneiron.osv.v1";
/// The advisory service's host and path (the table of outside requests).
pub const ADVISORY_HOST: &str = "api.osv.dev";
pub const ADVISORY_PATH: &str = "/v1/querybatch";
/// The default of `hubs.scan.advisory_batch`: coordinates in one lookup.
pub const DEFAULT_ADVISORY_BATCH: usize = 256;
/// The default of `hubs.scan.advisory_answer_max_bytes`.
pub const DEFAULT_ADVISORY_ANSWER_MAX_BYTES: usize = 1_048_576;
/// The ecosystems a coordinate may name.
const ECOSYSTEMS: [&str; 8] = ["npm", "PyPI", "crates.io", "Go", "Maven", "NuGet", "RubyGems", "Packagist"];
/// The longest name, version or advisory id.
const TOKEN_MAX_BYTES: usize = 256;

const INVALID: &str = "invalid OSV dependency query or response";

/// One dependency by its registry identity.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DependencyCoordinate {
    pub ecosystem: String,
    pub name: String,
    pub version: String,
}

impl DependencyCoordinate {
    /// A known ecosystem, and a name and version made only of the allowed bytes.
    ///
    /// # Errors
    /// Any part is outside its rule.
    pub fn check(&self) -> Result<(), &'static str> {
        if !ECOSYSTEMS.contains(&self.ecosystem.as_str()) || !token(&self.name, true) || !token(&self.version, false) {
            return Err(INVALID);
        }
        Ok(())
    }
}

/// A name, version or id: 1 to 256 bytes of letters, digits and `._+-` (a package name also `/@:`), with no
/// `://` and no `..`.
fn token(text: &str, package: bool) -> bool {
    !text.is_empty()
        && text.len() <= TOKEN_MAX_BYTES
        && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"._+-".contains(&b) || (package && b"/@:".contains(&b)))
        && !text.contains("://")
        && !text.contains("..")
}

/// The coordinates a package's files declare: every `package-lock.json` (its `packages` under `node_modules/`,
/// links skipped, the row's own `name` over the path's) and every `requirements.txt` (`name==version` lines; a
/// comment, an option line or an environment marker is skipped). Sorted, without repeats, each checked: one bad
/// coordinate refuses the whole inventory. `files` are `(path, content)`.
///
/// # Errors
/// A lock file that is not JSON, a row with no version, a requirements file that is not UTF-8, or a coordinate
/// outside its rule.
pub fn dependency_inventory(files: &[(&str, &[u8])]) -> Result<Vec<DependencyCoordinate>, &'static str> {
    let mut coordinates = BTreeSet::new();
    for (path, content) in files {
        match path.rsplit('/').next() {
            Some("package-lock.json") => npm_lock(content, &mut coordinates)?,
            Some("requirements.txt") => pip_requirements(content, &mut coordinates)?,
            _ => {}
        }
    }
    let coordinates: Vec<_> = coordinates.into_iter().collect();
    coordinates.iter().try_for_each(DependencyCoordinate::check)?;
    Ok(coordinates)
}

fn npm_lock(content: &[u8], out: &mut BTreeSet<DependencyCoordinate>) -> Result<(), &'static str> {
    let value: serde_json::Value = serde_json::from_slice(content).map_err(|_| INVALID)?;
    let Some(packages) = value.get("packages").and_then(serde_json::Value::as_object) else {
        return Ok(());
    };
    for (path, row) in packages {
        let Some((_, name)) = path.rsplit_once("node_modules/") else { continue };
        if row.get("link").and_then(serde_json::Value::as_bool) == Some(true) {
            continue;
        }
        let version = row.get("version").and_then(serde_json::Value::as_str).ok_or(INVALID)?;
        let name = row.get("name").and_then(serde_json::Value::as_str).unwrap_or(name);
        out.insert(DependencyCoordinate { ecosystem: "npm".into(), name: name.into(), version: version.into() });
    }
    Ok(())
}

fn pip_requirements(content: &[u8], out: &mut BTreeSet<DependencyCoordinate>) -> Result<(), &'static str> {
    let text = std::str::from_utf8(content).map_err(|_| INVALID)?;
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or_default().trim();
        let Some((name, version)) = line.split_once("==") else { continue };
        if name.starts_with('-') || version.contains(';') {
            continue;
        }
        let version = version.split_whitespace().next().ok_or(INVALID)?;
        out.insert(DependencyCoordinate { ecosystem: "PyPI".into(), name: name.trim().into(), version: version.into() });
    }
    Ok(())
}

/// The bodies of the lookups, `batch` coordinates each (`hubs.scan.advisory_batch`, at least 1): JSON
/// `{"queries":[{"package":{"ecosystem":..,"name":..},"version":..}]}`. No coordinates make no lookup.
///
/// # Errors
/// A coordinate outside its rule, or a batch of 0.
pub fn advisory_request_bodies(coordinates: &[DependencyCoordinate], batch: usize) -> Result<Vec<Vec<u8>>, &'static str> {
    coordinates.iter().try_for_each(DependencyCoordinate::check)?;
    if batch == 0 {
        return Err(INVALID);
    }
    coordinates
        .chunks(batch)
        .map(|chunk| {
            let queries: Vec<_> = chunk
                .iter()
                .map(|d| serde_json::json!({"package": {"ecosystem": d.ecosystem, "name": d.name}, "version": d.version}))
                .collect();
            serde_json::to_vec(&serde_json::json!({ "queries": queries })).map_err(|_| INVALID)
        })
        .collect()
}

/// One answer of a lookup of `count` coordinates: one list of advisory ids for each, in order. Any status
/// outside 2xx, a body past `max_bytes` (`hubs.scan.advisory_answer_max_bytes`), a count that differs, an
/// `error` in a result or an id outside the token rule refuses the whole answer.
///
/// # Errors
/// The answer is refused as above.
pub fn read_advisory_answer(status: u16, body: &[u8], count: usize, max_bytes: usize) -> Result<Vec<Vec<String>>, &'static str> {
    if !(200..300).contains(&status) || body.len() > max_bytes {
        return Err(INVALID);
    }
    let value: serde_json::Value = serde_json::from_slice(body).map_err(|_| INVALID)?;
    let results = value.get("results").and_then(serde_json::Value::as_array).ok_or(INVALID)?;
    if results.len() != count {
        return Err(INVALID);
    }
    results
        .iter()
        .map(|result| {
            // A result the service paged (`next_page_token`) was not read whole: the lookup failed, and its
            // outcome is an unknown, partial signal, never a complete one.
            if !result.is_object() || result.get("error").is_some() || result.get("next_page_token").is_some() {
                return Err(INVALID);
            }
            let Some(vulns) = result.get("vulns") else { return Ok(Vec::new()) };
            vulns
                .as_array()
                .ok_or(INVALID)?
                .iter()
                .map(|vuln| {
                    let id = vuln.get("id").and_then(serde_json::Value::as_str).ok_or(INVALID)?;
                    if token(id, false) { Ok(id.to_owned()) } else { Err(INVALID) }
                })
                .collect()
        })
        .collect()
}

/// What the lookup could say.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DependencyScanStatus {
    NoCoordinates,
    Complete,
    Unavailable,
}

/// What a lookup comes to: its status, the advisory ids (sorted, without repeats), and the signal to keep, if
/// any. `answers` is `None` when no coordinate was asked about; `Some(Err)` when the lookup failed or was
/// refused. Unavailable keeps an `Unknown`/`Partial` signal, never a clean one; a complete lookup keeps a
/// signal when it found advisories or when this provider already said something of the hash
/// (`advisory_signal_kept_before`), so a clean answer can stand over an older finding.
#[must_use]
pub fn advisory_outcome(
    coordinates: usize,
    answers: Option<Result<Vec<Vec<String>>, &'static str>>,
    advisory_signal_kept_before: bool,
    scanned_at: u64,
) -> (DependencyScanStatus, Vec<String>, Option<SignalReceipt>) {
    let (status, ids) = match answers {
        None => (DependencyScanStatus::NoCoordinates, Vec::new()),
        Some(Ok(lists)) if lists.len() == coordinates && lists.iter().flatten().all(|id| token(id, false)) => {
            let ids: BTreeSet<String> = lists.into_iter().flatten().collect();
            (DependencyScanStatus::Complete, ids.into_iter().collect())
        }
        Some(_) => (DependencyScanStatus::Unavailable, Vec::new()),
    };
    let signal = |verdict, risk, completeness| SignalReceipt {
        provider: ADVISORY_PROVIDER.to_owned(),
        scanned_at,
        verdict,
        risk,
        completeness,
        governance: ScanGovernance::Recommended,
        scanned_at_declared: None,
        static_input_digest: None,
    };
    let receipt = match status {
        DependencyScanStatus::Unavailable => Some(signal(ScanVerdict::Unknown, ScanRisk::None, ScanCompleteness::Partial)),
        DependencyScanStatus::Complete if !ids.is_empty() => Some(signal(ScanVerdict::Suspicious, ScanRisk::High, ScanCompleteness::Complete)),
        DependencyScanStatus::Complete if advisory_signal_kept_before => Some(signal(ScanVerdict::Clean, ScanRisk::None, ScanCompleteness::Complete)),
        _ => None,
    };
    (status, ids, receipt)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn npm(name: &str, version: &str) -> DependencyCoordinate {
        DependencyCoordinate { ecosystem: "npm".into(), name: name.into(), version: version.into() }
    }

    #[test]
    fn the_inventory_reads_lock_files_and_requirements_and_nothing_else() {
        let lock = br#"{"packages":{"":{"name":"root"},"node_modules/left-pad":{"version":"1.3.0"},
            "node_modules/a/node_modules/@scope/b":{"version":"2.0.0"},"node_modules/linked":{"link":true},
            "node_modules/alias":{"name":"real","version":"0.1.0"}}}"#;
        let reqs = b"requests==2.31.0 # pinned\n-e git+x==1\nflask==3.0; python_version<'3'\nnumpy>=1\n";
        let files: [(&str, &[u8]); 3] = [("app/package-lock.json", lock), ("requirements.txt", reqs), ("SKILL.md", b"requests==9.9.9")];
        let got = dependency_inventory(&files).unwrap();
        let names: Vec<_> = got.iter().map(|c| (c.ecosystem.as_str(), c.name.as_str(), c.version.as_str())).collect();
        assert_eq!(names, [("PyPI", "requests", "2.31.0"), ("npm", "@scope/b", "2.0.0"), ("npm", "left-pad", "1.3.0"), ("npm", "real", "0.1.0")]);
    }

    #[test]
    fn a_bad_coordinate_refuses_the_inventory() {
        let lock = br#"{"packages":{"node_modules/evil":{"version":"https://example.test/../y"}}}"#;
        assert!(dependency_inventory(&[("package-lock.json", lock)]).is_err());
        assert!(dependency_inventory(&[("package-lock.json", br#"{"packages":{"node_modules/x":{}}}"#)]).is_err());
        assert!(npm("a..b", "1").check().is_err());
        assert!(DependencyCoordinate { ecosystem: "Cargo".into(), name: "x".into(), version: "1".into() }.check().is_err());
        assert!(npm(&"a".repeat(257), "1").check().is_err());
    }

    #[test]
    fn the_request_holds_names_and_versions_only_in_batches() {
        let coordinates: Vec<_> = (0..5).map(|i| npm(&format!("p{i}"), "1.0.0")).collect();
        let bodies = advisory_request_bodies(&coordinates, 2).unwrap();
        assert_eq!(bodies.len(), 3);
        let first: serde_json::Value = serde_json::from_slice(&bodies[0]).unwrap();
        assert_eq!(first, serde_json::json!({"queries":[{"package":{"ecosystem":"npm","name":"p0"},"version":"1.0.0"},{"package":{"ecosystem":"npm","name":"p1"},"version":"1.0.0"}]}));
        assert!(advisory_request_bodies(&[], 2).unwrap().is_empty());
        assert!(advisory_request_bodies(&coordinates, 0).is_err());
    }

    #[test]
    fn a_credential_in_a_coordinate_is_refused_before_any_request() {
        let in_name = npm("https://stand-in-user:stand-in-secret@example.test/lodash", "4.17.21");
        let in_version = npm("lodash", "https://stand-in-user:stand-in-secret@example.test/archive");
        for coordinate in [in_name, in_version] {
            assert_eq!(advisory_request_bodies(&[npm("left-pad", "1.3.0"), coordinate], 256), Err(INVALID));
        }
    }

    #[test]
    fn the_answer_is_read_whole_or_refused() {
        let body = br#"{"results":[{},{"vulns":[{"id":"GHSA-1234"}]}]}"#;
        assert_eq!(read_advisory_answer(200, body, 2, 1024).unwrap(), vec![vec![], vec!["GHSA-1234".to_owned()]]);
        assert!(read_advisory_answer(429, body, 2, 1024).is_err());
        assert!(read_advisory_answer(200, body, 3, 1024).is_err());
        assert!(read_advisory_answer(200, body, 2, body.len() - 1).is_err());
        assert!(read_advisory_answer(200, br#"{"results":[{"error":"x"}]}"#, 1, 1024).is_err());
        // The service pages a long result: one that names a next page was not read whole, and is no complete answer.
        assert!(read_advisory_answer(200, br#"{"results":[{"vulns":[{"id":"GHSA-jf85-cpcp-j695","modified":"2024-02-16T08:18:21Z"}],"next_page_token":"stand-in-page-0002"}]}"#, 1, 1024).is_err());
        assert!(read_advisory_answer(200, br#"{"results":[{"vulns":[{"id":"a://b"}]}]}"#, 1, 1024).is_err());
    }

    #[test]
    fn unavailable_is_unknown_and_partial_never_clean() {
        let (status, ids, signal) = advisory_outcome(1, Some(Err(INVALID)), false, 9);
        assert_eq!((status, ids.len()), (DependencyScanStatus::Unavailable, 0));
        let signal = signal.unwrap();
        assert_eq!((signal.verdict, signal.completeness), (ScanVerdict::Unknown, ScanCompleteness::Partial));
        let (status, _, signal) = advisory_outcome(0, None, true, 9);
        assert_eq!((status, signal), (DependencyScanStatus::NoCoordinates, None));
    }

    #[test]
    fn a_complete_lookup_keeps_a_finding_or_a_clean_answer_over_an_older_one() {
        let lists = vec![vec!["B-2".to_owned(), "A-1".to_owned()], vec!["A-1".to_owned()]];
        let (_, ids, signal) = advisory_outcome(2, Some(Ok(lists)), false, 9);
        assert_eq!(ids, ["A-1", "B-2"]);
        assert_eq!(signal.unwrap().risk, ScanRisk::High);
        assert_eq!(advisory_outcome(1, Some(Ok(vec![vec![]])), false, 9).2, None);
        assert_eq!(advisory_outcome(1, Some(Ok(vec![vec![]])), true, 9).2.unwrap().verdict, ScanVerdict::Clean);
        assert_eq!(advisory_outcome(2, Some(Ok(vec![vec![]])), false, 9).0, DependencyScanStatus::Unavailable);
    }
}
