//! Compatibility tests pinning the Gate-private `case_sources` projection directly against rows
//! written by the real `pack-experiment-loop` pack body in a real rooted vault.

use crate::set_up::*;
use core_gate::view::BodyOf;
use core_gate::view::case_sources::{
    EffectiveCaseExclusion, TABLE_CASE, TABLE_CASES, TABLE_FLAG, scan_candidate_writers,
    scan_snapshot,
};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::base::register::Name;
use core_pack_api::rows::scope::Moment;
use core_pack_api::rows::store::{Draft, Row, RowKey, Stamp, View};
use pack_experiment_loop::forms::{
    AuthorArgs, CaseDraft, CasePurpose, CohortState, Confirmed, CutAudit,
};
use pack_experiment_loop::{PACK, verbs};
use serde::Serialize;

struct StoredView(Vec<(RowKey, Row)>);

impl View for StoredView {
    fn get(&self, key: &RowKey) -> Option<Row> {
        self.0
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, r)| r.clone())
    }

    fn scan(&self, table: &Name, prefix: &[u8]) -> Vec<(Vec<u8>, Row)> {
        let mut out: Vec<(Vec<u8>, Row)> = self
            .0
            .iter()
            .filter(|(k, _)| &k.table == table && k.key.starts_with(prefix))
            .map(|(k, r)| (k.key.clone(), r.clone()))
            .collect();
        out.sort_by(|(a, _), (b, _)| a.cmp(b));
        out
    }

    fn seq(&self) -> u64 {
        0
    }
}

#[test]
fn gate_case_sources_projection_decodes_real_pack_rows_across_states_and_erases() {
    let mut bed = bed();
    few_families_suffice(&mut bed, 2);

    // 1. Real candidate (written by Wren), development cohort, and sealed held-out cohort.
    let made = bed.ready_candidate("compat-change");

    // 2. Pre-seal held-out cohort (NOT sealed yet, must already be protected).
    let fam = |tag: &[u8]| Id::of(Purpose::new("experiment.compat.fam"), &[tag]);
    let pre_seal_src = note(
        &mut bed.vault,
        "pre-seal held-out prompt text for near copy audit check",
        home(),
    );
    let pre_seal: CohortState = bed.vault.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: bed.thing.clone(),
            purpose: CasePurpose::HeldOut,
            cases: vec![CaseDraft {
                source: pre_seal_src.clone(),
                family: fam(b"pre-seal"),
                label: None,
            }],
        },
        home(),
    );
    assert!(!pre_seal.sealed);

    // 3. Development probe near the pre-seal held-out case to produce a real `experiment.flag` row.
    let probe_src = note(
        &mut bed.vault,
        "pre-seal held-out prompt text for near copy audit check today",
        home(),
    );
    let dev_probe: CohortState = bed.vault.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: bed.thing.clone(),
            purpose: CasePurpose::Development,
            cases: vec![CaseDraft {
                source: probe_src.clone(),
                family: fam(b"dev-probe"),
                label: None,
            }],
        },
        home(),
    );
    assert_eq!(dev_probe.cases, 1);

    // 4. Reference cohort (pre-seal, then also test retired held-out cohort).
    let ref_src = note(&mut bed.vault, "fixed reference prompt case", home());
    let reference: CohortState = bed.vault.owner(
        verbs::CASES_AUTHOR,
        &AuthorArgs {
            thing: bed.thing.clone(),
            purpose: CasePurpose::Reference,
            cases: vec![CaseDraft {
                source: ref_src.clone(),
                family: fam(b"reference"),
                label: None,
            }],
        },
        home(),
    );
    assert_eq!(reference.cases, 1);

    // 5. Expose and confirm `made.held_out` so it retires (retirement retains `purpose: HeldOut`).
    owner_confirming(&mut bed.vault, verbs::EXPOSE, &made.serving(), home());
    let _: Confirmed = bed.vault.owner(verbs::CONFIRM, &made.serving(), home());
    let retired_shown = bed.cohort_shown(made.held_out);
    assert!(retired_shown.state.retired);

    // 6. Inspect the REAL stored rows produced by `pack-experiment-loop`.
    let rows = bed.vault.stored_rows();
    let stored = StoredView(rows.clone());
    let scan = scan_snapshot(&stored);
    assert!(
        !scan.incomplete,
        "real pack-experiment-loop rows must decode cleanly without failing closed"
    );
    assert!(
        !scan.excluded.contains(&probe_src),
        "development source must not be excluded"
    );
    assert!(
        scan.excluded.contains(&pre_seal_src),
        "pre-seal held-out source must be excluded"
    );
    assert!(
        scan.excluded.contains(&ref_src),
        "reference source must be excluded"
    );
    for sealed in &made.sealed_cases {
        assert!(
            scan.excluded.contains(sealed),
            "retired held-out source must remain excluded for writer runs: {sealed:?}"
        );
    }

    // Real `experiment.candidate` writer decoding.
    let cand_scan = scan_candidate_writers(&stored);
    assert!(!cand_scan.incomplete);
    assert!(
        cand_scan.writers.contains(&bed.writer.person.0),
        "real CandidateRow writer must match Wren"
    );

    // Real `experiment.case` and `experiment.flag` rows referencing excluded sources are blocked.
    let eff = EffectiveCaseExclusion::Excluded(scan.excluded.clone());
    let body = BodyOf::Pack(PACK);
    let flag_rows: Vec<_> = rows.iter().filter(|(k, _)| k.table == TABLE_FLAG).collect();
    assert!(!flag_rows.is_empty(), "expected at least one real flag row");
    for (k, r) in &flag_rows {
        assert!(
            eff.blocks_row(&body, k, Some(r)),
            "flag row referencing pre-seal held-out source must be blocked"
        );
    }
    let case_rows: Vec<_> = rows.iter().filter(|(k, _)| k.table == TABLE_CASE).collect();
    let blocked_cases = case_rows
        .iter()
        .filter(|(k, r)| eff.blocks_row(&body, k, Some(r)))
        .count();
    let visible_cases = case_rows.len() - blocked_cases;
    assert_eq!(
        blocked_cases, 4,
        "2 retired held-out + 1 pre-seal held-out + 1 reference case rows must be blocked"
    );
    assert_eq!(
        visible_cases, 3,
        "2 dev + 1 dev-probe case rows must remain visible"
    );

    // 7. Reopen, erase one sealed source, and verify `scan_snapshot` still reports complete.
    bed.vault.reopen();
    bed.vault.erase(&pre_seal_src, home());
    let after_erase = StoredView(bed.vault.stored_rows());
    let scan_after_erase = scan_snapshot(&after_erase);
    assert!(
        !scan_after_erase.incomplete,
        "erased sealed case leaves Mark::Erased and must not trigger false incompleteness"
    );
    assert!(scan_after_erase.excluded.contains(&ref_src));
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

    let cohort_id = Id::of(Purpose::new("experiment.compat.legacy"), &[b"cohort"]);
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
    let draft = Draft::in_form(
        RowKey::by_id(TABLE_CASES, cohort_id),
        TABLE_CASES,
        home(),
        &legacy,
    )
    .expect("legacy cohort encodes");
    let (key, row) = draft.stamped(&Stamp {
        who: cohort_id,
        when: Moment(1),
        basis: cohort_id,
        machine: cohort_id,
    });
    let scan = scan_snapshot(&StoredView(vec![(key, row)]));
    assert!(
        !scan.incomplete,
        "legacy CohortRow without retired_at/retired_by must decode canonically"
    );
}
