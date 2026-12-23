//! The fit's read against the REAL pack `standing-questions` (the crate `pack-standing-questions`, landed, a
//! dev-dependency), not a stand-in of it: its read `standq.labels` is installed in the base host beside this pack. The
//! forms of the read are one type for both packs (`forms-typed-judgments`, held by its kept bytes).

use core_gate::ReceiptEnd;
use core_pack_api::decls::grant::pack_holder;
use pack_typed_judgments::forms::FitRow;
use pack_typed_judgments::{PACK, body, declaration, kinds, verbs};
use proofs_host::{Build, Vault};

/// The fit's job reads its labels through `standq.labels` of the REAL pack, installed in the base host, nested in its
/// own firing under the pack's Grant. With no label in the vault (none can be written until the core's typed decision
/// lands, need G9) the read is SERVED with no label: the run is applied with no `judge.labels_not_served`, and no fit
/// row stands. Red before the read was wired (every firing ended `judge.labels_not_served`), and red while the
/// pack's Grant does not name `standq.labels` (the nested read is refused and the firing says it was not served).
#[test]
fn the_fit_job_reads_the_real_standq_labels_and_with_no_label_writes_no_fit() {
    let build = Build::default().with_pack(pack_standing_questions::declaration(), pack_standing_questions::body()).with_pack(declaration(), body());
    let mut vault = Vault::open(build);
    vault.install(&pack_standing_questions::declaration());
    let report = vault.install(&declaration());
    let fired: Vec<_> = report.receipts.iter().filter(|r| r.verb == verbs::FIT_RUN && r.actor == pack_holder(&PACK) && !r.under.is_empty()).collect();
    assert_eq!(fired.len(), 1, "the fit job fires at the first tick after the install");
    assert_eq!((fired[0].end.clone(), fired[0].word.clone()), (ReceiptEnd::Applied, None), "the read of the real pack's labels was served");
    assert!(vault.rows_of::<FitRow>(&kinds::TABLE_FIT).is_empty(), "no label, no fit");
}
