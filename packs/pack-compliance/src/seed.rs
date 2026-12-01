//! The rows' validation and the shipped seed. Port of the old `campaign/compliance/pack_store.rs` (its loading,
//! validation and coverage; its persistence is the Gate's batch now). A set of rows that cannot be applied the
//! same way every time is refused before it is ever in force, seed or change.

use crate::declaration::SEED_JSON;
use crate::forms::{B2bExemption, ExemptionEvidence, PLACE_NONE, RuleKind, RuleRow};
use crate::judge::shape_defect;
use serde::Deserialize;
use std::collections::BTreeSet;

/// The old pack file around its rows: the dials (now Settings, whose defaults are these values), the pack-wide
/// lists the rows now carry each, and the warning.
#[derive(Deserialize)]
struct SeedFile {
    strict_pole_jurisdiction: String,
    prohibited_list_provenance_classes: Vec<String>,
    conditional_exemption_evidence: Vec<SeedBinding>,
    warning: String,
    rows: Vec<RuleRow>,
}

#[derive(Deserialize)]
struct SeedBinding {
    jurisdiction: String,
    evidence: ExemptionEvidence,
}

/// The shipped rows, each carrying what the old pack held for all of them: a conditional lawful-basis row the
/// evidence of the FIRST binding of its place (a later one was inert), a source-hygiene row the prohibited list.
pub fn seed_rows() -> Result<Vec<RuleRow>, String> {
    let seed = seed_file()?;
    let mut rows = seed.rows;
    for row in &mut rows {
        if row.kind == RuleKind::LawfulBasis && row.b2b_exemption == B2bExemption::Conditional && row.basis_requirement.is_none() {
            row.exemption_evidence = seed.conditional_exemption_evidence.iter().find(|b| b.jurisdiction == row.place).map(|b| b.evidence);
        }
        if row.kind == RuleKind::SourceHygiene {
            row.prohibited_list_sources = seed.prohibited_list_provenance_classes.clone();
        }
    }
    validate(&rows, &seed.strict_pole_jurisdiction)?;
    Ok(rows)
}

/// The pack's standing warning: not legal advice, not every place. Carried, never suppressed.
pub fn warning() -> String {
    seed_file().map(|seed| seed.warning).unwrap_or_default()
}

fn seed_file() -> Result<SeedFile, String> {
    serde_json::from_slice(SEED_JSON).map_err(|e| format!("the shipped seed does not read: {e}"))
}

/// Refuses rows that cannot be applied the same way every time, naming the first defect.
pub fn validate(rows: &[RuleRow], strict_place: &str) -> Result<(), String> {
    if rows.is_empty() {
        return Err("rows must be present".into());
    }
    if strict_place.trim().is_empty() || strict_place == PLACE_NONE {
        return Err("the strict place (compliance.strict_place) must name a place the rows name".into());
    }
    let mut keys = BTreeSet::new();
    for row in rows {
        validate_row(row)?;
        if !keys.insert(row.rule_ref()) {
            return Err(format!("two rows of one place, channel and kind: {} {} {}", row.place, row.channel, row.kind.as_str()));
        }
    }
    validate_coverage(rows, strict_place)
}

fn validate_row(row: &RuleRow) -> Result<(), String> {
    let blank = [&row.place, &row.channel, &row.requirement, &row.penalty_note, &row.source.citation, &row.source.url].iter().any(|f| f.trim().is_empty());
    if blank {
        return Err("a rule row has a blank required field".into());
    }
    if row.verified_at == 0 || row.version == 0 {
        return Err("a rule row needs a verified_at and a version".into());
    }
    if let Some(requirement) = &row.basis_requirement {
        if row.kind != RuleKind::LawfulBasis {
            return Err("only a lawful-basis row carries a basis requirement".into());
        }
        if let Some(defect) = shape_defect(requirement) {
            return Err(defect.into());
        }
    }
    Ok(())
}

/// Every disposition the evaluator relies on must be there.
fn validate_coverage(rows: &[RuleRow], strict_place: &str) -> Result<(), String> {
    if !rows.iter().any(|row| row.place == PLACE_NONE) {
        return Err("the rows need an explicit unknown-place disposition row (place `none`)".into());
    }
    if !rows.iter().any(|row| row.place == strict_place) {
        return Err(format!("the strict place {strict_place} has no rows (compliance.strict_place)"));
    }
    // A row with a lawful basis as data is checked against it alone, so it needs no evidence.
    let unbound = rows.iter().any(|row| {
        row.b2b_exemption == B2bExemption::Conditional
            && row.kind == RuleKind::LawfulBasis
            && row.basis_requirement.is_none()
            && row.place != PLACE_NONE
            && row.exemption_evidence.is_none()
    });
    if unbound {
        return Err("a conditional lawful-basis row names no exemption evidence".into());
    }
    Ok(())
}
