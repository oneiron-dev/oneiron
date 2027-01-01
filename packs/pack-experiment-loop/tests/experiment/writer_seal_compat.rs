use crate::set_up::*;
use core_gate::view::BodyOf;
use core_gate::view::case_sources::{
    EffectiveCaseExclusion, TABLE_CASE, TABLE_CASES, TABLE_FLAG, scan_candidate_writers, scan_snapshot,
};
use core_pack_api::base::fingerprint::Id;
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Draft, RowKey};
use pack_experiment_loop::forms::{CaseDraft, CasePurpose, CutAudit};
use pack_experiment_loop::PACK;
use proofs_host::models::{Rows, id, stamp};
use serde::Serialize;

#[test]
fn gate_case_sources_projection_decodes_real_pack_rows_across_states_and_erases() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);

    let made = bed.ready_candidate("compat-change");
    let mut add = |purpose, text: &str| {
        let source = note(&mut bed.vault, text, home());
        let draft = CaseDraft { source: source.clone(), family: id(text), label: None };
        let cut = bed.author(purpose, vec![draft]);
        assert_eq!(cut.cases, 1);
        assert!(!cut.sealed);
        source
    };
    let prompt = "pre-seal held-out prompt text for near copy audit check";
    let pre_seal = add(CasePurpose::HeldOut, prompt);
    let probe = add(CasePurpose::Development, &format!("{prompt} today"));
    let reference = add(CasePurpose::Reference, "fixed reference prompt case");
    expose_and_confirm(&mut bed.vault, made.serving());
    assert!(bed.cohort_shown(made.held_out).state.retired);

    let stored = Rows(bed.vault.rows_and_reopen().into_iter().collect());
    let scan = scan_snapshot(&stored);
    assert!(!scan.incomplete);
    assert!(!scan.excluded.contains(&probe));
    let mut expected = made.sealed_cases;
    expected.extend([pre_seal.clone(), reference.clone()]);
    assert_eq!(scan.excluded, expected.into_iter().collect());
    let writers = scan_candidate_writers(&stored);
    assert!(!writers.incomplete && writers.writers.contains(&bed.writer.person.0));

    let exclusion = EffectiveCaseExclusion::Excluded(scan.excluded);
    let (mut flags, mut blocked, mut visible) = (0, 0, 0);
    for (key, row) in &stored.0 {
        let hidden = exclusion.blocks_row(&BodyOf::Pack(PACK), key, Some(row));
        if key.table == TABLE_FLAG {
            assert!(hidden, "a near-copy flag discloses the held-out text");
            flags += 1;
        } else if key.table == TABLE_CASE {
            if hidden {
                blocked += 1;
            } else {
                visible += 1;
            }
        }
    }
    assert!(flags > 0);
    assert_eq!((blocked, visible), (4, 3));
    bed.vault.erase(&pre_seal, home());
    let after = scan_snapshot(&Rows(bed.vault.rows_and_reopen().into_iter().collect()));
    assert!(!after.incomplete && after.excluded.contains(&reference));
}

#[test]
fn gate_case_sources_decodes_legacy_cohort_row_without_retirement_fields() {
    #[derive(Serialize)]
    struct LegacyCohortRow {
        thing: RowKey,
        purpose: CasePurpose,
        sealed: bool,
        retired: bool,
        cases: u32,
        servings: u32,
        cut_at: Moment,
        cut_by: Id,
        audit: CutAudit,
    }

    let cohort_id = id("cohort");
    let thing = RowKey::by_id(Name::new("memory.record"), cohort_id);
    let legacy = LegacyCohortRow {
        thing,
        purpose: CasePurpose::HeldOut,
        sealed: true,
        retired: false,
        cases: 0,
        servings: 0,
        cut_at: Moment(1),
        cut_by: cohort_id,
        audit: CutAudit::default(),
    };
    let draft =
        Draft::in_form(RowKey::by_id(TABLE_CASES, cohort_id), TABLE_CASES, home(), &legacy).expect("legacy cohort encodes");
    let stored = Rows([draft.stamped(&stamp("legacy cohort"))].into());
    assert!(!scan_snapshot(&stored).incomplete);
}
