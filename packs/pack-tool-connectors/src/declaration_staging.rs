// PORTED FROM crates/oneiron/src/connector_key/lifecycle/manifest_ops.rs @ fc850abbb26
// WAITS FOR its caller: the probes (`tools.qualify` and its runner), which need a request that leaves (G19).
//! The pure rules of staging a server's declaration (old lines 111-147, 176-215, 498-535): which drift a new
//! declaration makes against what the server holds, that a staged declaration is whole and within its bound, that
//! a probe listing declares what the candidate declares, and the form of a report hash. Reading and writing the
//! server's row, running the probes and the qualify step stay with the spine.

use std::collections::BTreeSet;

use serde_json::Value;

use crate::bounds::ParseBounds;
use crate::declaration_drift::{DeclarationDrift, ResolvedDeclaration, ToolDeclaration};
use crate::qualification_receipt::validate_protocol_revision;

/// A server's protocol revision can change only through its own revise step when it came from a catalog.
pub const CATALOG_REVISION_CHANGE: &str = "catalog protocol changes go through revise_connector_protocol";

/// The drift a new declaration at `revision` makes against what the server holds: its retained declaration and
/// pinned revision, if any. A server pinned to another revision with nothing retained, or one with a declaration
/// but no pin, is refused; a catalog server whose revision would change is refused (`CATALOG_REVISION_CHANGE`).
pub fn staging_drift(
    retained: Option<&ResolvedDeclaration>,
    pinned_revision: Option<&str>,
    declaration: &ResolvedDeclaration,
    revision: &str,
    from_catalog: bool,
) -> Result<DeclarationDrift, String> {
    let drift = match (retained, pinned_revision) {
        (Some(old), Some(old_revision)) => DeclarationDrift::between(old, declaration, old_revision, revision),
        (None, Some(pinned)) if pinned == revision => DeclarationDrift::first_registration(declaration),
        (None, None) => DeclarationDrift::first_registration(declaration),
        (None, Some(_)) => return Err(CATALOG_REVISION_CHANGE.to_owned()),
        (Some(_), None) => return Err("connector manifest pin incomplete".to_owned()),
    };
    if from_catalog && drift.requires_reregistration {
        return Err(CATALOG_REVISION_CHANGE.to_owned());
    }
    Ok(drift)
}

/// A staged declaration is one `resolve` makes, its revision is well formed, and its JSON is within
/// `manifest_bytes`. Answers the bytes its hash is taken of (the hash is the core's fingerprint).
pub fn validate_staged(declaration: &ResolvedDeclaration, revision: &str, bounds: &ParseBounds) -> Result<Vec<u8>, String> {
    let bytes = declaration.canonical_bytes(bounds)?;
    validate_protocol_revision(revision)?;
    if bytes.len() > bounds.manifest_bytes {
        return Err("resolved manifest exceeds aggregate bound".to_owned());
    }
    Ok(bytes)
}

/// One tool of a probe listing: what a probe session's `tools/list` showed.
#[derive(Debug, Clone, PartialEq)]
pub struct ProbeListedTool {
    pub name: String,
    pub trigger: Option<String>,
    pub input_schema: Value,
}

/// A probe listing is a literal declaration: it is compared only after the same resolution the candidate went
/// through. A listing carries no permission rows, no client capability and no output schema, so those come from
/// the candidate by tool name, and the candidate's elicitation declaration stands.
pub fn ensure_declared(candidate: &ResolvedDeclaration, listed: &[ProbeListedTool], bounds: &ParseBounds) -> Result<(), String> {
    let observed = ResolvedDeclaration::resolve(
        listed
            .iter()
            .map(|tool| {
                let known = candidate.tools().iter().find(|known| known.name == tool.name);
                ToolDeclaration {
                    name: tool.name.clone(),
                    permissions: known.map(|known| known.permissions.clone()).unwrap_or_default(),
                    triggers: tool.trigger.iter().cloned().collect::<BTreeSet<_>>(),
                    input_schema: tool.input_schema.clone(),
                    output_schema: known.and_then(|known| known.output_schema.clone()),
                }
            })
            .collect(),
        bounds,
    )?
    .with_elicitation(candidate.declares_elicitation());
    if observed != *candidate {
        return Err("connector declarations differ from candidate".to_owned());
    }
    Ok(())
}

/// A report hash is 64 hex digits; a qualify step that gives anything else has no report.
pub fn valid_report_hash(value: &str) -> bool {
    value.len() == 64 && value.bytes().all(|byte| byte.is_ascii_hexdigit())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn declaration(schema: Value) -> ResolvedDeclaration {
        let tool = ToolDeclaration {
            name: "search".into(),
            permissions: ["read".to_owned()].into(),
            triggers: ["manual".to_owned()].into(),
            input_schema: schema,
            output_schema: None,
        };
        ResolvedDeclaration::resolve(vec![tool], &ParseBounds::default()).unwrap()
    }

    #[test]
    fn the_drift_follows_what_the_server_holds() {
        let held = declaration(json!({"type":"object"}));
        let next = declaration(json!({"type":"object","properties":{"q":{"type":"string"}}}));
        assert!(staging_drift(Some(&held), Some("r1"), &next, "r1", false).unwrap().asks_owner_again());
        assert_eq!(staging_drift(None, None, &next, "r1", false).unwrap(), DeclarationDrift::first_registration(&next));
        assert!(staging_drift(None, Some("r1"), &next, "r1", false).is_ok());
        assert_eq!(staging_drift(None, Some("r0"), &next, "r1", false).unwrap_err(), CATALOG_REVISION_CHANGE);
        assert!(staging_drift(Some(&held), None, &next, "r1", false).unwrap_err().contains("pin incomplete"));
        assert_eq!(staging_drift(Some(&held), Some("r0"), &held, "r1", true).unwrap_err(), CATALOG_REVISION_CHANGE);
        assert!(staging_drift(Some(&held), Some("r0"), &held, "r1", false).unwrap().requires_reregistration);
    }

    #[test]
    fn a_staged_declaration_is_whole_and_within_its_bound() {
        let held = declaration(json!({"type":"object"}));
        assert!(validate_staged(&held, "2025-06-18", &ParseBounds::default()).is_ok());
        assert!(validate_staged(&held, "bad revision", &ParseBounds::default()).is_err());
        let small = ParseBounds { manifest_bytes: 10, ..ParseBounds::default() };
        assert!(validate_staged(&held, "r1", &small).unwrap_err().contains("aggregate bound"));
        assert!(valid_report_hash(&"a".repeat(64)) && !valid_report_hash(&"g".repeat(64)) && !valid_report_hash("ab"));
    }

    #[test]
    fn a_probe_listing_declares_what_the_candidate_declares() {
        let candidate = declaration(json!({"type":"object","properties":{"q":{"type":"string"}}}));
        let same = ProbeListedTool { name: "search".into(), trigger: Some("manual".into()), input_schema: json!({"type":"object","properties":{"q":{"type":"string"}}}) };
        assert!(ensure_declared(&candidate, &[same.clone()], &ParseBounds::default()).is_ok());
        let wider = ProbeListedTool { input_schema: json!({"type":"object"}), ..same.clone() };
        assert!(ensure_declared(&candidate, &[wider], &ParseBounds::default()).is_err());
        let extra = ProbeListedTool { name: "delete".into(), ..same.clone() };
        assert!(ensure_declared(&candidate, &[same, extra], &ParseBounds::default()).is_err());
    }
}
