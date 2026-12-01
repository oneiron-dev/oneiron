//! The rows' validation and the shipped seed. Port of the old `campaign/compliance/pack_store.rs` (its loading,
//! validation and coverage; its persistence is the Gate's batch now). A set of rows that cannot be applied the
//! same way every time is refused before it is ever in force, seed or change.

use crate::declaration::SEED_JSON;
use crate::forms::{B2bExemption, CHANNEL_ANY, ExemptionEvidence, PLACE_NONE, RuleKind, RuleRow};
use crate::judge::{normalize_place, normalize_token, shape_defect};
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
    shipped().map(|seed| seed.rows)
}

/// The shipped seed, read once: its rows and the pack's standing warning (not legal advice, not every place;
/// carried, never suppressed).
pub struct Shipped {
    pub rows: Vec<RuleRow>,
    pub warning: String,
}

pub fn shipped() -> Result<Shipped, String> {
    let seed: SeedFile = serde_json::from_slice(SEED_JSON).map_err(|e| format!("the shipped seed does not read: {e}"))?;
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
    Ok(Shipped { rows, warning: seed.warning })
}

/// Refuses rows that cannot be applied the same way every time, naming the first defect.
pub fn validate(rows: &[RuleRow], strict_place: &str) -> Result<(), String> {
    if rows.is_empty() {
        return Err("rows must be present".into());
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

/// What a change or a verification is held to: every row it WRITES is whole, and the set that would be in force
/// is covered. A row it does not write is not read for its words, so a rule whose record does not show (its words
/// read as blank) blocks no change of another rule at the place.
pub fn validate_change(written: &[RuleRow], next: &[RuleRow], strict_place: &str) -> Result<(), String> {
    written.iter().try_for_each(validate_row)?;
    validate_coverage(next, strict_place)
}

/// The longest token a row takes: a ceiling in code, set high.
pub const MOST_TOKEN_BYTES: usize = 64;

fn is_token(token: &str) -> bool {
    !token.is_empty() && token.len() <= MOST_TOKEN_BYTES && token.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn validate_row(row: &RuleRow) -> Result<(), String> {
    let blank = [&row.place, &row.channel, &row.requirement, &row.penalty_note, &row.source.citation, &row.source.url].iter().any(|f| f.trim().is_empty());
    if blank {
        return Err("a rule row has a blank required field".into());
    }
    // A send's place and channel are compared in normal form: a row spelt otherwise would never bind, in silence.
    if (row.place != PLACE_NONE && row.place != normalize_place(&row.place)) || (row.channel != CHANNEL_ANY && row.channel != normalize_token(&row.channel)) {
        return Err(format!("a rule row's place or channel is not in normal form: {} {}", row.place, row.channel));
    }
    if row.verified_at == 0 || row.version == 0 {
        return Err("a rule row needs a verified_at and a version".into());
    }
    // The row in force stores these beside the states and numbers: a list source and a legal form are tokens, so
    // no free text enters the pack's own table (a token spelt otherwise would also never match a send's).
    let legal_forms = row.basis_requirement.iter().flat_map(|requirement| &requirement.any_of).flat_map(|branch| &branch.all_of).flat_map(|fact| &fact.tokens);
    if let Some(token) = row.prohibited_list_sources.iter().chain(legal_forms).find(|token| !is_token(token)) {
        return Err(format!("a list source or a legal form is a token of 1 to {MOST_TOKEN_BYTES} lower-case letters, digits and `_`; one of {} bytes is not", token.len()));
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
    if strict_place.trim().is_empty() || strict_place == PLACE_NONE {
        return Err("the strict place (compliance.strict_place) must name a place the rows name".into());
    }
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
