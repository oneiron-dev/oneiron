//! NOT PASSED TODAY, and kept on the lead's word: the fit job reads the label rows that another pack keeps. Today's
//! core gives a pack's body no row of another pack's plain table, whatever its reader rule (need JUDGE-N1 in
//! `CORE-CHANGE-REQUESTS.md`), so the job is shown none of the 60 rows below and writes no fit. This test FAILS until
//! the core gives those rows; it leans on no gap and needs no change then.

use super::label_fixture::{self, KIND_LABEL, Seed};
use core_pack_api::base::fingerprint::{Id, Purpose};
use core_pack_api::rows::scope::Place;
use pack_typed_judgments::forms::{AnswerRoute, FitRow, LabelledAnswer};
use pack_typed_judgments::values::Rung;
use pack_typed_judgments::{body, declaration, kinds};
use proofs_host::{Build, Vault};

const TEST: Purpose = Purpose::new("judge.real_vault_test");

fn label(i: u32) -> LabelledAnswer {
    LabelledAnswer {
        question: "example.question.is_spam".into(),
        version: 1,
        answer: Id::of(TEST, &[b"answer", &i.to_le_bytes()]),
        fact: Id::of(TEST, &[b"fact", &i.to_le_bytes()]),
        label: i % 3 != 0,
        weight_permille: 1000,
        chance_permille: ((i * 37) % 1001) as u16,
        route: AnswerRoute::Direct { rung: Rung::DecisionWire },
        model: Id::of(TEST, &[b"model"]),
        policy: 1,
        yes_no: Some(true),
    }
}

#[test]
fn the_fit_job_reads_the_label_rows_another_pack_keeps_and_writes_their_fit_at_their_place() {
    let home = Place::whole_world(Id::of(TEST, &[b"home"]));
    let mut vault = Vault::open(Build::default().with_pack(label_fixture::declaration(), label_fixture::body()).with_pack(declaration(), body()));
    vault.install(&label_fixture::declaration());
    let wrote: u32 = vault.owner(label_fixture::SEED, &Seed { rows: (0..60).map(label).collect() }, home);
    assert_eq!(wrote, 60);
    // The install's tick fires the fit job, the pack's own act under its own Grant, which asks the core's read power.
    vault.install(&declaration());
    // First, the rows the job should have been shown are there: 60 labels at home, read by anyone in the place.
    let rows = vault.stored_rows();
    let labels = rows.iter().filter(|(key, row)| key.table == KIND_LABEL && row.place == home && row.read::<LabelledAnswer>().is_some()).count();
    assert_eq!(labels, 60, "the fixture's 60 label rows are stored at home");
    // Then the fit of those 60 rows, at their place. Fails while need JUDGE-N1 is open: the job is shown none of them.
    let fits: Vec<(Place, u32)> = rows.iter().filter(|(key, _)| key.table == kinds::TABLE_FIT).map(|(_, row)| (row.place, row.read_in_form::<FitRow>().map(|fit| fit.fit_pairs + fit.check_pairs).expect("a fit row in its form"))).collect();
    assert_eq!(fits, [(home, 60)], "need JUDGE-N1: the fit job must be given another pack's label rows; today it is given none of the 60");
}
