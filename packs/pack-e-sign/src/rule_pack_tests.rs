//! The cases of the old rule pack: the review row is never waived, and a change is ordered before it is put in force.
use super::*;
use crate::request_forms::EsignNoticeSwitches;

fn row(id: &str, waivable: bool) -> ComplianceRow {
    ComplianceRow {
        id: id.into(),
        regime: "US UETA/ESIGN".into(),
        kind: ComplianceRowKind::Requirement,
        waivable,
        rule: "the signer reviews before completing".into(),
        source: ComplianceSource {
            citation: "UETA s10".into(),
            url: "https://example.com/ueta".into(),
        },
        verified_at: 1,
        version: 1,
    }
}

fn pack(version: u32) -> RulePack {
    RulePack {
        pack_id: RULE_PACK_ID.into(),
        pack_version: version,
        lifecycle: EsignLifecycleRules {
            expiry_after_seconds: 7_776_000,
            first_reminder_after_seconds: 432_000,
            repeat_reminder_every_seconds: 172_800,
            reminder_cap_seconds: 2_592_000,
            notices: EsignNoticeSwitches::default(),
            token_cap_seconds: None,
        },
        rows: vec![
            row(REVIEW_BEFORE_COMPLETE_ROW, false),
            row("eu.eidas.notice", true),
        ],
    }
}

#[test]
fn a_pack_keeps_the_review_row_as_a_requirement_that_cannot_be_waived() {
    assert!(validate_rule_pack(&pack(1)).is_ok());
    let mut waived = pack(1);
    waived.rows[0].waivable = true;
    assert!(validate_rule_pack(&waived).is_err());
    let mut removed = pack(1);
    removed.rows.remove(0);
    assert!(validate_rule_pack(&removed).is_err());
    let mut twice = pack(1);
    twice.rows.push(row("eu.eidas.notice", true));
    assert_eq!(
        validate_rule_pack(&twice).unwrap_err().reason,
        "two compliance rows share one id"
    );
    let mut blank = pack(1);
    blank.rows[1].source.url = " ".into();
    assert!(validate_rule_pack(&blank).is_err());
    assert!(validate_rule_pack(&pack(0)).is_err());
}

#[test]
fn a_change_is_ordered_against_the_pack_in_force() {
    let current = pack(1);
    assert_eq!(
        classify_rule_change(&current, &pack(1)).unwrap_err().reason,
        "an amend must advance the pack version"
    );
    let mut refreshed = pack(2);
    refreshed.rows[1].verified_at = 99;
    assert_eq!(
        classify_rule_change(&current, &refreshed),
        Ok(RuleChangeClass::MetadataRefresh)
    );
    let mut shorter = pack(2);
    shorter.lifecycle.expiry_after_seconds -= 1;
    assert_eq!(
        classify_rule_change(&current, &shorter),
        Ok(RuleChangeClass::Tightening)
    );
    let mut capped = pack(2);
    capped.lifecycle.token_cap_seconds = Some(86_400);
    assert_eq!(
        classify_rule_change(&current, &capped),
        Ok(RuleChangeClass::Tightening)
    );
    let mut made_law = pack(2);
    made_law.rows[1].waivable = false;
    assert_eq!(
        classify_rule_change(&current, &made_law),
        Ok(RuleChangeClass::Tightening)
    );
    let mut sooner = pack(2);
    sooner.lifecycle.first_reminder_after_seconds -= 1;
    assert_eq!(
        classify_rule_change(&current, &sooner),
        Ok(RuleChangeClass::LooseningOrAmbiguous)
    );
    let mut quiet = pack(2);
    quiet.lifecycle.notices.expiry = false;
    assert_eq!(
        classify_rule_change(&current, &quiet),
        Ok(RuleChangeClass::LooseningOrAmbiguous)
    );
    let mut dropped = pack(2);
    dropped.rows.pop();
    assert_eq!(
        classify_rule_change(&current, &dropped),
        Ok(RuleChangeClass::LooseningOrAmbiguous)
    );
    let mut added = pack(2);
    added.rows.push(row("uk.eca.notice", true));
    assert_eq!(
        classify_rule_change(&current, &added),
        Ok(RuleChangeClass::LooseningOrAmbiguous)
    );
}

#[test]
fn a_change_never_rewrites_a_row_that_cannot_be_waived() {
    let mut current = pack(1);
    current.rows[1].waivable = false;
    let mut rewritten = pack(2);
    rewritten.rows[1].waivable = false;
    rewritten.rows[1].rule = "something else".into();
    let refusal = classify_rule_change(&current, &rewritten).unwrap_err();
    assert_eq!(refusal.row.as_deref(), Some("eu.eidas.notice"));
    let in_order = canonical_rule_pack(&pack(1));
    assert_eq!(in_order.rows[0].id, "eu.eidas.notice");
}
