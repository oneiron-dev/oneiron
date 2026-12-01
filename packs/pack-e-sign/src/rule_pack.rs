// PORTED FROM crates/oneiron/src/blob_artifact/esign/rules.rs @ fc850abbb26
// (with the forms of crates/oneiron-verb-wire/src/blob_artifact/esign/rules.rs)
//! The rules that come with the pack, by version: the default window and reminder steps, and the rows of law. A
//! change to them is judged here: a provable tightening, a refresh of citations, or a change that widens or cannot
//! be ordered. Who may make which change is the Gate's and the Settings'; this module only orders the change.
use crate::request_forms::EsignLifecycleRules;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// The one rule pack's id.
pub const RULE_PACK_ID: &str = "esign.rules";
/// The row of the review before completion (US UETA section 10): the one row that is never waived, rewritten or
/// removed. The design holds it to be law and not a vendor's term.
pub const REVIEW_BEFORE_COMPLETE_ROW: &str = "us.ueta.s10.review_before_complete";
/// The most rows a rule pack holds (added in the port: the old pack had no ceiling).
pub const RULE_ROWS_AT_MOST: usize = 4_096;
/// The longest text of one field of a row (added in the port).
pub const RULE_TEXT_BYTES_AT_MOST: usize = 16_384;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RulePack {
    pub pack_id: String,
    /// Every change advances it by at least one.
    pub pack_version: u32,
    /// The default row: a draft with no rules of its own carries a copy, so a later change never moves a draft.
    pub lifecycle: EsignLifecycleRules,
    /// The rows of law, one id each.
    pub rows: Vec<ComplianceRow>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceRow {
    pub id: String,
    /// The legal regime the row cites.
    pub regime: String,
    pub kind: ComplianceRowKind,
    /// `false` only for a legal requirement that cannot be waived.
    pub waivable: bool,
    /// What the row asks, in words.
    pub rule: String,
    pub source: ComplianceSource,
    /// Seconds of the moment the citation was last checked.
    pub verified_at: u64,
    /// The row's own version, at least 1.
    pub version: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum ComplianceRowKind {
    Requirement,
    Accommodation,
    Informational,
    Conditional,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ComplianceSource {
    pub citation: String,
    pub url: String,
}

/// How a proposed pack orders against the one in force.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuleChangeClass {
    /// Strictly narrower.
    Tightening,
    /// Citations, check dates or row versions only.
    MetadataRefresh,
    /// Wider, or not provably narrower.
    LooseningOrAmbiguous,
}

/// A refusal of a rule pack: the reason, and the row it names when one does.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RulePackRefused {
    pub reason: &'static str,
    pub row: Option<String>,
}

fn refused(reason: &'static str) -> RulePackRefused {
    RulePackRefused { reason, row: None }
}

fn text_fits(value: &str) -> bool {
    !value.trim().is_empty() && value.len() <= RULE_TEXT_BYTES_AT_MOST
}

/// Refuses a pack that cannot apply: run on the pack that comes with the pack, on every proposal before it is kept
/// and on every pack before it is put in force.
pub fn validate_rule_pack(pack: &RulePack) -> Result<(), RulePackRefused> {
    if pack.pack_id != RULE_PACK_ID {
        return Err(refused("the pack id is esign.rules"));
    }
    if pack.pack_version == 0 {
        return Err(refused("the pack version starts at 1"));
    }
    if pack.lifecycle.validate().is_err() {
        return Err(refused(
            "the lifecycle default row is not a valid lifecycle",
        ));
    }
    if pack.rows.len() > RULE_ROWS_AT_MOST {
        return Err(refused("too many compliance rows"));
    }
    let mut ids = BTreeSet::new();
    for row in &pack.rows {
        let filled = [
            &row.id,
            &row.regime,
            &row.rule,
            &row.source.citation,
            &row.source.url,
        ];
        if !filled.iter().all(|value| text_fits(value)) {
            return Err(refused("a compliance row has a blank required field"));
        }
        if row.verified_at == 0 || row.version == 0 {
            return Err(refused(
                "a compliance row needs a verified_at and a version",
            ));
        }
        if !ids.insert(row.id.as_str()) {
            return Err(refused("two compliance rows share one id"));
        }
    }
    match pack
        .rows
        .iter()
        .find(|row| row.id == REVIEW_BEFORE_COMPLETE_ROW)
    {
        Some(row) if !row.waivable && row.kind == ComplianceRowKind::Requirement => Ok(()),
        Some(_) => Err(refused(
            "the UETA section 10 review-before-complete row is a non-waivable requirement",
        )),
        None => Err(refused(
            "the non-waivable UETA section 10 review-before-complete row may not be removed",
        )),
    }
}

/// `Some(true)` when `proposed` is looser than `current`, `Some(false)` when tighter, `None` when equal;
/// `looser_when_greater` names the direction that widens.
fn order(current: u64, proposed: u64, looser_when_greater: bool) -> Option<bool> {
    (proposed != current).then_some((proposed > current) == looser_when_greater)
}

fn same_law(a: &ComplianceRow, b: &ComplianceRow) -> bool {
    a.kind == b.kind && a.regime == b.regime && a.rule == b.rule
}

/// Orders `proposed` against `current`; refuses a proposal that does not advance the version or that waives,
/// rewrites or removes a row that cannot be waived. Rows are looked up by id in a map: linear in the two packs.
pub fn classify_rule_change(
    current: &RulePack,
    proposed: &RulePack,
) -> Result<RuleChangeClass, RulePackRefused> {
    validate_rule_pack(proposed)?;
    if current.rows.len() > RULE_ROWS_AT_MOST {
        return Err(refused("too many compliance rows"));
    }
    if proposed.pack_version <= current.pack_version {
        return Err(refused("an amend must advance the pack version"));
    }
    let proposed_rows: BTreeMap<&str, &ComplianceRow> =
        proposed.rows.iter().map(|r| (r.id.as_str(), r)).collect();
    let current_rows: BTreeMap<&str, &ComplianceRow> =
        current.rows.iter().map(|r| (r.id.as_str(), r)).collect();
    for kept in current.rows.iter().filter(|row| !row.waivable) {
        let unchanged = proposed_rows
            .get(kept.id.as_str())
            .is_some_and(|row| !row.waivable && same_law(row, kept));
        if !unchanged {
            return Err(RulePackRefused {
                reason: "a non-waivable row may not be waived, rewritten or removed",
                row: Some(kept.id.clone()),
            });
        }
    }
    let (now_rules, new_rules) = (&current.lifecycle, &proposed.lifecycle);
    // A longer window or reminder cap, and an earlier or more frequent reminder, widen what the pack sends and how
    // long a link may sign; an unset link cap lets a link live to the deadline, the widest cap.
    let mut orders = vec![
        order(
            now_rules.expiry_after_seconds,
            new_rules.expiry_after_seconds,
            true,
        ),
        order(
            now_rules.reminder_cap_seconds,
            new_rules.reminder_cap_seconds,
            true,
        ),
        order(
            now_rules.first_reminder_after_seconds,
            new_rules.first_reminder_after_seconds,
            false,
        ),
        order(
            now_rules.repeat_reminder_every_seconds,
            new_rules.repeat_reminder_every_seconds,
            false,
        ),
        order(
            now_rules.token_cap_seconds.unwrap_or(u64::MAX),
            new_rules.token_cap_seconds.unwrap_or(u64::MAX),
            true,
        ),
    ];
    // A notice switch changes what a signer is told: never provably narrower.
    if now_rules.notices != new_rules.notices {
        orders.push(Some(true));
    }
    for row in &proposed.rows {
        match current_rows.get(row.id.as_str()) {
            // A new row waits for the Owner, as a new place's rows do.
            None => orders.push(Some(true)),
            Some(held) => {
                if !same_law(held, row) {
                    orders.push(Some(true));
                }
                if held.waivable && !row.waivable {
                    orders.push(Some(false));
                }
            }
        }
    }
    if current
        .rows
        .iter()
        .any(|held| !proposed_rows.contains_key(held.id.as_str()))
    {
        orders.push(Some(true));
    }
    let loosened = orders.contains(&Some(true));
    let tightened = orders.contains(&Some(false));
    Ok(match (loosened, tightened) {
        (true, _) => RuleChangeClass::LooseningOrAmbiguous,
        (false, true) => RuleChangeClass::Tightening,
        (false, false) => RuleChangeClass::MetadataRefresh,
    })
}

/// The pack in the order its hash is taken in: its rows by id. The hash itself is the core's.
pub fn canonical_rule_pack(pack: &RulePack) -> RulePack {
    let mut canonical = pack.clone();
    canonical.rows.sort_by(|left, right| left.id.cmp(&right.id));
    canonical
}

#[cfg(test)]
#[path = "rule_pack_tests.rs"]
mod tests;
